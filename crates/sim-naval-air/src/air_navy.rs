//! Air and naval operations: air zones, wings and missions, fleets, convoys and
//! raiding. Methods of `World`, called from `World::step_day` in the parent module.

use crate::NavalAirHost;
use crate::air_hour_runtime::reconcile_air_hour_identities;
use crate::air_training::reconcile_air_wing_pilots;
use crate::aircraft_designs::{aircraft_design_profile, aircraft_wing_batches};
use crate::aircraft_service::commit_aircraft_service_with_crew;
use crate::aircraft_service::transfers::{native_land_air_reinforcements, synchronize_aircraft_service};
use crate::carrier_aircraft::{carrier_reinforcement_blocked, reconcile_carrier_air_wings, reinforce_carrier_air_wings};
use crate::naval_organization::reconcile_naval_organization;
use crate::naval_refit_voyages::prune_naval_refit_voyages;
use crate::naval_repair_return::prune_naval_repair_returns;
use crate::naval_transfer_voyages::prune_naval_transfer_voyages;
use aoww_data::defines::Defines;
use aoww_navy::naval_ship_runtime::{ShipId, ShipStatus};
use aoww_types::CountryId;
use aoww_world::state::raids;
use aoww_world::types::{AirWing, AirWingType, NavalMission, take_planes};
use aoww_world::{NONE, World};
use std::collections::{BTreeMap, BTreeSet};

/// Strike inputs collected alongside presence from the same wing assessments.
/// Presence-only callers still build and discard these tables, as before.
pub struct AirOperationStrikeInputs {
    zones: usize,
    states: usize,
    bombers: BTreeMap<(usize, usize), i32>,
    logistics: BTreeMap<(usize, usize), i32>,
    ports: BTreeMap<(usize, usize), i32>,
    naval: BTreeMap<(usize, usize), i32>,
}

/// Share of full mission efficiency a wing of `wing_type` has `days` days after
/// a region change. The game (`NAir`) drops efficiency by
/// `EFFICIENCY_REGION_CHANGE_PENALTY_FACTOR` and regains
/// `EFFICIENCY_REGION_CHANGE_DAILY_GAIN_<TYPE>` per day, applied hourly; gains
/// are linear, so the daily step reads the same value at each day boundary.
pub fn region_recovery(d: &Defines, wing_type: AirWingType, days: u16) -> f64 {
    region_recovery_hours(d, wing_type, days as u64 * 24)
}
pub fn region_recovery_hours(d: &Defines, wing_type: AirWingType, hours: u64) -> f64 {
    let gain = match wing_type {
        AirWingType::Fighter => d.efficiency_gain_fighter,
        AirWingType::CAS => d.efficiency_gain_cas,
        AirWingType::StrategicBomber => d.efficiency_gain_strategic_bomber,
        // NAir has no key of its own for transport planes: the default gain.
        AirWingType::Transport | AirWingType::Scout => d.efficiency_gain_default,
    };
    aoww_air_service::wing_policy::region_recovery_hours_for_gain(d.efficiency_region_change_penalty, gain, hours)
}

/// Exact homogeneous physical-profile provenance. None means anonymous,
/// missing/ambiguous types or mixed recovery subtypes; the existing wing
/// compatibility policy remains in force, rather than inventing weights.
/// This is a pure projection and does not create a new regional clock.
pub fn air_wing_region_recovery_gain(w: &World, wing_id: u32) -> Option<(&'static str, f32)> {
    let wing = w.air.wings.iter().find(|w| w.id == wing_id)?;
    known_air_region_recovery_gain(w, wing)
}

