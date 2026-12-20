//! Saved physical repair voyages, port waiting and return to the original task force.
//! Fleet-zone positions and split rounding remain documented engine conventions;
//! this adapter does not substitute teleportation for elapsed ship navigation.
use crate::NavalAirHost;
use crate::naval_refit_voyages::refit_fleet_locked;
use crate::naval_transfer_voyages::naval_transfer_transit_zone;
use crate::nuclear_strikes::{military_hour, naval_base_level};
use aoww_data::map::{MapData, ProvKind};
use aoww_navy::naval_navigation::FleetNavigation;
use aoww_navy::naval_ship_runtime::{FleetId, ShipId, ShipStatus, TransferPlan, TransferStep};
use aoww_types::CountryId;
use aoww_world::types::{Fleet, NavalMission, VoyagePhase};
use aoww_world::{Bin, World};
use std::collections::BTreeMap;
use std::fmt;

pub use aoww_world::state::naval_repair_return::{FleetRepairPolicy, NavalRepairReturn};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RepairPolicyError {
    Conflict(&'static str),
    Invalid(&'static str),
    Forbidden(&'static str),
}

impl fmt::Display for RepairPolicyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Conflict(m) | Self::Invalid(m) | Self::Forbidden(m) => f.write_str(m),
        }
    }
}

pub fn repair_edge_mm(map: &MapData, from: u32, to: u32) -> Option<u64> {
    let offset = map.neighbors(from as usize).iter().position(|&p| p == to)?;
    let start = map.adj_start.get(from as usize).copied()? as usize;
    let len = map.adj_len_m.get(start + offset).copied()?;
    Some(aoww_types::cast::to_u64(len.max(1)) * 1000)
}

/// Replanning starts beyond an entered edge; its already travelled
/// millimetres remain physical material and may never be rewound.
fn repair_replan_from(r: &NavalRepairReturn) -> u32 {
    if r.progress_mm > 0 { r.route.get(r.leg as usize + 1).copied().unwrap_or(r.position()) } else { r.position() }
}

fn repair_replace_route(r: &mut NavalRepairReturn, route: Vec<u32>) {
    let from = r.position();
    if r.progress_mm > 0 {
        r.route = std::iter::once(from).chain(route).collect();
    } else {
        r.route = route;
        r.progress_mm = 0;
    }
    r.leg = 0;
}

pub fn set_fleet_repair_policy(w: &mut World, owner: CountryId, fleet: u32, priority: u8, split: bool) -> Result<(), RepairPolicyError> {
    if refit_fleet_locked(w, fleet) {
        return Err(RepairPolicyError::Conflict("refit detachment remains reserved until physical return"));
    }
    if priority > 3 {
        return Err(RepairPolicyError::Invalid("fleet repair priority must be never (0), low (1), medium (2), or high (3)"));
    }
    if !w.alive.get(owner.index()).copied().unwrap_or(false)
        || !w.naval.fleets.contains_key(&fleet)
        || !w.naval.fleet_registry.fleets.iter().any(|f| f.id == fleet && f.owner == owner)
    {
        return Err(RepairPolicyError::Forbidden("repair policy requires an owned named task force"));
    }
    w.naval.fleet_repair_policies.insert(fleet, FleetRepairPolicy { fleet, owner: owner.raw(), priority, split });
    Ok(())
}

pub fn naval_support_recovery_refusal(w: &World, host: &dyn NavalAirHost, id: u64) -> Option<&'static str> {
    if crate::naval_support::naval_support_catalog_refusal(w).is_some() {
        return Some("native support effect catalog is incomplete or non-finite");
    }
    if crate::naval_support::naval_ship_support_info(w, host, id).recovery_chance.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return Some("no effective repair-support capacity");
    }
    let Some(ship) = w.naval.runtime.ship(ShipId(id)).filter(|s| s.status == ShipStatus::Available && s.hp > 0.0) else {
        return Some("ship is unavailable");
    };
    if w.naval.repair_returns.contains_key(&id) || w.naval.transfer_voyages.contains_key(&id) || w.naval.refit_voyages.contains_key(&id) {
        return Some("ship already has a reserved physical voyage");
    }
    let Some(runtime) = ship.fleet else {
        return Some("ship has no actual named fleet");
    };
    let now = aoww_types::cast::to_u32(military_hour(w).min(u32::MAX as u64));
    let Some((cursor, _)) = repair_departure_position(w, runtime, now) else {
        return Some("ship has no current physical navigation cursor");
    };
    let Some(&from) = cursor.last() else {
        return Some("ship has no current physical navigation cursor");
    };
    repair_port_route(w, host, CountryId(ship.owner), from, None, true)
        .is_none()
        .then_some("no reachable operational repair port with live dockyard budget")
}

