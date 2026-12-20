//! Ordinary named-hull transfers retain a physical cursor until actual docking
//! or rendezvous. Closest-port distance/ID ordering is an engine policy; the
//! native reserve tooltip establishes travel and docking, not its exact metric.
use crate::NavalAirHost;
use crate::naval_physical_ports::named_ship_physical_port;
use crate::nuclear_strikes::military_hour;
use aoww_data::map::{MapData, ProvKind};
use aoww_navy::naval_ship_runtime::{ShipId, ShipStatus, TransferPlan, TransferStep};
use aoww_types::{CountryId, NONE};
use aoww_world::types::NavalMission;
use aoww_world::{Bin, World};

pub use aoww_world::state::naval_transfer_voyages::{NavalTransferPosition, NavalTransferVoyage};

pub fn transfer_edge_mm(map: &MapData, a: u32, b: u32) -> Option<u64> {
    let offset = map.neighbors(a as usize).iter().position(|&p| p == b)?;
    map.adj_start.get(a as usize).and_then(|&start| map.adj_len_m.get(start as usize + offset)).map(|&len| len.max(1) as u64 * 1000)
}

fn transfer_replan_from(v: &NavalTransferVoyage) -> Option<u32> {
    if v.progress_mm > 0 { v.route.get(v.leg as usize + 1).copied() } else { v.position() }
}

pub fn transfer_replace_route(v: &mut NavalTransferVoyage, route: Vec<u32>) {
    if v.progress_mm > 0
        && let Some(pos) = v.position()
    {
        v.route = std::iter::once(pos).chain(route).collect();
    } else {
        v.route = route;
    }
    v.leg = 0;
}

pub fn naval_transfer_position(w: &World, ship: u64) -> Option<NavalTransferPosition> {
    if let Some(v) = w.naval.transfer_voyages.get(&ship) {
        return Some(v.cursor());
    }
    if let Some(v) = w.naval.repair_returns.get(&ship) {
        return Some(NavalTransferPosition {
            route: v.route.clone(),
            leg: v.leg,
            progress_mm: v.progress_mm,
            last_hour: w.naval.repair_return_last_hour.map(u64::from).unwrap_or(v.started_hour as u64),
        });
    }
    if let Some((chase, actor)) = w
        .naval
        .condition_runtime
        .chases
        .iter()
        .find_map(|chase| chase.chasers.iter().find(|actor| actor.ship == ship).map(|actor| (chase, actor)))
    {
        return Some(NavalTransferPosition {
            route: actor.route.clone(),
            leg: actor.leg,
            progress_mm: actor.progress_mm,
            last_hour: chase.last_hour.unwrap_or(chase.started_hour) as u64,
        });
    }
    let s = w.naval.runtime.ship(ShipId(ship)).filter(|s| s.status != ShipStatus::Sunk && s.hp > 0.0)?;
    if let Some(runtime) = s.fleet
        && let Some(row) = w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == runtime.0 && r.owner == s.owner)
    {
        return Some(NavalTransferPosition::from(row));
    }
    named_ship_physical_port(w, ship).map(|port| NavalTransferPosition {
        route: vec![port],
        last_hour: military_hour(w),
        ..Default::default()
    })
}

pub fn naval_transfer_route_blocked(w: &World, host: &dyn NavalAirHost, ship: u64) -> Option<bool> {
    let v = w.naval.transfer_voyages.get(&ship)?;
    let from = transfer_replan_from(v)?;
    if v.progress_mm > 0 && !crate::sea_access::sea_edge_allowed(w, host, CountryId(v.owner), v.position()?, from, true) {
        return Some(true);
    }
    Some(if let Some(target) = v.target {
        transfer_target_position(w, CountryId(v.owner), target, military_hour(w))
            .and_then(|t| transfer_route_to(w, host, CountryId(v.owner), from, &t))
            .is_none()
    } else {
        transfer_nearest_port(w, host, CountryId(v.owner), from).is_none()
    })
}

