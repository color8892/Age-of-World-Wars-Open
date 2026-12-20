//! Physical refit detachments. Route choice on loss of the selected port is an
//! explicit engine policy (reachable own port, distance then province ID).
use crate::NavalAirHost;
use crate::naval_organization::reconcile_naval_organization;
use crate::naval_physical_ports::named_ship_physical_port;
use crate::nuclear_strikes::military_hour;
use aoww_data::map::{MapData, ProvKind};
use aoww_navy::naval_navigation::FleetNavigation;
use aoww_navy::naval_ship_runtime::{FleetId, ShipId, ShipStatus, TransferPlan, TransferStep};
use aoww_types::CountryId;
use aoww_world::Bin;
use aoww_world::World;
use aoww_world::types::{Fleet, NavalMission, VoyagePhase};
use std::collections::BTreeSet;

pub use aoww_world::state::naval_refit_voyages::NavalRefitVoyage;

fn refit_edge_mm(map: &MapData, from: u32, to: u32) -> Option<u64> {
    let offset = map.neighbors(from as usize).iter().position(|&p| p == to)?;
    map.adj_start.get(from as usize).and_then(|&start| map.adj_len_m.get(start as usize + offset)).map(|&len| len.max(1) as u64 * 1000)
}

pub fn refit_fleet_locked(w: &World, engine: u32) -> bool {
    w.naval.refit_voyages.values().any(|v| v.fleet == engine)
}

/// Passive sea exposure, not a mission, search source or supremacy grant.
pub fn naval_refit_transit_fleet(w: &World, engine: u32) -> bool {
    w.naval.refit_voyages.values().any(|v| v.fleet == engine && v.phase != VoyagePhase::Docked)
}

fn refit_ship_in_battle(w: &World, ship: u64, hour: u64) -> bool {
    w.naval.engagements.values().any(|e| {
        e.started_hour as u64 <= hour
            && e.last_hour.is_some_and(|last| (last as u64).saturating_add(1) >= hour)
            && e.participants.iter().flatten().any(|&id| id == ship)
    })
}

/// Fuel observes intended physical departure before navigation builds its
/// next route. This does not spend time or move either rendezvous partner.
pub fn naval_refit_movement_intent(w: &World, host: &dyn NavalAirHost, engine: u32) -> bool {
    let Some(v) = w.naval.refit_voyages.values().find(|v| v.fleet == engine && v.phase != VoyagePhase::Docked) else {
        return false;
    };
    if crate::naval_condition::naval_ship_in_chase(w, v.ship) || refit_ship_in_battle(w, v.ship, military_hour(w)) {
        return false;
    }
    let Some(id) = w.naval.fleets.get(&engine) else {
        return false;
    };
    let Some(row) = w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == id.0) else {
        return false;
    };
    let Some(from) = row.province() else {
        return false;
    };
    let target = if v.phase == VoyagePhase::Returning && refit_origin_valid(w, v) {
        v.origin_runtime.and_then(|id| w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == id))
    } else {
        None
    };
    if target.is_some_and(|t| refit_same_position(w, row, t)) {
        return false;
    }
    if row.progress_mm > 0 {
        return row
            .route
            .get(row.leg as usize + 1)
            .is_some_and(|&to| crate::sea_access::sea_edge_allowed(w, host, CountryId(v.owner), from, to, true));
    }
    if let Some(t) = target {
        let Some(to) = t.province() else {
            return false;
        };
        return if from == to {
            t.progress_mm > 0
                && t.route
                    .get(t.leg as usize + 1)
                    .is_some_and(|&next| crate::sea_access::sea_edge_allowed(w, host, CountryId(v.owner), from, next, true))
        } else {
            refit_route(w, host, CountryId(v.owner), from, to).is_some()
        };
    }
    if refit_port_open(w, host, CountryId(v.owner), v.port) {
        return from != v.port && refit_route(w, host, CountryId(v.owner), from, v.port).is_some();
    }
    host.naval_base_provinces(w).into_iter().any(|p| {
        p != from
            && w.controller.get(p as usize) == Some(&CountryId(v.owner))
            && refit_port_open(w, host, CountryId(v.owner), p)
            && refit_route(w, host, CountryId(v.owner), from, p).is_some()
    })
}

