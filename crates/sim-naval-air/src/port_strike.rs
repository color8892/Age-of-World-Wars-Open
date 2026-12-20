//! Port strikes (v141): CAS-type wings (close support, naval and tactical bombers) on the
//! `port_strike` mission attack enemy ships docked in their zone's ports. A docked ship is one
//! physically at a land port endpoint, with no partially traversed voyage leg. Damage
//! reaches ordinary ships as hull loss and docked refits as lost refit progress
//! (`apply_named_naval_port_damage`). Naval strikes (`naval_strike`) attack enemy ships at sea in
//! the zone the same way. Ships' anti-air shoots planes down and reduces the damage they take.
//! See docs/navy.md#port-strikes.
use crate::air_defense::{state_aa_strike_losses, strike_batch_losses};
use crate::air_hour_runtime::{air_batch_mission_completion, air_hour_now, air_hour_strike_allowed};
use crate::air_operations::{air_mission_assessment, air_strike_planes, air_strike_reaches_state};
use crate::air_training::award_air_ground_target;
use crate::air_war_score::record_air_sunk_ship_score;
use crate::aircraft_designs::{
    aircraft_batch_payload, aircraft_batch_reaches, aircraft_batch_sortie_planes, aircraft_coverage_fraction, aircraft_wing_batches,
};
use crate::carrier_aircraft::is_carrier_air_wing;
use crate::naval_condition::apply_naval_organisation_damage;
use crate::naval_construction::designs::resolve_naval_service_design;
use crate::naval_construction::work_orders::{NavalStrikeSync, apply_named_naval_port_damage};
use crate::naval_navigation::{naval_fleet_province, naval_order_zone};
use crate::naval_physical_ports::named_ship_physical_port;
use crate::naval_refit_voyages::naval_refit_transit_fleet;
use crate::naval_ships::naval_country_modifiers;
use crate::naval_spotting::naval_search_ship_allowed;
use crate::{NavalAirHost, aces, naval_search_runtime};
use aoww_data::defines::Defines;
use aoww_navy::naval_ship_catalog::ShipRole;
use aoww_navy::naval_ship_combat::CombatShip;
use aoww_navy::naval_ship_runtime::{FleetId, ShipId, ShipInstance, ShipStatus};
use aoww_types::CountryId;
use aoww_types::rng::Stream;
use aoww_world::World;
use aoww_world::types::{AirMission, AirWing, NavalMission};
use std::collections::BTreeSet;

/// Public naval-battle formula: chance * max(targeting - agility conversion,
/// .01); a successful defence destroys own AA * amount of the attacking wing.
/// One deterministic target and defence event is shared by all its model batches.
pub fn naval_aa_fraction(profiles: &[(f64, f64)], agility: f64, wing: u32, hour: u64, salt: u64, d: &Defines) -> f64 {
    let total = profiles.iter().map(|p| p.1).sum::<f64>();
    if total <= 0.0 {
        return 0.0;
    }
    let draw = aces::roll(Stream::PortStrike, aoww_types::cast::to_u32(hour / 24), wing as u64, salt ^ hour ^ 0xAA70_0000) * total;
    let mut cumulative = 0.0;
    let mut own = 0.0;
    for &(aa, weight) in profiles {
        cumulative += weight;
        if draw < cumulative {
            own = aa;
            break;
        }
    }
    let chance = naval_aa_chance(agility, d);
    if aces::roll(Stream::PortStrike, aoww_types::cast::to_u32(hour / 24), wing as u64, salt ^ hour ^ 0xAA10_0000) >= chance {
        return 0.0;
    }
    (own * d.ship_anti_air_to_amount as f64).clamp(0.0, 1.0)
}
fn naval_aa_chance(agility: f64, d: &Defines) -> f64 {
    (d.ship_anti_air_chance as f64
        * (d.ship_anti_air_targeting as f64 - d.naval_condition.strike_agility_factor as f64 * agility).max(0.01))
    .clamp(0.0, 1.0)
}