pub fn known_air_region_recovery_gain(w: &World, wing: &AirWing) -> Option<(&'static str, f32)> {
    let batches = aircraft_wing_batches(w, wing)
        .into_iter()
        .filter(|&(_, n)| n > 0)
        .map(|(model, n)| Some((aircraft_design_profile(w, model?)?.types.clone(), n)))
        .collect::<Option<Vec<_>>>()?;
    let subtype = aoww_air_service::wing_policy::air_region_recovery_subtype(batches, wing.count)?;
    let d = &w.st.defines;
    Some((
        subtype,
        match subtype {
            "fighter" => d.efficiency_gain_fighter,
            "cas" => d.efficiency_gain_cas,
            "naval_bomber" => d.efficiency_gain_naval_bomber,
            "tactical_bomber" => d.efficiency_gain_tactical_bomber,
            "strategic_bomber" => d.efficiency_gain_strategic_bomber,
            _ => return None,
        },
    ))
}

pub fn air_region_recovery_hours(w: &World, wing: &AirWing, hours: u64) -> f64 {
    let Some((_, gain)) = known_air_region_recovery_gain(w, wing) else {
        return region_recovery_hours(&w.st.defines, wing.wing_type, hours);
    };
    aoww_air_service::wing_policy::region_recovery_hours_for_gain(w.st.defines.efficiency_region_change_penalty, gain, hours)
}

/// Whether coastal province `p` is held by `owner` or an ally.
pub fn is_port_of(w: &World, host: &dyn NavalAirHost, p: usize, owner: CountryId) -> bool {
    if !w.st.map.defs.get(p).is_some_and(|d| d.coastal) || aoww_world::helpers::built_naval_base_level(w, aoww_types::cast::to_u32(p)) == 0
    {
        return false;
    }
    let Some(&c) = w.controller.get(p) else { return false };
    c == owner || (c != NONE && host.is_ally(w, owner, c))
}

pub use aoww_world::shared_reads::reserves;

/// Whether state `s` has an air base and belongs to `owner`.
/// A state with an air base held by `owner`, or by its host for a government in exile with
/// enough legitimacy (`flies_from_host`).
pub fn is_air_base_of(w: &World, host: &dyn crate::NavalAirLogisticsHost, s: usize, owner: CountryId) -> bool {
    if s >= w.st.states.len() || w.buildings.state_air_base.get(s).copied().unwrap_or(0) == 0 {
        return false;
    }
    let holder = crate::state_holder(w, s);
    holder == owner || (holder != NONE && host.flies_from_host(w, owner, CountryId(holder)))
}

/// A new wing of `count` planes at `base_state`, flying the type's usual
/// mission over the base's own air zone. The caller pushes it.
pub fn new_wing(w: &mut World, host: &dyn NavalAirHost, owner: CountryId, base_state: u16, wing_type: AirWingType, count: u32) -> AirWing {
    let id = w.air.air_service.next_wing_id;
    w.air.air_service.next_wing_id += 1;
    let xp = host.exile_starting_wing_experience(w, owner);
    if xp > 0 {
        w.air.wing_experience.push(raids::WingExperience { wing: id, xp: aoww_types::cast::to_u16(xp) });
        w.air.wing_experience.sort_by_key(|r| r.wing);
    }
    AirWing {
        id,
        owner: owner.raw(),
        base_state,
        wing_type,
        count,
        target_zone: Some(w.st.state_air_zone.get(base_state as usize).copied().unwrap_or(0)),
        mission: wing_type.default_mission(),
        mission_efficiency: 100,
        days_in_zone: 90,
    }
}

pub use aoww_world::shared_reads::force_balance;

