use super::{ActiveRaid, RaidCargo, RaidHistory, RaidTravel, RaidUnit};
use crate::raid_origins::{raid_origin_unit_matches, raid_ship_origin};
use crate::raid_returns::{begin_raid_return, finish_raid_return, raid_return_state_valid, raid_ship_reference_valid, retry_raid_return};
use crate::raid_routes::{RaidRoute, advance_raid_route, freeze_raid_route, raid_path, raid_route_blocked, raid_route_valid};
use crate::raids::setup::{
    collect_raid_equipment, raid_context, raid_land_equipment_slot, raid_source_matches, raid_target_context_matches,
};
use crate::{IntelCommandError, IntelHost};
use aoww_data::map::KM_PER_PIXEL;
use aoww_data::raids::{RaidTarget, RaidType};
use aoww_navy::naval_invasion;
use aoww_types::{CountryId, NONE};
use aoww_world::DivisionOwnerMethods;
use aoww_world::ledger::Asset;
use aoww_world::types::{AirMission, AirWingType, Division, NO_SLOT};
use aoww_world::{FULL, NO_HOP, World, template_of};
use std::collections::{BTreeMap, BTreeSet};

pub use aoww_world::shared_reads::raid_distance;

pub fn raid_travel(
    world: &World,
    host: &dyn IntelHost,
    actor: u16,
    def: &RaidType,
    source: u32,
    target: u32,
    unit: RaidUnit,
    cargo: &[RaidCargo],
) -> Result<RaidTravel, String> {
    raid_assessment(world, host, actor, def, source, target, unit, cargo).map(|(travel, _)| travel)
}

pub fn raid_assessment(
    world: &World,
    host: &dyn IntelHost,
    actor: u16,
    def: &RaidType,
    source: u32,
    target: u32,
    unit: RaidUnit,
    cargo: &[RaidCargo],
) -> Result<(RaidTravel, Option<RaidRoute>), String> {
    let route = raid_path(world, host, actor, def, source, target, unit, cargo)?;
    let distance_km = route.as_ref().map_or_else(|| raid_distance(world, source, target), |r| r.distance_m as f64 / 1000.0);
    if def.max_distance.is_some_and(|max| distance_km / KM_PER_PIXEL > max) {
        return Err("target beyond maximum distance".into());
    }
    let mut wings = BTreeSet::new();
    if unit.kind == RaidUnit::WING {
        wings.insert(unit.id);
    }
    wings.extend(cargo.iter().filter_map(|c| c.wing));
    let (speed, range_km) = if unit.kind == RaidUnit::MISSILE_LAUNCHER {
        if def.arrow != "ballistic" {
            return Err("missile units require a ballistic raid".into());
        }
        let (speed, range) = host.missile_raid_profile(world, CountryId(actor), unit.id)?;
        (speed, Some(range * def.range_factor))
    } else if !wings.is_empty() {
        let mut speed = f64::INFINITY;
        let mut range = f64::INFINITY;
        for id in wings {
            let wing = world.air.wings.iter().find(|w| w.id == id && w.owner == actor && w.count > 0).ok_or("raid aircraft unavailable")?;
            for (model, _) in aoww_world::shared_reads::aircraft_wing_batches(world, wing).into_iter().filter(|(_, n)| *n > 0) {
                let stats = |key| host.aircraft_batch_property(world, wing, model, key).filter(|v| v.is_finite() && *v > 0.0);
                speed = speed.min(stats("maximum_speed").ok_or("actual aircraft speed unavailable")?);
                range = range.min(stats("air_range").ok_or("actual aircraft range unavailable")?);
            }
        }
        // Every selected physical batch must reach: no short-range plane borrows
        // the range or speed of another batch. Native mixed-wing aggregation is unverified.
        let factor =
            (1.0 + world.countries.country_mods.get(actor as usize).map_or(0.0, |m| m.air_range_factor) as f64).max(0.0) * def.range_factor;
        (speed, Some(range * factor))
    } else {
        if def.arrow == "air" {
            return Err("collecting raid aircraft".into());
        }
        let d = world
            .divisions
            .iter()
            .find(|d| d.id == unit.id && d.owner == actor)
            .copied()
            .or_else(|| world.war.conflicts.active_raids.iter().filter_map(|r| r.division).find(|d| d.id == unit.id && d.owner == actor))
            .ok_or("raid division unavailable")?;
        let modifier = world
            .countries
            .template_combat
            .get(actor as usize)
            .and_then(|c| c.get(d.template_id as usize))
            .copied()
            .flatten()
            .map_or(1.0, |c| c.speed_factor) as f64;
        let recon = template_of(&world.training_state.templates, &d).map_or(1.0, |t| t.speed_mult()) as f64;
        if route.as_ref().is_some_and(|r| r.mode == RaidRoute::SEA) {
            let knots = if world.st.equipment.year_of("convoy_1").is_some() {
                world.st.equipment.stats("convoy_1").naval_speed as f64
            } else {
                naval_invasion::CONVOY_KM_PER_DAY as f64 / 24.0 / 1.852
            };
            if !knots.is_finite() || knots <= 0.0 {
                return Err("invalid convoy speed".into());
            }
            (
                knots * 1.852,
                Some(
                    world.st.defines.raid_naval_commando_distance as f64 * def.range_factor
                        + f64::from(world.countries.country_mods.get(actor as usize).map_or(0.0, |m| m.naval_commando_raid_distance)),
                ),
            )
        } else {
            (d.kind.base_speed_m_h() as f64 / 1000.0 * modifier * recon, None)
        }
    };
    if range_km.is_some_and(|r| !r.is_finite() || r < distance_km) {
        return Err("target beyond actual unit range".into());
    }
    let speed_kmh = speed * def.speed_multiplier * world.st.defines.raid_unit_speed_multiplier as f64;
    let hours = (distance_km / speed_kmh).ceil().max(1.0);
    if !distance_km.is_finite() || !speed_kmh.is_finite() || speed_kmh <= 0.0 || !hours.is_finite() || hours > u32::MAX as f64 {
        return Err("invalid raid travel time".into());
    }
    let mut travel = RaidTravel { distance_km, range_km, speed_kmh, hours: aoww_types::cast::f64_to_u32(hours) };
    let route = route.map(|r| freeze_raid_route(world, r, &mut travel)).transpose()?;
    Ok((travel, route))
}