/// Resolve the living physical ship's immutable value before a casualty.
/// Search visibility is not an industrial-value or nationality substitute.
pub fn air_ship_score_snapshot(w: &World, ship: u64) -> Option<CombatShip> {
    let before = w.naval.runtime.ship(ShipId(ship))?;
    if before.status == ShipStatus::Sunk || before.hp <= 0.0 {
        return None;
    }
    let design = resolve_naval_service_design(w, before).ok()?;
    let mut combat = CombatShip::from_design(before, &w.st.naval_catalog, design);
    if let Some(snapshot) = w.naval.equipment_snapshots.get(&ship) {
        combat.stats.apply_equipment_bonus(&snapshot.combined_bonus());
    }
    Some(combat)
}

/// Take the ship's value before damage and score only its first actual
/// sinking. Docked refits lose engineering progress instead of hull HP,
/// and therefore cannot produce a fictitious sunk-ship credit.
pub fn settle_air_ship_damage(w: &mut World, host: &dyn NavalAirHost, actor: u16, ship: u64, damage: f32) -> Result<(), String> {
    settle_strike_hull(w, host, CountryId(actor), ship, damage, &mut NavalStrikeSync::default())
}

/// `settle_air_ship_damage` for one hull of a strike's settlement loop: `sync` carries what the
/// strike's earlier hulls established about the naval count synchronization.
pub fn settle_strike_hull(
    w: &mut World,
    host: &dyn NavalAirHost,
    actor: CountryId,
    ship: u64,
    damage: f32,
    sync: &mut NavalStrikeSync,
) -> Result<(), String> {
    let id = ShipId(ship);
    let before = w.naval.runtime.ship(id).ok_or("unknown air-strike ship")?;
    if !w.wars.at_war(actor.raw(), before.owner) {
        return Err("air-strike ship is not an enemy".into());
    }
    let value = air_ship_score_snapshot(w, ship);
    apply_named_naval_port_damage(w, host, ship, damage, sync)?;
    if let Some(value) = value
        && w.naval.runtime.ship(id).is_some_and(|after| after.status == ShipStatus::Sunk && after.hp <= 0.0)
    {
        record_air_sunk_ship_score(w, host, actor.raw(), &value);
    }
    Ok(())
}

/// A ship's anti-air attack and its weight as a strike target (`NNavy`):
/// max HP × `NAVAL_COMBAT_AIR_<TYPE>_TARGET_SCALE` (submarine and screen 10, capital 50,
/// carrier 200: the wiki's "10x, 10x, 50x, 200x") × (1 + `NAVAL_COMBAT_AIR_STRENGTH_TARGET_SCORE`
/// × the share of HP lost, the wiki's "up to +500%") × (1 + `NAVAL_COMBAT_AIR_LOW_AA_TARGET_SCORE`
/// × how far its anti-air is below 5). The scale is the define's value at zero screening;
/// screening is not followed outside naval battles (an engine estimate).
pub fn ship_strike_profile(w: &World, host: &dyn NavalAirHost, ship: &ShipInstance) -> (f64, f64) {
    let Ok(design) = resolve_naval_service_design(w, ship) else { return (0.0, 0.0) };
    let mut combat = CombatShip::from_design(ship, &w.st.naval_catalog, design);
    if let Some(snapshot) = w.naval.equipment_snapshots.get(&ship.id.0) {
        combat.stats.apply_equipment_bonus(&snapshot.combined_bonus());
    }
    naval_country_modifiers(w, host, &mut combat);
    let aa = combat.stats.anti_air_attack.max(0.0) as f64;
    let d = &w.st.defines;
    let scale = if combat.is_carrier {
        d.naval_air_target_carrier
    } else {
        match combat.role {
            ShipRole::Capital => d.naval_air_target_capital,
            ShipRole::Submarine => d.naval_air_target_sub,
            _ => d.naval_air_target_screen,
        }
    } as f64;
    let max = ship.hp_max.max(0.0) as f64;
    let lost = if max > 0.0 { (1.0 - ship.hp.max(0.0) as f64 / max).clamp(0.0, 1.0) } else { 0.0 };
    let low_aa = ((5.0 - aa) / 5.0).clamp(0.0, 1.0);
    let weight = max * scale * (1.0 + d.naval_air_target_strength as f64 * lost) * (1.0 + d.naval_air_target_low_aa as f64 * low_aa);
    (aa, weight)
}