fn refit_port_open(w: &World, host: &dyn NavalAirHost, owner: CountryId, port: u32) -> bool {
    crate::naval_construction::work_orders::naval_port_capacity(w, host, owner, port) > 0
}

fn refit_route(w: &World, host: &dyn crate::NavalAirHost, owner: CountryId, from: u32, to: u32) -> Option<(Vec<u32>, u64)> {
    crate::sea_access::find_sea_navigation(w, host, owner, from, &[to], true)
}

pub fn begin_naval_refit_voyage(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    ship: u64,
    work: u64,
    port: u32,
) -> Result<(), String> {
    if w.naval.refit_voyages.contains_key(&ship) {
        return Err("ship already has a refit voyage".into());
    }
    if w.alive.get(owner.index()) != Some(&true) || !refit_port_open(w, host, owner, port) {
        return Err("refit needs a usable naval port".into());
    }
    let s = w
        .naval
        .runtime
        .ship(ShipId(ship))
        .filter(|s| s.owner == owner && s.status != ShipStatus::Sunk && s.hp > 0.0)
        .cloned()
        .ok_or("refit ship unavailable")?;
    if s.fleet.is_none() && named_ship_physical_port(w, ship) == Some(port) {
        return Ok(());
    }
    let runtime = s.fleet.ok_or("reserve refit ship is not physically at the selected port")?;
    let origin = w
        .naval
        .fleet_registry
        .fleets
        .iter()
        .find(|f| f.owner == owner && w.naval.fleets.get(&f.id) == Some(&runtime))
        .map(|f| f.id)
        .ok_or("refit ship has no named origin")?;
    let observed_initial = !w.naval.navigation_runtime.fleets.iter().any(|r| r.fleet == runtime.0);
    let mut row = w
        .naval
        .navigation_runtime
        .fleets
        .iter()
        .find(|r| r.fleet == runtime.0)
        .cloned()
        .or_else(|| {
            named_ship_physical_port(w, ship).map(|actual| FleetNavigation {
                fleet: runtime.0,
                owner: owner.raw(),
                last_hour: military_hour(w),
                route: vec![actual],
                ..Default::default()
            })
        })
        .ok_or("refit ship physical location unavailable")?;
    let initial_row = row.clone();
    // Keep an edge already entered. At zero progress the physical point
    // is still the vertex; an unstarted mission leg is only a future order.
    row.route.truncate((row.leg as usize + if row.progress_mm > 0 { 2 } else { 1 }).min(row.route.len()));
    let endpoint = *row.route.last().ok_or("refit route is empty")?;
    if refit_route(w, host, owner, endpoint, port).is_none() {
        return Err("refit port is unreachable".into());
    }
    let next = w.naval.fleet_registry.next_fleet_id.checked_add(1).ok_or("fleet id overflow")?;
    let engine = w.naval.fleet_registry.next_fleet_id;
    let temp = w.naval.runtime.peek_next_fleet_id();
    if temp.0 == u64::MAX {
        return Err("runtime fleet id overflow".into());
    }
    let plan = TransferPlan {
        owner: owner.raw(),
        steps: vec![
            TransferStep::CreateFleet { fleet: temp, name: format!("Refit {ship}"), base: Some(port) },
            TransferStep::ToFleet { ship: ShipId(ship), fleet: temp },
        ],
    };
    let fuel = host.fleet_fuel_distribution_snapshot(w, owner);
    w.naval.runtime.apply_transfer(&plan).map_err(|e| format!("{e:?}"))?;
    w.naval.runtime.rebase_fleet(temp, port)?;
    w.naval.runtime.set_dockyard_unavailable(owner.raw(), ShipId(ship), false)?;
    w.naval.fleet_registry.next_fleet_id = next;
    w.naval.fleets.insert(engine, temp);
    let n = w.naval.runtime.fleet_counts(temp).unwrap_or_default();
    w.naval.fleet_registry.fleets.push(Fleet {
        id: engine,
        owner: owner.raw(),
        base_prov: port,
        target_zone: None,
        mission: NavalMission::Hold,
        capitals: n.capitals,
        screens: n.screens,
        submarines: n.submarines,
        mission_efficiency: 100,
    });
    if observed_initial {
        w.naval.navigation_runtime.fleets.push(initial_row);
    }
    row.fleet = temp.0;
    row.destination_zone = None;
    // Never grant movement for time before the ship was detached.
    row.last_hour = row.last_hour.max(military_hour(w));
    w.naval.navigation_runtime.fleets.push(row);
    w.naval.navigation_runtime.fleets.sort_by_key(|r| r.fleet);
    w.naval.refit_voyages.insert(
        ship,
        NavalRefitVoyage {
            ship,
            work,
            owner: owner.raw(),
            origin: Some(origin),
            origin_runtime: Some(runtime.0),
            fleet: engine,
            port,
            phase: VoyagePhase::Outbound,
            cancelled: false,
        },
    );
    w.naval.search_runtime.invalidate_fleet(origin);
    crate::naval_ships::refresh_naval_roster(w, host);
    host.redistribute_fleet_fuel(w, owner, &fuel, Some(engine));
    // A detachment already at the chosen port may start work immediately.
    if refit_row_docked(w, engine, port) {
        if let Some(voyage) = w.naval.refit_voyages.get_mut(&ship) {
            voyage.phase = VoyagePhase::Docked;
        }
        w.naval.runtime.set_dockyard_unavailable(owner.raw(), ShipId(ship), true)?;
    }
    Ok(())
}