/// Wings and fleets under strength take up to 5 planes / 2 ships a day
/// from the reserve (new aircraft and ships from production land there).
pub fn reinforce_wings_and_fleets(world: &mut World, host: &dyn NavalAirHost) {
    reconcile_air_wing_pilots(world, host);
    let mut reserve = reserves(world);
    let original_wings = world.air.wings.clone();
    let original_service = world.air.air_service.aircraft_service.clone();
    let original_exile_crew = world.people.exile.air_wings.clone();
    let original_manpower = world.pools.manpower.clone();
    let original_exile_veterans = world.people.exile.veteran_manpower.clone();
    let carrier_blocked: BTreeSet<_> = world
        .air
        .wings
        .iter()
        .filter(|w| {
            carrier_reinforcement_blocked(world, w.id)
                || world
                    .air
                    .airborne_runtime
                    .flights
                    .iter()
                    .any(|flight| flight.wings.iter().any(|busy| busy.wing == w.id && busy.phase != 3))
        })
        .map(|w| w.id)
        .collect();
    let land_result = if world.st.unit_data.air_wings.units.is_empty() {
        for w in &mut world.air.wings {
            if carrier_blocked.contains(&w.id) {
                continue;
            }
            let Some(res) = reserve.get_mut(w.owner as usize) else { continue };
            let pool = match w.wing_type {
                AirWingType::Fighter => &mut res.fighters,
                AirWingType::CAS => &mut res.cas,
                AirWingType::StrategicBomber => &mut res.bombers,
                AirWingType::Transport => &mut res.transports,
                AirWingType::Scout => &mut res.scouts,
            };
            let capacity = aoww_types::cast::to_u32(world.st.defines.wing_size.max(1)).min(world.st.defines.air_wing_max_size);
            let add = capacity.saturating_sub(w.count).min(5).min(aoww_types::cast::to_u32((*pool).max(0)));
            w.count += add;
            *pool -= aoww_types::cast::to_i32(add);
        }
        synchronize_aircraft_service(world, host)
    } else {
        native_land_air_reinforcements(world, host, &carrier_blocked).and_then(|(ledger, growth)| {
            for w in &mut world.air.wings {
                if let Some(&n) = growth.get(&w.id) {
                    w.count += n;
                }
            }
            commit_aircraft_service_with_crew(world, host, ledger, true)
        })
    };
    // Both paths settle actual land draws before carriers can spend stock.
    if let Err(e) = land_result {
        world.air.wings = original_wings;
        world.air.air_service.aircraft_service = original_service;
        world.people.set_exile_air_crews(original_exile_crew, original_exile_veterans);
        world.pools.restore_manpower(original_manpower);
        host.diag(&format!("aircraft reinforcement refused: {e}"));
        return;
    }
    reinforce_carrier_air_wings(world, host);
    if let Err(e) = synchronize_aircraft_service(world, host) {
        world.air.wings = original_wings;
        world.air.air_service.aircraft_service = original_service;
        world.people.set_exile_air_crews(original_exile_crew, original_exile_veterans);
        world.pools.restore_manpower(original_manpower);
        host.diag(&format!("aircraft reinforcement refused: {e}"));
        return;
    }
    reconcile_air_wing_pilots(world, host);
    for f in &mut world.naval.fleet_registry.fleets {
        if world.naval.fleets.contains_key(&f.id) {
            continue;
        }
        let Some(r) = reserve.get_mut(f.owner as usize) else { continue };
        if f.mission == NavalMission::ConvoyRaiding {
            let add = r.submarines.clamp(0, 2);
            f.submarines += aoww_types::cast::to_u32(add);
            r.submarines -= add;
        } else if f.capitals + f.screens > 0 {
            for _ in 0..r.ships.min(2) {
                // Keep about three screens per capital ship.
                if f.capitals * 3 < f.screens {
                    f.capitals += 1
                } else {
                    f.screens += 1
                }
                r.ships -= 1;
            }
        }
    }
}