pub fn raid_launch_error(world: &World, host: &dyn IntelHost, actor: u16, id: u32) -> Option<String> {
    let Some(raid) = world.war.conflicts.active_raids.iter().find(|r| r.id == id && r.actor == actor) else {
        return Some("unknown owned raid".into());
    };
    if raid.launched.is_some() {
        return Some("raid already launched".into());
    }
    let Some(def) = world.st.raids.types.get(raid.raid_type as usize) else {
        return Some("unknown raid type".into());
    };
    let ctx = raid_context(world, raid);
    if world.controller.get(raid.target as usize).is_none_or(|c| c.raw() != raid.victim)
        || !raid_target_context_matches(world, host, def, ctx)
    {
        return Some("target changed".into());
    }
    let source_ok = if let Some(ship) = raid.origin_ship {
        raid_ship_origin(world, host, CountryId(actor), raid.raid_type, ship) == Ok(raid.source)
    } else {
        raid_source_matches(world, actor, def, raid.source)
    };
    if !source_ok || !raid_origin_unit_matches(world, host, actor, def, raid.source, raid.unit, raid.origin_ship) {
        return Some("starting point or unit unavailable".into());
    }
    if def.launchable.as_ref().is_some_and(|s| host.raid_trigger(world, s, ctx) != Some(true)) {
        return Some("launch conditions unmet".into());
    }
    if def.launchable_from.as_ref().is_some_and(|s| host.raid_source_trigger(world, s, ctx) != Some(true)) {
        return Some("starting country cannot launch".into());
    }
    if host.raid_chances(world, raid).is_none() {
        return Some("cannot evaluate raid success factors".into());
    }
    for (id, amount) in def.equipment_needed() {
        if raid.cargo.iter().filter(|c| c.equipment == id).map(|c| c.amount as u64).sum::<u64>() < amount as u64 {
            return Some(format!("collecting {id}"));
        }
    }
    if raid.preparation < def.days_to_prepare {
        return Some("raid is still preparing".into());
    }
    if let Err(error) = raid_travel(world, host, actor, def, raid.source, raid.target, raid.unit, &raid.cargo) {
        return Some(error);
    }
    None
}