fn refit_row_docked(w: &World, engine: u32, port: u32) -> bool {
    w.naval
        .fleets
        .get(&engine)
        .and_then(|id| w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == id.0))
        .is_some_and(|r| r.province() == Some(port) && r.progress_mm == 0 && r.route.get(r.leg as usize + 1).is_none())
}

pub fn naval_refit_docked(w: &World, ship: u64, port: u32) -> bool {
    match w.naval.refit_voyages.get(&ship) {
        Some(v) => v.phase == VoyagePhase::Docked && v.port == port && refit_row_docked(w, v.fleet, port),
        None => named_ship_physical_port(w, ship) == Some(port),
    }
}

pub fn finish_naval_refit_voyage(w: &mut World, ship: u64, cancelled: bool) {
    let now = military_hour(w);
    let Some(v) = w.naval.refit_voyages.get_mut(&ship) else {
        return;
    };
    // Cancellation at sea reverses orders only after completing its edge.
    v.phase = VoyagePhase::Returning;
    v.cancelled |= cancelled;
    let owner = v.owner;
    let fleet = v.fleet;
    if let Some(id) = w.naval.fleets.get(&fleet)
        && let Some(row) = w.naval.navigation_runtime.fleets.iter_mut().find(|r| r.fleet == id.0)
    {
        row.route.truncate((row.leg as usize + 2).min(row.route.len()));
        row.last_hour = row.last_hour.max(now);
    }
    let _ = w.naval.runtime.set_dockyard_unavailable(owner, ShipId(ship), false);
}

fn remove_empty_refit_fleet(w: &mut World, fleet: u32) {
    let Some(id) = w.naval.fleets.get(&fleet).copied() else {
        return;
    };
    if w.naval.runtime.active_ships().any(|s| s.fleet == Some(id)) {
        return;
    }
    w.naval.fleets.remove(&fleet);
    w.naval.fleet_repair_policies.remove(&fleet);
    w.naval.fleet_registry.fleets.retain(|f| f.id != fleet);
    w.naval.navigation_runtime.fleets.retain(|r| r.fleet != id.0);
    w.naval.search_runtime.invalidate_fleet(fleet);
    reconcile_naval_organization(w);
}