/// Damage share a ship's anti-air removes from an air attack (`NNavy`): (own anti-air +
/// `SHIP_TO_FLEET_ANTI_AIR_RATIO` × the targets' total) ^ `ANTI_AIR_POW_ON_INCOMING_AIR_DAMAGE` ×
/// `ANTI_AIR_MULT_ON_INCOMING_AIR_DAMAGE`, at most `MAX_ANTI_AIR_REDUCTION_EFFECT_ON_INCOMING_AIR_DAMAGE`.
pub fn ship_air_damage_reduction(w: &World, own: f64, fleet: f64) -> f64 {
    let d = &w.st.defines;
    ((own + fleet * d.ship_to_fleet_anti_air as f64).max(0.0).powf(d.ship_anti_air_pow as f64) * d.ship_anti_air_mult as f64)
        .clamp(0.0, d.ship_anti_air_max_reduction as f64)
}

/// Hull damage of `planes` of `owner`'s wings on `mission` in `zone`, shared evenly by
/// `ships`, each share reduced by that ship's anti-air. The ships' anti-air first shoots planes
/// down using the selected target's own AA and the actual wing's average agility.
fn strike_ships(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    zone: u16,
    mission: AirMission,
    province: usize,
    planes: f64,
    ships: Vec<(u64, f32)>,
) {
    if planes <= 0.0 || ships.is_empty() {
        return;
    }
    let profiles: Vec<(f64, f64)> =
        ships.iter().map(|&(id, _)| w.naval.runtime.ship(ShipId(id)).map_or((0.0, 0.0), |s| ship_strike_profile(w, host, s))).collect();
    let fleet: f64 = profiles.iter().map(|p| p.0).sum();
    if mission == AirMission::NavalStrike {
        // Real allocated attackers, frozen before AA/casualties. Docked
        // port raids are a separate source, and spare national planes never
        // become observers' external-aircraft combat intel.
        let (_, _, eligible, internal) = strike_stats(w, host, owner, zone, mission, province);
        let accepted = planes.min(eligible).max(0.0);
        if accepted > 0.0 && profiles.iter().any(|p| p.1 > 0.0) {
            let observers = ships
                .iter()
                .filter_map(|&(id, _)| w.naval.runtime.ship(ShipId(id)))
                .filter(|s| w.wars.at_war(s.owner, owner.raw()))
                .map(|s| s.owner)
                .collect::<BTreeSet<_>>();
            let internal = if eligible > 0.0 { accepted * internal / eligible } else { 0.0 };
            let external = (accepted - internal).max(0.0);
            for observer in observers {
                host.record_naval_air_intel(
                    w,
                    observer,
                    owner.raw(),
                    aoww_types::cast::f64_to_u32(internal.floor().min(u32::MAX as f64)),
                    aoww_types::cast::f64_to_u32(external.floor().min(u32::MAX as f64)),
                );
            }
        }
    }
    let d = w.st.defines.clone();
    let hour = air_hour_now(w).unwrap_or(w.day as u64 * 24);
    let salt = 0x5EA0_0000 ^ province as u64 ^ (mission as u64) << 40;
    let lost = strike_batch_losses(w, host, owner, zone, mission, province, salt, |wing, batches, _| {
        let planes = batches.iter().map(|b| b.planes as f64).sum::<f64>();
        let agility = batches.iter().map(|b| b.planes as f64 * b.stats.agility as f64).sum::<f64>() / planes.max(1.0);
        naval_aa_fraction(&profiles, agility, wing, hour, salt, &d)
    }) as f64;
    let (attack, targetting, eligible, _) = strike_stats(w, host, owner, zone, mission, province);
    let planes = (planes - lost).max(0.0).min(eligible);
    let d = &w.st.defines;
    // The wiki: the planes that hit are "naval targeting / 10 · 30%" of those that strike.
    let hit = (targetting / 10.0 * d.port_strike_targetting as f64).clamp(0.0, 1.0);
    let damage = planes * hit * attack * d.port_strike_damage_to_str as f64;
    // Each wing picks its target from the weighted ships; the expected damage follows the weights.
    let total: f64 = profiles.iter().map(|p| p.1).sum();
    if total.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return;
    }
    let mut organisation = Vec::new();
    // Hulls after the strike's first synchronization skip the ones that would only repeat it.
    let mut sync = NavalStrikeSync::default();
    for ((ship, hp), (own, weight)) in ships.into_iter().zip(profiles) {
        let taken = aoww_types::cast::f64_to_f32(damage * weight / total * (1.0 - ship_air_damage_reduction(w, own, fleet)));
        if settle_strike_hull(w, host, owner, ship, taken.min(hp), &mut sync).is_ok() {
            organisation.push((ship, taken));
        }
    }
    apply_naval_organisation_damage(w, host, &organisation, air_hour_now(w).unwrap_or(w.day as u64 * 24), true);
    if damage > 0.0 {
        award_air_ground_target(w, host, owner, mission, province, planes, None);
    }
}