pub fn launch_raid(world: &mut World, host: &dyn IntelHost, actor: u16, id: u32) -> Result<(), String> {
    if let Some(error) = raid_launch_error(world, host, actor, id) {
        return Err(error);
    }
    let i = world.war.conflicts.active_raids.iter().position(|r| r.id == id).ok_or("raid not found")?;
    let raid = world.war.conflicts.active_raids.get(i).ok_or("raid not found")?;
    let def = world.st.raids.types.get(raid.raid_type as usize).ok_or("unknown raid type")?.clone();
    let (travel, route) = raid_assessment(world, host, actor, &def, raid.source, raid.target, raid.unit, &raid.cargo)?;
    let hour = aoww_world::military_hour(world);
    hour.checked_add(travel.hours as u64).ok_or("raid arrival time exhausted")?;
    if raid.unit.kind == RaidUnit::WING {
        host.takeoff_raid_wing(&mut world.clone(), CountryId(actor), raid.unit.id, raid.origin_ship)?;
    }
    let unit = raid.unit;
    let ship = raid.origin_ship;
    let missile = if unit.kind == RaidUnit::MISSILE_LAUNCHER {
        Some(host.launch_raid_missiles(world, CountryId(actor), unit.id, &def)?)
    } else {
        None
    };
    if unit.kind == RaidUnit::WING {
        host.takeoff_raid_wing(world, CountryId(actor), unit.id, ship)?;
    }
    let division =
        if unit.kind == RaidUnit::DIVISION { Some(world.divisions.take_division(unit.id).ok_or("raid division missing")?) } else { None };
    if division.is_some() {
        host.reconcile_land_reserves(world);
    }
    let equipment = division.as_ref().and_then(|d| world.equipment.take_division_equipment(d.id));
    let deficit = division.as_ref().and_then(|d| world.equipment.clear_division_deficit(d.id));
    if let Some(d) = &division {
        world.army_command.drop_division_from_armies(d.id);
    }
    let raid = world.war.conflicts.raid_mut(i).ok_or("raid not found")?;
    raid.launched = Some(aoww_types::cast::to_u32(hour / 24));
    raid.remaining_hours = travel.hours;
    raid.launched_hour = Some(hour);
    raid.travel_hour = hour;
    raid.travel = Some(travel);
    raid.route = route;
    raid.missile = missile;
    raid.division = division;
    raid.division_equipment = equipment;
    raid.division_deficit = deficit;
    Ok(())
}

