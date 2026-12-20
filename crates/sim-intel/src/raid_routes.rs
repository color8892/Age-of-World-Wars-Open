//! Physical raid paths and millimetre progress, with live borders/canal checks.

use crate::IntelHost;
use crate::raids::execution::raid_distance;
use crate::raids::{ActiveRaid, RaidCargo, RaidTravel, RaidUnit};
use aoww_data::raids::{RaidTarget, RaidType};
use aoww_logistics::shipments::SeaRoute;
use aoww_types::{CountryId, NONE};
use aoww_world::{Static, World};
use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap};

pub use aoww_world::state::raids::RaidRoute;

fn edge_m(st: &Static, a: u32, b: u32) -> Option<u64> {
    let index = st.map.neighbors(a as usize).iter().position(|&p| p == b)?;
    st.map.adj_start.get(a as usize).and_then(|&start| st.map.adj_len_m.get(start as usize + index)).map(|&m| m.max(1) as u64)
}

pub fn raid_route_blocked(w: &World, host: &dyn IntelHost, route: &RaidRoute, actor: u16, victim: u16) -> bool {
    let Some((&from, &to)) = route.provinces.get(route.leg as usize..).and_then(|p| p.first().zip(p.get(1))) else {
        return false;
    };
    if route.mode == RaidRoute::AIR || route.mode == RaidRoute::BALLISTIC {
        false
    } else if route.mode == RaidRoute::SEA {
        !host.sea_edge_allowed(w, CountryId(actor), from, to, true)
    } else {
        !raid_land_edge_open(w, host, actor, victim, from, to)
    }
}

pub fn raid_route_remaining_km(w: &World, route: &RaidRoute) -> Option<f64> {
    route_remaining_mm(w, route).map(|n| n as f64 / 1_000_000.0)
}

fn raid_land_edge_open(w: &World, host: &dyn IntelHost, actor: u16, victim: u16, a: u32, b: u32) -> bool {
    let Some(&owner) = w.controller.get(b as usize) else {
        return false;
    };
    w.st.is_land(b as usize)
        && host.sea_edge_allowed(w, CountryId(actor), a, b, true)
        && owner != NONE
        && (owner == actor
            || owner == victim
            || aoww_world::is_ally(w, actor, owner.raw())
            || w.wars.at_war(actor, owner.raw())
            || w.diplomacy.military_access.contains(&(owner.raw(), actor)))
}