/// Enemy ships of `owner` at sea in air zone `zone`: in fleets with a mission in one of its sea
/// zones, ready to fight; and a sea province of the zone for range.
/// Shared physical fleet admission for planning and actual naval air strikes.
/// Sea-zone orders only count after the named fleet physically occupies that zone.
pub fn naval_air_strike_fleets(w: &World, enemy_of: Option<u16>, target: Option<u16>, region: u16) -> Vec<(FleetId, u16)> {
    let mut fleets: Vec<(FleetId, u16)> = w
        .naval
        .fleet_registry
        .fleets
        .iter()
        .filter(|f| {
            enemy_of.is_none_or(|owner| w.wars.at_war(owner, f.owner))
                && target.is_none_or(|target| target == f.owner)
                && (f.mission != NavalMission::Hold || naval_refit_transit_fleet(w, f.id))
        })
        .filter_map(|f| {
            let sz = naval_order_zone(w, f)?;
            let id = *w.naval.fleets.get(&f.id)?;
            let province = naval_fleet_province(w, id)?;
            (w.st.sea_zone_air_zone.get(sz as usize).copied() == Some(region) && w.st.prov_sea_zone.get(province as usize) == Some(&sz))
                .then_some((id, sz))
        })
        .collect();
    let province = fleets.first().and_then(|&(id, _)| naval_fleet_province(w, id));
    fleets.retain(|&(id, _)| naval_fleet_province(w, id) == province);
    fleets
}

pub fn ships_at_sea_in(w: &World, host: &dyn NavalAirHost, owner: CountryId, zone: usize) -> (Vec<(u64, f32)>, Option<usize>) {
    let mut fleets = naval_air_strike_fleets(w, Some(owner.raw()), w.air.hour_runtime.covert_target, aoww_types::cast::to_u16(zone));
    let province = fleets.first().and_then(|&(id, _)| naval_fleet_province(w, id)).map(|p| p as usize);
    fleets.retain(|&(id, _)| naval_fleet_province(w, id).map(|p| p as usize) == province);
    let ships = w
        .naval
        .runtime
        .ships()
        .filter(|s| s.status == ShipStatus::Available && s.fleet.is_some_and(|f| fleets.iter().any(|x| x.0 == f)))
        .filter(|s| {
            naval_search_ship_allowed(
                w,
                host,
                owner.raw(),
                s.id.0,
                air_hour_now(w).unwrap_or(w.day as u64 * 24),
                naval_search_runtime::SearchAccess::SeaAirStrike,
            )
        })
        .map(|s| (s.id.0, s.hp))
        .collect();
    (ships, province)
}

/// One day of `owner`'s naval strikes in `zone` with `attackers` sortie planes.
pub fn naval_strike(world: &mut World, host: &dyn NavalAirHost, zone: usize, owner: CountryId, attackers: i32) {
    if attackers <= 0 {
        return;
    }
    let (ships, Some(province)) = ships_at_sea_in(world, host, owner, zone) else { return };
    let reach = world.air.wings.iter().any(|w| {
        (world.air.hour_runtime.covert_target.is_none() || air_hour_strike_allowed(world, w.id))
            && w.owner == owner
            && w.target_zone == Some(aoww_types::cast::to_u16(zone))
            && w.mission == AirMission::NavalStrike
            && aircraft_coverage_fraction(world, host, w, province) > 0.0
    });
    if reach {
        strike_ships(world, host, owner, aoww_types::cast::to_u16(zone), AirMission::NavalStrike, province, attackers as f64, ships);
    }
}

