//! Results settle once; the physical unit/cargo remain reserved until a real return.

use crate::IntelHost;
use crate::raid_origins::raid_ship_origin;
use crate::raid_routes::{RaidRoute, freeze_raid_route, raid_land_route, raid_route_blocked};
use crate::raids::execution::{raid_assessment, raid_damage_wing, raid_distance, release_raid};
use crate::raids::{ActiveRaid, RaidTravel, RaidUnit};
use aoww_types::CountryId;
use aoww_world::World;
use aoww_world::ledger::Asset;

pub fn has_due_raid(w: &World, hour: u64) -> bool {
    w.war
        .conflicts
        .active_raids
        .iter()
        .any(|r| r.launched.is_some() && !r.return_blocked && r.remaining_hours == 0 && r.travel_hour <= hour)
}

pub fn begin_raid_return(world: &mut World, host: &dyn IntelHost, i: usize, hour: u64, outcome: u8, destroy: f64) {
    let Some(raid) = world.war.conflicts.raid_mut(i) else {
        return;
    };
    raid.returning = true;
    raid.result = Some(outcome);
    raid.return_started_hour = Some(hour);
    raid.return_destroy = destroy;
    raid.return_destination = None;
    raid.return_blocked = true;
    settle_raid_return_cargo(world, host, i, destroy);
    let Some(raid) = world.war.conflicts.active_raids.get(i) else {
        return;
    };
    // An exhausted transport or unit cannot refund survivors it no longer has.
    if raid.division.as_ref().is_some_and(|d| d.strength <= 0)
        || raid.unit.kind == RaidUnit::WING && !world.air.wings.iter().any(|w| w.id == raid.unit.id && w.count > 0)
    {
        let raid = world.war.conflicts.take_raid(i);
        release_raid(world, host, raid, 1.0);
        return;
    }
    retry_raid_return(world, host, i, hour);
}

fn settle_raid_return_cargo(world: &mut World, host: &dyn IntelHost, i: usize, destroy: f64) {
    let mut raid = world.war.conflicts.take_raid(i);
    let additional = world.st.raids.types.get(raid.raid_type as usize).map(|r| r.additional_equipment.clone()).unwrap_or_default();
    let mut totals = std::collections::BTreeMap::<String, (u64, u64)>::new();
    for cargo in &mut raid.cargo {
        let fraction = if cargo.equipment == "nukes" {
            1.0
        } else if additional.contains_key(&cargo.equipment) {
            destroy
        } else {
            0.0
        };
        let (seen, returned) = totals.entry(cargo.equipment.clone()).or_default();
        *seen += cargo.amount as u64;
        let cumulative = aoww_types::cast::f64_to_u64((*seen as f64 * (1.0 - fraction)).floor());
        let keep = aoww_types::cast::to_u32(cumulative.saturating_sub(*returned).min(cargo.amount as u64));
        *returned = cumulative;
        if cargo.equipment == "convoy" {
            let reserved = aoww_world::shared_reads::sea_refuel_reserved_convoys(world, CountryId(raid.actor));
            if let Some(convoys) = world.pools.count_mut(Asset::Convoys, raid.actor as usize) {
                *convoys = convoys
                    .saturating_sub(aoww_types::cast::to_i32(
                        (cargo.amount - keep).min(aoww_types::cast::to_u32((*convoys as i64 - reserved).max(0))).min(i32::MAX as u32),
                    ))
                    .max(0);
            }
        }
        if let Some(wing) = cargo.wing {
            raid_damage_wing(world, host, raid.actor, wing, cargo.amount - keep);
            if keep == 0 {
                world.air.remove_wing(wing);
                host.reconcile_air_wing_names(world);
            }
        }
        let before = cargo.lots.clone();
        let mut left = keep as i64;
        for n in cargo.lots.0.values_mut() {
            *n = (*n).min(left);
            left -= *n;
        }
        cargo.lots.0.retain(|_, n| *n > 0);
        cargo.lots.retain_origin_counts(&before);
        cargo.lots.retain_scalar_property_counts(&before, cargo.amount as i64, keep as i64);
        cargo.amount = keep;
    }
    raid.cargo.retain(|c| c.amount > 0);
    raid.return_destroy = 0.0;
    world.war.conflicts.put_raid_back(i, raid);
    let _ = host.synchronize_aircraft_service(world);
}