pub fn prune_naval_refit_voyages(world: &mut World) {
    let keys: Vec<_> = world.naval.refit_voyages.keys().copied().collect();
    for key in keys {
        let Some(v) = world.naval.refit_voyages.get(&key).cloned() else {
            continue;
        };
        let valid = world.naval.runtime.ship(ShipId(key)).is_some_and(|s| {
            s.owner == v.owner && s.status != ShipStatus::Sunk && s.hp > 0.0 && world.naval.fleets.get(&v.fleet) == s.fleet.as_ref()
        }) && world.alive.get(v.owner as usize) == Some(&true);
        if !valid {
            world.naval.refit_voyages.remove(&key);
            remove_empty_refit_fleet(world, v.fleet);
            continue;
        }
        if !refit_origin_valid(world, &v)
            && let Some(r) = world.naval.refit_voyages.get_mut(&key)
        {
            r.origin = None;
            r.origin_runtime = None;
        }
        // Runtime recovery for an order removed by another lifecycle:
        // return the physical ship without granting work, rewards or refunds.
        let work = world.naval.work.iter().find(|w| w.id == v.work && w.owner == v.owner && w.ship == Some(key));
        if v.phase != VoyagePhase::Returning && work.is_none_or(|w| w.status == "completed") {
            finish_naval_refit_voyage(world, key, work.is_none());
        } else if v.phase == VoyagePhase::Returning
            && !v.cancelled
            && work.is_none()
            && let Some(r) = world.naval.refit_voyages.get_mut(&key)
        {
            r.cancelled = true;
        }
    }
}

fn refit_origin_valid(w: &World, v: &NavalRefitVoyage) -> bool {
    match (v.origin, v.origin_runtime) {
        (Some(engine), Some(runtime)) => {
            w.naval.fleets.get(&engine) == Some(&FleetId(runtime))
                && w.naval.fleet_registry.fleets.iter().any(|f| f.id == engine && f.owner == v.owner)
                && w.naval.navigation_runtime.fleets.iter().any(|r| r.fleet == runtime && r.owner == v.owner)
        }
        _ => false,
    }
}