pub fn release_raid(world: &mut World, host: &dyn IntelHost, mut raid: ActiveRaid, destroy: f64) {
    let c = raid.actor as usize;
    let st = world.st.clone();
    let Some(def) = st.raids.types.get(raid.raid_type as usize) else {
        return;
    };
    let thermonuclear = def.thermonuclear;
    let mut survivors: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    for cargo in raid.cargo {
        let destroy = if raid.launched.is_some() && cargo.equipment == "nukes" {
            1.0
        } else if def.additional_equipment.contains_key(&cargo.equipment) {
            destroy
        } else {
            0.0
        };
        // The native outcome percentage applies to an equipment archetype,
        // even when preparation collected several physical wings. Keep our
        // existing floor rule once per archetype; cumulative allocation to
        // its recorded batches is deterministic, not a verified native tie break.
        let progress = survivors.entry(cargo.equipment.clone()).or_default();
        progress.0 += cargo.amount as u64;
        let keep = aoww_types::cast::f64_to_u64((progress.0 as f64 * (1.0 - destroy)).floor());
        let remaining = aoww_types::cast::to_u32(keep.saturating_sub(progress.1).min(cargo.amount as u64));
        progress.1 = keep;
        if cargo.equipment == "nukes" {
            world.strategic.return_nuclear_stock(c, thermonuclear, remaining);
        } else if cargo.equipment == "convoy" {
            // Reservations are already part of the national fleet; freeing
            // one never adds ships. Only actual destroyed ships debit it.
            let reserved = aoww_world::shared_reads::sea_refuel_reserved_convoys(world, CountryId(raid.actor));
            if let Some(convoys) = world.pools.count_mut(Asset::Convoys, c) {
                let loss = cargo.amount.saturating_sub(remaining).min(aoww_types::cast::to_u32((*convoys as i64 - reserved).max(0)));
                *convoys -= aoww_types::cast::to_i32(loss);
            }
        } else if let Some(wing) = cargo.wing {
            let remove = cargo.amount.saturating_sub(remaining);
            raid_damage_wing(world, host, raid.actor, wing, remove);
            world.air.remove_wing(wing);
            host.reconcile_air_wing_names(world);
        } else if let Some(slot) = raid_land_equipment_slot(world, &cargo.equipment) {
            if let Some(sp) = world.equipment.stock_row_mut(c).and_then(|s| s.get_mut(slot)) {
                *sp = sp.saturating_add(remaining as i64);
            }
            let mut keep = remaining as i64;
            let before = cargo.lots.clone();
            let mut returned = cargo.lots;
            for amount in returned.0.values_mut() {
                *amount = (*amount).min(keep);
                keep -= *amount;
            }
            returned.0.retain(|_, n| *n > 0);
            returned.retain_origin_counts(&before);
            returned.retain_scalar_property_counts(&before, cargo.amount as i64, remaining as i64);
            if let Some(stock) = world.equipment.named_stock_mut(c) {
                stock.merge(returned);
            }
        }
    }
    if let Some(previous) = raid.preparation_orders {
        let restore = |d: &mut Division| {
            d.manual = previous.manual;
            d.order = previous.order;
            d.front = previous.front;
            d.next = NO_HOP;
            d.progress_m = 0;
            d.order_slot = NO_SLOT;
        };
        if let Some(d) = raid.division.as_mut() {
            restore(d);
        } else {
            world.divisions.restore_orders_of(previous.id, CountryId(raid.actor), previous.manual, previous.order, previous.front);
        }
    }
    if let Some(mut division) = raid.division.take()
        && division.strength > 0
    {
        // Return to a controlled province if the starting point was lost during travel.
        if world.controller.get(division.loc as usize) != Some(&CountryId(raid.actor)) {
            if let Some(p) =
                world.controller.iter().enumerate().find(|(p, owner)| **owner == raid.actor && world.st.is_land(*p)).map(|(p, _)| p)
            {
                division.loc = aoww_types::cast::to_u32(p);
            } else {
                division.strength = 0;
            }
        }
        if division.strength > 0 {
            if !world.army_command.return_division_to_army(division.army as u32, raid.actor, division.id) {
                division.army = NONE;
            }
            if let Some(equipment) = raid.division_equipment {
                world.equipment.assign_division_equipment(division.id, equipment);
            }
            if let Some(deficit) = raid.division_deficit {
                world.equipment.set_division_deficit(division.id, deficit);
            }
            world.divisions.add_division(division);
        }
    }
    if raid.unit.kind == RaidUnit::WING {
        world.air.restore_wing_mission(raid.unit.id, raid.actor, raid.previous_air_mission);
    }
    let cap = crate::command_power::command_power_cap(world, CountryId(raid.actor).index());
    world.experience.refund_command_power_capped(c, raid.command_power, cap);
    host.reconcile_aircraft_service_and_named_divisions(world);
}

pub fn raid_damage_wing(world: &mut World, host: &dyn IntelHost, actor: u16, id: u32, losses: u32) {
    let Some((loss, wing_type)) = world.air.lose_wing_planes(id, actor, losses) else { return };
    let pool = match wing_type {
        AirWingType::Fighter => world.pools.column_mut(Asset::Fighters),
        AirWingType::CAS => world.pools.column_mut(Asset::Cas),
        AirWingType::StrategicBomber => world.pools.column_mut(Asset::Bombers),
        AirWingType::Transport => world.pools.column_mut(Asset::Transports),
        AirWingType::Scout => world.pools.column_mut(Asset::Scouts),
    };
    if let Some(slot) = pool.get_mut(actor as usize) {
        *slot = slot.saturating_sub(aoww_types::cast::to_i32(loss)).max(0);
    }
    // Reconciliation trims the wing's existing model batches and never returns lost planes.
    let _ = host.synchronize_aircraft_service(world);
}