pub fn prune_naval_repair_returns(w: &mut World) {
    w.naval
        .fleet_aggression
        .retain(|id, p| w.naval.fleet_registry.fleets.iter().any(|f| f.id == *id && f.owner == p.owner) && w.naval.fleets.contains_key(id));
    w.naval
        .fleet_repair_policies
        .retain(|id, p| w.naval.fleet_registry.fleets.iter().any(|f| f.id == *id && f.owner == p.owner) && w.naval.fleets.contains_key(id));
    w.naval.repair_returns.retain(|id, r| {
        let Some(s) =
            w.naval.runtime.ship(ShipId(*id)).filter(|s| s.status != ShipStatus::Sunk && w.alive.get(s.owner as usize) == Some(&true))
        else {
            return false;
        };
        if s.fleet.is_some() {
            return false;
        }
        if r.owner != s.owner {
            r.owner = s.owner;
            r.waiting_hours = 0;
            if r.origin.is_none_or(|id| !w.naval.fleet_registry.fleets.iter().any(|f| f.id == id && f.owner == r.owner)) {
                r.origin = None;
                r.group = r.ship;
                r.whole_fleet = false;
            }
        }
        if r.origin.is_some_and(|id| {
            !w.naval.fleet_registry.fleets.iter().any(|f| f.id == id && f.owner == r.owner) || !w.naval.fleets.contains_key(&id)
        }) {
            r.origin = None;
        }
        true
    });
}

pub fn repair_port_open(w: &World, host: &dyn NavalAirHost, owner: CountryId, port: u32) -> bool {
    crate::naval_construction::work_orders::naval_port_capacity(w, host, owner, port) > 0
        && !w
            .naval
            .port_repair_policies
            .get(&port)
            .is_some_and(|p| w.controller.get(port as usize) == Some(&CountryId(p.owner)) && !p.enabled)
}

fn repair_route(w: &World, host: &dyn crate::NavalAirHost, owner: CountryId, from: u32, to: &[u32]) -> Option<Vec<u32>> {
    crate::sea_access::find_sea_navigation(w, host, owner, from, to, true).map(|r| r.0)
}

fn repair_port_route(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    from: u32,
    exclude: Option<u32>,
    require_budget: bool,
) -> Option<Vec<u32>> {
    let yards = crate::naval_construction::work_orders::naval_dockyard_counts(w);
    host.naval_base_provinces(w)
        .into_iter()
        .filter(|&p| Some(p) != exclude && repair_port_open(w, host, owner, p))
        .filter_map(|port| {
            let controller = w.controller.get(port as usize).copied()?;
            let supplier = controller.index();
            let available = yards.get(supplier).copied().unwrap_or(0);
            let repair_limit = w.naval.repair_limits.get(supplier).copied().unwrap_or(0);
            let limit = if repair_limit == u32::MAX {
                aoww_types::cast::f32_to_u32(available as f32 * w.st.defines.naval_repair_ratio)
            } else {
                available.min(repair_limit)
            };
            if require_budget && (!w.alive.get(supplier).copied().unwrap_or(false) || limit == 0) {
                return None;
            }
            let (provinces, distance_m) = crate::sea_access::find_sea_navigation(w, host, owner, from, &[port], true)?;
            let waiting = repair_port_queue(w, port);
            let slots = naval_base_level(w, port) as usize;
            let overflow = waiting.saturating_sub(slots);
            // Prefer an available slot, then nearest physical route. Score units
            // in the original executable are unknown; this tie-break is explicit.
            Some(((waiting >= slots, distance_m, overflow, controller != owner, port), provinces))
        })
        .min_by_key(|(key, _)| *key)
        .map(|(_, route)| route)
}

fn repair_port_queue(w: &World, port: u32) -> usize {
    let waiting = w
        .naval
        .runtime
        .active_ships()
        .filter(|s| {
            s.home_port == Some(port)
                && s.hp < s.hp_max
                && s.fleet.is_none_or(|id| {
                    w.naval.fleet_registry.fleets.iter().any(|f| w.naval.fleets.get(&f.id) == Some(&id) && f.mission == NavalMission::Hold)
                })
        })
        .count();
    waiting + w.naval.repair_returns.values().filter(|r| r.phase == VoyagePhase::Outbound && r.destination() == port).count()
}

fn repair_origin_position(w: &World, owner: CountryId, origin: u32) -> Option<FleetNavigation> {
    let fleet = w.naval.fleet_registry.fleets.iter().find(|f| f.id == origin && f.owner == owner)?;
    let runtime = w.naval.fleets.get(&fleet.id)?;
    w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == runtime.0 && r.owner == owner).cloned()
}