fn transfer_target_position(w: &World, owner: CountryId, target: u32, hour: u64) -> Option<NavalTransferPosition> {
    let f = w.naval.fleet_registry.fleets.iter().find(|f| f.id == target && f.owner == owner)?;
    let runtime = w.naval.fleets.get(&target)?;
    if let Some(row) = w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == runtime.0 && r.owner == owner) {
        return (row.last_hour <= hour).then(|| NavalTransferPosition::from(row));
    }
    // Initial Hold placement needs actual hull/base proof, never just an order.
    let real = w.naval.runtime.fleet(*runtime)?;
    let proved = real.members.iter().any(|&id| named_ship_physical_port(w, id) == Some(f.base_prov));
    (f.mission == NavalMission::Hold && proved).then(|| NavalTransferPosition {
        last_hour: hour,
        route: vec![f.base_prov],
        ..Default::default()
    })
}

pub fn transfer_route_to(
    w: &World,
    host: &dyn crate::NavalAirHost,
    owner: CountryId,
    from: u32,
    target: &NavalTransferPosition,
) -> Option<Vec<u32>> {
    let mut route = crate::sea_access::find_sea_navigation(w, host, owner, from, &[target.province()?], true)?.0;
    if target.progress_mm > 0 {
        let next = *target.route.get(target.leg as usize + 1)?;
        // Reverse-edge approach already crosses the exact fractional point.
        if route.len() < 2 || route.get(route.len() - 2) != Some(&next) {
            route.push(next);
        }
    }
    Some(route)
}

pub fn transfer_nearest_port(w: &World, host: &dyn NavalAirHost, owner: CountryId, from: u32) -> Option<Vec<u32>> {
    host.naval_base_provinces(w)
        .into_iter()
        .filter(|&port| crate::naval_construction::work_orders::naval_port_capacity(w, host, owner, port) > 0)
        .filter_map(|port| {
            crate::sea_access::find_sea_navigation(w, host, owner, from, &[port], true)
                .map(|(provinces, distance_m)| ((distance_m, port), provinces))
        })
        .min_by_key(|(key, _)| *key)
        .map(|(_, route)| route)
}

pub fn transfer_meeting_distance(w: &World, v: &NavalTransferVoyage, target: &NavalTransferPosition) -> Option<u64> {
    if naval_transfer_positions_equal(w, &v.cursor(), target) {
        return Some(0);
    }
    let mut distance = 0u64;
    for leg in v.leg as usize..v.route.len().saturating_sub(1) {
        let (Some(&a), Some(&b)) = (v.route.get(leg), v.route.get(leg + 1)) else {
            return None;
        };
        let length = transfer_edge_mm(&w.st.map, a, b)?;
        let progress = if leg == v.leg as usize { v.progress_mm } else { 0 };
        let offset = if target.progress_mm == 0 && target.province() == Some(a) {
            Some(0)
        } else if target.progress_mm == 0 && target.province() == Some(b) {
            Some(length)
        } else if target.province() == Some(a) && target.route.get(target.leg as usize + 1) == Some(&b) {
            Some(target.progress_mm)
        } else if target.province() == Some(b) && target.route.get(target.leg as usize + 1) == Some(&a) {
            length.checked_sub(target.progress_mm)
        } else {
            None
        };
        if let Some(offset) = offset.filter(|&p| p >= progress) {
            return Some(distance.saturating_add(offset - progress));
        }
        distance = distance.saturating_add(length.saturating_sub(progress));
    }
    None
}

pub fn naval_transfer_positions_equal(w: &World, a: &NavalTransferPosition, b: &NavalTransferPosition) -> bool {
    if a.province() == b.province() && a.progress_mm == 0 && b.progress_mm == 0 {
        return a.province().is_some();
    }
    let an = a.route.get(a.leg as usize + 1);
    let bn = b.route.get(b.leg as usize + 1);
    if a.province() == b.province() && an == bn {
        return a.progress_mm == b.progress_mm;
    }
    match (a.province(), an, b.province(), bn) {
        (Some(ap), Some(&at), Some(bp), Some(&bt)) if ap == bt && at == bp => {
            transfer_edge_mm(&w.st.map, ap, at).is_some_and(|length| a.progress_mm.checked_add(b.progress_mm) == Some(length))
        }
        _ => false,
    }
}