pub fn tick_raids(world: &mut World, host: &dyn IntelHost) {
    host.reconcile_missile_launchers(world);
    let ids: Vec<_> = world.war.conflicts.active_raids.iter().map(|r| r.id).collect();
    for id in ids {
        let Some(i) = world.war.conflicts.active_raids.iter().position(|r| r.id == id) else { continue };
        let Some((actor, launched)) = world.war.conflicts.active_raids.get(i).map(|r| (r.actor, r.launched)) else {
            continue;
        };
        if !world.alive.get(actor as usize).copied().unwrap_or(false) {
            let raid = world.war.conflicts.take_raid(i);
            release_raid(world, host, raid, 0.0);
            continue;
        }
        if launched.is_none() {
            let mut raid = world.war.conflicts.take_raid(i);
            let Some(def) = world.st.raids.types.get(raid.raid_type as usize).cloned() else {
                world.war.conflicts.put_raid_back(i, raid);
                continue;
            };
            for (equipment, amount) in def.equipment_needed() {
                let _ = collect_raid_equipment(world, host, &mut raid, &equipment, amount, false);
            }
            // Native equipment tooltip requires the cargo to be assembled
            // before preparation starts (military_raids_l_english.yml).
            let assembled = def.equipment_needed().iter().all(|(equipment, amount)| {
                raid.cargo.iter().filter(|c| &c.equipment == equipment).map(|c| c.amount as u64).sum::<u64>() >= *amount as u64
            });
            if assembled {
                raid.preparation = raid.preparation.saturating_add(1).min(def.days_to_prepare);
            }
            world.war.conflicts.put_raid_back(i, raid);
        }
    }
}

pub fn next_raid_arrival(world: &World, hour: u64) -> Option<u64> {
    world
        .war
        .conflicts
        .active_raids
        .iter()
        .filter(|r| r.launched.is_some())
        .filter_map(|r| {
            if r.route.is_some() || r.return_blocked { hour.checked_add(1) } else { r.travel_hour.checked_add(r.remaining_hours as u64) }
        })
        .filter(|&due| due > hour)
        .min()
}

pub fn tick_raid_travel(world: &mut World, host: &dyn IntelHost, hour: u64) {
    for i in 0..world.war.conflicts.active_raids.len() {
        let Some(raid) = world.war.conflicts.active_raids.get(i) else {
            continue;
        };
        if raid.launched.is_none() {
            continue;
        }
        let stalled = raid.returning
            && raid
                .route
                .as_ref()
                .is_some_and(|route| route.progress_mm == 0 && raid_route_blocked(world, host, route, raid.actor, raid.victim));
        if raid.returning && (raid.return_blocked || stalled) {
            retry_raid_return(world, host, i, hour);
            continue;
        }
        let Some(raid) = world.war.conflicts.raid_mut(i) else {
            continue;
        };
        let elapsed = hour.saturating_sub(raid.travel_hour);
        let (actor, victim, route) = (raid.actor, raid.victim, raid.route.take());
        if let Some(mut route) = route {
            let remaining = advance_raid_route(world, host, &mut route, actor, victim, elapsed);
            if let Some(raid) = world.war.conflicts.raid_mut(i) {
                raid.remaining_hours = remaining;
                raid.route = Some(route);
                raid.travel_hour = raid.travel_hour.max(hour);
            }
        } else {
            raid.remaining_hours = raid.remaining_hours.saturating_sub(aoww_types::cast::to_u32(elapsed.min(u32::MAX as u64)));
            raid.travel_hour = raid.travel_hour.max(hour);
        }
    }
    let mut due: Vec<_> = world
        .war
        .conflicts
        .active_raids
        .iter()
        .filter(|r| r.launched.is_some() && r.remaining_hours == 0 && !r.return_blocked)
        .map(|r| r.id)
        .collect();
    due.sort_unstable();
    for id in due {
        finish_raid(world, host, id);
    }
}

pub fn reset_raids_of(world: &mut World, host: &dyn IntelHost, country: CountryId) {
    let ids: Vec<_> = world.war.conflicts.active_raids.iter().filter(|r| r.actor == country || r.victim == country).map(|r| r.id).collect();
    for id in ids {
        if let Some(i) = world.war.conflicts.active_raids.iter().position(|r| r.id == id) {
            let raid = world.war.conflicts.take_raid(i);
            release_raid(world, host, raid, 0.0);
        }
    }
    world.war.conflicts.forget_raid_history_of(country);
    world.strategic.reset_nuclear_of(country, &world.controller);
}