fn raid_return_plan(w: &World, host: &dyn IntelHost, r: &ActiveRaid, from: u32) -> Option<(u32, RaidTravel, Option<RaidRoute>)> {
    let def = w.st.raids.types.get(r.raid_type as usize)?;
    let frozen = r.travel.or_else(|| raid_assessment(w, host, r.actor, def, r.source, r.target, r.unit, &r.cargo).ok().map(|(t, _)| t))?;
    let air = r.unit.kind == RaidUnit::WING || r.cargo.iter().any(|c| c.wing.is_some());
    if def.arrow == "air" && !air {
        return None;
    }
    let mut destinations = Vec::new();
    let mut preferred = false;
    if air {
        if let Some(ship) = r.origin_ship {
            if let Ok(p) = raid_ship_origin(w, host, CountryId(r.actor), r.raid_type, ship)
                && raid_return_airbase_valid(w, host, r, p, Some(ship))
            {
                destinations.push(p);
                preferred = true;
            }
        } else if raid_return_airbase_valid(w, host, r, r.source, None) {
            destinations.push(r.source);
            preferred = true;
        }
        for s in 0..w.st.states.len() {
            if host.is_air_base_of(w, s, CountryId(r.actor))
                && let Some(b) = aoww_world::shared_reads::air_base_location_static(&w.st, s)
                && raid_return_airbase_valid(w, host, r, b.province, None)
                && !destinations.contains(&b.province)
            {
                destinations.push(b.province);
            }
        }
    } else {
        if w.controller.get(r.source as usize) == Some(&CountryId(r.actor))
            && (def.arrow != "naval" || aoww_world::naval_base_level(w, r.source) > 0)
        {
            destinations.push(r.source);
            preferred = true;
        }
        destinations.extend(
            (0..w.controller.len())
                .filter(|&p| {
                    w.controller.get(p).is_some_and(|c| *c == r.actor)
                        && w.st.is_land(p)
                        && (def.arrow != "naval" || aoww_world::naval_base_level(w, aoww_types::cast::to_u32(p)) > 0)
                })
                .map(|p| aoww_types::cast::to_u32(p))
                .filter(|&p| p != r.source),
        );
    }
    // Prefer the real origin, then a deterministic nearest available alternative.
    let start = usize::from(preferred);
    if let Some(rest) = destinations.get_mut(start..) {
        rest.sort_by(|a, b| raid_distance(w, from, *a).total_cmp(&raid_distance(w, from, *b)).then(a.cmp(b)));
    }
    for destination in destinations {
        let route = if from == destination {
            None
        } else if air {
            let m = (raid_distance(w, from, destination) * 1000.0).round().max(1.0);
            if !m.is_finite() || m >= u64::MAX as f64 {
                continue;
            }
            Some(RaidRoute {
                mode: RaidRoute::AIR,
                provinces: vec![from, destination],
                distance_m: aoww_types::cast::f64_to_u64(m),
                ..Default::default()
            })
        } else if def.arrow == "naval" {
            let Some(path) = aoww_world::sea_paths::find_with(&w.st.map, &[from], &[destination], |a, b| {
                host.sea_edge_allowed(w, CountryId(r.actor), a, b, true)
            }) else {
                continue;
            };
            Some(RaidRoute { mode: RaidRoute::SEA, provinces: path.provinces, distance_m: path.distance_m, ..Default::default() })
        } else {
            match raid_land_route(w, host, r.actor, r.victim, from, destination) {
                Ok(path) => path,
                Err(_) => continue,
            }
        };
        let distance = route.as_ref().map_or(0.0, |p| p.distance_m as f64 / 1000.0);
        if frozen.range_km.is_some_and(|range| range < distance) {
            continue;
        }
        let mut travel = RaidTravel { distance_km: distance, range_km: frozen.range_km, speed_kmh: frozen.speed_kmh, hours: 1 };
        let route = match route.map(|path| freeze_raid_route(w, path, &mut travel)).transpose() {
            Ok(p) => p,
            Err(_) => continue,
        };
        return Some((destination, travel, route));
    }
    None
}

fn raid_return_airbase_valid(w: &World, host: &dyn IntelHost, r: &ActiveRaid, province: u32, ship: Option<u64>) -> bool {
    let mut probe = w.clone();
    land_raid_return_aircraft(&mut probe, host, r, province, ship).is_ok()
}

fn land_raid_return_aircraft(w: &mut World, host: &dyn IntelHost, r: &ActiveRaid, province: u32, ship: Option<u64>) -> Result<(), String> {
    if ship.is_none() && w.controller.get(province as usize) != Some(&CountryId(r.actor)) {
        return Err("return airport province is no longer controlled".into());
    }
    if r.unit.kind == RaidUnit::WING {
        host.land_raid_wing_from(w, CountryId(r.actor), r.unit.id, province, ship, r.origin_ship)?;
    }
    for wing in r.cargo.iter().filter_map(|c| c.wing) {
        let origin_ship = aoww_world::shared_reads::carrier_air_wing_ship(w, wing);
        host.land_raid_wing_from(w, CountryId(r.actor), wing, province, None, origin_ship)?;
    }
    Ok(())
}