/// Called after ordinary navigation: the rendezvous target is its actual
/// post-movement position, never a mission zone or a historical base.
pub fn advance_naval_refit_voyages(world: &mut World, host: &dyn NavalAirHost, hour: u64) {
    crate::naval_construction::settle_naval_refit_port_captures(world, host);
    prune_naval_refit_voyages(world);
    let keys: Vec<_> = world.naval.refit_voyages.keys().copied().collect();
    for ship in keys {
        let Some(mut v) = world.naval.refit_voyages.get(&ship).cloned() else {
            continue;
        };
        let Some(fleet) = world.naval.fleet_registry.fleets.iter().find(|f| f.id == v.fleet && f.owner == v.owner).cloned() else {
            continue;
        };
        if v.phase == VoyagePhase::Docked {
            host.settle_naval_fuel_hour(world, &fleet, hour, false);
            continue;
        }
        let Some(runtime) = world.naval.fleets.get(&v.fleet).copied() else {
            host.settle_naval_fuel_hour(world, &fleet, hour, false);
            continue;
        };
        let Some(i) = world.naval.navigation_runtime.fleets.iter().position(|r| r.fleet == runtime.0) else {
            host.settle_naval_fuel_hour(world, &fleet, hour, false);
            continue;
        };
        let Some(mut row) = world.naval.navigation_runtime.fleets.get(i).cloned() else {
            host.settle_naval_fuel_hour(world, &fleet, hour, false);
            continue;
        };
        if row.last_hour >= hour {
            host.settle_naval_fuel_hour(world, &fleet, hour, false);
            continue;
        }
        let elapsed = hour - row.last_hour;
        row.last_hour = hour;
        let in_battle = host.naval_fleet_in_combat_hour(world, &fleet, hour);
        if crate::naval_condition::naval_ship_in_chase(world, ship) || in_battle {
            if let Some(slot) = world.naval.navigation_runtime.fleets.get_mut(i) {
                *slot = row;
            }
            host.settle_naval_fuel_hour(world, &fleet, hour, false);
            continue;
        }
        // Retarget only beyond the edge already physically entered.
        row.route.truncate((row.leg as usize + if row.progress_mm > 0 { 2 } else { 1 }).min(row.route.len()));
        let Some(from) = row.province() else {
            if let Some(slot) = world.naval.navigation_runtime.fleets.get_mut(i) {
                *slot = row;
            }
            host.settle_naval_fuel_hour(world, &fleet, hour, false);
            continue;
        };
        // Rejoining uses a snapshot AFTER the original fleet's real move.
        let target = if v.phase == VoyagePhase::Returning {
            v.origin_runtime.and_then(|id| world.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == id).cloned())
        } else {
            None
        };
        if target.is_none() && !refit_port_open(world, host, CountryId(v.owner), v.port) {
            // Existing configured port first. Loss fallback is a documented
            // engine policy; distance includes only still-reachable routes.
            let endpoint = *row.route.last().unwrap_or(&from);
            if let Some((_, port)) = host
                .naval_base_provinces(world)
                .into_iter()
                .filter(|&p| {
                    world.controller.get(p as usize) == Some(&CountryId(v.owner)) && refit_port_open(world, host, CountryId(v.owner), p)
                })
                .filter_map(|p| refit_route(world, host, CountryId(v.owner), endpoint, p).map(|r| (r.1, p)))
                .min()
            {
                v.port = port;
                if let Some(f) = world.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == v.fleet) {
                    f.base_prov = port;
                }
                let _ = world.naval.runtime.rebase_fleet(runtime, port);
                if v.phase == VoyagePhase::Outbound
                    && let Some(w) = world.naval.work.iter_mut().find(|w| w.id == v.work)
                {
                    w.port = port;
                }
            }
        }
        let speed = crate::naval_navigation::naval_effective_ship_speed(world, host, ship, from);
        let mut budget = aoww_types::cast::f64_to_u64((speed * 1_852_000.0 * elapsed as f64).round().clamp(0.0, u64::MAX as f64));
        let mut actually_moved = false;
        loop {
            if target.as_ref().is_some_and(|t| refit_same_position(world, &row, t)) {
                break;
            }
            let at_end = row.route.get(row.leg as usize + 1).is_none();
            if at_end {
                let Some(p) = row.province() else {
                    break;
                };
                let dest = target.as_ref().and_then(|t| t.province()).unwrap_or(v.port);
                if p == dest {
                    if let Some(t) = target.as_ref().filter(|t| t.progress_mm > 0) {
                        let Some(&next) = t.route.get(t.leg as usize + 1) else {
                            break;
                        };
                        row.route = vec![p, next];
                        row.leg = 0;
                        row.progress_mm = 0;
                    } else {
                        break;
                    }
                } else if let Some((provinces, _)) = refit_route(world, host, CountryId(v.owner), p, dest) {
                    row.route = provinces;
                    row.leg = 0;
                    row.progress_mm = 0;
                } else {
                    break;
                }
            }
            let Some(p) = row.province() else {
                break;
            };
            let Some(&to) = row.route.get(row.leg as usize + 1) else {
                break;
            };
            if !crate::sea_access::sea_edge_allowed(world, host, CountryId(v.owner), p, to, true) {
                break;
            }
            let Some(length) = refit_edge_mm(&world.st.map, p, to) else {
                break;
            };
            let target_progress = target.as_ref().and_then(|t| {
                let value = if t.province() == Some(p) && t.route.get(t.leg as usize + 1) == Some(&to) {
                    Some(t.progress_mm)
                } else if t.province() == Some(to) && t.route.get(t.leg as usize + 1) == Some(&p) {
                    length.checked_sub(t.progress_mm)
                } else {
                    None
                };
                value.filter(|&progress| progress >= row.progress_mm)
            });
            let limit = target_progress.unwrap_or(length);
            let remaining = limit.saturating_sub(row.progress_mm);
            let moved = budget.min(remaining);
            if moved > 0 {
                actually_moved = true;
                crate::naval_mines::record_naval_mine_movement(world, ship, CountryId(v.owner), hour, p, to);
            }
            row.progress_mm += moved;
            budget -= moved;
            if row.progress_mm == length {
                row.progress_mm = 0;
                row.leg += 1;
            }
            if target_progress.is_some() || budget == 0 || moved < remaining {
                break;
            }
        }
        if let Some(slot) = world.naval.navigation_runtime.fleets.get_mut(i) {
            *slot = row.clone();
        }
        // Pay while this is still the travelling, Available single-ship
        // fleet: docking or merging first would erase its real fuel need.
        let payment_fleet = world.naval.fleet_registry.fleets.iter().find(|f| f.id == v.fleet).cloned().unwrap_or(fleet);
        host.settle_naval_fuel_hour(world, &payment_fleet, hour, actually_moved);
        let joined = target.as_ref().is_some_and(|t| refit_same_position(world, &row, t));
        let docked = row.province() == Some(v.port)
            && row.progress_mm == 0
            && row.route.get(row.leg as usize + 1).is_none()
            && refit_port_open(world, host, CountryId(v.owner), v.port);
        if v.phase == VoyagePhase::Outbound && docked {
            v.phase = VoyagePhase::Docked;
            let _ = world.naval.runtime.set_dockyard_unavailable(v.owner, ShipId(ship), true);
        }
        world.naval.refit_voyages.insert(ship, v.clone());
        if v.phase == VoyagePhase::Returning && (joined || target.is_none() && docked) {
            let fuel = host.fleet_fuel_distribution_snapshot(world, CountryId(v.owner));
            let step = match v.origin_runtime.filter(|_| joined) {
                Some(origin) => TransferStep::ToFleet { ship: ShipId(ship), fleet: FleetId(origin) },
                None => TransferStep::ToReserve { ship: ShipId(ship) },
            };
            if world.naval.runtime.apply_transfer(&TransferPlan { owner: v.owner, steps: vec![step] }).is_ok() {
                if let Some(origin) = v.origin_runtime {
                    let base = world.naval.runtime.fleet(FleetId(origin)).and_then(|f| f.base_prov);
                    let _ = world.naval.runtime.set_ship_port(v.owner, ShipId(ship), base);
                    if let Some(r) = world.naval.navigation_runtime.fleets.iter_mut().find(|r| r.fleet == origin) {
                        r.last_hour = r.last_hour.max(hour);
                    }
                }
                world.naval.refit_voyages.remove(&ship);
                remove_empty_refit_fleet(world, v.fleet);
                crate::naval_ships::refresh_naval_roster(world, host);
                host.redistribute_fleet_fuel(world, CountryId(v.owner), &fuel, v.origin);
            }
        }
    }
}

