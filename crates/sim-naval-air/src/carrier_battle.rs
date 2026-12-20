//! Carrier aircraft fight in actual named naval engagements on the naval hour clock.
//! Each cycle resolves physical model batches, interception, ship AA and hull damage.
use crate::NavalAirHost;
use crate::aces::{self, ace_accident_outcomes, ace_bonus, ace_combat_outcomes};
use crate::air_combat;
use crate::air_hour_runtime::{self, air_hour_lease_delta, award_carrier_hour_xp};
use crate::air_operations::{self, aircraft_bombing_night_effect};
use crate::air_training::{air_wing_experience_bonus, reconcile_air_wing_pilots};
use crate::air_war_score::record_sunk_ship_scores;
use crate::air_wing_names::reconcile_air_wing_names;
use crate::aircraft_designs::{
    aircraft_batch_equipment_modifier, aircraft_batch_mission_supported, aircraft_batch_payload, aircraft_batch_property,
    aircraft_cas_night_effect,
};
use crate::aircraft_service::{
    SortieSource, air_wing_weather_accidents, aircraft_active_service_stats_for, aircraft_origin_flight, aircraft_sortie_batches,
    award_aircraft_origin_flight, commit_aircraft_service_with_crew,
};
use crate::carrier_aircraft::{
    aircraft_base_crowding, carrier_air_wing_ship, carrier_location, carrier_naval_air_capable, reconcile_carrier_air_wings,
    submarine_aircraft_platform,
};
use crate::carrier_platforms::carrier_model_allowed_on;
use crate::carrier_recovery::{
    begin_carrier_sortie, carrier_airborne_planes, carrier_recovery_busy, carrier_sorties_attack, carrier_sorties_outbound,
    record_carrier_sortie_recovery,
};
use crate::carrier_sortie_modifiers::carrier_sortie_modifiers;
use crate::nuclear_strikes::military_hour;
use aoww_air_combat::AirStats;
use aoww_air_service::ServicePropertyEntry;
use aoww_data::defines::PositioningEffects;
use aoww_logistics::equipment_types::EquipmentType;
use aoww_navy::naval_ship_catalog::ShipRole;
use aoww_navy::naval_ship_combat::{BattleReport, CombatShip, Hit, ShipOutcome, SideOutcome, SunkRecord, WeaponKind};
use aoww_navy::naval_ship_runtime::{ShipId, ShipStatus};
use aoww_types::CountryId;
use aoww_world::ledger::Asset;
pub use aoww_world::state::carrier_battle::CarrierBattleDeck;
use aoww_world::types::{AirMission, AirWing, AirWingType, NavalMission};
use aoww_world::{Bin, World};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CarrierBattleError {
    Invalid(&'static str),
    NotFound(&'static str),
}

#[derive(Clone)]
pub struct CycleGroup {
    ship: u64,
    pub wing: u32,
    owner: u16,
    pub model: u32,
    mission: AirMission,
    pub group: air_combat::ModelGroup,
}

pub fn carrier_offensive_stance_check(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    ship: u64,
    stance: u8,
) -> Result<(), CarrierBattleError> {
    if (stance as usize) >= w.st.defines.carrier_battle.offensive_ratios.len() {
        return Err(CarrierBattleError::Invalid("invalid carrier offensive stance"));
    }
    if w.naval.runtime.ship(ShipId(ship)).is_none_or(|s| s.owner != owner || s.status == ShipStatus::Sunk)
        || !carrier_naval_air_capable(w, host, ship)
    {
        return Err(CarrierBattleError::NotFound("owned carrier capable of naval air combat not found"));
    }
    Ok(())
}
pub fn carrier_battle_deck(w: &World, ship: u64) -> Option<&CarrierBattleDeck> {
    w.naval.carrier_battle_decks.iter().find(|r| r.ship == ship)
}
pub fn carrier_offensive_ratio(w: &World, ship: u64, hour: u64, start: u64) -> f32 {
    let d = &w.st.defines.carrier_battle;
    aoww_air_combat::carrier_offensive_ratio(
        hour,
        start,
        d.selected_stance_hours,
        carrier_battle_deck(w, ship).and_then(|r| r.stance),
        d.default_stance,
        &d.offensive_ratios,
    )
}

pub fn set_carrier_offensive_stance(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    ship: u64,
    stance: u8,
) -> Result<(), CarrierBattleError> {
    carrier_offensive_stance_check(w, host, owner, ship, stance)?;
    if let Some(r) = w.naval.carrier_battle_decks.iter_mut().find(|r| r.ship == ship) {
        r.stance = Some(stance);
    } else {
        w.naval.carrier_battle_decks.push(CarrierBattleDeck { ship, owner: owner.raw(), stance: Some(stance), ..Default::default() });
    }
    w.naval.carrier_battle_decks.sort_by_key(|r| r.ship);
    Ok(())
}

/// Only valid for an immutable fleet and engagement snapshot. Unassigned
/// land wings never need the fleet index, even in a large air batch.
#[derive(Default)]
pub(crate) struct ReservationIndex {
    fleets: std::sync::OnceLock<ReservationFleets>,
    named: std::sync::OnceLock<BTreeSet<u16>>,
}

#[derive(Default)]
struct ReservationFleets {
    // Keep the first registry match, including an inactive fleet.
    by_runtime: std::collections::HashMap<u64, usize>,
    by_target: std::collections::HashMap<u16, Vec<usize>>,
}

impl ReservationIndex {
    fn fleets(&self, w: &World) -> &ReservationFleets {
        self.fleets.get_or_init(|| {
            let mut index = ReservationFleets::default();
            for (i, f) in w.naval.fleet_registry.fleets.iter().enumerate() {
                if let Some(id) = w.naval.fleets.get(&f.id) {
                    index.by_runtime.entry(id.0).or_insert(i);
                    if let Some(zone) = f.target_zone {
                        index.by_target.entry(zone).or_default().push(i);
                    }
                }
            }
            index
        })
    }
}

/// The reader borrows the snapshot, so no fleet reassignment, move or
/// change of control can be observed through an index from an earlier tick.
pub fn carrier_reservations(w: &World) -> impl Fn(u32) -> bool + Sync + '_ {
    let index = ReservationIndex::default();
    move |wing| reserved_in(w, wing, Some(&index))
}

/// Reserve the wing before the daily fuel/area pass as well as during a
/// live battle. A sea zone containing named enemies starts combat this hour.
pub fn carrier_internal_reserved(w: &World, _host: &dyn NavalAirHost, wing: u32) -> bool {
    reserved_in(w, wing, None)
}

pub(crate) fn reserved_in(w: &World, wing: u32, index: Option<&ReservationIndex>) -> bool {
    if carrier_recovery_busy(w, wing) {
        return true;
    }
    let Some(ship) = carrier_air_wing_ship(w, wing) else {
        return false;
    };
    // The official submarine-carrier contract excludes internal naval air
    // combat. Keep ordinary regional missions on their existing path;
    // do not reserve their aircraft or fuel for a nonexistent deck cycle.
    if submarine_aircraft_platform(w, ship) {
        return false;
    }
    if carrier_battle_deck(w, ship).and_then(|r| r.last_cycle_hour).is_some_and(|h| h / 24 == w.day as u64) {
        return true;
    }
    if w.naval.engagements.values().any(|e| e.participants.iter().any(|side| side.contains(&ship))) {
        return true;
    }
    let Some(s) = w.naval.runtime.ship(ShipId(ship)).filter(|s| s.status == ShipStatus::Available) else {
        return false;
    };
    let Some(runtime) = s.fleet else { return false };
    let rows = &w.naval.fleet_registry.fleets;
    let fleet = match index {
        Some(cache) => cache.fleets(w).by_runtime.get(&runtime.0).and_then(|&i| rows.get(i)),
        None => rows.iter().find(|f| w.naval.fleets.get(&f.id) == Some(&runtime)),
    };
    let Some(f) = fleet.filter(|f| f.mission != NavalMission::Hold && f.mission_efficiency > 0) else {
        return false;
    };
    let Some(zone) = f.target_zone else {
        return false;
    };
    let named = || crate::naval_ships::named_naval_zones(w);
    let eligible = match index {
        Some(cache) => cache.named.get_or_init(named).contains(&zone),
        None => named().contains(&zone),
    };
    if !eligible {
        return false;
    }
    let active_enemy = |enemy: &aoww_world::types::Fleet| {
        enemy.target_zone == Some(zone)
            && enemy.mission != NavalMission::Hold
            && enemy.mission_efficiency > 0
            && w.wars.at_war(s.owner, enemy.owner)
            && w.naval.fleets.get(&enemy.id).is_some_and(|id| {
                let ready = w.naval.runtime.fleet_active_ships(*id).any(|target| target.status == ShipStatus::Available && target.hp > 0.0);
                debug_assert_eq!(
                    ready,
                    w.naval
                        .runtime
                        .active_ships()
                        .any(|target| target.fleet == Some(*id) && target.status == ShipStatus::Available && target.hp > 0.0)
                );
                ready
            })
    };
    match index {
        Some(cache) => cache.fleets(w).by_target.get(&zone).into_iter().flatten().filter_map(|&i| rows.get(i)).any(active_enemy),
        None => rows.iter().any(active_enemy),
    }
}

pub fn carrier_cycle_groups(world: &World, host: &dyn NavalAirHost, ship: u64, zone: u16, hour: u64, start: u64) -> Vec<CycleGroup> {
    if !carrier_naval_air_capable(world, host, ship) {
        return Vec::new();
    }
    let Some(s) = world.naval.runtime.ship(ShipId(ship)).filter(|s| s.status == ShipStatus::Available && s.hp > 0.0) else {
        return Vec::new();
    };
    let Some(base) = carrier_location(world, host, ship) else {
        return Vec::new();
    };
    let Some(&air_zone) = world.st.sea_zone_air_zone.get(zone as usize) else {
        return Vec::new();
    };
    let d = &world.st.defines;
    let ratio = carrier_offensive_ratio(world, ship, hour, start) as f64;
    let mods = world.countries.country_mods.get(s.owner as usize).copied().unwrap_or_default();
    let src = SortieSource::new(world, host);
    let mut out = Vec::new();
    for w in world.air.wings.iter().filter(|w| w.owner == s.owner && carrier_air_wing_ship(world, w.id) == Some(ship) && w.count > 0) {
        if carrier_recovery_busy(world, w.id) {
            continue;
        }
        if host.raid_wing_busy(world, w.id) {
            continue;
        }
        let mission = if w.mission == AirMission::NavalKamikaze {
            if !aoww_world::country_rule(world, CountryId(w.owner).raw(), "can_use_kamikaze_pilots").unwrap_or(false) {
                continue;
            }
            AirMission::NavalKamikaze
        } else if w.wing_type == AirWingType::Fighter {
            AirMission::AirSuperiority
        } else {
            AirMission::NavalStrike
        };
        let order = AirWing { mission, target_zone: Some(air_zone), ..*w };
        let weather = d.air_weather(world.state_grid.weather.get(base.province as usize).copied().unwrap_or_default()).efficiency as f64;
        let weather = (1.0 - (1.0 - weather) * (1.0 + mods.air_weather_penalty as f64).max(0.0)).clamp(0.0, 1.0);
        let sortie = carrier_sortie_modifiers(world, host, CountryId(w.owner), ship, w.wing_type).map_or(0.0, |s| s.efficiency());
        let mut efficiency =
            aoww_types::cast::f64_to_u8((100.0 * sortie * aircraft_base_crowding(world, host, w) * weather).round().clamp(0.0, 100.0));
        if let Some(paid) = world.air.wing_flights.iter().find(|r| r.wing == w.id && r.last_day == Some(world.day)) {
            efficiency = efficiency.min(paid.efficiency).min((paid.sorties as u64 * 100 / w.count as u64).min(100) as u8);
        }
        let count = air_combat::sortie_planes(w.count, efficiency);
        let Ok(batches) = aircraft_sortie_batches(world, host, &world.air.air_service.aircraft_service, &src, &order, count, efficiency)
        else {
            continue;
        };
        let ace = ace_bonus(world, w.id, w.count);
        let xp = air_wing_experience_bonus(world, host, w.id);
        for batch in batches {
            let Some(model) = batch.model.filter(|m| carrier_model_allowed_on(world, host, ship, *m)) else {
                continue;
            };
            if !aircraft_batch_mission_supported(world, host, &order, Some(model)) {
                continue;
            }
            let Ok(stats) = aircraft_active_service_stats_for(world, host, CountryId(w.owner), model, mission) else {
                continue;
            };
            let night = if air_operations::is_night(&world.st.map, base.province as usize, aoww_types::cast::to_u32(hour)) {
                (1.0 - (1.0 - d.air_attack_night_factor as f64)
                    * (1.0
                        + mods.air_night_penalty as f64
                        + xp.night_penalty as f64
                        + aircraft_batch_equipment_modifier(world, host, w, Some(model), "night_penalty"))
                    .max(0.0))
                .clamp(0.0, 1.0)
            } else {
                1.0
            };
            let stats = AirStats {
                attack: aoww_types::cast::f64_to_f32(stats.attack as f64 * ace.attack * (1.0 + xp.attack as f64).max(0.0) * night),
                defence: stats.defence,
                agility: aoww_types::cast::f64_to_f32(stats.agility as f64 * ace.agility * (1.0 + xp.agility as f64).max(0.0)),
                speed: aoww_types::cast::f64_to_f32(stats.speed as f64 * ace.speed),
            };
            let offensive = aoww_types::cast::f64_to_u32((batch.planes as f64 * ratio).floor());
            if w.wing_type == AirWingType::Fighter && mission != AirMission::NavalKamikaze {
                if offensive > 0 {
                    out.push(CycleGroup {
                        ship,
                        wing: w.id,
                        owner: w.owner,
                        model,
                        mission,
                        group: air_combat::ModelGroup { role: air_combat::GroupRole::AirSuperiority, planes: offensive, stats },
                    });
                }
                let defensive = batch
                    .planes
                    .saturating_sub(offensive)
                    .min(aoww_types::cast::f64_to_u32((batch.planes as f64 * d.carrier_battle.defensive_fighters as f64).ceil()));
                if defensive > 0 {
                    out.push(CycleGroup {
                        ship,
                        wing: w.id,
                        owner: w.owner,
                        model,
                        mission,
                        group: air_combat::ModelGroup { role: air_combat::GroupRole::Interception, planes: defensive, stats },
                    });
                }
            } else if offensive > 0
                && (mission == AirMission::NavalKamikaze
                    || aircraft_batch_payload(world, host, &order, Some(model), "naval_strike_attack") > 0.0
                        && aircraft_batch_payload(world, host, &order, Some(model), "naval_strike_targetting") > 0.0)
            {
                out.push(CycleGroup {
                    ship,
                    wing: w.id,
                    owner: w.owner,
                    model,
                    mission,
                    group: air_combat::ModelGroup { role: air_combat::GroupRole::CloseAirSupport, planes: offensive, stats },
                });
            }
        }
    }
    out.sort_by_key(|g| (g.owner, g.ship, g.wing, g.model, g.group.role as u8));
    out
}

/// Reserve a daily share before airport transfers. This uses the same
/// actual groups as a cycle; the 24h reservation is a scheduling estimate.
pub fn carrier_internal_daily_fuel_request(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> Option<f64> {
    if !carrier_internal_reserved(w, host, wing.id) {
        return None;
    }
    reserved_daily_fuel_request(w, host, wing)
}

// The airport batch has already verified the reservation on this snapshot.
pub(crate) fn reserved_daily_fuel_request(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> Option<f64> {
    let ship = carrier_air_wing_ship(w, wing.id)?;
    let s = w.naval.runtime.ship(ShipId(ship))?;
    let zone =
        w.naval.fleet_registry.fleets.iter().find(|f| s.fleet.is_some_and(|id| w.naval.fleets.get(&f.id) == Some(&id)))?.target_zone?;
    let hour = military_hour(w);
    // A new engagement can begin while the previous deck clock survives.
    // Its stance window begins at the current battle, even before its first
    // launch has refreshed the deck's last-cycle metadata.
    let start = w
        .naval
        .engagements
        .values()
        .find(|e| e.participants.iter().any(|side| side.contains(&ship)))
        .map(|e| e.started_hour as u64)
        .or_else(|| {
            w.naval
                .condition_runtime
                .chases
                .iter()
                .find(|c| c.target == ship || c.chasers.iter().any(|s| s.ship == ship))
                .map(|c| c.clock.started_hour as u64)
        })
        // A retained deck record belongs to a completed previous battle.
        // Potential contact without a current actor starts a fresh window.
        .unwrap_or(hour);
    let groups = carrier_cycle_groups(w, host, ship, zone, hour, start);
    let mut total = 0.0;
    for g in groups.iter().filter(|g| g.wing == wing.id) {
        let raw = aircraft_batch_property(w, host, wing, Some(g.model), "fuel_consumption")?;
        let index = if g.mission == AirMission::NavalKamikaze {
            7
        } else if g.mission == AirMission::NavalStrike {
            4
        } else if g.group.role == air_combat::GroupRole::Interception {
            2
        } else {
            0
        };
        total += raw
            * g.group.planes as f64
            * 24.0
            * w.st.defines.air_mission_fuel_costs.get(index).copied().unwrap_or(0.0) as f64
            * w.st.defines.air_fuel_cost_mult as f64
            * (1.0 + w.countries.country_mods.get(wing.owner as usize).map_or(0.0, |m| m.air_fuel_consumption_factor as f64)).max(0.0);
    }
    (total.is_finite() && total >= 0.0).then_some(total)
}

/// Internal cycles use the existing shared physical fuel/carry pool.
/// A previously paid daily flight funds the cycle, never a second debit.
fn fund_carrier_cycle(world: &mut World, host: &dyn NavalAirHost, groups: &mut Vec<CycleGroup>) -> BTreeMap<u64, i64> {
    let duration = 3.0; // User-selected 0/0/0/2/1h cycle, not measured native flight phases.
    let mut costs = BTreeMap::<u32, (u16, f64, bool)>::new();
    for g in groups.iter() {
        let entry = costs.entry(g.wing).or_insert((
            g.owner,
            0.0,
            world.air.wing_flights.iter().any(|r| r.wing == g.wing && r.last_day == Some(world.day)),
        ));
        let Some(w) = world.air.wings.iter().find(|w| w.id == g.wing) else {
            continue;
        };
        let mission = if g.group.role == air_combat::GroupRole::Interception { AirMission::Interception } else { g.mission };
        let raw = aircraft_batch_property(world, host, w, Some(g.model), "fuel_consumption");
        let index = if mission == AirMission::NavalKamikaze {
            7
        } else if mission == AirMission::NavalStrike {
            4
        } else if mission == AirMission::Interception {
            2
        } else {
            0
        };
        let amount = raw.filter(|v| v.is_finite() && *v >= 0.0).map(|v| {
            v * g.group.planes as f64
                * duration
                * world.st.defines.air_mission_fuel_costs.get(index).copied().unwrap_or(0.0) as f64
                * world.st.defines.air_fuel_cost_mult as f64
                * (1.0 + world.countries.country_mods.get(g.owner as usize).map_or(0.0, |m| m.air_fuel_consumption_factor as f64)).max(0.0)
        });
        entry.1 += amount.unwrap_or(f64::INFINITY);
    }
    let mut demand = vec![0.0; world.st.n_countries];
    for &(owner, cost, paid) in costs.values() {
        if !paid
            && cost.is_finite()
            && let Some(slot) = demand.get_mut(owner as usize)
        {
            *slot += cost;
        }
    }
    let ratios: Vec<_> = demand
        .iter()
        .enumerate()
        .map(|(c, &need)| {
            let fuel = world.pools.fuel.get(c).copied().unwrap_or(0).max(0) as f64;
            let carry = world.air.fuel_carry.get(c).copied().unwrap_or(0) as f64 / 1_000_000.0;
            let available = (fuel - carry).max(0.0);
            if need > 0.0 { (available / need).min(1.0) } else { 1.0 }
        })
        .collect();
    for g in groups.iter_mut() {
        let Some(&(_, cost, paid)) = costs.get(&g.wing) else {
            continue;
        };
        let ratio = if !cost.is_finite() {
            0.0
        } else if paid {
            1.0
        } else {
            let lack = world.st.defines.mission_efficiency_at_lack_of_fuel.clamp(0.0, 1.0) as f64;
            // Same interpolation, but exactly 1 when fully funded: lack+(1-lack) can
            // round below 1 and floor away a whole plane.
            1.0 - (1.0 - lack) * (1.0 - ratios.get(g.owner as usize).copied().unwrap_or(0.0))
        };
        g.group.planes = aoww_types::cast::f64_to_u32((g.group.planes as f64 * ratio).floor());
    }
    let mut charged = BTreeMap::<u64, i64>::new();
    for (wing, (owner, cost, paid)) in costs {
        if paid || !cost.is_finite() {
            continue;
        }
        let c = owner as usize;
        let micro =
            aoww_types::cast::f64_to_u64((cost * ratios.get(c).copied().unwrap_or(0.0) * 1_000_000.0).round().clamp(0.0, u64::MAX as f64));
        let fuel_c = aoww_types::cast::to_u64(world.pools.fuel.get(c).copied().unwrap_or(0).max(0));
        let carry_c = world.air.fuel_carry.get(c).copied().unwrap_or(0) as u64;
        let available = fuel_c.saturating_mul(1_000_000).saturating_sub(carry_c);
        let used = micro.min(available).saturating_add(carry_c);
        world.pools.debit_fuel(c, aoww_types::cast::to_i64(used / 1_000_000));
        if let Some(slot) = world.air.fuel_carry.get_mut(c) {
            *slot = (used % 1_000_000) as u32;
        }
        if let Some(ship) = carrier_air_wing_ship(world, wing) {
            let amount = charged.entry(ship).or_default();
            *amount = amount.saturating_add(aoww_types::cast::to_i64(used / 1_000_000));
        }
    }
    groups.retain(|g| g.group.planes > 0);
    charged
}

pub fn apply_carrier_cycle_losses(w: &mut World, host: &dyn NavalAirHost, losses: &BTreeMap<(u16, u32, u32), u32>) -> bool {
    let physical = losses.iter().map(|(&(owner, wing, model), &count)| ((owner, wing, Some(model)), count)).collect();
    apply_physical_air_losses(w, host, &physical)
}

pub fn apply_physical_air_losses(w: &mut World, host: &dyn NavalAirHost, losses: &BTreeMap<(u16, u32, Option<u32>), u32>) -> bool {
    let mut ledger = w.air.air_service.aircraft_service.clone();
    let mut by_wing = BTreeMap::<(u16, u32), Vec<(Option<u32>, u32)>>::new();
    for (&(owner, wing, model), &count) in losses {
        if count > 0 {
            by_wing.entry((owner, wing)).or_default().push((model, count));
        }
    }
    for ((owner, wing), losses) in &by_wing {
        if let Err(e) = ledger.apply_losses(*owner, *wing, losses) {
            host.diag(&format!("carrier aircraft losses refused: {e}"));
            return false;
        }
    }
    if let Err(e) = commit_aircraft_service_with_crew(w, host, ledger, false) {
        host.diag(&format!("aircraft crew casualties refused: {e}"));
        return false;
    }
    finish_physical_air_losses(w, host, by_wing)
}

pub fn apply_physical_air_property_losses(w: &mut World, host: &dyn NavalAirHost, rows: &[ServicePropertyEntry]) -> bool {
    let mut ledger = w.air.air_service.aircraft_service.clone();
    if let Err(e) = ledger.apply_physical_property_losses(rows) {
        host.diag(&format!("aircraft property losses refused: {e}"));
        return false;
    }
    let mut totals = BTreeMap::<(u16, u32), BTreeMap<Option<u32>, u32>>::new();
    for row in rows {
        let Some(wing) = row.wing else {
            return false;
        };
        let count = totals.entry((row.owner, wing)).or_default().entry(row.model).or_default();
        *count = count.saturating_add(row.count);
    }
    if let Err(e) = commit_aircraft_service_with_crew(w, host, ledger, false) {
        host.diag(&format!("aircraft crew casualties refused: {e}"));
        return false;
    }
    finish_physical_air_losses(w, host, totals.into_iter().map(|(key, models)| (key, models.into_iter().collect())).collect())
}

pub fn finish_physical_air_losses(
    world: &mut World,
    host: &dyn NavalAirHost,
    by_wing: BTreeMap<(u16, u32), Vec<(Option<u32>, u32)>>,
) -> bool {
    for ((owner, id), losses) in by_wing {
        let lost = losses.iter().map(|(_, n)| *n).sum::<u32>();
        if let Some(ship) = carrier_air_wing_ship(world, id)
            && let Some(r) = world.naval.carrier_battle_decks.iter_mut().find(|r| r.ship == ship)
        {
            r.air_losses = r.air_losses.saturating_add(lost);
        }
        if let Some(w) = world.air.wings.iter_mut().find(|w| w.id == id) {
            w.count = w.count.saturating_sub(lost);
            let pool = world.pools.count_mut(Asset::from(w.wing_type), owner as usize);
            if let Some(total) = pool {
                *total = total.saturating_sub(aoww_types::cast::to_i32(lost.min(i32::MAX as u32))).max(0);
            }
        }
    }
    // A wing that lost every plane (e.g. a whole suicide wave) leaves, like other
    // air-loss paths, and so does its carrier binding; airborne raid planes keep it.
    if world.air.wings.iter().any(|w| w.count == 0) {
        let airborne: BTreeSet<_> =
            world.air.wings.iter().filter(|w| carrier_airborne_planes(world, host, w.id) > 0).map(|w| w.id).collect();
        world.air.wings.retain(|w| w.count > 0 || airborne.contains(&w.id));
        reconcile_air_wing_names(world);
        reconcile_carrier_air_wings(world, host);
    }
    reconcile_air_wing_pilots(world, host);
    true
}

fn carrier_cycle_accidents(world: &mut World, host: &dyn NavalAirHost, groups: &mut Vec<CycleGroup>, hour: u64) -> bool {
    let mut flying = BTreeMap::<(u16, u32, u32, u64), u32>::new();
    let mut deck_wings = BTreeMap::<u64, BTreeSet<u32>>::new();
    for g in groups.iter() {
        *flying.entry((g.owner, g.wing, g.model, g.ship)).or_default() += g.group.planes;
        deck_wings.entry(g.ship).or_default().insert(g.wing);
    }
    let mut losses = BTreeMap::new();
    let mut property_losses = Vec::new();
    let mut accidents = BTreeMap::<u32, u32>::new();
    for ((owner, wing, model, ship), planes) in flying {
        let Some(d) = host.equipment_design_any(world, model) else {
            continue;
        };
        let Some(reliability) = host.equipment_model_stat(world, CountryId(owner), d, "reliability").filter(|v| v.is_finite()) else {
            continue;
        };
        let d = &world.st.defines;
        let weather_accidents = world.air.wings.iter().find(|w| w.id == wing).map_or(0.0, |w| air_wing_weather_accidents(world, host, w));
        let common = (d.air_accident_chance_base as f64
            * 0.01
            * d.air_accident_balance as f64
            * d.air_accident_reliability as f64
            * (1.0
                + world.countries.country_mods.get(owner as usize).map_or(0.0, |m| m.air_accidents as f64)
                + air_wing_experience_bonus(world, host, wing).accidents as f64
                + weather_accidents)
                .max(0.0)
            * d.carrier_accident_mult as f64)
            .max(0.0);
        let rows = match world.air.air_service.aircraft_service.wing_sortie_property_batches(wing, Some(model), planes) {
            Ok(rows) => rows,
            Err(e) => {
                host.diag(&format!("carrier accident property allocation refused: {e}"));
                return false;
            }
        };
        let weighted = rows
            .iter()
            .map(|row| {
                let r = (reliability + row.reliability_delta_ppm as f64 / 1_000_000.0).clamp(0.0, 1.0);
                row.count as f64 * (common * (1.0 - r)).clamp(0.0, 1.0)
            })
            .sum::<f64>();
        let hourly = if rows.iter().all(|row| row.reliability_delta_ppm == 0) {
            (common * (1.0 - reliability.clamp(0.0, 1.0))).clamp(0.0, 1.0)
        } else {
            weighted / planes.max(1) as f64
        };
        let deck_count = deck_wings.get(&ship).map_or(1, |s| s.len().max(1));
        let expected = 3.0 * hourly * d.air_accident_effect as f64 * 0.5 / deck_count as f64 * planes as f64;
        let lost = aoww_types::cast::f64_to_u32(
            (expected + air_combat::dither_hour(hour ^ wing as u64, 0, owner, ((model ^ 0xACCD) & 0xFF) as u8))
                .floor()
                .clamp(0.0, planes as f64),
        );
        if lost == 0 {
            continue;
        }
        if rows.iter().all(|row| row.reliability_delta_ppm == 0) {
            losses.insert((owner, wing, model), lost);
        } else {
            let mut allocated = 0u32;
            let mut remainder = Vec::new();
            let mut selected = rows.clone();
            for (i, row) in selected.iter_mut().enumerate() {
                let r = (reliability + row.reliability_delta_ppm as f64 / 1_000_000.0).clamp(0.0, 1.0);
                let share =
                    if weighted > 0.0 { lost as f64 * row.count as f64 * (common * (1.0 - r)).clamp(0.0, 1.0) / weighted } else { 0.0 };
                let n = aoww_types::cast::f64_to_u32(share.floor()).min(row.count);
                row.count = n;
                allocated += n;
                remainder.push((share - n as f64, i));
            }
            remainder.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
            while allocated < lost {
                let mut changed = false;
                for &(_, i) in &remainder {
                    if allocated == lost {
                        break;
                    }
                    if let (Some(sel), Some(orig)) = (selected.get_mut(i), rows.get(i))
                        && sel.count < orig.count
                    {
                        sel.count += 1;
                        allocated += 1;
                        changed = true;
                    }
                }
                if !changed {
                    break;
                }
            }
            property_losses.extend(selected.into_iter().filter(|row| row.count > 0));
        }
        *accidents.entry(wing).or_default() += lost;
        let mut left = lost;
        for g in groups.iter_mut().filter(|g| g.wing == wing && g.model == model) {
            let n = left.min(g.group.planes);
            g.group.planes -= n;
            left -= n;
        }
    }
    if !apply_carrier_cycle_losses(world, host, &losses) {
        return false;
    }
    if !property_losses.is_empty() && !apply_physical_air_property_losses(world, host, &property_losses) {
        return false;
    }
    ace_accident_outcomes(world, host, &accidents.into_iter().collect::<Vec<_>>());
    groups.retain(|g| g.group.planes > 0);
    true
}

pub fn tick_carrier_battle_air(
    w: &mut World,
    host: &dyn NavalAirHost,
    zone: u16,
    hour: u64,
    start: u64,
    sides: [&[CombatShip]; 2],
    detected_submarines: [&BTreeSet<ShipId>; 2],
) {
    tick_carrier_battle_air_with_positioning(w, host, zone, hour, start, sides, detected_submarines, [PositioningEffects::FULL; 2]);
}

/// The naval gun phase supplies its exact side effects before this hour's
/// losses settle. Recomputing from post-gun survivors would retroactively
/// improve screening and AA for ships whose escorts just sank.
pub fn tick_carrier_battle_air_with_positioning(
    world: &mut World,
    host: &dyn NavalAirHost,
    zone: u16,
    hour: u64,
    start: u64,
    sides: [&[CombatShip]; 2],
    detected_submarines: [&BTreeSet<ShipId>; 2],
    positioning: [PositioningEffects; 2],
) {
    // Native minimum between air battles is independent of the selected
    // physical return (2h) plus readiness (1h). Recovery gates below keep
    // the same planes unavailable even if a mod shortens this define.
    let delay = world.st.defines.carrier_battle.combat_delay as u64;
    if hour < start {
        return;
    }
    if hour.saturating_sub(start) < world.st.defines.naval_carrier_activate_hours as u64 {
        return;
    }
    let carriers: Vec<_> = sides
        .iter()
        .flat_map(|side| side.iter())
        .filter(|s| {
            s.is_carrier&&carrier_naval_air_capable(world, host, s.id.0)
        &&world.naval.runtime.ship(s.id).is_some_and(|s|s.status==ShipStatus::Available&&s.hp>0.0)
        // Cannon/mine settlement may have killed the last enemy after the
        // pending aviation event was queued. Such an event cannot launch a
        // new flight, spend fuel or consume the surviving deck's cooldown.
        &&sides.iter().flat_map(|side|side.iter()).any(|enemy|world.naval.runtime.ship(enemy.id)
            .is_some_and(|enemy|enemy.status==ShipStatus::Available&&enemy.hp>0.0
                &&world.wars.at_war(s.owner,enemy.owner)))
        &&carrier_battle_deck(world, s.id.0).and_then(|r|r.last_cycle_hour).is_none_or(|last|{
            // `carrier_sortie_hours_delay` of the owner changes the minimum time between air battles (at least one hour).
            let extra = aoww_types::cast::f64_to_i64(f64::from(
                world.countries.country_mods.get(s.owner as usize).map_or(0.0, |m| m.carrier_sortie_hours_delay).round(),
            ));
            let min_wait = if extra >= 0 {
                delay.saturating_add(extra.unsigned_abs()).max(1)
            } else {
                delay.saturating_sub(extra.unsigned_abs()).max(1)
            };
            hour >= last.saturating_add(min_wait)
        })
        })
        .map(|s| (s.id.0, s.owner))
        .collect();
    if carriers.is_empty() {
        return;
    }
    let mut groups = Vec::new();
    for &(ship, _) in &carriers {
        let launch = carrier_cycle_groups(world, host, ship, zone, hour, start);
        // No eligible physical aircraft means no air battle took place.
        // In particular a returning wing or an empty deck must not keep
        // extending its cooldown before newly ready aircraft can launch.
        if launch.is_empty() {
            continue;
        }
        groups.extend(launch);
    }
    if groups.is_empty() {
        return;
    }
    let mut charged = fund_carrier_cycle(world, host, &mut groups);
    let flying: BTreeSet<_> = groups.iter().map(|g| g.ship).collect();
    for &(ship, owner) in &carriers {
        let fuel_used = charged.remove(&ship).unwrap_or(0);
        if !flying.contains(&ship) {
            // Preserve the existing fuel receipt contract even when integer
            // plane rounding left no flight: no refund is invented, and a
            // fuel bill does not manufacture an air-battle timestamp.
            if fuel_used > 0 {
                if let Some(r) = world.naval.carrier_battle_decks.iter_mut().find(|r| r.ship == ship) {
                    r.fuel_used = r.fuel_used.saturating_add(fuel_used);
                } else {
                    world.naval.carrier_battle_decks.push(CarrierBattleDeck { ship, owner, fuel_used, ..Default::default() });
                }
            }
            continue;
        }
        if let Some(r) = world.naval.carrier_battle_decks.iter_mut().find(|r| r.ship == ship) {
            r.last_cycle_hour = Some(hour);
            r.battle_start_hour = Some(start);
            r.sorties = 0;
            r.fuel_used = fuel_used;
            r.air_losses = 0;
        } else {
            world.naval.carrier_battle_decks.push(CarrierBattleDeck {
                ship,
                owner,
                last_cycle_hour: Some(hour),
                battle_start_hour: Some(start),
                fuel_used,
                ..Default::default()
            });
        }
    }
    world.naval.carrier_battle_decks.sort_by_key(|r| r.ship);
    if groups.is_empty() {
        return;
    }
    let launched: BTreeSet<_> = groups.iter().map(|g| (g.wing, g.owner, g.ship)).collect();
    for (wing, owner, ship) in launched {
        begin_carrier_sortie(world, wing, CountryId(owner), ship, hour);
    }
    carrier_sorties_outbound(world, hour);
    for g in &groups {
        if let Some(r) = world.naval.carrier_battle_decks.iter_mut().find(|r| r.ship == g.ship) {
            r.sorties = r.sorties.saturating_add(g.group.planes);
        }
    }
    if !carrier_cycle_accidents(world, host, &mut groups, hour) {
        world.air.hour_runtime.sorties.retain(|s| s.launched != hour || s.phase != air_hour_runtime::CarrierSortie::OUTBOUND);
        return;
    }
    carrier_sorties_attack(world, hour);
    let initial_counts: BTreeMap<_, _> = world.air.wings.iter().map(|w| (w.id, w.count)).collect();
    let mut by_owner = BTreeMap::<u16, Vec<usize>>::new();
    for (i, g) in groups.iter().enumerate() {
        by_owner.entry(g.owner).or_default().push(i);
    }
    let forces: Vec<_> = by_owner
        .iter()
        .map(|(&owner, indices)| air_combat::SideGroups {
            owner,
            groups: indices.iter().filter_map(|&i| groups.get(i).map(|g| g.group)).collect(),
        })
        .collect();
    let combat_participants: BTreeSet<_> = forces
        .iter()
        .filter(|a| {
            forces.iter().any(|b| {
                world.wars.at_war(a.owner, b.owner)
                    && a.groups
                        .iter()
                        .chain(&b.groups)
                        .any(|g| matches!(g.role, air_combat::GroupRole::AirSuperiority | air_combat::GroupRole::Interception))
            })
        })
        .map(|a| a.owner)
        .collect();
    let mut ace_flights = BTreeMap::<u32, aces::Sortie>::new();
    let mut lease_flights = BTreeMap::<u32, (u16, EquipmentType, u32)>::new();
    for g in groups.iter().filter(|g| combat_participants.contains(&g.owner)) {
        let Some(w) = world.air.wings.iter().find(|w| w.id == g.wing) else {
            continue;
        };
        let zone = world.st.sea_zone_air_zone.get(zone as usize).copied().unwrap_or(0);
        let row = ace_flights.entry(g.wing).or_insert(aces::Sortie {
            wing: g.wing,
            owner: g.owner,
            zone,
            wing_type: w.wing_type,
            flown: 0,
            before: w.count,
        });
        row.flown = row.flown.saturating_add(g.group.planes);
        let kind = match w.wing_type {
            AirWingType::Fighter => EquipmentType::Fighter,
            AirWingType::CAS => EquipmentType::Cas,
            AirWingType::StrategicBomber => EquipmentType::Bomber,
            AirWingType::Scout => EquipmentType::Scout,
            AirWingType::Transport => EquipmentType::Transport,
        };
        let row = lease_flights.entry(g.wing).or_insert((g.owner, kind, 0));
        row.2 = row.2.saturating_add(g.group.planes);
    }
    let lease_origins: BTreeMap<_, _> = lease_flights
        .keys()
        .map(|&wing| {
            let batches = groups
                .iter()
                .filter(|g| g.wing == wing && combat_participants.contains(&g.owner))
                .map(|g| (Some(g.model), g.group.planes))
                .collect::<Vec<_>>();
            (wing, aircraft_origin_flight(world, wing, &batches))
        })
        .collect();
    let mut air_hits = BTreeMap::<(u64, u64), f64>::new();
    let mut d = (*world.st.defines).clone();
    d.air_damage_stats_mult = d.carrier_battle.air_damage_stats;
    d.air_damage_scale = d.carrier_battle.air_damage_scale;
    let mission_completion = air_combat::mission_disruption(
        &forces,
        &d,
        true,
        |a, b| world.wars.at_war(a, b),
        |a, b| host.is_ally(world, CountryId(a), CountryId(b)),
        |_| 1.0,
    );
    let mut losses = BTreeMap::<(u16, u32, u32), u32>::new();
    let mut group_losses = vec![0u32; groups.len()];
    for loss in air_combat::settle_groups_one_with_completion(
        zone,
        hour,
        &forces,
        |a, b| world.wars.at_war(a, b),
        &d,
        |_| 1.0,
        &mission_completion,
        |_, _| 1.0,
    ) {
        if let Some(indices) = by_owner.get(&loss.owner) {
            for (&index, n) in indices.iter().zip(loss.losses) {
                if let (Some(g), Some(slot)) = (groups.get(index), group_losses.get_mut(index)) {
                    *slot = n;
                    *losses.entry((g.owner, g.wing, g.model)).or_default() += n;
                }
            }
        }
    }
    let mut damage = BTreeMap::<u64, f64>::new();
    let mut completions = BTreeMap::<u32, u32>::new();
    let mut wing_agility = BTreeMap::<u32, (f64, f64)>::new();
    for (i, g) in groups.iter().enumerate() {
        let n = g.group.planes.saturating_sub(group_losses.get(i).copied().unwrap_or(0)) as f64;
        let row = wing_agility.entry(g.wing).or_default();
        row.0 += n;
        row.1 += n * g.group.stats.agility as f64;
    }
    for (index, g) in groups.iter().enumerate().filter(|(_, g)| matches!(g.mission, AirMission::NavalStrike | AirMission::NavalKamikaze)) {
        let remaining = g.group.planes.saturating_sub(group_losses.get(index).copied().unwrap_or(0));
        if remaining == 0 {
            continue;
        }
        let Some(observer) = sides.iter().position(|side| side.iter().any(|s| s.owner == g.owner)) else {
            continue;
        };
        let detected = detected_submarines.get(observer);
        let targets: Vec<_> = sides
            .iter()
            .flat_map(|side| side.iter())
            .filter(|s| world.wars.at_war(g.owner, s.owner))
            .filter(|s| s.role != ShipRole::Submarine || detected.is_some_and(|d| d.contains(&s.id)))
            .filter_map(|s| world.naval.runtime.ship(s.id).filter(|s| s.status == ShipStatus::Available && s.hp > 0.0))
            .collect();
        let profiles: Vec<_> = targets.iter().map(|s| crate::port_strike::ship_strike_profile(world, host, s)).collect();
        let fleet_aa: f64 = profiles.iter().map(|p| p.0).sum();
        let weight: f64 = profiles.iter().map(|p| p.1).sum();
        if weight <= 0.0 {
            continue;
        }
        let suicide = g.mission == AirMission::NavalKamikaze;
        let (count, agility) = wing_agility.get(&g.wing).copied().unwrap_or((0.0, 0.0));
        // The agility modifiers of the country help the planes against the ships' anti-air.
        let agility = {
            let m = world.countries.country_mods.get(g.owner as usize).copied().unwrap_or_default();
            let boost =
                m.navy_carrier_air_agility_factor + if g.mission == AirMission::NavalStrike { m.naval_strike_agility_factor } else { 0.0 };
            agility * (1.0 + f64::from(boost)).max(0.0)
        };
        let aa = crate::port_strike::naval_aa_fraction(&profiles, agility / count.max(1.0), g.wing, hour, 0xCAAA_0000 ^ zone as u64, &d)
            * positioning.get(1 - observer).map_or(1.0, |p| p.anti_air as f64);
        let expected = remaining as f64 * aa * if suicide { d.carrier_battle.kamikaze_losses_mult as f64 } else { 1.0 };
        let lost = aoww_types::cast::f64_to_u32(
            (expected + air_combat::dither_hour(hour ^ g.wing as u64, zone, g.owner, low_byte(g.model ^ aoww_types::cast::to_u32(g.ship))))
                .floor()
                .clamp(0.0, remaining as f64),
        );
        *losses.entry((g.owner, g.wing, g.model)).or_default() += lost;
        let Some(w) = world.air.wings.iter().find(|w| w.id == g.wing) else {
            continue;
        };
        // Preserve the actual naval mission region when resolving holder
        // equipment modifiers; a standby wing otherwise has no target and
        // its valid frozen night bonus would be silently filtered out.
        let order = if g.mission == AirMission::NavalStrike {
            AirWing { mission: g.mission, target_zone: world.st.sea_zone_air_zone.get(zone as usize).copied(), ..*w }
        } else {
            AirWing { mission: g.mission, ..*w }
        };
        let attack = aircraft_batch_payload(world, host, &order, Some(g.model), "naval_strike_attack").max(if suicide {
            d.carrier_battle.kamikaze_base_damage as f64
        } else {
            0.0
        });
        let targeting = aircraft_batch_payload(world, host, &order, Some(g.model), "naval_strike_targetting").max(if suicide {
            d.carrier_battle.kamikaze_base_targeting as f64
        } else {
            0.0
        });
        // The plane modifiers of the country: carrier planes always, naval strike planes on top.
        let (attack, targeting) = {
            let m = world.countries.country_mods.get(g.owner as usize).copied().unwrap_or_default();
            let strike = g.mission == AirMission::NavalStrike;
            (
                attack
                    * (1.0 + f64::from(m.navy_carrier_air_attack) + if strike { f64::from(m.naval_strike_attack) } else { 0.0 }).max(0.0),
                targeting
                    * (1.0 + f64::from(m.navy_carrier_air_targeting) + if strike { f64::from(m.naval_strike_targeting) } else { 0.0 })
                        .max(0.0),
            )
        };
        let night = carrier_location(world, host, g.ship)
            .is_some_and(|b| air_operations::is_night(&world.st.map, b.province as usize, aoww_types::cast::to_u32(hour)));
        // The native bombing modifier establishes the NavalStrike branch.
        // Kamikaze night targeting remains its prior unverified adapter;
        // do not extend the ordinary bombing mapping without a source.
        let night_factor = if !night {
            1.0
        } else {
            let base_night = if g.mission == AirMission::NavalStrike {
                aircraft_bombing_night_effect(world, host, &order)
            } else {
                aircraft_cas_night_effect(world, host, &order)
            };
            let reduction =
                world.countries.country_mods.get(g.owner as usize).map_or(0.0, |m| m.air_carrier_night_penalty_reduction_factor as f64);
            (base_night + (1.0 - base_night) * reduction.clamp(0.0, 1.0)).clamp(0.0, 1.0)
        };
        let Some(group_index) = by_owner.get(&g.owner).and_then(|indices| indices.iter().position(|&i| i == index)) else {
            continue;
        };
        let completion = mission_completion.get(&(g.owner, group_index)).copied().unwrap_or(1.0);
        let raw = (remaining - lost) as f64
            * (targeting / 10.0 * d.port_strike_targetting as f64).clamp(0.0, 1.0)
            * attack
            * d.port_strike_damage_to_str as f64
            * d.carrier_battle.strike_damage_multiplier as f64
            * night_factor
            * if suicide { d.carrier_battle.kamikaze_damage_mult as f64 } else { 1.0 }
            * completion;
        if suicide {
            *losses.entry((g.owner, g.wing, g.model)).or_default() += remaining - lost;
        }
        if raw > 0.0 {
            *completions.entry(g.wing).or_default() +=
                aoww_types::cast::f64_to_u32((remaining.saturating_sub(lost) as f64 * completion).floor());
        }
        for (target, (aa, score)) in targets.iter().zip(profiles) {
            let amount = raw * score / weight * (1.0 - crate::port_strike::ship_air_damage_reduction(world, aa, fleet_aa));
            *damage.entry(target.id.0).or_default() += amount;
            if amount > 0.0 {
                *air_hits.entry((g.ship, target.id.0)).or_default() += amount;
            }
        }
    }
    if !apply_carrier_cycle_losses(world, host, &losses) {
        world.air.hour_runtime.sorties.retain(|s| s.launched != hour || s.phase != air_hour_runtime::CarrierSortie::ATTACK);
        return;
    }
    for observer in &forces {
        for target in &forces {
            if !world.wars.at_war(observer.owner, target.owner)
                || !combat_participants.contains(&observer.owner)
                || !combat_participants.contains(&target.owner)
            {
                continue;
            }
            let planes = target.groups.iter().fold(0u32, |n, g| n.saturating_add(g.planes));
            host.record_air_combat_intel(world, observer.owner, target.owner, planes);
        }
    }
    let naval_observers = sides.iter().flat_map(|side| side.iter()).filter(|s| s.hp > 0.0).map(|s| s.owner).collect::<BTreeSet<_>>();
    for observer in naval_observers {
        for target in &forces {
            if !world.wars.at_war(observer, target.owner) {
                continue;
            }
            let planes = target.groups.iter().fold(0u32, |n, g| n.saturating_add(g.planes));
            host.record_naval_air_intel(world, observer, target.owner, planes, 0);
        }
    }
    let mut recovering = BTreeMap::<(u32, u64), BTreeMap<u32, u32>>::new();
    for g in groups.iter().filter(|g| g.mission != AirMission::NavalKamikaze) {
        *recovering.entry((g.wing, g.ship)).or_default().entry(g.model).or_default() += g.group.planes;
    }
    for ((wing, ship), mut models) in recovering {
        let Some(owner) = world.air.wings.iter().find(|w| w.id == wing).map(|w| w.owner) else {
            continue;
        };
        for (model, count) in &mut models {
            *count = count.saturating_sub(losses.get(&(owner, wing, *model)).copied().unwrap_or(0));
        }
        record_carrier_sortie_recovery(world, host, wing, ship, hour, models.into_iter().filter(|(_, count)| *count > 0).collect());
    }
    // The serial aviation phase owns one named-count synchronization for
    // all pending cycles, separate from the earlier cannon outcomes.
    let outcomes: Vec<_> = damage
        .into_iter()
        .filter_map(|(id, damage)| {
            world.naval.runtime.ship(ShipId(id)).map(|s| (s.id, aoww_types::cast::f64_to_f32((s.hp as f64 - damage).max(0.0))))
        })
        .collect();
    let mut air_report = carrier_air_report(zone, world.day, hour, sides, &outcomes, &air_hits);
    match crate::naval_support::settle_naval_supported_report(world, host, &mut air_report, hour) {
        Ok(_) => {
            let organisation =
                air_report.sides.iter().flat_map(|side| side.ships.iter().map(|s| (s.id.0, s.damage_taken))).collect::<Vec<_>>();
            crate::naval_condition::apply_naval_organisation_damage(world, host, &organisation, hour, true);
            record_sunk_ship_scores(world, host, &air_report, sides);
            if !air_report.hits.is_empty() {
                world.naval.battles.push(air_report);
            }
        }
        Err(e) => host.diag(&format!("carrier hull outcomes refused: {e:?}")),
    }
    let mut awards = BTreeMap::<u32, (u16, u32)>::new();
    for (i, g) in groups.iter().enumerate() {
        let entry = awards.entry(g.wing).or_insert((g.owner, 0));
        entry.1 = entry.1.saturating_add(g.group.planes.saturating_sub(group_losses.get(i).copied().unwrap_or(0)));
    }
    for (wing, (owner, flown)) in awards {
        let Some(w) = world.air.wings.iter().find(|w| w.id == wing && w.count > 0) else {
            continue;
        };
        let count = initial_counts.get(&wing).copied().unwrap_or(w.count).max(1);
        award_carrier_hour_xp(
            world,
            host,
            wing,
            CountryId(owner),
            if combat_participants.contains(&owner) { flown } else { 0 },
            completions.get(&wing).copied().unwrap_or(0),
            count,
        );
    }
    ace_combat_outcomes(world, host, &ace_flights.into_values().collect::<Vec<_>>());
    for (wing, (owner, kind, planes)) in lease_flights {
        let delta = air_hour_lease_delta(world, wing, CountryId(owner), planes);
        if let Some(budget) = lease_origins.get(&wing) {
            award_aircraft_origin_flight(world, host, CountryId(owner), kind, delta, planes, budget);
        }
    }
    host.reconcile_lend_lease_origins(world);
    reconcile_carrier_air_wings(world, host);
    let live: BTreeSet<_> = world.air.wings.iter().map(|w| w.id).collect();
    for s in &mut world.air.hour_runtime.sorties {
        if s.launched == hour && s.phase == air_hour_runtime::CarrierSortie::ATTACK {
            s.phase = air_hour_runtime::CarrierSortie::READYING;
            s.due = hour.saturating_add(3);
        }
    }
    world.air.hour_runtime.sorties.retain(|s| live.contains(&s.wing));
}

pub fn reconcile_carrier_battle_decks(w: &mut World, host: &dyn NavalAirHost) {
    let live: BTreeSet<_> = w
        .naval
        .carrier_battle_decks
        .iter()
        .filter(|r| {
            w.naval.runtime.ship(ShipId(r.ship)).is_some_and(|s| s.owner == r.owner && s.status != ShipStatus::Sunk)
                && carrier_naval_air_capable(w, host, r.ship)
        })
        .map(|r| r.ship)
        .collect();
    w.naval.carrier_battle_decks.retain(|r| live.contains(&r.ship));
}

pub fn state_carrier_battle_decks(w: &mut World, host: &dyn NavalAirHost, b: &mut Bin) {
    b.vec(&mut w.naval.carrier_battle_decks);
    if w.naval.carrier_battle_decks.windows(2).any(|r| matches!(r, [a, b] if a.ship >= b.ship))
        || w.naval.carrier_battle_decks.iter().any(|r| {
            w.naval.runtime.ship(ShipId(r.ship)).is_none_or(|s| s.owner != r.owner || s.status == ShipStatus::Sunk)
                || !carrier_naval_air_capable(w, host, r.ship)
                || r.stance.is_some_and(|v| v as usize >= w.st.defines.carrier_battle.offensive_ratios.len())
                || r.last_cycle_hour.is_some() != r.battle_start_hour.is_some()
                || r.last_cycle_hour.zip(r.battle_start_hour).is_some_and(|(last, start)| last < start || last > w.day as u64 * 24 + 23)
                || r.fuel_used < 0
        })
    {
        b.fail("invalid carrier combat clocks or stances");
    }
}

/// A separate accepted aviation event preserves the earlier gun report and
/// attributes each sinking only to real participating carrier damage sources.
pub fn carrier_air_report(
    zone: u16,
    day: u32,
    hour: u64,
    sides: [&[CombatShip]; 2],
    outcomes: &[(ShipId, f32)],
    sources: &BTreeMap<(u64, u64), f64>,
) -> BattleReport {
    let carriers = sides
        .iter()
        .flat_map(|ships| ships.iter())
        .filter(|ship| ship.hp > 0.0 && ship.is_carrier)
        .map(|ship| ship.id.0)
        .collect::<BTreeSet<_>>();
    let legal_sources = sources
        .iter()
        .filter(|((carrier, _), _)| carriers.contains(carrier))
        .map(|(&key, &amount)| (key, amount))
        .collect::<BTreeMap<_, _>>();
    let sources = &legal_sources;
    let mut report = BattleReport {
        zone,
        day,
        hour: Some(aoww_types::cast::to_u32(hour)),
        screening: [0.0; 2],
        hits: Vec::new(),
        sides: [SideOutcome::default(), SideOutcome::default()],
        sunk: Vec::new(),
    };
    let applied = sides
        .iter()
        .flat_map(|ships| ships.iter())
        .filter_map(|ship| outcomes.iter().find(|(id, _)| *id == ship.id).map(|&(_, after)| (ship.id.0, (ship.hp - after).max(0.0) as f64)))
        .collect::<BTreeMap<_, _>>();
    let mut totals = BTreeMap::<u64, f64>::new();
    for (&(_, target), &amount) in sources {
        *totals.entry(target).or_default() += amount;
    }
    report.hits = sources
        .iter()
        .filter(|((_, target), damage)| **damage > 0.0 && applied.get(target).copied().unwrap_or(0.0) > 0.0)
        .map(|(&(carrier, target), &damage)| Hit {
            attacker: ShipId(carrier),
            target: ShipId(target),
            weapon: WeaponKind::CarrierAirStrike,
            hits: 1,
            damage: aoww_types::cast::f64_to_f32(
                damage * applied.get(&target).copied().unwrap_or(0.0) / totals.get(&target).copied().unwrap_or(1.0).max(f64::MIN_POSITIVE),
            ),
        })
        .collect();
    for (side, ships) in sides.iter().enumerate() {
        for ship in *ships {
            let Some(&(_, after)) = outcomes.iter().find(|(id, _)| *id == ship.id) else {
                continue;
            };
            let before = ship.hp;
            // The caller's pending sides are refreshed from the hull ledger before
            // aviation. A gun sinking cannot be credited again to an air event.
            let sunk = before > 0.0 && after <= 0.0;
            let killer = if sunk {
                sources
                    .iter()
                    .filter(|((_, target), damage)| *target == ship.id.0 && **damage > 0.0)
                    .max_by(|((a, _), x), ((b, _), y)| x.total_cmp(y).then_with(|| b.cmp(a)))
                    .map(|(&(id, _), _)| (ShipId(id), WeaponKind::CarrierAirStrike))
            } else {
                None
            };
            if let Some(side_out) = report.sides.get_mut(side) {
                side_out.ships.push(ShipOutcome {
                    id: ship.id,
                    owner: ship.owner,
                    hp_before: before,
                    damage_taken: (before - after).max(0.0),
                    hp_after: after,
                    sunk,
                    killed_by: killer,
                });
            }
            if sunk {
                report.sunk.push(SunkRecord {
                    ship: ship.id,
                    owner: ship.owner,
                    side,
                    by: killer.map(|k| k.0),
                    weapon: killer.map(|k| k.1),
                });
            }
        }
    }
    report
}

/// Low eight bits of a seed. The wrap is the point: it only feeds the dither hash,
/// and a checked narrowing would panic on any model or ship id above 255.
pub fn low_byte(value: u32) -> u8 {
    u8::try_from(value & 0xFF).unwrap_or(u8::MAX)
}