/// Keeps wings and fleets within what the country owns: the totals
/// (`fighters`, `cas`, `bombers`, `ships`, `submarines`) are the authority, and
/// losses taken there (or by capitulation) come off the last wings and
/// fleets. Forces of countries that no longer exist are removed.
pub fn reconcile_forces(world: &mut World, host: &dyn NavalAirHost) {
    crate::naval_ships::reconcile_naval_runtime(world, host);
    reconcile_carrier_air_wings(world, host);
    let alive = &world.alive;
    world.air.wings.retain(|w| alive.get(w.owner as usize).copied().unwrap_or(false));
    world.naval.fleet_registry.fleets.retain(|f| alive.get(f.owner as usize).copied().unwrap_or(false));
    for (c, r) in force_balance(world).into_iter().enumerate() {
        let owner = aoww_types::cast::to_u16(c);
        for (kind, excess) in [
            (AirWingType::Fighter, -r.fighters),
            (AirWingType::CAS, -r.cas),
            (AirWingType::StrategicBomber, -r.bombers),
            (AirWingType::Transport, -r.transports),
            (AirWingType::Scout, -r.scouts),
        ] {
            if excess > 0 {
                take_planes(
                    world.air.wings.iter_mut().rev().filter(|w| w.owner == owner && w.wing_type == kind),
                    aoww_types::cast::to_u32(excess),
                );
            }
        }
        let (mut ships, mut subs) = (aoww_types::cast::to_u32((-r.ships).max(0)), aoww_types::cast::to_u32((-r.submarines).max(0)));
        for f in world.naval.fleet_registry.fleets.iter_mut().rev().filter(|f| f.owner == owner) {
            let s = ships.min(f.screens);
            f.screens -= s;
            ships -= s;
            let k = ships.min(f.capitals);
            f.capitals -= k;
            ships -= k;
            let u = subs.min(f.submarines);
            f.submarines -= u;
            subs -= u;
        }
    }
    world.air.wings.retain(|w| w.count > 0);
    crate::air_wing_names::reconcile_air_wing_names(world);
    reconcile_carrier_air_wings(world, host);
    if let Err(e) = synchronize_aircraft_service(world, host) {
        host.diag(&format!("aircraft reconciliation refused: {e}"));
    }
    world.naval.fleet_registry.fleets.retain(|f| {
        f.capitals + f.screens + f.submarines > 0
            || (world.alive.get(f.owner as usize) == Some(&true)
                && world.naval.fleets.get(&f.id).is_some_and(|&runtime| {
                    world.naval.runtime.fleet(runtime).is_some_and(|record| {
                        record.owner == f.owner
                            && record.members.iter().any(|&id| {
                                world.naval.runtime.ship(ShipId(id)).is_some_and(|ship| {
                                    ship.owner == f.owner && ship.fleet == Some(runtime) && ship.status != ShipStatus::Sunk && ship.hp > 0.0
                                })
                            })
                    })
                }))
            || world.naval.repair_returns.values().any(|r| r.origin == Some(f.id))
            || world.naval.refit_voyages.values().any(|r| r.origin == Some(f.id))
            || world.naval.transfer_voyages.values().any(|v| v.target == Some(f.id))
    });
    world.naval.fleets.retain(|id, _| world.naval.fleet_registry.fleets.iter().any(|f| f.id == *id));
    // Fleet removal also retires its physical cursor and hold orders.
    crate::naval_navigation::reconcile_naval_navigation(world);
    prune_naval_repair_returns(world);
    prune_naval_refit_voyages(world);
    prune_naval_transfer_voyages(world);
    // A loss can be applied after the last hourly condition tick. Retire its
    // organisation and any invalid chases before the day can be saved.
    crate::naval_condition::prune_naval_condition(world, host);
    crate::sea_supply::retire_inactive_shipments(world);
    host.reconcile_unit_fuel_buffers(world);
    // Daily reconciliation can remove a wing after the final search hour.
    // Retain clocks only for its actual surviving identity before saving.
    reconcile_air_hour_identities(world);
    reconcile_naval_organization(world);
}

#[path = "air_navy/air_ops.rs"]
pub mod air_ops;
#[path = "air_navy/navy_ops.rs"]
pub mod navy_ops;

pub fn player_air_bases(w: &World, host: &dyn NavalAirHost, owner: CountryId) -> Vec<(u32, u8)> {
    w.st.states
        .iter()
        .enumerate()
        .filter(|&(i, _state)| is_air_base_of(w, host, i, owner))
        .map(|(i, state)| (state.id, w.buildings.state_air_base.get(i).copied().unwrap_or(0)))
        .collect()
}