pub fn retry_raid_return(w: &mut World, host: &dyn IntelHost, i: usize, hour: u64) {
    let Some(raid) = w.war.conflicts.active_raids.get(i) else {
        return;
    };
    // Keep a partial edge's real progress; blocked time never becomes free movement.
    if let Some(route) = &raid.route
        && raid.return_destination.is_some()
        && route.progress_mm > 0
    {
        let blocked = raid_route_blocked(w, host, route, raid.actor, raid.victim);
        if let Some(raid) = w.war.conflicts.raid_mut(i) {
            raid.return_blocked = blocked;
            raid.travel_hour = hour;
        }
        return;
    }
    let from = raid.route.as_ref().and_then(|p| p.province()).unwrap_or(raid.target);
    let plan = raid_return_plan(w, host, raid, from);
    let Some(raid) = w.war.conflicts.raid_mut(i) else {
        return;
    };
    raid.travel_hour = hour;
    if let Some((destination, travel, route)) = plan {
        raid.return_started_hour = Some(hour);
        raid.return_destination = Some(destination);
        raid.travel = Some(travel);
        raid.route = route;
        raid.remaining_hours = travel.hours;
        raid.return_blocked = false;
    } else {
        raid.return_blocked = true;
    }
}

pub fn finish_raid_return(world: &mut World, host: &dyn IntelHost, i: usize) {
    let Some(raid) = world.war.conflicts.active_raids.get(i) else {
        return;
    };
    if raid.division.as_ref().is_some_and(|d| d.strength <= 0)
        || raid.unit.kind == RaidUnit::WING && !world.air.wings.iter().any(|w| w.id == raid.unit.id && w.count > 0)
    {
        let raid = world.war.conflicts.take_raid(i);
        release_raid(world, host, raid, 1.0);
        return;
    }
    let Some(destination) = raid.return_destination else {
        return;
    };
    let ship =
        raid.origin_ship.filter(|&ship| raid_ship_origin(world, host, CountryId(raid.actor), raid.raid_type, ship) == Ok(destination));
    let mut landed_world = world.clone();
    let landed = if raid.unit.kind == RaidUnit::WING || raid.cargo.iter().any(|c| c.wing.is_some()) {
        land_raid_return_aircraft(&mut landed_world, host, raid, destination, ship).is_ok()
    } else {
        world.controller.get(destination as usize) == Some(&CountryId(raid.actor))
            && (world.st.raids.types.get(raid.raid_type as usize).is_some_and(|t| t.arrow != "naval")
                || aoww_world::naval_base_level(world, destination) > 0)
    };
    if !landed {
        let hour = aoww_world::military_hour(world);
        if let Some(raid) = world.war.conflicts.raid_mut(i) {
            raid.return_blocked = true;
        }
        retry_raid_return(world, host, i, hour);
        return;
    }
    let mut raid = landed_world.war.conflicts.take_raid(i);
    if let Some(d) = &mut raid.division {
        d.loc = destination;
    }
    let destroy = raid.return_destroy;
    release_raid(&mut landed_world, host, raid, destroy);
    *world = landed_world;
}

pub fn raid_return_state_valid(w: &World, r: &ActiveRaid) -> bool {
    if !raid_ship_reference_valid(w, r.raid_type, r.origin_ship)
        || r.origin_ship.is_some() && !r.return_enabled && r.unit.kind != RaidUnit::MISSILE_LAUNCHER
    {
        return false;
    }
    if !r.returning {
        return r.result.is_none()
            && r.return_started_hour.is_none()
            && r.return_destination.is_none()
            && !r.return_blocked
            && r.return_destroy == 0.0;
    }
    r.return_enabled
        && r.launched.is_some()
        && r.result.is_some_and(|n| n < 4)
        && r.return_started_hour.is_some_and(|h| h <= r.travel_hour)
        && r.return_destroy.is_finite()
        && (0.0..=1.0).contains(&r.return_destroy)
        && r.return_destination.is_none_or(|p| (p as usize) < w.controller.len())
        && (r.return_destination.is_some() || r.return_blocked)
        && w.war.conflicts.raid_history.iter().filter(|h| h.id == r.id && Some(h.outcome) == r.result).count() == 1
}

pub fn raid_ship_reference_valid(w: &World, raid_type: u16, ship: Option<u64>) -> bool {
    // Named ships are allocated from zero; None, rather than ShipId(0),
    // represents a raid without a historical ship origin.
    ship.is_none_or(|id| {
        id < w.naval.runtime.next_ship_id()
            && w.st.raids.types.get(raid_type as usize).is_some_and(|d| d.starting_types.iter().any(|s| s == "carrier" || s == "submarine"))
    })
}