pub fn cancel_raid(w: &mut World, host: &dyn IntelHost, actor: u16, id: u32) -> Result<(), IntelCommandError> {
    let i = w
        .war
        .conflicts
        .active_raids
        .iter()
        .position(|r| r.id == id && r.actor == actor && r.launched.is_none())
        .ok_or(IntelCommandError::Forbidden("only an owned preparing raid can be cancelled".into()))?;
    let raid = w.war.conflicts.take_raid(i);
    release_raid(w, host, raid, 0.0);
    Ok(())
}

pub fn finish_raid(world: &mut World, host: &dyn IntelHost, id: u32) {
    let Some(i) = world.war.conflicts.active_raids.iter().position(|r| r.id == id) else { return };
    let Some(raid) = world.war.conflicts.active_raids.get(i) else { return };
    if raid.returning {
        finish_raid_return(world, host, i);
        return;
    }
    if world.war.conflicts.raid_history.iter().any(|r| r.id == id) {
        return;
    }
    let incoming = raid.missile.as_ref().map(|f| (raid.actor, raid.target, f.design, f.amount));
    let mut missile_intercepted = false;
    if let Some((actor, target, model, amount)) = incoming {
        let hits =
            match host.sam_intercept_volley(world, 1, id as u64, CountryId(actor), target, model, amount, aoww_world::military_hour(world))
            {
                Ok(hits) => hits,
                Err(error) => {
                    host.diag(&format!("SAM launch check refused: {error}"));
                    aoww_world::shared_reads::sam_committed_hits(world, 1, id as u64)
                }
            };
        missile_intercepted = hits >= amount;
    }
    let Some(raid) = world.war.conflicts.active_raids.get(i) else { return };
    let ctx = raid_context(world, raid);
    let chances = host.raid_chances(world, raid).unwrap_or([0.0, 0.0, 1.0]);
    let roll = raid_roll(world, raid.actor, id) as f64 / (1u64 << 31) as f64;
    let disaster = chances[2];
    let success = chances[0].min(1.0 - disaster);
    let unit_lost = missile_intercepted
        || raid.division.as_ref().is_some_and(|d| d.strength <= 0)
        || raid.unit.kind == RaidUnit::WING && !world.air.wings.iter().any(|w| w.id == raid.unit.id && w.count > 0);
    let raid_def = world.st.raids.types.get(raid.raid_type as usize);
    let outcome = if unit_lost
        || world.controller.get(raid.target as usize).is_none_or(|c| c.raw() != raid.victim)
        || raid.target_leader.is_some() && !raid_def.is_some_and(|def| raid_target_context_matches(world, host, def, ctx))
        || roll < disaster
    {
        0
    } else if roll < disaster + success * chances[1] {
        3
    } else if roll < disaster + success {
        2
    } else {
        1
    };
    let hour = aoww_world::military_hour(world);
    let history = RaidHistory {
        id,
        actor: raid.actor,
        victim: raid.victim,
        raid_type: raid.raid_type,
        target: raid.target,
        source: raid.source,
        day: aoww_types::cast::to_u32(hour / 24),
        hour,
        outcome,
        chances,
        target_leader: raid.target_leader,
        target_capture: raid.target_capture,
        origin_ship: raid.origin_ship,
    };
    // Record before effects: recursive scripts cannot complete the same raid twice.
    world.war.conflicts.record_raid(history);
    let Some(output) = raid_def.and_then(|def| def.outcomes.get(outcome as usize)).cloned() else {
        return;
    };
    host.apply_raid_outcome(world, &output, ctx);
    if let Some(i) = world.war.conflicts.active_raids.iter().position(|r| r.id == id) {
        if world.war.conflicts.active_raids.get(i).is_some_and(|r| r.return_enabled) {
            begin_raid_return(world, host, i, hour, outcome, output.destroy_additional_equipment);
        } else {
            let raid = world.war.conflicts.take_raid(i);
            release_raid(world, host, raid, output.destroy_additional_equipment);
        }
    }
}