fn refit_same_position(w: &World, a: &FleetNavigation, b: &FleetNavigation) -> bool {
    if a.province() == b.province() && a.progress_mm == 0 && b.progress_mm == 0 {
        return true;
    }
    let an = a.route.get(a.leg as usize + 1);
    let bn = b.route.get(b.leg as usize + 1);
    if a.province() == b.province() && an == bn {
        return a.progress_mm == b.progress_mm;
    }
    match (a.province(), an, b.province(), bn) {
        (Some(ap), Some(&at), Some(bp), Some(&bt)) if ap == bt && at == bp => {
            refit_edge_mm(&w.st.map, ap, at).is_some_and(|length| a.progress_mm.checked_add(b.progress_mm) == Some(length))
        }
        _ => false,
    }
}

fn refit_voyages_shape(w: &World, rows: &[NavalRefitVoyage]) -> bool {
    let mut fleets = BTreeSet::new();
    let mut works = BTreeSet::new();
    rows.windows(2).all(|r| matches!(r, [a, b] if a.ship < b.ship))
        && rows.iter().all(|v| {
            (v.owner as usize) < w.st.n_countries
                && w.st.map.defs.get(v.port as usize).is_some_and(|d| d.kind == ProvKind::Land)
                && (!v.cancelled || v.phase == VoyagePhase::Returning)
                && v.origin.is_some() == v.origin_runtime.is_some()
                && v.origin != Some(v.fleet)
                && fleets.insert(v.fleet)
                && works.insert(v.work)
        })
}