/// Actual sea presence, not the requested destination. A hull still at a
/// port vertex is not at sea merely because its next order leaves port.
pub fn naval_transfer_transit_zone(w: &World, ship: u64) -> Option<u32> {
    let v = w.naval.transfer_voyages.get(&ship)?;
    let current = v.position()?;
    let province = if w.st.map.defs.get(current as usize)?.kind == ProvKind::Sea {
        current
    } else if v.progress_mm > 0 {
        *v.route.get(v.leg as usize + 1)?
    } else {
        return None;
    };
    w.st.prov_sea_zone.get(province as usize).copied().filter(|&zone| zone != NONE).map(u32::from)
}

pub fn fleet_transfer_position(w: &World, fleet: u32) -> Option<NavalTransferPosition> {
    let owner = w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet)?.owner;
    transfer_target_position(w, CountryId(owner), fleet, military_hour(w))
}

/// Read-only command preflight. Call before detachment/count reconciliation.
pub fn plan_naval_transfer_voyage(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    ship: u64,
    target: Option<u32>,
    hour: u64,
) -> Result<NavalTransferVoyage, String> {
    let s = w
        .naval
        .runtime
        .ship(ShipId(ship))
        .filter(|s| s.owner == owner && s.hp > 0.0 && s.status == ShipStatus::Available)
        .ok_or("transfer requires an available owned hull")?;
    if w.alive.get(owner.index()) != Some(&true)
        || w.naval.transfer_voyages.contains_key(&ship)
        || w.naval.repair_returns.contains_key(&ship)
        || w.naval.refit_voyages.contains_key(&ship)
        || crate::naval_condition::naval_ship_in_chase(w, ship)
    {
        return Err("hull already has an active physical operation".into());
    }
    if s.fleet.is_some_and(|runtime| w.naval.navigation_runtime.fleets.iter().any(|r| r.fleet == runtime.0 && r.last_hour > hour)) {
        return Err("transfer departure clock is newer than requested hour".into());
    }
    let source = if let Some(runtime) = s.fleet {
        w.naval
            .navigation_runtime
            .fleets
            .iter()
            .find(|r| r.fleet == runtime.0 && r.owner == owner && r.last_hour <= hour)
            .map(NavalTransferPosition::from)
    } else {
        None
    };
    let source = source
        .or_else(|| {
            named_ship_physical_port(w, ship).map(|port| NavalTransferPosition { last_hour: hour, route: vec![port], ..Default::default() })
        })
        .ok_or("transfer departure position is unknown or newer than requested hour")?;
    let p = source.province().ok_or("invalid transfer departure cursor")?;
    let mut v = NavalTransferVoyage {
        ship,
        owner: owner.raw(),
        target,
        started_hour: hour,
        last_hour: hour,
        route: if source.progress_mm > 0 {
            vec![p, *source.route.get(source.leg as usize + 1).ok_or("missing entered edge")?]
        } else {
            vec![p]
        },
        progress_mm: source.progress_mm,
        ..Default::default()
    };
    let endpoint = transfer_replan_from(&v).ok_or("invalid transfer departure")?;
    let route = if let Some(target) = target {
        let target = transfer_target_position(w, owner, target, hour).ok_or("transfer destination position is unknown")?;
        transfer_route_to(w, host, owner, endpoint, &target)
    } else {
        transfer_nearest_port(w, host, owner, endpoint)
    };
    if let Some(route) = route {
        if target.is_none() {
            v.destination = route.last().copied();
        }
        transfer_replace_route(&mut v, route);
    }
    Ok(v)
}

/// Install only after a successful staged ToReserve and physical fuel split.
pub fn apply_naval_transfer_voyage(w: &mut World, v: NavalTransferVoyage) -> Result<(), String> {
    let valid = w
        .naval
        .runtime
        .ship(ShipId(v.ship))
        .is_some_and(|s| s.owner == v.owner && s.fleet.is_none() && s.status == ShipStatus::Available && s.hp > 0.0);
    if !valid || w.naval.transfer_voyages.contains_key(&v.ship) || !transfer_voyage_shape(w, &v) {
        return Err("invalid detached transfer voyage".into());
    }
    w.naval.runtime.set_ship_port(v.owner, ShipId(v.ship), None)?;
    w.naval.transfer_voyages.insert(v.ship, v);
    Ok(())
}