/// Whether the raids, the raid-unit experience and the nuclear stock a save restored fit together.
/// Core reads and writes those fields in its save sections; this only checks them.
pub fn raids_valid(world: &World, host: &dyn IntelHost) -> bool {
    let nc = world.st.n_countries;
    let np = world.controller.len();
    let nt = world.st.raids.types.len();
    let mut ids = BTreeSet::new();
    let mut units = BTreeSet::new();
    let mut history_ids = BTreeSet::new();
    world.war.conflicts.next_raid_id > 0
        && world.strategic.nuclear_stock.len() == nc
        && world.air.wing_experience.windows(2).all(|entries| entries.first().zip(entries.get(1)).is_some_and(|(a, b)| a.wing < b.wing))
        && world.air.wing_experience.iter().all(|e| e.wing < world.air.air_service.next_wing_id && e.xp <= 10_000)
        && world.war.conflicts.active_raids.iter().all(|r| {
            r.id > 0
                && r.id < world.war.conflicts.next_raid_id
                && ids.insert(r.id)
                && (r.actor as usize) < nc
                && (r.victim as usize) < nc
                && r.actor != r.victim
                && (r.raid_type as usize) < nt
                && (r.target as usize) < np
                && (r.source as usize) < np
                && r.created <= world.day
                && r.launched.is_none_or(|d| d >= r.created && d <= world.day)
                && match r.launched {
                    None => {
                        r.launched_hour.is_none() && r.travel_hour == 0 && r.travel.is_none() && r.route.is_none() && r.remaining_hours == 0
                    }
                    Some(day) => {
                        r.launched_hour.is_some_and(|h| h / 24 == day as u64 && h <= r.travel_hour)
                            && r.travel_hour <= world.day as u64 * 24
                            && r.travel_hour.checked_add(r.remaining_hours as u64).is_some()
                            && r.travel.is_none_or(|t| {
                                t.distance_km.is_finite()
                                    && t.distance_km >= 0.0
                                    && t.speed_kmh.is_finite()
                                    && t.speed_kmh > 0.0
                                    && t.range_km.is_none_or(|n| n.is_finite() && n >= t.distance_km)
                                    && t.hours > 0
                                    && r.remaining_hours <= t.hours
                                    && r.launched_hour.is_some_and(|h| {
                                        if r.route.is_some() {
                                            h.checked_add(t.hours as u64)
                                                .zip(r.travel_hour.checked_add(r.remaining_hours as u64))
                                                .is_some_and(|(earliest, actual)| earliest <= actual)
                                        } else if r.returning {
                                            r.return_started_hour.is_some_and(|start| start <= r.travel_hour)
                                                && (r.return_blocked
                                                    || r.return_started_hour.and_then(|start| start.checked_add(t.hours as u64))
                                                        == r.travel_hour.checked_add(r.remaining_hours as u64))
                                        } else {
                                            h.checked_add(t.hours as u64) == r.travel_hour.checked_add(r.remaining_hours as u64)
                                        }
                                    })
                            })
                    }
                }
                && raid_return_state_valid(world, r)
                && host.missile_flight_valid(world, r)
                && r.route.as_ref().is_none_or(|route| raid_route_valid(world, route, r))
                && r.risk <= 2
                && r.command_power >= 0
                && units.insert((r.unit.kind, r.unit.id))
                && raid_capture_reference_valid(world, r.raid_type, r.actor, r.victim, r.target_leader, r.target_capture)
                && r.preparation_orders
                    .as_ref()
                    .is_none_or(|d| d.id == r.unit.id && d.owner == r.actor && r.unit.kind == RaidUnit::DIVISION)
                && r.division_equipment.as_ref().is_none_or(|a| r.division.is_some() && a.lots.origins_valid(Some(nc)))
                && r.division_deficit.as_ref().is_none_or(|e| {
                    r.division
                        .as_ref()
                        .is_some_and(|d| e.division == d.id && e.strength > 0 && e.strength <= FULL && e.missing.iter().all(|&n| n >= 0))
                })
                && r.cargo.iter().all(|c| {
                    c.amount > 0
                        && !c.equipment.is_empty()
                        && c.lots.0.values().all(|&n| n > 0)
                        && c.lots.origins_valid(Some(nc))
                        && (c.equipment != "convoy" || c.amount <= i32::MAX as u32 && c.wing.is_none() && c.lots.0.is_empty())
                        && c.lots.0.values().try_fold(0i64, |n, &amount| n.checked_add(amount)).is_some_and(|n| n <= c.amount as i64)
                        && c.wing.is_none_or(|id| {
                            units.insert((RaidUnit::WING, id))
                                && world
                                    .air
                                    .wings
                                    .iter()
                                    .any(|w| w.id == id && w.owner == r.actor && w.count == c.amount && w.mission == AirMission::None)
                        })
                })
                && if r.unit.kind == RaidUnit::DIVISION {
                    r.division.as_ref().map_or_else(
                        || world.divisions.iter().any(|d| d.id == r.unit.id && d.owner == r.actor),
                        |d| {
                            r.launched.is_some()
                                && d.id == r.unit.id
                                && d.owner == r.actor
                                && !world.divisions.iter().any(|live| live.id == d.id)
                        },
                    )
                } else if r.unit.kind == RaidUnit::MISSILE_LAUNCHER {
                    r.division.is_none() && r.preparation_orders.is_none() && host.missile_flight_valid(world, r)
                } else {
                    r.unit.kind == RaidUnit::WING
                        && r.division.is_none()
                        && world.air.wings.iter().any(|w| w.id == r.unit.id && w.owner == r.actor && w.mission == AirMission::None)
                }
        })
        && world.war.conflicts.raid_history.iter().all(|r| {
            r.id > 0
                && r.id < world.war.conflicts.next_raid_id
                && history_ids.insert(r.id)
                && (ids.insert(r.id)
                    || world.war.conflicts.active_raids.iter().any(|active| {
                        active.id == r.id
                            && active.returning
                            && active.result == Some(r.outcome)
                            && active.actor == r.actor
                            && active.victim == r.victim
                            && active.target == r.target
                            && active.source == r.source
                            && active.raid_type == r.raid_type
                            && active.origin_ship == r.origin_ship
                            && active.target_leader == r.target_leader
                            && active.target_capture == r.target_capture
                    }))
                && (r.actor as usize) < nc
                && (r.victim as usize) < nc
                && (r.raid_type as usize) < nt
                && (r.target as usize) < np
                && (r.source as usize) < np
                && r.day <= world.day
                && r.outcome < 4
                && r.hour / 24 == r.day as u64
                && r.hour <= world.day as u64 * 24
                && raid_ship_reference_valid(world, r.raid_type, r.origin_ship)
                && raid_capture_reference_valid(world, r.raid_type, r.actor, r.victim, r.target_leader, r.target_capture)
                && r.chances.iter().all(|n| n.is_finite() && (0.0..=1.0).contains(n))
        })
}