/// The graph supplies metres, rather than a direct line across mountains,
/// disconnected islands or inland shortcuts between seas.
pub fn raid_path(
    w: &World,
    host: &dyn IntelHost,
    actor: u16,
    def: &RaidType,
    source: u32,
    target: u32,
    unit: RaidUnit,
    cargo: &[RaidCargo],
) -> Result<Option<RaidRoute>, String> {
    if source as usize >= w.controller.len() || target as usize >= w.controller.len() {
        return Err("invalid raid endpoints".into());
    }
    if def.arrow == "ballistic" {
        if unit.kind != RaidUnit::MISSILE_LAUNCHER {
            return Err("actual missile launcher required".into());
        }
        let distance = host.missile_launch_distance(w, unit.id, target).ok_or("actual missile launch position unavailable")?;
        let metres = (distance * 1000.0).round();
        if !metres.is_finite() || metres < 0.0 || metres >= u64::MAX as f64 {
            return Err("invalid ballistic distance".into());
        }
        return Ok(Some(RaidRoute {
            mode: RaidRoute::BALLISTIC,
            provinces: vec![source, target],
            distance_m: aoww_types::cast::f64_to_u64(metres).max(1),
            ..Default::default()
        }));
    }
    if unit.kind == RaidUnit::WING || def.arrow == "air" || cargo.iter().any(|c| c.wing.is_some()) {
        return Ok(None);
    }
    if def.arrow == "naval" {
        // A native state target can be approached at any controlled coast
        // of that state; it need not have its capital directly on the sea.
        let coasts = if w.st.map.defs.get(target as usize).is_some_and(|d| d.coastal) {
            vec![target]
        } else if def.targets.iter().any(|t| matches!(t, RaidTarget::State(_))) {
            let state = aoww_world::state_of_province(w, target).ok_or("invalid raid target state")?;
            let target_ctrl = w.controller.get(target as usize);
            w.st.states
                .get(state)
                .map(|s| {
                    s.provinces
                        .iter()
                        .copied()
                        .filter(|&p| {
                            w.st.map.defs.get(p as usize).is_some_and(|d| d.coastal) && w.controller.get(p as usize) == target_ctrl
                        })
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let route =
            aoww_world::sea_paths::find_with(&w.st.map, &[source], &coasts, |a, b| host.sea_edge_allowed(w, CountryId(actor), a, b, true))
                .ok_or("no open sea route to raid target")?;
        return Ok(Some(RaidRoute {
            mode: RaidRoute::SEA,
            provinces: route.provinces,
            distance_m: route.distance_m,
            ..Default::default()
        }));
    }
    if !w.st.is_land(source as usize) || !w.st.is_land(target as usize) {
        return Err("land raid endpoints must be on land".into());
    }
    if source == target {
        return Ok(None);
    }
    let victim = w.controller.get(target as usize).map_or(NONE, |c| c.raw());
    raid_land_route(w, host, actor, victim, source, target)
}

pub fn raid_land_route(
    w: &World,
    host: &dyn IntelHost,
    actor: u16,
    victim: u16,
    source: u32,
    target: u32,
) -> Result<Option<RaidRoute>, String> {
    if source as usize >= w.controller.len()
        || target as usize >= w.controller.len()
        || !w.st.is_land(source as usize)
        || !w.st.is_land(target as usize)
    {
        return Err("invalid land raid endpoints".into());
    }
    if source == target {
        return Ok(None);
    }
    let mut distance = vec![u64::MAX; w.controller.len()];
    let mut previous = vec![u32::MAX; w.controller.len()];
    let mut queue = BinaryHeap::new();
    if let Some(d) = distance.get_mut(source as usize) {
        *d = 0;
    }
    queue.push(Reverse((0u64, source)));
    while let Some(Reverse((cost, province))) = queue.pop() {
        if distance.get(province as usize).copied() != Some(cost) {
            continue;
        }
        if province == target {
            let mut path = vec![province];
            let mut at = province;
            while let Some(&prev) = previous.get(at as usize).filter(|&&p| p != u32::MAX) {
                at = prev;
                path.push(at);
            }
            path.reverse();
            return Ok(Some(RaidRoute { mode: RaidRoute::LAND, provinces: path, distance_m: cost, ..Default::default() }));
        }
        for &next in w.st.map.neighbors(province as usize) {
            if !raid_land_edge_open(w, host, actor, victim, province, next) {
                continue;
            }
            let Some(candidate) = edge_m(&w.st, province, next).and_then(|step| cost.checked_add(step)) else {
                continue;
            };
            if distance.get(next as usize).is_some_and(|&d| candidate < d) {
                if let Some(d) = distance.get_mut(next as usize) {
                    *d = candidate;
                }
                if let Some(p) = previous.get_mut(next as usize) {
                    *p = province;
                }
                queue.push(Reverse((candidate, next)));
            }
        }
    }
    Err("no open land route to raid target".into())
}

fn route_remaining_mm(w: &World, route: &RaidRoute) -> Option<u64> {
    let length = route.provinces.get(route.leg as usize..)?.windows(2).try_fold(0u64, |total, e| {
        let (&a, &b) = e.first().zip(e.get(1))?;
        total.checked_add(raid_route_edge_m(w, route, a, b)?.checked_mul(1000)?)
    })?;
    length.checked_sub(route.progress_mm)
}

pub fn raid_route_hours(w: &World, route: &RaidRoute) -> Option<u32> {
    let remaining = route_remaining_mm(w, route)?;
    if route.speed_mm_per_hour == 0 {
        return None;
    }
    u32::try_from(remaining / route.speed_mm_per_hour + u64::from(!remaining.is_multiple_of(route.speed_mm_per_hour))).ok()
}

pub fn freeze_raid_route(w: &World, mut route: RaidRoute, travel: &mut RaidTravel) -> Result<RaidRoute, String> {
    let speed = (travel.speed_kmh * 1_000_000.0).round();
    if !speed.is_finite() || speed < 1.0 || speed >= u64::MAX as f64 {
        return Err("invalid physical raid speed".into());
    }
    route.speed_mm_per_hour = aoww_types::cast::f64_to_u64(speed);
    travel.hours = raid_route_hours(w, &route).ok_or("raid path time exhausted")?.max(1);
    Ok(route)
}

pub fn advance_raid_route(w: &World, host: &dyn IntelHost, route: &mut RaidRoute, actor: u16, victim: u16, hours: u64) -> u32 {
    let mut budget = route.speed_mm_per_hour as u128 * hours as u128;
    while budget > 0 && (route.leg as usize + 1) < route.provinces.len() {
        if raid_route_blocked(w, host, route, actor, victim) {
            break;
        }
        let i = route.leg as usize;
        let Some((&from, &to)) = route.provinces.get(i).zip(route.provinces.get(i + 1)) else {
            break;
        };
        let Some(leg_mm) = raid_route_edge_m(w, route, from, to).and_then(|m| m.checked_mul(1000)) else {
            break;
        };
        let take = aoww_types::cast::to_u64(budget.min(leg_mm.saturating_sub(route.progress_mm) as u128));
        route.progress_mm += take;
        budget -= take as u128;
        if route.progress_mm == leg_mm {
            route.leg += 1;
            route.progress_mm = 0;
        }
    }
    raid_route_hours(w, route).unwrap_or(u32::MAX)
}

pub fn raid_route_valid(w: &World, route: &RaidRoute, raid: &ActiveRaid) -> bool {
    if raid.returning {
        if raid.return_destination.is_none() && raid.return_blocked {
            let mut old = raid.clone();
            old.returning = false;
            return raid_route_valid(w, route, &old);
        }
        return raid_return_route_valid(w, route, raid);
    }
    let Some(def) = w.st.raids.types.get(raid.raid_type as usize) else {
        return false;
    };
    if raid.launched.is_none()
        || route.provinces.is_empty()
        || route.provinces.len() > w.controller.len()
        || route.provinces.first() != Some(&raid.source)
        || route.leg as usize >= route.provinces.len()
        || route.speed_mm_per_hour == 0
        || !(raid.unit.kind == RaidUnit::DIVISION || raid.unit.kind == RaidUnit::MISSILE_LAUNCHER && route.mode == RaidRoute::BALLISTIC)
        || def.arrow == "air"
        || raid.cargo.iter().any(|c| c.wing.is_some())
    {
        return false;
    }
    let mut seen = BTreeSet::new();
    if !route.provinces.iter().all(|&p| (p as usize) < w.controller.len() && seen.insert(p)) {
        return false;
    }
    let Some(&end) = route.provinces.last() else {
        return false;
    };
    match route.mode {
        RaidRoute::BALLISTIC => {
            let Some(flight) = &raid.missile else {
                return false;
            };
            if def.arrow != "ballistic" || route.provinces.len() != 2 || end != raid.target || raid.unit.kind != RaidUnit::MISSILE_LAUNCHER
            {
                return false;
            }
            if aoww_world::shared_reads::missile_distance_from(w, (flight.origin_x, flight.origin_y), raid.target)
                .is_none_or(|d| (d * 1000.0).round().max(1.0) != route.distance_m as f64)
            {
                return false;
            }
        }
        RaidRoute::LAND => {
            if def.arrow == "naval" || end != raid.target || route.provinces.iter().any(|&p| !w.st.is_land(p as usize)) {
                return false;
            }
        }
        RaidRoute::SEA => {
            if def.arrow != "naval" {
                return false;
            }
            if !aoww_world::sea_paths::valid(&w.st.map, &SeaRoute { provinces: route.provinces.clone(), distance_m: route.distance_m }) {
                return false;
            }
            if end != raid.target
                && !(def.targets.iter().any(|t| matches!(t, RaidTarget::State(_)))
                    && aoww_world::state_of_province(w, end) == aoww_world::state_of_province(w, raid.target))
            {
                return false;
            }
        }
        _ => return false,
    }
    let length = route.provinces.windows(2).try_fold(0u64, |n, e| {
        let (&a, &b) = e.first().zip(e.get(1))?;
        n.checked_add(raid_route_edge_m(w, route, a, b)?)
    });
    if length != Some(route.distance_m) {
        return false;
    }
    let i = route.leg as usize;
    if let Some((&from, &to)) = route.provinces.get(i).zip(route.provinces.get(i + 1)) {
        if raid_route_edge_m(w, route, from, to).and_then(|m| m.checked_mul(1000)).is_none_or(|n| route.progress_mm >= n) {
            return false;
        }
    } else if route.progress_mm != 0 {
        return false;
    }
    let Some(travel) = raid.travel else {
        return false;
    };
    let initial_hours = (route.distance_m as u128 * 1000).div_ceil(route.speed_mm_per_hour as u128).max(1);
    (travel.distance_km - route.distance_m as f64 / 1000.0).abs() < 0.000001
        && (travel.speed_kmh * 1_000_000.0).round() == route.speed_mm_per_hour as f64
        && initial_hours == travel.hours as u128
        && raid_route_hours(w, route) == Some(raid.remaining_hours)
}

pub fn raid_route_edge_m(w: &World, route: &RaidRoute, a: u32, b: u32) -> Option<u64> {
    if route.mode == RaidRoute::BALLISTIC {
        return (route.provinces.len() == 2 && route.provinces == [a, b] && route.distance_m > 0).then_some(route.distance_m);
    }
    if route.mode != RaidRoute::AIR {
        return edge_m(&w.st, a, b);
    }
    if a as usize >= w.controller.len() || b as usize >= w.controller.len() {
        return None;
    }
    let metres = (raid_distance(w, a, b) * 1000.0).round();
    (metres.is_finite() && metres >= 0.0 && metres < u64::MAX as f64).then_some(aoww_types::cast::f64_to_u64(metres).max(1))
}

pub fn raid_return_route_valid(w: &World, route: &RaidRoute, raid: &ActiveRaid) -> bool {
    if route.provinces.is_empty()
        || route.provinces.len() > w.controller.len()
        || route.leg as usize >= route.provinces.len()
        || route.speed_mm_per_hour == 0
        || route.provinces.last().copied() != raid.return_destination
    {
        return false;
    }
    let mut seen = BTreeSet::new();
    if !route.provinces.iter().all(|&p| (p as usize) < w.controller.len() && seen.insert(p)) {
        return false;
    }
    match route.mode {
        RaidRoute::AIR => {
            if route.provinces.len() != 2 || !(raid.unit.kind == RaidUnit::WING || raid.cargo.iter().any(|c| c.wing.is_some())) {
                return false;
            }
        }
        RaidRoute::LAND => {
            if route.provinces.iter().any(|&p| !w.st.is_land(p as usize)) {
                return false;
            }
        }
        RaidRoute::SEA => {
            if !aoww_world::sea_paths::valid(&w.st.map, &SeaRoute { provinces: route.provinces.clone(), distance_m: route.distance_m }) {
                return false;
            }
        }
        _ => return false,
    }
    let length = route.provinces.windows(2).try_fold(0u64, |n, e| {
        let &[from, to] = e else { return None };
        n.checked_add(raid_route_edge_m(w, route, from, to)?)
    });
    if length != Some(route.distance_m) {
        return false;
    }
    let i = route.leg as usize;
    if let (Some(&from), Some(&to)) = (route.provinces.get(i), route.provinces.get(i + 1)) {
        if raid_route_edge_m(w, route, from, to).and_then(|m| m.checked_mul(1000)).is_none_or(|n| route.progress_mm >= n) {
            return false;
        }
    } else if route.progress_mm != 0 {
        return false;
    }
    let Some(travel) = raid.travel else {
        return false;
    };
    let initial_hours = (route.distance_m as u128 * 1000).div_ceil(route.speed_mm_per_hour as u128).max(1);
    (travel.distance_km - route.distance_m as f64 / 1000.0).abs() < 0.000001
        && (travel.speed_kmh * 1_000_000.0).round() == route.speed_mm_per_hour as f64
        && initial_hours == travel.hours as u128
        && raid_route_hours(w, route) == Some(raid.remaining_hours)
}