pub fn prune_naval_transfer_voyages(w: &mut World) {
    let ids: Vec<_> = w.naval.transfer_voyages.keys().copied().collect();
    for id in ids {
        let Some(s) = w
            .naval
            .runtime
            .ship(ShipId(id))
            .filter(|s| s.status != ShipStatus::Sunk && s.hp > 0.0 && w.alive.get(s.owner as usize) == Some(&true))
        else {
            w.naval.transfer_voyages.remove(&id);
            continue;
        };
        if s.fleet.is_some() {
            w.naval.transfer_voyages.remove(&id);
            continue;
        }
        let Some(v) = w.naval.transfer_voyages.get_mut(&id) else {
            continue;
        };
        if s.owner != v.owner {
            v.owner = s.owner;
            v.target = None;
            v.destination = None;
        }
        if v.target.is_some_and(|target| {
            !w.naval.fleets.contains_key(&target) || !w.naval.fleet_registry.fleets.iter().any(|f| f.id == target && f.owner == v.owner)
        }) {
            v.target = None;
            v.destination = None;
        }
    }
}

pub fn advance_naval_transfer_voyages(w: &mut World, host: &dyn NavalAirHost, hour: u64) {
    prune_naval_transfer_voyages(w);
    let ids: Vec<_> = w.naval.transfer_voyages.keys().copied().collect();
    for id in ids {
        let Some(mut v) = w.naval.transfer_voyages.get(&id).cloned() else {
            continue;
        };
        if v.last_hour >= hour {
            continue;
        }
        for tick in v.last_hour.saturating_add(1)..=hour {
            let target = v.target.and_then(|f| transfer_target_position(w, CountryId(v.owner), f, tick));
            let Some(endpoint) = transfer_replan_from(&v) else {
                break;
            };
            let route = if v.target.is_some() {
                target.as_ref().and_then(|t| transfer_route_to(w, host, CountryId(v.owner), endpoint, t))
            } else {
                transfer_nearest_port(w, host, CountryId(v.owner), endpoint)
            };
            // No reachable route keeps the entered edge and then waits at its
            // endpoint; never continue a stale future route into a lost port.
            let route = route.unwrap_or_else(|| vec![endpoint]);
            v.destination = route.last().copied().filter(|&dest| {
                v.target.is_none() && crate::naval_construction::work_orders::naval_port_capacity(w, host, CountryId(v.owner), dest) > 0
            });
            transfer_replace_route(&mut v, route);
            let mut work = if v.started_hour >= tick {
                0
            } else if let Some(pos) = v.position() {
                aoww_types::cast::f64_to_u64(
                    (crate::naval_navigation::naval_effective_ship_speed(w, host, id, pos) * 1_852_000.0)
                        .round()
                        .clamp(0.0, u64::MAX as f64),
                )
            } else {
                0
            };
            if let Some(t) = &target
                && let Some(distance) = transfer_meeting_distance(w, &v, t)
            {
                work = work.min(distance);
            }
            if let Ok(chase_hour) = u32::try_from(tick) {
                crate::naval_condition::advance_naval_chase_target_for_route(
                    w,
                    host,
                    chase_hour,
                    id,
                    CountryId(v.owner),
                    &v.route,
                    v.leg,
                    v.progress_mm,
                    work,
                );
            }
            let mut moved = false;
            while v.leg as usize + 1 < v.route.len() {
                let Some(a) = v.position() else {
                    break;
                };
                let Some(&b) = v.route.get(v.leg as usize + 1) else {
                    break;
                };
                if !crate::sea_access::sea_edge_allowed(w, host, CountryId(v.owner), a, b, true) {
                    break;
                }
                let Some(length) = transfer_edge_mm(&w.st.map, a, b) else {
                    break;
                };
                let remaining = length.saturating_sub(v.progress_mm);
                let distance = work.min(remaining);
                if distance > 0 {
                    moved = true;
                    crate::naval_mines::record_naval_mine_movement(w, id, CountryId(v.owner), tick, a, b);
                }
                if work < remaining {
                    v.progress_mm += work;
                    break;
                }
                work -= remaining;
                v.progress_mm = 0;
                v.leg += 1;
                if work == 0 {
                    break;
                }
            }
            if v.leg > 0 {
                v.route.drain(..v.leg as usize);
                v.leg = 0;
            }
            v.last_hour = tick;
            w.naval.transfer_voyages.insert(id, v.clone());
            crate::repair_ship_fuel::settle_repair_ship_fuel_hour(w, host, id, tick, moved);
            if let Some(engine) = v.target.filter(|_| target.is_some_and(|t| naval_transfer_positions_equal(w, &v.cursor(), &t)))
                && let Some(&runtime) = w.naval.fleets.get(&engine)
            {
                let _ = w.naval.runtime.apply_transfer(&TransferPlan {
                    owner: v.owner,
                    steps: vec![TransferStep::ToFleet { ship: ShipId(id), fleet: runtime }],
                });
                crate::repair_ship_fuel::join_repair_ship_fuel(w, host, id, Some(engine));
                let port = w.naval.runtime.fleet(runtime).and_then(|f| f.base_prov);
                let _ = w.naval.runtime.set_ship_port(v.owner, ShipId(id), port);
                if let Some(row) = w.naval.navigation_runtime.fleets.iter_mut().find(|r| r.fleet == runtime.0) {
                    row.last_hour = row.last_hour.max(tick);
                }
                w.naval.transfer_voyages.remove(&id);
                break;
            }
            if v.target.is_none() && v.progress_mm == 0 && v.route.len() == 1 && v.destination == v.position() {
                let _ = w.naval.runtime.set_ship_port(v.owner, ShipId(id), v.destination);
                crate::repair_ship_fuel::join_repair_ship_fuel(w, host, id, None);
                w.naval.transfer_voyages.remove(&id);
                break;
            }
        }
    }
    crate::naval_ships::refresh_naval_roster(w, host);
}