fn raid_capture_reference_valid(w: &World, raid_type: u16, actor: u16, victim: u16, leader: Option<u32>, capture: Option<u64>) -> bool {
    match (leader, capture) {
        (None, None) => {
            w.st.raids.types.get(raid_type as usize).is_some_and(|r| !r.targets.iter().any(|t| matches!(t, RaidTarget::CapturedLeader)))
        }
        (Some(ch), Some(id)) => {
            (ch as usize) < w.people.character_data.characters.len() && id > 0 && id < w.people.next_army_capture_id
            && w.st.raids.types.get(raid_type as usize).is_some_and(|r| r.targets.iter().any(|t| matches!(t, RaidTarget::CapturedLeader)))
            // Released or relocated captures may leave an invalidated mission.
            // A still-live epoch must never be rebound to a different person/country.
            && w.people.captured_army_leaders.iter().find(|c| c.id == id).is_none_or(|c| c.character == ch && c.owner == actor && c.captor == victim)
        }
        _ => false,
    }
}

/// Same roll as the script engine's `stable_roll`, salted for raids.
fn raid_roll(w: &World, actor: u16, id: u32) -> i64 {
    let keys = [u64::from(w.day), u64::from(CountryId(actor).raw()), u64::from(id ^ 0x5241_4944)];
    aoww_types::cast::to_i64(aoww_types::rng::roll(aoww_types::rng::Stream::ScriptEffect, &keys) >> 33)
}