/// Enemy ships of `owner` docked in state `s`: (ship id, hull points), in ship order.
pub fn docked_enemy_ships(w: &World, owner: CountryId, s: usize) -> Vec<(u64, f32)> {
    w.naval
        .runtime
        .ships()
        .filter(|ship| w.wars.at_war(owner.raw(), ship.owner) && w.air.hour_runtime.covert_target.is_none_or(|target| target == ship.owner))
        .filter(|ship| named_ship_physical_port(w, ship.id.0).and_then(|p| aoww_world::state_of_province(w, p)) == Some(s))
        .map(|ship| (ship.id.0, ship.hp))
        .collect()
}

/// Reachable, eligible post-AA sortie-weighted payload. A named unarmed
/// batch never borrows another model's mission or the legacy proxy.
pub fn strike_stats(
    world: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    zone: u16,
    mission: AirMission,
    province: usize,
) -> (f64, f64, f64, f64) {
    let (mut planes, mut attack, mut targetting, mut internal) = (0.0, 0.0, 0.0, 0.0);
    for w in world.air.wings.iter().filter(|w| {
        w.owner == owner
            && w.target_zone == Some(zone)
            && w.mission == mission
            && (world.air.hour_runtime.covert_target.is_none() || air_hour_strike_allowed(world, w.id))
    }) {
        let a = air_mission_assessment(world, host, w);
        if a.blocked.is_some() {
            continue;
        }
        let wing = AirWing { mission_efficiency: a.efficiency, ..*w };
        for (model, count) in aircraft_wing_batches(world, &wing) {
            if !aircraft_batch_reaches(world, host, &wing, model, province) {
                continue;
            }
            let stat = |key: &str| aircraft_batch_payload(world, host, &wing, model, key);
            if stat("naval_strike_attack") <= 0.0 || stat("naval_strike_targetting") <= 0.0 {
                continue;
            }
            let n = aircraft_batch_sortie_planes(world, host, &wing, count) as f64
                * a.night_effect
                * air_batch_mission_completion(world, w.id, model);
            planes += n;
            if is_carrier_air_wing(world, w.id) {
                internal += n;
            }
            attack += n * stat("naval_strike_attack");
            targetting += n * stat("naval_strike_targetting");
        }
    }
    if planes > 0.0 { (attack / planes, targetting / planes, planes, internal) } else { (0.0, 0.0, 0.0, 0.0) }
}

/// One day of `owner`'s port strikes in `zone` with `attackers` sortie planes. A state of the zone
/// with enemy ships in port is picked (rotating by day); its anti-air takes its toll; at most
/// `NAVAL_STRIKE_BASE_STR_TO_PLANES_RATIO` × the docked hull points of planes strike; hits =
/// planes × targetting × `NAVAL_STRIKE_TARGETTING_TO_AMOUNT`; hull damage = hits × attack ×
/// `NAVAL_STRIKE_DAMAGE_TO_STR`, shared evenly among the docked ships (an engine estimate) and
/// reduced by each ship's anti-air.
pub fn port_strike(w: &mut World, host: &dyn NavalAirHost, zone: usize, owner: CountryId, attackers: i32, zone_states: &[usize]) {
    if attackers <= 0 {
        return;
    }
    let targets: Vec<usize> = zone_states
        .iter()
        .copied()
        .filter(|&s| {
            air_strike_reaches_state(w, host, owner, aoww_types::cast::to_u16(zone), AirMission::PortStrike, s)
                && !docked_enemy_ships(w, owner, s).is_empty()
        })
        .collect();
    if targets.is_empty() {
        return;
    }
    let Some(&target) = targets.get((w.day as usize + zone) % targets.len()) else {
        return;
    };
    state_aa_strike_losses(w, host, owner, aoww_types::cast::to_u16(zone), AirMission::PortStrike, target);
    let ships = docked_enemy_ships(w, owner, target);
    let hull: f64 = ships.iter().map(|s| s.1 as f64).sum();
    let cap = (hull * w.st.defines.port_strike_planes_ratio as f64).ceil().max(1.0);
    let planes =
        (attackers.min(air_strike_planes(w, host, owner, aoww_types::cast::to_u16(zone), AirMission::PortStrike, target)) as f64).min(cap);
    let Some(state) = w.st.states.get(target) else {
        return;
    };
    let province = state.capital as usize;
    strike_ships(w, host, owner, aoww_types::cast::to_u16(zone), AirMission::PortStrike, province, planes, ships);
}

#[cfg(test)]
#[path = "port_strike_aa_formula_tests.rs"]
mod aa_formula_tests;