pub fn repair_rendezvous(w: &World, host: &dyn NavalAirHost, owner: CountryId, origin: u32, from: u32) -> Option<Vec<u32>> {
    let target = repair_origin_position(w, owner, origin)?;
    let mut route = repair_route(w, host, owner, from, &[target.province()?])?;
    if target.progress_mm > 0 {
        let next = *target.route.get(target.leg as usize + 1)?;
        // A reverse approach is already on B->A and meets A->B
        // before reaching A. Appending B would create a false new loop.
        if route.iter().rev().nth(1).copied() != Some(next) {
            route.push(next);
        }
    }
    Some(route)
}

/// A shortest replacement route is simple, but completing an already
/// entered edge can lead back through its starting vertex. Only that
/// physical prefix may repeat: the entire replacement suffix stays simple.
pub fn repair_navigation_valid(w: &World, route: &[u32], leg: u32, progress_mm: u64) -> bool {
    aoww_world::sea_paths::valid_navigation(&w.st.map, route)
        || (leg == 0
            && progress_mm > 0
            && route.len() >= 2
            && route.get(..2).is_some_and(|head| aoww_world::sea_paths::valid_navigation(&w.st.map, head))
            && route.get(1..).is_some_and(|tail| aoww_world::sea_paths::valid_navigation(&w.st.map, tail)))
}

fn repair_departure_position(w: &World, runtime: FleetId, hour: u32) -> Option<(Vec<u32>, u64)> {
    let row = w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == runtime.0 && r.last_hour <= hour as u64)?;
    let from = row.province()?;
    Some((if row.progress_mm > 0 { vec![from, *row.route.get(row.leg as usize + 1)?] } else { vec![from] }, row.progress_mm))
}

fn repair_at_rendezvous(w: &World, r: &NavalRepairReturn, target: &FleetNavigation) -> bool {
    if Some(r.position()) == target.province() && r.progress_mm == 0 && target.progress_mm == 0 {
        return true;
    }
    let next = r.route.get(r.leg as usize + 1);
    let target_next = target.route.get(target.leg as usize + 1);
    if Some(r.position()) == target.province() && next == target_next {
        return r.progress_mm == target.progress_mm;
    }
    match (next, target.province(), target_next) {
        (Some(&to), Some(other), Some(&back)) if to == other && back == r.position() => {
            repair_edge_mm(&w.st.map, r.position(), to).is_some_and(|length| r.progress_mm.checked_add(target.progress_mm) == Some(length))
        }
        _ => false,
    }
}