pub fn validate_naval_refit_voyages(world: &World) -> bool {
    let rows: Vec<_> = world.naval.refit_voyages.values().cloned().collect();
    world.naval.refit_voyages.iter().all(|(k, v)| *k == v.ship)
        && refit_voyages_shape(world, &rows)
        && rows.iter().all(|v| {
            let Some(id) = world.naval.fleets.get(&v.fleet) else {
                return false;
            };
            let Some(s) = world.naval.runtime.ship(ShipId(v.ship)) else {
                return false;
            };
            world.alive.get(v.owner as usize) == Some(&true)
                && v.work > 0
                && v.work < world.naval.fleet_registry.next_naval_work_id
                && v.fleet < world.naval.fleet_registry.next_fleet_id
                && v.origin.is_none_or(|origin| !rows.iter().any(|other| other.fleet == origin))
                && s.owner == v.owner
                && s.status != ShipStatus::Sunk
                && s.hp > 0.0
                && s.fleet == Some(*id)
                && s.home_port == Some(v.port)
                && world.naval.runtime.fleet(*id).is_some_and(|f| {
                    f.owner == v.owner && f.base_prov == Some(v.port) && f.members.len() == 1 && f.members.contains(&v.ship)
                })
                && world
                    .naval
                    .fleet_registry
                    .fleets
                    .iter()
                    .any(|f| f.id == v.fleet && f.owner == v.owner && f.mission == NavalMission::Hold && f.base_prov == v.port)
                && world.naval.navigation_runtime.fleets.iter().any(|r| r.fleet == id.0 && r.owner == v.owner)
                && (v.origin.is_none() || refit_origin_valid(world, v))
                && (v.phase != VoyagePhase::Docked || refit_row_docked(world, v.fleet, v.port) && s.status == ShipStatus::Repairing)
                && (v.phase == VoyagePhase::Docked || s.status == ShipStatus::Available)
                && (if v.phase != VoyagePhase::Returning {
                    world.naval.work.iter().any(|w| {
                        w.id == v.work && w.ship == Some(v.ship) && w.owner == v.owner && w.port == v.port && w.status != "completed"
                    })
                } else if v.cancelled {
                    !world.naval.work.iter().any(|w| w.id == v.work)
                } else {
                    world
                        .naval
                        .work
                        .iter()
                        .any(|w| w.id == v.work && w.ship == Some(v.ship) && w.owner == v.owner && w.status == "completed")
                })
        })
}

pub fn state_naval_refit_voyages(w: &mut World, b: &mut Bin) {
    if b.writing() && w.naval.refit_voyages.iter().any(|(k, v)| *k != v.ship) {
        b.fail("refit voyage map key mismatch");
        return;
    }
    let mut rows: Vec<_> = if b.writing() { w.naval.refit_voyages.values().cloned().collect() } else { Vec::new() };
    b.vec(&mut rows);
    if b.is_err() {
        return;
    }
    // World navigation/fuel is read later; reference checks belong to the
    // full-world validator after restoration, not this staged codec.
    if !refit_voyages_shape(w, &rows) {
        b.fail("invalid refit voyage order or shape");
        return;
    }
    if !b.writing() {
        w.naval.refit_voyages = rows.into_iter().map(|v| (v.ship, v)).collect();
    }
}