fn transfer_voyage_shape(w: &World, v: &NavalTransferVoyage) -> bool {
    (v.owner as usize) < w.st.n_countries
        && v.started_hour <= v.last_hour
        && v.last_hour < (w.day as u64 + 1) * 24
        && crate::naval_repair_return::repair_navigation_valid(w, &v.route, v.leg, v.progress_mm)
        && (v.leg as usize) < v.route.len()
        && (if v.leg as usize + 1 == v.route.len() {
            v.progress_mm == 0
        } else {
            v.route
                .get(v.leg as usize)
                .zip(v.route.get(v.leg as usize + 1))
                .and_then(|(&a, &b)| transfer_edge_mm(&w.st.map, a, b))
                .is_some_and(|length| v.progress_mm < length)
        })
        && v.destination.is_none_or(|p| {
            w.st.map.defs.get(p as usize).is_some_and(|d| d.kind == ProvKind::Land && d.coastal)
                && v.target.is_none()
                && v.route.last() == Some(&p)
        })
}

pub fn validate_naval_transfer_voyages(w: &World) -> bool {
    w.naval.transfer_voyages.iter().all(|(&key, v)| {
        key == v.ship
            && v.ship < w.naval.runtime.next_ship_id()
            && transfer_voyage_shape(w, v)
            && w.alive.get(v.owner as usize) == Some(&true)
            && w.naval.runtime.ship(ShipId(v.ship)).is_some_and(|s| {
                s.owner == v.owner && s.hp > 0.0 && s.status == ShipStatus::Available && s.fleet.is_none() && s.home_port.is_none()
            })
            && !w.naval.repair_returns.contains_key(&v.ship)
            && !w.naval.refit_voyages.contains_key(&v.ship)
            && v.target.is_none_or(|target| {
                w.naval.fleets.contains_key(&target) && w.naval.fleet_registry.fleets.iter().any(|f| f.id == target && f.owner == v.owner)
            })
    })
}

pub fn state_naval_transfer_voyages(w: &mut World, b: &mut Bin) {
    if b.writing() && w.naval.transfer_voyages.iter().any(|(&key, v)| key != v.ship) {
        b.fail("transfer voyage key mismatch");
        return;
    }
    let mut rows: Vec<_> = if b.writing() { w.naval.transfer_voyages.values().cloned().collect() } else { Vec::new() };
    b.vec(&mut rows);
    if b.is_err() {
        return;
    }
    if !rows.windows(2).all(|r| matches!(r, [a, b] if a.ship < b.ship)) || !rows.iter().all(|v| transfer_voyage_shape(w, v)) {
        b.fail("invalid transfer voyage order, clock or physical route");
        return;
    }
    if !b.writing() {
        w.naval.transfer_voyages = rows.into_iter().map(|v| (v.ship, v)).collect();
    }
}