/// Distance along this real planned route to the FIRST exact target point.
/// This also caps the sweep supplied to pursuit, not just the final cursor.
pub fn repair_distance_to_rendezvous(w: &World, r: &NavalRepairReturn, target: &FleetNavigation) -> Option<u64> {
    if repair_at_rendezvous(w, r, target) {
        return Some(0);
    }
    let mut distance = 0u64;
    for (idx, pair) in r.route.get(r.leg as usize..)?.windows(2).enumerate() {
        let [from, to] = *pair else {
            continue;
        };
        let length = repair_edge_mm(&w.st.map, from, to)?;
        let progress = if idx == 0 { r.progress_mm } else { 0 };
        let offset = if target.progress_mm == 0 && target.province() == Some(from) {
            Some(0)
        } else if target.progress_mm == 0 && target.province() == Some(to) {
            Some(length)
        } else if target.province() == Some(from) && target.route.get(target.leg as usize + 1) == Some(&to) {
            Some(target.progress_mm)
        } else if target.province() == Some(to) && target.route.get(target.leg as usize + 1) == Some(&from) {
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

fn repair_ship_speed(w: &World, host: &dyn NavalAirHost, id: u64, province: u32) -> f64 {
    crate::naval_navigation::naval_effective_ship_speed(w, host, id, province)
}

fn repair_detach_base_micro(w: &World, host: &dyn crate::NavalAirLogisticsHost, fleet: &Fleet, runtime: FleetId) -> u64 {
    // Several port-capacity groups can leave sequentially in one tick.
    // Freeze the CURRENT remaining named fleet, not the stale engine clone.
    let mut payer = fleet.clone();
    if let Some(n) = w.naval.runtime.fleet_counts(runtime) {
        payer.capitals = n.capitals;
        payer.screens = n.screens;
        payer.submarines = n.submarines;
    }
    host.fleet_detach_base_micro(w, &payer)
}

pub fn begin_combat_repair_return(w: &mut World, host: &dyn NavalAirHost, id: u64, hour: u32) -> bool {
    begin_combat_repair_return_with_budget(w, host, id, hour, false)
}

pub fn begin_supported_repair_return(w: &mut World, host: &dyn NavalAirHost, id: u64, hour: u32) -> bool {
    begin_combat_repair_return_with_budget(w, host, id, hour, true)
}

fn begin_combat_repair_return_with_budget(w: &mut World, host: &dyn NavalAirHost, id: u64, hour: u32, require_budget: bool) -> bool {
    if w.naval.refit_voyages.contains_key(&id) {
        return false;
    }
    // An already independent ordinary voyage keeps its real escape cursor;
    // do not require membership in a fleet merely to leave combat.
    if w.naval.transfer_voyages.contains_key(&id) {
        return true;
    }
    if w.naval.repair_returns.contains_key(&id) {
        return true;
    }
    if w.naval.repair_return_last_hour.is_some_and(|last| last > hour) {
        return false;
    }
    let Some(ship) = w.naval.runtime.ship(ShipId(id)).filter(|s| s.status == ShipStatus::Available && s.hp > 0.0).cloned() else {
        return false;
    };
    let Some(runtime) = ship.fleet else {
        return false;
    };
    let Some(fleet) =
        w.naval.fleet_registry.fleets.iter().find(|f| w.naval.fleets.get(&f.id) == Some(&runtime) && f.owner == ship.owner).cloned()
    else {
        return false;
    };
    let Some((cursor, progress)) = repair_departure_position(w, runtime, hour) else {
        return false;
    };
    let Some(&from) = cursor.last() else {
        return false;
    };
    let Some(route) = repair_port_route(w, host, CountryId(ship.owner), from, None, require_budget) else {
        return false;
    };
    let before_base = repair_detach_base_micro(w, host, &fleet, runtime);
    if w.naval.runtime.apply_transfer(&TransferPlan { owner: ship.owner, steps: vec![TransferStep::ToReserve { ship: ship.id }] }).is_err()
    {
        return false;
    }
    crate::repair_ship_fuel::detach_repair_ship_fuel(w, host, CountryId(ship.owner), fleet.id, &[id], before_base);
    let _ = w.naval.runtime.set_ship_port(ship.owner, ship.id, None);
    let mut voyage = NavalRepairReturn {
        ship: id,
        owner: ship.owner,
        origin: Some(fleet.id),
        group: id,
        started_hour: hour,
        route: cursor,
        progress_mm: progress,
        observed_hp: ship.hp,
        ..Default::default()
    };
    repair_replace_route(&mut voyage, route);
    if w.naval.repair_returns.is_empty() {
        w.naval.repair_return_last_hour = Some(hour);
    }
    w.naval.repair_returns.insert(id, voyage);
    w.naval.search_runtime.invalidate_fleet(fleet.id);
    crate::naval_ships::refresh_naval_roster(w, host);
    true
}

fn begin_repair_returns(w: &mut World, host: &dyn NavalAirHost, hour: u32) {
    let policies: Vec<_> = w.naval.fleet_repair_policies.values().filter(|p| p.priority > 0).cloned().collect();
    for policy in policies {
        let Some(fleet) = w
            .naval
            .fleet_registry
            .fleets
            .iter()
            .find(|f| f.id == policy.fleet && f.owner == policy.owner && f.mission != NavalMission::Hold)
            .cloned()
        else {
            continue;
        };
        let Some(&runtime) = w.naval.fleets.get(&fleet.id) else {
            continue;
        };
        let ships: Vec<_> = w.naval.runtime.fleet_active_ships(runtime).filter(|s| s.status == ShipStatus::Available).cloned().collect();
        if ships.is_empty()
            || w.naval.engagements.values().any(|e| {
                e.last_hour.is_some_and(|last| last.saturating_add(1) >= hour)
                    && e.participants.iter().flatten().any(|id| ships.iter().any(|s| s.id.0 == *id))
            })
        {
            continue;
        }
        let priority_idx = usize::from(policy.priority.saturating_sub(1));
        let Some(&threshold) = w.st.defines.naval_repair_return_strength.get(priority_idx) else {
            continue;
        };
        let mut selected: Vec<_> = ships
            .iter()
            .filter(|s| s.hp / s.hp_max < threshold || s.hp / s.hp_max <= w.st.defines.naval_repair_dying_strength)
            .cloned()
            .collect();
        if policy.split {
            selected.sort_by(|a, b| (a.hp / a.hp_max).total_cmp(&(b.hp / b.hp_max)).then(a.id.cmp(&b.id)));
            let fraction = w.st.defines.naval_repair_return_fraction.get(priority_idx).copied().unwrap_or(0.0);
            let limit = aoww_types::cast::f32_to_usize((selected.len() as f32 * fraction).ceil());
            selected.truncate(limit);
        } else {
            let strength = ships.iter().map(|s| s.hp as f64).sum::<f64>() / ships.iter().map(|s| s.hp_max as f64).sum::<f64>();
            if strength >= threshold as f64 && !ships.iter().any(|s| s.hp / s.hp_max <= w.st.defines.naval_repair_dying_strength) {
                continue;
            }
            selected = ships;
        }
        if selected.is_empty() {
            continue;
        }
        let Some((cursor, progress)) = repair_departure_position(w, runtime, hour) else {
            continue;
        };
        let Some(&initial) = cursor.last() else {
            continue;
        };
        while !selected.is_empty() {
            let Some(route) = repair_port_route(w, host, CountryId(policy.owner), initial, None, false) else {
                break;
            };
            let Some(&port) = route.last() else {
                break;
            };
            let free = (naval_base_level(w, port) as usize).saturating_sub(repair_port_queue(w, port));
            let size = if !policy.split {
                selected.len()
            } else if free > 0 {
                free.min(selected.len())
            } else {
                aoww_types::cast::to_usize(w.st.defines.naval_repair_split_size.max(1)).min(selected.len())
            };
            let departing: Vec<_> = selected.drain(..size).collect();
            let Some(group) = departing.iter().map(|s| s.id.0).min() else {
                break;
            };
            let steps = departing.iter().map(|s| TransferStep::ToReserve { ship: s.id }).collect();
            let departed: Vec<_> = departing.iter().map(|s| s.id.0).collect();
            let before_base = repair_detach_base_micro(w, host, &fleet, runtime);
            if w.naval.runtime.apply_transfer(&TransferPlan { owner: policy.owner, steps }).is_err() {
                break;
            }
            crate::repair_ship_fuel::detach_repair_ship_fuel(w, host, CountryId(policy.owner), fleet.id, &departed, before_base);
            for ship in departing {
                let _ = w.naval.runtime.set_ship_port(policy.owner, ship.id, None);
                let mut voyage = NavalRepairReturn {
                    ship: ship.id.0,
                    owner: policy.owner,
                    origin: Some(fleet.id),
                    group,
                    started_hour: hour,
                    whole_fleet: !policy.split,
                    route: cursor.clone(),
                    progress_mm: progress,
                    observed_hp: ship.hp,
                    ..Default::default()
                };
                repair_replace_route(&mut voyage, route.clone());
                w.naval.repair_returns.insert(ship.id.0, voyage);
            }
        }
    }
    crate::naval_ships::refresh_naval_roster(w, host);
}

pub fn advance_naval_repair_returns(w: &mut World, host: &dyn NavalAirHost, hour: u32) {
    prune_naval_repair_returns(w);
    if w.naval.fleet_repair_policies.is_empty() && w.naval.repair_returns.is_empty() {
        return;
    }
    if w.naval.repair_return_last_hour.is_some_and(|last| last >= hour) {
        return;
    }
    let first = w.naval.repair_return_last_hour.map_or(hour, |last| last.saturating_add(1));
    for tick in first..=hour {
        begin_repair_returns(w, host, tick);
        let ids: Vec<_> = w.naval.repair_returns.keys().copied().collect();
        // Common group speed is frozen for this hour before any ship arrives.
        let mut speeds = BTreeMap::<(u16, u64, u32, VoyagePhase), f64>::new();
        let mut group_routes = BTreeMap::<(u16, u64, u32, u8), Vec<u32>>::new();
        {
            let mut inputs = crate::naval_navigation::SpeedInputs::new(host);
            let mut designs = crate::naval_construction::designs::ServiceDesignCache::default();
            for r in w.naval.repair_returns.values().filter(|r| r.phase != VoyagePhase::Docked) {
                let speed = inputs.read(w, host, r.ship, r.position(), &mut designs);
                let entry = speeds.entry((r.owner, r.group, r.started_hour, r.phase)).or_insert(speed);
                *entry = entry.min(speed);
            }
        }
        for id in ids {
            let Some(mut r) = w.naval.repair_returns.get(&id).cloned() else {
                continue;
            };
            let Some((ship_id, hp, hp_max)) = w.naval.runtime.ship(ShipId(id)).map(|s| (s.id, s.hp, s.hp_max)) else {
                continue;
            };
            let position = r.position();
            let previous_phase = r.phase;
            let group_key = (r.owner, r.group, r.started_hour, 0);
            if r.phase == VoyagePhase::Docked {
                if !repair_port_open(w, host, CountryId(r.owner), position) {
                    let shared = if r.whole_fleet {
                        group_routes.get(&group_key).filter(|route| route.first() == Some(&position)).cloned()
                    } else {
                        None
                    };
                    if let Some(route) = shared.or_else(|| repair_port_route(w, host, CountryId(r.owner), position, Some(position), false))
                    {
                        if r.whole_fleet {
                            group_routes.insert(group_key, route.clone());
                        }
                        let _ = w.naval.runtime.set_dockyard_unavailable(r.owner, ship_id, false);
                        let _ = w.naval.runtime.set_ship_port(r.owner, ship_id, None);
                        r.phase = VoyagePhase::Outbound;
                        r.route = route;
                        r.leg = 0;
                        r.progress_mm = 0;
                        r.waiting_hours = 0;
                    }
                } else if hp >= hp_max
                    && (!r.whole_fleet
                        || w.naval
                            .repair_returns
                            .values()
                            .filter(|other| other.owner == r.owner && other.group == r.group && other.started_hour == r.started_hour)
                            .all(|other| w.naval.runtime.ship(ShipId(other.ship)).is_some_and(|s| s.hp >= s.hp_max)))
                {
                    if let Some(origin) = r.origin {
                        if let Some(route) = repair_rendezvous(w, host, CountryId(r.owner), origin, position) {
                            let _ = w.naval.runtime.set_dockyard_unavailable(r.owner, ship_id, false);
                            let _ = w.naval.runtime.set_ship_port(r.owner, ship_id, None);
                            r.phase = VoyagePhase::Returning;
                            r.route = route;
                            r.leg = 0;
                            r.progress_mm = 0;
                            r.waiting_hours = 0;
                        }
                    } else {
                        let _ = w.naval.runtime.set_dockyard_unavailable(r.owner, ship_id, false);
                        crate::repair_ship_fuel::settle_repair_ship_fuel_hour(w, host, id, tick as u64, false);
                        crate::repair_ship_fuel::join_repair_ship_fuel(w, host, id, None);
                        w.naval.repair_returns.remove(&id);
                        continue;
                    }
                } else if hp >= hp_max {
                    // A whole-force member awaiting its damaged siblings is
                    // ready, not starved of allied repair work.
                    r.waiting_hours = 0;
                    r.observed_hp = hp;
                } else {
                    r.waiting_hours = if hp > r.observed_hp { 0 } else { r.waiting_hours.saturating_add(1) };
                    r.observed_hp = hp;
                    if w.controller.get(position as usize).copied() != Some(CountryId(r.owner))
                        && r.waiting_hours >= w.st.defines.naval_ally_repair_wait_hours
                    {
                        let shared = if r.whole_fleet {
                            group_routes.get(&group_key).filter(|route| route.first() == Some(&position)).cloned()
                        } else {
                            None
                        };
                        if let Some(route) =
                            shared.or_else(|| repair_port_route(w, host, CountryId(r.owner), position, Some(position), true))
                        {
                            if r.whole_fleet {
                                group_routes.insert(group_key, route.clone());
                            }
                            let _ = w.naval.runtime.set_dockyard_unavailable(r.owner, ship_id, false);
                            let _ = w.naval.runtime.set_ship_port(r.owner, ship_id, None);
                            r.phase = VoyagePhase::Outbound;
                            r.route = route;
                            r.leg = 0;
                            r.progress_mm = 0;
                            r.waiting_hours = 0;
                        }
                    }
                }
                w.naval.repair_returns.insert(id, r);
                crate::repair_ship_fuel::settle_repair_ship_fuel_hour(w, host, id, tick as u64, false);
                continue;
            }
            // A new detachment starts at the post-navigation position. It
            // cannot earn another hour of travel in its birth tick.
            if r.started_hour >= tick {
                crate::repair_ship_fuel::settle_repair_ship_fuel_hour(w, host, id, tick as u64, false);
                if r.phase == VoyagePhase::Outbound
                    && r.progress_mm == 0
                    && r.leg as usize + 1 == r.route.len()
                    && repair_port_open(w, host, CountryId(r.owner), r.destination())
                {
                    let _ = w.naval.runtime.set_ship_port(r.owner, ship_id, Some(r.destination()));
                    r.phase = VoyagePhase::Docked;
                    r.route = vec![r.destination()];
                    r.leg = 0;
                    r.waiting_hours = 0;
                    r.observed_hp = hp;
                    w.naval.repair_returns.insert(id, r);
                }
                continue;
            }
            let target = if r.phase == VoyagePhase::Returning {
                r.origin.and_then(|origin| repair_origin_position(w, CountryId(r.owner), origin))
            } else {
                None
            };
            let endpoint = repair_replan_from(&r);
            let passage_open = r.route.get(r.leg as usize..).is_some_and(|rest| {
                rest.windows(2).all(
                    |edge| matches!(edge, [from, to] if crate::sea_access::sea_edge_allowed(w, host, CountryId(r.owner), *from, *to, true)),
                )
            });
            if r.phase == VoyagePhase::Returning {
                let route = r.origin.and_then(|origin| repair_rendezvous(w, host, CountryId(r.owner), origin, endpoint));
                if let Some(route) = route {
                    repair_replace_route(&mut r, route);
                } else if let Some(route) = repair_port_route(w, host, CountryId(r.owner), endpoint, None, false) {
                    r.phase = VoyagePhase::Outbound;
                    repair_replace_route(&mut r, route);
                }
            } else if (!repair_port_open(w, host, CountryId(r.owner), r.destination()) || !passage_open)
                && let Some(route) = repair_port_route(w, host, CountryId(r.owner), endpoint, None, false)
            {
                repair_replace_route(&mut r, route);
            }
            let target = if r.phase == VoyagePhase::Returning { target } else { None };
            let speed = speeds
                .get(&(r.owner, r.group, r.started_hour, r.phase))
                .or_else(|| speeds.get(&(r.owner, r.group, r.started_hour, previous_phase)))
                .copied()
                .unwrap_or_else(|| repair_ship_speed(w, host, id, r.position()));
            let mut work = aoww_types::cast::f64_to_u64((speed * 1_852_000.0).round());
            if let Some(target) = &target
                && let Some(distance) = repair_distance_to_rendezvous(w, &r, target)
            {
                work = work.min(distance);
            }
            // Pursuit sees exactly the same capped physical sweep as the
            // returning vessel, including a fractional rendezvous endpoint.
            crate::naval_condition::advance_naval_chase_target(w, host, tick, &r, work);
            let mut moved = false;
            while (r.leg as usize) + 1 < r.route.len() {
                let from = r.position();
                let Some(&to) = r.route.get(r.leg as usize + 1) else {
                    break;
                };
                if !crate::sea_access::sea_edge_allowed(w, host, CountryId(r.owner), from, to, true) {
                    break;
                }
                let Some(edge) = repair_edge_mm(&w.st.map, from, to) else {
                    break;
                };
                let remaining = edge.saturating_sub(r.progress_mm);
                let distance = work.min(remaining);
                if distance > 0 {
                    moved = true;
                    crate::naval_mines::record_naval_mine_movement(w, id, CountryId(r.owner), tick as u64, from, to);
                }
                if work < remaining {
                    r.progress_mm += work;
                    break;
                }
                work -= remaining;
                r.progress_mm = 0;
                r.leg += 1;
                if work == 0 {
                    break;
                }
            }
            // Discard only completed edges. After leaving the preserved
            // prefix, a folded-back route is again an ordinary simple path.
            if r.leg > 0 {
                r.route.drain(..r.leg as usize);
                r.leg = 0;
            }
            w.naval.repair_returns.insert(id, r.clone());
            crate::repair_ship_fuel::settle_repair_ship_fuel_hour(w, host, id, tick as u64, moved);
            let joined = target.as_ref().is_some_and(|target| repair_at_rendezvous(w, &r, target));
            if r.phase == VoyagePhase::Returning
                && joined
                && let Some((origin, engine)) = r.origin.and_then(|engine| w.naval.fleets.get(&engine).copied().map(|id| (id, engine)))
            {
                let _ = w
                    .naval
                    .runtime
                    .apply_transfer(&TransferPlan { owner: r.owner, steps: vec![TransferStep::ToFleet { ship: ship_id, fleet: origin }] });
                crate::repair_ship_fuel::join_repair_ship_fuel(w, host, id, Some(engine));
                let port = w.naval.runtime.fleet(origin).and_then(|f| f.base_prov);
                let _ = w.naval.runtime.set_ship_port(r.owner, ship_id, port);
                if let Some(row) = w.naval.navigation_runtime.fleets.iter_mut().find(|row| row.fleet == origin.0) {
                    row.last_hour = row.last_hour.max(tick as u64);
                }
                w.naval.repair_returns.remove(&id);
                continue;
            }
            if r.phase == VoyagePhase::Outbound
                && r.leg as usize + 1 == r.route.len()
                && repair_port_open(w, host, CountryId(r.owner), r.destination())
            {
                let _ = w.naval.runtime.set_ship_port(r.owner, ship_id, Some(r.destination()));
                r.phase = VoyagePhase::Docked;
                r.route = vec![r.destination()];
                r.leg = 0;
                r.progress_mm = 0;
                r.waiting_hours = 0;
                r.observed_hp = hp;
            }
            w.naval.repair_returns.insert(id, r);
        }
        w.naval.repair_return_last_hour = Some(tick);
        crate::naval_ships::refresh_naval_roster(w, host);
    }
}

pub fn naval_repair_transit_zone(w: &World, ship: u64) -> Option<u16> {
    if let Some(zone) = naval_transfer_transit_zone(w, ship) {
        return u16::try_from(zone).ok();
    }
    let r = w.naval.repair_returns.get(&ship).filter(|r| r.phase != VoyagePhase::Docked)?;
    let p = if w.st.map.defs.get(r.position() as usize).is_some_and(|d| d.kind == ProvKind::Sea) {
        r.position()
    } else {
        *r.route.get(r.leg as usize + 1)?
    };
    w.st.prov_sea_zone.get(p as usize).copied().filter(|&z| z != u16::MAX)
}

pub fn state_naval_repair_returns(w: &mut World, b: &mut Bin) {
    if b.writing()
        && (w.naval.fleet_repair_policies.iter().any(|(id, p)| *id != p.fleet)
            || w.naval.repair_returns.iter().any(|(id, r)| *id != r.ship))
    {
        b.fail("repair voyage map key mismatch");
        return;
    }
    let mut policies: Vec<_> = if b.writing() { w.naval.fleet_repair_policies.values().cloned().collect() } else { Vec::new() };
    let mut returns: Vec<_> = if b.writing() { w.naval.repair_returns.values().cloned().collect() } else { Vec::new() };
    b.vec(&mut policies);
    b.vec(&mut returns);
    b.item(&mut w.naval.repair_return_last_hour);
    if b.is_err() {
        return;
    }
    if w.naval.repair_return_last_hour.is_some_and(|hour| hour >= w.day.saturating_add(1).saturating_mul(24))
        || (!returns.is_empty() && w.naval.repair_return_last_hour.is_none())
        || !policies.windows(2).all(|p| matches!(p, [a, b] if a.fleet < b.fleet))
        || !returns.windows(2).all(|r| matches!(r, [a, b] if a.ship < b.ship))
    {
        b.fail("invalid repair voyage clock or order");
        return;
    }
    for p in &policies {
        if p.priority > 3
            || !w.naval.fleets.contains_key(&p.fleet)
            || !w.naval.fleet_registry.fleets.iter().any(|f| f.id == p.fleet && f.owner == p.owner)
            || !w.alive.get(p.owner as usize).copied().unwrap_or(false)
        {
            b.fail("invalid fleet repair policy");
            return;
        }
    }
    for r in &returns {
        let Some(ship) = w.naval.runtime.ship(ShipId(r.ship)) else {
            b.fail("missing repair voyage ship");
            return;
        };
        let valid = ship.owner == r.owner
            && ship.status != ShipStatus::Sunk
            && ship.fleet.is_none()
            && r.group <= r.ship
            && r.group < w.naval.runtime.next_ship_id()
            && w.alive.get(r.owner as usize) == Some(&true)
            && w.naval.repair_return_last_hour.is_some_and(|last| r.started_hour <= last && r.waiting_hours <= last - r.started_hour)
            && repair_navigation_valid(w, &r.route, r.leg, r.progress_mm)
            && (r.leg as usize) < r.route.len()
            && (r.phase != VoyagePhase::Outbound || w.st.map.defs.get(r.destination() as usize).is_some_and(|d| d.kind == ProvKind::Land))
            && r.origin.is_none_or(|origin| {
                w.naval.fleets.contains_key(&origin) && w.naval.fleet_registry.fleets.iter().any(|f| f.id == origin && f.owner == r.owner)
            })
            && r.observed_hp.is_finite()
            && r.observed_hp >= 0.0
            && r.observed_hp <= ship.hp_max
            && (if r.phase == VoyagePhase::Docked {
                r.route.len() == 1
                    && r.leg == 0
                    && r.progress_mm == 0
                    && r.route.first().is_some_and(|&p| {
                        ship.home_port == Some(p) && w.st.map.defs.get(p as usize).is_some_and(|d| d.kind == ProvKind::Land)
                    })
            } else {
                ship.home_port.is_none()
                    && ship.status == ShipStatus::Available
                    && (if r.leg as usize + 1 == r.route.len() {
                        r.progress_mm == 0
                    } else {
                        r.route
                            .get(r.leg as usize)
                            .zip(r.route.get(r.leg as usize + 1))
                            .and_then(|(&from, &to)| repair_edge_mm(&w.st.map, from, to))
                            .is_some_and(|length| r.progress_mm < length)
                    })
            });
        if !valid {
            b.fail("invalid repair voyage state or reference");
            return;
        }
    }
    if !b.writing() {
        w.naval.fleet_repair_policies = policies.into_iter().map(|p| (p.fleet, p)).collect();
        w.naval.repair_returns = returns.into_iter().map(|r| (r.ship, r)).collect();
    }
}
