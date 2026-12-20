//! v165 actual ship organisation. No anonymous hull or historic damage is invented.
use crate::air_war_score::record_sunk_ship_scores;
use crate::naval_air_recon::naval_recon_targets;
use crate::naval_engagement_policy::{naval_ship_aggression_level, naval_submarine_escape_trigger_at};
use crate::naval_mines::record_naval_mine_movement;
use crate::naval_navigation::{naval_effective_ship_speed, naval_fleet_province};
use crate::naval_repair_return::{NavalRepairReturn, begin_combat_repair_return};
use crate::naval_support::{NavalSupportBatchCache, naval_support_org_scale, naval_support_org_scales, settle_naval_supported_report};
use crate::sea_access::sea_edge_allowed;
use crate::{Bin, NavalAirHost};
use aoww_data::map::{MapData, ProvKind};
pub use aoww_navy::naval_condition::{
    ChaseSweep, ChaseVessel, NavalChase, PendingChaseContact, ShipCondition, chase_should_resign, chase_sweeps_contact,
};
use aoww_navy::naval_ship_catalog::ShipRole;
use aoww_navy::naval_ship_combat::{BattleRules, CombatShip, NavalEngagement};
use aoww_navy::naval_ship_runtime::{ShipId, ShipStatus, TransferPlan, TransferStep};
use aoww_types::{CountryId, NONE};
use aoww_world::World;
use aoww_world::state::air_hour_runtime::PendingCarrierAir;
use aoww_world::types::VoyagePhase;
use std::collections::{BTreeMap, BTreeSet};

fn chase_edge_mm(map: &MapData, a: u32, b: u32) -> Option<u64> {
    let i = map.neighbors(a as usize).iter().position(|&p| p == b)?;
    let start = *map.adj_start.get(a as usize)? as usize;
    Some((*map.adj_len_m.get(start + i)?).max(1) as u64 * 1000)
}

pub fn naval_ship_organisation(w: &World, host: &dyn NavalAirHost, id: u64) -> Option<(f32, f32)> {
    let (org, max) = naval_base_organisation(w, id)?;
    let scale = naval_support_org_scale(w, host, id);
    Some((org * scale, max * scale))
}

/// `naval_ship_organisation` with a caller-owned support cache over an
/// unchanged World: one cache per read-only pass instead of one per ship.
pub fn naval_ship_organisation_with<'a>(
    w: &'a World,
    host: &dyn NavalAirHost,
    id: u64,
    support: &mut NavalSupportBatchCache<'a>,
) -> Option<(f32, f32)> {
    let (org, max) = naval_base_organisation(w, id)?;
    let scale = support.org_scale(w, host, id);
    Some((org * scale, max * scale))
}

/// Position adapter only: ordinary transfers are not repair orders and no
/// fake repair origin is persisted. Chase clocks retain their u32 boundary.
fn naval_chase_target_voyage(w: &World, target: u64) -> Option<NavalRepairReturn> {
    let ship = w
        .naval
        .runtime
        .ship(ShipId(target))
        .filter(|s| s.fleet.is_none() && s.status != ShipStatus::Sunk && s.hp > 0.0 && w.alive.get(s.owner as usize) == Some(&true))?;
    if let Some(v) = w.naval.repair_returns.get(&target).filter(|v| v.owner == ship.owner) {
        return Some(v.clone());
    }
    let v = w.naval.transfer_voyages.get(&target).filter(|v| v.owner == ship.owner)?;
    let started_hour = u32::try_from(v.started_hour).ok()?;
    u32::try_from(v.last_hour).ok()?;
    Some(NavalRepairReturn {
        ship: target,
        owner: v.owner,
        started_hour,
        route: v.route.clone(),
        leg: v.leg,
        progress_mm: v.progress_mm,
        ..Default::default()
    })
}

/// Transfer books are a later save tail: invoke after complete restoration.
pub fn validate_naval_chase_targets(w: &World) -> bool {
    w.naval.condition_runtime.chases.iter().all(|c| naval_chase_target_voyage(w, c.target).is_some())
}

pub fn naval_ship_in_chase(w: &World, ship: u64) -> bool {
    w.naval.condition_runtime.chases.iter().any(|c| c.target == ship || c.chasers.iter().any(|v| v.ship == ship))
}

/// Membership snapshot for a single immutable pass over the fleet.
pub(crate) fn chase_members(world: &World) -> std::collections::HashSet<u64> {
    let mut chasing = std::collections::HashSet::new();
    for chase in &world.naval.condition_runtime.chases {
        chasing.insert(chase.target);
        chasing.extend(chase.chasers.iter().map(|v| v.ship));
    }
    chasing
}

/// Clocks and identities come exclusively from this battle's actual survivors.
pub fn begin_naval_chases(
    w: &mut World,
    host: &dyn NavalAirHost,
    hour: u32,
    escaped: &BTreeSet<ShipId>,
    sides: &[Vec<CombatShip>],
    clock: &mut NavalEngagement,
) -> BTreeSet<ShipId> {
    let mut departing = escaped.clone();
    for target in escaped {
        let Some(side) = sides.iter().position(|s| s.iter().any(|s| s.id == *target)) else {
            continue;
        };
        let Some(voyage) = naval_chase_target_voyage(w, target.0) else {
            continue;
        };
        let mut chasers = Vec::new();
        let Some(chaser_side) = sides.get(1 - side) else {
            continue;
        };
        let chaser_participants = clock.participants.get(1 - side);
        for ship in chaser_side {
            if ship.hp <= 0.0
                || departing.contains(&ship.id)
                || naval_ship_in_chase(w, ship.id.0)
                || chaser_participants.is_none_or(|p| p.binary_search(&ship.id.0).is_err())
            {
                continue;
            }
            let Some(instance) = w.naval.runtime.ship(ship.id) else {
                continue;
            };
            let Some(fleet) = instance.fleet else {
                continue;
            };
            let Some(nav) = w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == fleet.0) else {
                continue;
            };
            let mut actor = ChaseVessel { ship: ship.id.0, route: nav.route.clone(), leg: nav.leg, progress_mm: nav.progress_mm };
            if chase_route(w, host, &mut actor, CountryId(instance.owner), voyage.destination()) {
                chasers.push(actor);
                departing.insert(ship.id);
            }
        }
        if chasers.is_empty() {
            continue;
        }
        chasers.sort_by_key(|v| v.ship);
        let mut carried = clock.clone();
        carried.participants = [chasers.iter().map(|v| v.ship).collect(), vec![target.0]];
        carried.positioning_join_work =
            [clock.positioning_join_work.get(1 - side).copied().unwrap_or(0), clock.positioning_join_work.get(side).copied().unwrap_or(0)];
        carried.ships.retain(|s| s.ship == target.0 || carried.participants[0].binary_search(&s.ship).is_ok());
        w.naval.condition_runtime.chases.push(NavalChase {
            target: target.0,
            started_hour: hour,
            last_hour: Some(hour),
            chasers,
            clock: carried,
            previous_gap_mm: None,
        });
    }
    w.naval.condition_runtime.chases.sort_by_key(|c| c.target);
    if !w.naval.condition_runtime.chases.is_empty() {
        w.naval.condition_runtime.last_hour = Some(hour as u64);
    }
    for ids in &mut clock.participants {
        ids.retain(|id| !departing.contains(&ShipId(*id)));
    }
    clock.ships.retain(|s| !departing.contains(&ShipId(s.ship)));
    departing
}

/// Preserve the partially traversed edge; replanning never teleports its cursor.
fn chase_route(w: &World, host: &dyn NavalAirHost, v: &mut ChaseVessel, owner: CountryId, destination: u32) -> bool {
    let Some(&from) = v.route.get(v.leg as usize) else {
        return false;
    };
    let next = v.route.get(v.leg as usize + 1).copied().filter(|_| v.progress_mm > 0);
    let start = next.unwrap_or(from);
    let Some((provinces, _)) = crate::sea_access::find_sea_navigation(w, host, owner, start, &[destination], true) else {
        return false;
    };
    if let Some(next) = next {
        if !sea_edge_allowed(w, host, owner, from, next, true) {
            return false;
        }
        v.route = vec![from];
        v.route.extend(provinces);
    } else {
        v.route = provinces;
        v.progress_mm = 0;
    }
    v.leg = 0;
    true
}

fn chase_sweep(w: &World, host: &dyn NavalAirHost, v: &mut ChaseVessel, owner: CountryId, work: u64) -> Vec<ChaseSweep> {
    let mut remaining = work;
    let mut out = Vec::new();
    while let (Some(&a), Some(&b)) = (v.route.get(v.leg as usize), v.route.get(v.leg as usize + 1)) {
        if !sea_edge_allowed(w, host, owner, a, b, true) {
            break;
        }
        let Some(length) = chase_edge_mm(&w.st.map, a, b) else {
            break;
        };
        let distance = remaining.min(length.saturating_sub(v.progress_mm));
        if distance == 0 {
            break;
        }
        let t0 = if work == 0 { 0.0 } else { (work - remaining) as f64 / work as f64 };
        let p0 = v.progress_mm;
        v.progress_mm += distance;
        remaining -= distance;
        let t1 = (work - remaining) as f64 / work as f64;
        out.push(ChaseSweep { a, b, p0: p0 as f64, p1: v.progress_mm as f64, t0, t1, length: length as f64 });
        if v.progress_mm < length {
            break;
        }
        v.progress_mm = 0;
        v.leg += 1;
    }
    let t = if work == 0 { 0.0 } else { (work - remaining) as f64 / work as f64 };
    if let Some(&a) = v.route.get(v.leg as usize) {
        if let Some(&b) = v.route.get(v.leg as usize + 1) {
            if let Some(length) = chase_edge_mm(&w.st.map, a, b) {
                out.push(ChaseSweep { a, b, p0: v.progress_mm as f64, p1: v.progress_mm as f64, t0: t, t1: 1.0, length: length as f64 });
            }
        } else {
            out.push(ChaseSweep { a, b: a, p0: 0.0, p1: 0.0, t0: t, t1: 1.0, length: 0.0 });
        }
    }
    out
}

fn chase_gap(w: &World, host: &dyn crate::NavalAirHost, v: &ChaseVessel, target: &ChaseVessel, owner: CountryId) -> Option<u64> {
    let a = *v.route.get(v.leg as usize)?;
    let b = *target.route.get(target.leg as usize)?;
    let next = v.route.get(v.leg as usize + 1).copied();
    let target_next = target.route.get(target.leg as usize + 1).copied();
    if a == b && next == target_next {
        return Some(v.progress_mm.abs_diff(target.progress_mm));
    }
    if next == Some(b) && target_next == Some(a) {
        return chase_edge_mm(&w.st.map, a, b).map(|d| d.abs_diff(v.progress_mm.saturating_add(target.progress_mm)));
    }
    let from = next.unwrap_or(a);
    let prefix = next.and_then(|n| chase_edge_mm(&w.st.map, a, n)).unwrap_or(0).saturating_sub(v.progress_mm);
    let (_, distance_m) = crate::sea_access::find_sea_navigation(w, host, owner, from, &[b], true)?;
    Some(prefix.saturating_add(distance_m * 1000).saturating_add(target.progress_mm))
}

#[allow(clippy::too_many_arguments)]
pub fn advance_naval_chase_target_for_route(
    w: &mut World,
    host: &dyn NavalAirHost,
    hour: u32,
    ship: u64,
    owner: CountryId,
    route: &[u32],
    leg: u32,
    progress_mm: u64,
    work: u64,
) {
    let adapter = NavalRepairReturn { ship, owner: owner.raw(), route: route.to_vec(), leg, progress_mm, ..Default::default() };
    advance_naval_chase_target(w, host, hour, &adapter, work);
}

/// Called with the actual repair voyage and this hour's frozen group work,
/// after rerouting and before its movement. Same-edge sweeps retain time.
pub fn advance_naval_chase_target(w: &mut World, host: &dyn NavalAirHost, hour: u32, voyage: &NavalRepairReturn, work: u64) {
    let Some(i) = w.naval.condition_runtime.chases.iter().position(|c| c.target == voyage.ship) else {
        return;
    };
    let mut chase = w.naval.condition_runtime.chases.remove(i);
    if chase.last_hour.is_some_and(|h| h >= hour) {
        w.naval.condition_runtime.chases.insert(i, chase);
        return;
    }
    let Some(target) = w.naval.runtime.ship(ShipId(chase.target)).filter(|s| s.status != ShipStatus::Sunk && s.hp > 0.0).cloned() else {
        return;
    };
    let mut target_cursor =
        ChaseVessel { ship: chase.target, route: voyage.route.clone(), leg: voyage.leg, progress_mm: voyage.progress_mm };
    let target_sweep = chase_sweep(w, host, &mut target_cursor, CountryId(target.owner), work);
    struct Movement {
        owner: CountryId,
        speed: f64,
        gap: Option<u64>,
        contact: Option<u16>,
        sweep: Vec<ChaseSweep>,
    }
    // Every vessel starts from the same target sweep, passage permissions
    // and fuel balances. Record mine transits and pay fuel in ship order.
    let movements: Vec<_> = {
        use crate::naval_construction::designs::ServiceDesignCache;
        use crate::naval_navigation::SpeedInputs;
        use rayon::prelude::*;
        let w = &*w;
        let count = chase.chasers.len();
        let init = || (SpeedInputs::new(host), ServiceDesignCache::default());
        let advance = |(inputs, designs): &mut (SpeedInputs, ServiceDesignCache), v: &mut ChaseVessel| {
            let ship = w.naval.runtime.ship(ShipId(v.ship)).filter(|s| s.status == ShipStatus::Available && s.hp > 0.0)?;
            if !w.wars.at_war(ship.owner, target.owner) {
                return None;
            }
            // A temporarily closed passage suspends pursuit; it is not ordinary resignation.
            let route_open = chase_route(w, host, v, CountryId(ship.owner), voyage.destination());
            let speed = v.route.get(v.leg as usize).map_or(0.0, |&prov| {
                if count < 4 { naval_effective_ship_speed(w, host, v.ship, prov) } else { inputs.read(w, host, v.ship, prov, designs) }
            });
            let budget =
                if route_open { aoww_types::cast::f64_to_u64((speed * 1_852_000.0).round().clamp(0.0, u64::MAX as f64)) } else { 0 };
            let sweep = chase_sweep(w, host, v, CountryId(ship.owner), budget);
            // Replanning prepends an already-entered edge to a simple route.
            // Once that edge is complete, drop it if it would leave a loop
            // or an intermediate port. Preserve the exact current position.
            if v.leg > 0
                && let Some((&origin, plan)) = v.route.split_first()
                && (plan.contains(&origin)
                    || plan.len() > 1
                        && plan.first().and_then(|&p| w.st.map.defs.get(p as usize)).is_some_and(|p| p.kind == ProvKind::Land))
            {
                v.route.remove(0);
                v.leg -= 1;
            }
            let encountered = sweep.iter().find(|a| {
                target_sweep.iter().any(|b| {
                    w.st.map.defs.get(a.a as usize).is_some_and(|d| d.kind == ProvKind::Sea)
                        && w.st.map.defs.get(a.b as usize).is_some_and(|d| d.kind == ProvKind::Sea)
                        && (a.a == a.b || sea_edge_allowed(w, host, CountryId(ship.owner), a.a, a.b, true))
                        && (b.a == b.b || sea_edge_allowed(w, host, CountryId(target.owner), b.a, b.b, true))
                        && chase_sweeps_contact(a, b)
                })
            });
            let owner = CountryId(ship.owner);
            let contact = encountered.and_then(|a| w.st.prov_sea_zone.get(a.a as usize).copied()).filter(|&zone| zone != NONE);
            let gap = chase_gap(w, host, v, &target_cursor, owner);
            Some(Movement { owner, speed: if route_open { speed } else { 0.0 }, gap, contact, sweep })
        };
        let workers = rayon::current_num_threads().min(8);
        if workers > 1 && aoww_types::parallel::NAVAL_CHASE_SHIPS.open(count) && host.independent_modifier_reads() {
            chase.chasers.par_iter_mut().with_min_len(count.div_ceil(workers).max(24)).map_init(init, advance).collect()
        } else {
            let mut inputs = init();
            chase.chasers.iter_mut().map(|v| advance(&mut inputs, v)).collect()
        }
    };
    let mut contact = Vec::new();
    let mut contact_zone = None;
    let mut fastest = 0.0f64;
    let mut gap = None;
    let mut fuel_moved = Vec::new();
    let mut movements = movements.into_iter();
    chase.chasers.retain(|v| {
        let Some(step) = movements.next().flatten() else { return false };
        fastest = fastest.max(step.speed);
        if step.sweep.iter().any(|s| s.p1 > s.p0) {
            fuel_moved.push(v.ship);
        }
        for segment in step.sweep.iter().filter(|s| s.p1 > s.p0) {
            record_naval_mine_movement(w, v.ship, step.owner, hour as u64, segment.a, segment.b);
        }
        if let Some(zone) = step.contact {
            contact.push(v.ship);
            contact_zone.get_or_insert(zone);
        }
        if let Some(d) = step.gap {
            gap = Some(gap.map_or(d, |old: u64| old.min(d)));
        }
        true
    });
    host.settle_naval_ship_fuel_event(w, &fuel_moved, hour as u64, false);
    if chase.chasers.is_empty() {
        return;
    }
    let target_speed = naval_effective_ship_speed(w, host, chase.target, voyage.position());
    let resign = chase_should_resign(
        hour.saturating_sub(chase.started_hour) as u64,
        w.st.defines.naval_condition.chase_resign_hours,
        chase.previous_gap_mm,
        gap,
        fastest,
        target_speed,
    );
    chase.previous_gap_mm = gap;
    if !contact.is_empty() {
        if let Some(zone) = contact_zone {
            chase.clock.zone = zone;
        }
        let sides = [
            contact.iter().filter_map(|&id| chase_combat_ship(w, host, id, chase.clock.zone)).collect::<Vec<_>>(),
            chase_combat_ship(w, host, chase.target, chase.clock.zone).into_iter().collect::<Vec<_>>(),
        ];
        w.naval.condition_runtime.pending_contacts.push(PendingChaseContact {
            hour,
            chase: chase.clone(),
            sides,
            release_after_contact: resign,
        });
    }
    // The queued contact retains the previous clock and settles its own decay.
    // Movement without contact must also age the saved joining penalty once.
    let elapsed = chase.clock.last_hour.map_or(0, |last| hour.saturating_sub(last));
    for work in &mut chase.clock.positioning_join_work {
        *work = w.st.defines.naval_position.joining_work(*work, elapsed, 0);
    }
    chase.last_hour = Some(hour);
    chase.clock.last_hour = Some(hour);
    chase.clock.participants = [chase.chasers.iter().map(|v| v.ship).collect(), vec![chase.target]];
    w.naval.condition_runtime.last_hour.get_or_insert(hour as u64);
    if !resign {
        w.naval.condition_runtime.chases.insert(i, chase);
    } else if contact.is_empty() {
        release_naval_chasers(w, host, &chase.chasers, hour);
    }
}

/// Stationary/blocked voyages still consume a pursuit hour and ordinary
/// resignation never runs before the native minimum duration.
pub fn advance_naval_chases(w: &mut World, host: &dyn NavalAirHost, hour: u64) {
    // Do not wrap a u64 transfer clock into a different historical battle.
    let Ok(chase_hour) = u32::try_from(hour) else {
        return;
    };
    prune_naval_condition(w, host);
    let targets = w.naval.condition_runtime.chases.iter().map(|c| c.target).collect::<Vec<_>>();
    for target in targets {
        if let Some(voyage) = naval_chase_target_voyage(w, target) {
            advance_naval_chase_target(w, host, chase_hour, &voyage, 0);
        } else if let Some(i) = w.naval.condition_runtime.chases.iter().position(|c| c.target == target) {
            let chase = w.naval.condition_runtime.chases.remove(i);
            release_naval_chasers(w, host, &chase.chasers, chase_hour);
        }
    }
    prune_naval_condition(w, host);
}

/// Return survivors along a saved physical voyage to their original force.
/// The fleet's shared cursor is never substituted for a pursuing ship's cursor.
fn release_naval_chasers(w: &mut World, host: &dyn NavalAirHost, chasers: &[ChaseVessel], hour: u32) {
    if chasers.is_empty() {
        return;
    }
    let before = crate::naval_ships::named_counts(w);
    for vessel in chasers {
        let Some(ship) = w.naval.runtime.ship(ShipId(vessel.ship)).filter(|s| s.status == ShipStatus::Available && s.hp > 0.0).cloned()
        else {
            continue;
        };
        let Some(runtime) = ship.fleet else {
            continue;
        };
        let origin = w.naval.fleets.iter().find(|(_, id)| **id == runtime).map(|(&id, _)| id);
        let fuel_base = origin.and_then(|id| w.naval.fleet_registry.fleets.iter().find(|f| f.id == id)).map_or(0, |f| {
            let mut current = f.clone();
            let n = w.naval.runtime.fleet_counts(runtime).unwrap_or_default();
            current.capitals = n.capitals;
            current.screens = n.screens;
            current.submarines = n.submarines;
            host.fleet_detach_base_micro(w, &current)
        });
        let mut cursor = vessel.clone();
        if let Some(destination) = naval_fleet_province(w, runtime) {
            chase_route(w, host, &mut cursor, CountryId(ship.owner), destination);
        }
        if w.naval
            .runtime
            .apply_transfer(&TransferPlan { owner: ship.owner, steps: vec![TransferStep::ToReserve { ship: ship.id }] })
            .is_err()
        {
            continue;
        }
        if let Some(origin) = origin {
            crate::repair_ship_fuel::detach_repair_ship_fuel(w, host, CountryId(ship.owner), origin, &[ship.id.0], fuel_base);
        }
        let _ = w.naval.runtime.set_ship_port(ship.owner, ship.id, None);
        w.naval.repair_returns.insert(
            ship.id.0,
            NavalRepairReturn {
                ship: ship.id.0,
                owner: ship.owner,
                origin,
                group: ship.id.0,
                started_hour: hour,
                phase: VoyagePhase::Returning,
                route: cursor.route,
                leg: cursor.leg,
                progress_mm: cursor.progress_mm,
                observed_hp: ship.hp,
                ..Default::default()
            },
        );
    }
    crate::naval_ships::synchronize_naval_counts(w, host, &before);
}

fn chase_combat_ship(w: &World, host: &dyn NavalAirHost, id: u64, zone: u16) -> Option<CombatShip> {
    let ship = w.naval.runtime.ship(ShipId(id)).filter(|s| s.status == ShipStatus::Available && s.hp > 0.0)?;
    let mut combat =
        CombatShip::from_design(ship, &w.st.naval_catalog, crate::naval_construction::designs::resolve_naval_service_design(w, ship).ok()?);
    if let Some(snapshot) = w.naval.equipment_snapshots.get(&id) {
        combat.stats.apply_equipment_bonus(&snapshot.combined_bonus());
    }
    crate::naval_ships::naval_country_modifiers(w, host, &mut combat);
    if let Some(&weather) = crate::naval_ships::naval_weather_modifiers(w).get(zone as usize) {
        crate::naval_ships::apply_naval_weather(&mut combat, weather);
    }
    Some(combat)
}

pub fn finish_chase_combat_hour(w: &mut World, host: &dyn NavalAirHost, hour: u64) {
    if w.naval.condition_runtime.spent_hour != Some(aoww_types::cast::to_u32(hour)) {
        w.naval.condition_runtime.spent_hour = Some(aoww_types::cast::to_u32(hour));
        w.naval.condition_runtime.spent_ships.clear();
    }
    let pending = std::mem::take(&mut w.naval.condition_runtime.pending_contacts);
    for mut event in pending {
        if event.hour as u64 > hour {
            w.naval.condition_runtime.pending_contacts.push(event);
            continue;
        }
        // Mines settled after the physical crossing; their losses cannot fire.
        for side in &mut event.sides {
            side.retain_mut(|snapshot| {
                let Some(ship) =
                    w.naval.runtime.ship(snapshot.id).filter(|s| s.status != ShipStatus::Sunk && s.hp > 0.0 && s.owner == snapshot.owner)
                else {
                    return false;
                };
                snapshot.hp = ship.hp;
                true
            });
        }
        if let Some(owner) = event.sides[1].first().map(|s| s.owner) {
            event.sides[0].retain(|s| w.wars.at_war(s.owner, owner));
        }
        w.naval.condition_runtime.spent_ships.extend(event.sides.iter().flatten().map(|s| s.id.0));
        w.naval.condition_runtime.spent_ships.sort_unstable();
        w.naval.condition_runtime.spent_ships.dedup();
        settle_naval_chase_contact(w, host, &mut event.chase, event.hour, event.sides);
        // A contact accepted on the resignation hour still owns its paying
        // fleet until mines and the gun step have settled. If mines removed
        // the target, release survivors without inventing a combat charge.
        if event.release_after_contact {
            release_naval_chasers(w, host, &event.chase.chasers, event.hour);
        }
        if let Some(chase) =
            w.naval.condition_runtime.chases.iter_mut().find(|c| c.target == event.chase.target && c.last_hour == Some(event.hour))
        {
            chase.clock.ships = event.chase.clock.ships;
            chase.clock.last_hour = Some(event.hour);
            chase.clock.positioning_join_work = event.chase.clock.positioning_join_work;
        }
    }
    prune_naval_condition(w, host);
    crate::repair_ship_fuel::reconcile_repair_ship_fuel(w, host);
    if w.naval.condition_runtime.spent_ships.is_empty() {
        w.naval.condition_runtime.spent_hour = None;
    }
}

fn settle_naval_chase_contact(world: &mut World, host: &dyn NavalAirHost, chase: &mut NavalChase, hour: u32, sides: [Vec<CombatShip>; 2]) {
    if sides.iter().any(Vec::is_empty) {
        return;
    }
    let observations = [&sides[0], &sides[1]]
        .map(|side| naval_recon_targets(world, host, &side.iter().map(|s| s.owner).collect(), chase.clock.zone, hour as u64));
    let Some(mut report) = chase.clock.step_with_observations(
        hour,
        [&sides[0], &sides[1]],
        &world.st.defines,
        &BattleRules {
            night: crate::naval_ships::naval_zone_is_night(world, chase.clock.zone, hour),
            ..BattleRules::from_defines(&world.st.defines)
        },
        1,
        [&observations[0], &observations[1]],
    ) else {
        return;
    };
    let fuel_ships = sides.iter().flatten().filter(|s| s.hp > 0.0).map(|s| s.id.0).collect::<Vec<_>>();
    host.settle_naval_ship_fuel_event(world, &fuel_ships, hour as u64, true);
    let positioning = chase.clock.positioning([&sides[0], &sides[1]], &world.st.defines);
    let before = crate::naval_ships::named_counts(world);
    if settle_naval_supported_report(world, host, &mut report, hour as u64).is_err() {
        return;
    }
    record_sunk_ship_scores(world, host, &report, [&sides[0][..], &sides[1][..]]);
    let damage = report.sides.iter().flat_map(|s| s.ships.iter().map(|s| (s.id.0, s.damage_taken))).collect::<Vec<_>>();
    apply_naval_organisation_damage(world, host, &damage, hour as u64, false);
    crate::naval_ships::settle_naval_chase_experience(world, &sides);
    let exposure = sides.iter().flatten().map(|s| (s.id.0, 1, true)).collect::<Vec<_>>();
    host.settle_naval_unit_mastery(world, &exposure, false, &BTreeSet::from([chase.clock.zone]));
    let detected = chase.clock.detected_submarines(hour, [&sides[0], &sides[1]], [&observations[0], &observations[1]]);
    for side in 0..2 {
        let Some(own_side) = sides.get(side) else {
            continue;
        };
        let Some(other_side) = sides.get(1 - side) else {
            continue;
        };
        let Some(side_detected) = detected.get(side) else {
            continue;
        };
        for observer in own_side.iter().map(|s| s.owner).collect::<BTreeSet<_>>() {
            let mut counts = BTreeMap::<u16, [u32; 3]>::new();
            for ship in other_side {
                let entry = counts.entry(ship.owner).or_default();
                match ship.role {
                    ShipRole::Submarine if side_detected.contains(&ship.id) => entry[0] += 1,
                    ShipRole::Screen => entry[1] += 1,
                    ShipRole::Capital => entry[2] += 1,
                    _ => continue,
                }
            }
            for (target, [subs, screens, capitals]) in counts {
                host.record_naval_combat_intel(world, observer, target, subs, screens, capitals, 0, 0, 0, 0);
            }
        }
    }
    if sides.iter().flatten().any(|s| s.is_carrier)
        && world.air.wings.iter().any(|w| {
            w.count > 0
                && crate::carrier_aircraft::carrier_air_wing_ship(world, w.id)
                    .is_some_and(|id| sides.iter().flatten().any(|s| s.id.0 == id))
        })
    {
        world.air.hour_runtime.carrier_attacks.push(PendingCarrierAir {
            zone: chase.clock.zone,
            hour: hour as u64,
            start: chase.clock.started_hour as u64,
            sides,
            detected,
            positioning,
        });
    }
    world.naval.battles.push(report);
    crate::naval_ships::synchronize_naval_counts(world, host, &before);
}

fn naval_max_organisation(w: &World, id: u64) -> Option<f32> {
    let ship = w.naval.runtime.ship(ShipId(id))?;
    max_organisation_for_ship(w, ship)
}

fn max_organisation_for_ship(w: &World, ship: &aoww_navy::naval_ship_runtime::ShipInstance) -> Option<f32> {
    if ship.status == ShipStatus::Sunk {
        return None;
    }
    let factor = w.countries.country_mods.get(ship.owner as usize).map_or(1.0, |m| (1.0 + m.navy_org).max(0.0));
    w.st.naval_catalog.classes.get(&ship.class).map(|c| c.max_organisation * factor).filter(|n| n.is_finite() && *n > 0.0)
}

pub fn naval_base_organisation(w: &World, id: u64) -> Option<(f32, f32)> {
    let max = naval_max_organisation(w, id)?;
    let org = w
        .naval
        .condition_runtime
        .ships
        .binary_search_by_key(&id, |r| r.ship)
        .ok()
        .map_or(max, |i| w.naval.condition_runtime.ships.get(i).map_or(max, |r| r.organisation.min(max)));
    Some((org, max))
}

pub fn prune_naval_condition(w: &mut World, host: &dyn NavalAirHost) {
    w.naval.condition_runtime.ships.retain(|r| {
        w.naval.runtime.ship(ShipId(r.ship)).is_some_and(|s| s.status != ShipStatus::Sunk && w.alive.get(s.owner as usize) == Some(&true))
    });
    let chases = std::mem::take(&mut w.naval.condition_runtime.chases);
    for mut c in chases {
        let Some(target_owner) = w
            .naval
            .runtime
            .ship(ShipId(c.target))
            .filter(|s| s.status != ShipStatus::Sunk && s.hp > 0.0 && w.alive.get(s.owner as usize) == Some(&true))
            .map(|s| s.owner)
        else {
            release_naval_chasers(w, host, &c.chasers, c.last_hour.unwrap_or(c.started_hour));
            continue;
        };
        let mut released = Vec::new();
        c.chasers.retain(|v| {
            let keep = w.naval.runtime.ship(ShipId(v.ship)).is_some_and(|s| {
                s.status == ShipStatus::Available
                    && s.hp > 0.0
                    && w.alive.get(s.owner as usize) == Some(&true)
                    && w.wars.at_war(s.owner, target_owner)
            });
            if !keep {
                released.push(v.clone());
            }
            keep
        });
        release_naval_chasers(w, host, &released, c.last_hour.unwrap_or(c.started_hour));
        c.clock.participants[0].clear();
        c.clock.participants[0].extend(c.chasers.iter().map(|v| v.ship));
        c.clock.ships.retain(|s| s.ship == c.target || c.clock.participants[0].binary_search(&s.ship).is_ok());
        if !c.chasers.is_empty() {
            w.naval.condition_runtime.chases.push(c);
        }
    }
    if w.naval.condition_runtime.ships.is_empty() && w.naval.condition_runtime.chases.is_empty() {
        w.naval.condition_runtime.last_hour = None;
    }
}

pub fn clear_naval_condition_country(w: &mut World, c: u16) {
    w.naval.condition_runtime.ships.retain(|r| w.naval.runtime.ship(ShipId(r.ship)).is_some_and(|s| s.owner != c));
    w.naval.condition_runtime.chases.retain(|chase| {
        w.naval.runtime.ship(ShipId(chase.target)).is_some_and(|s| s.owner != c)
            && chase.chasers.iter().all(|v| w.naval.runtime.ship(ShipId(v.ship)).is_some_and(|s| s.owner != c))
    });
    if w.naval.condition_runtime.ships.is_empty() && w.naval.condition_runtime.chases.is_empty() {
        w.naval.condition_runtime.last_hour = None;
    }
}

pub fn advance_naval_organisation(w: &mut World, host: &dyn NavalAirHost, hour: u64) {
    prune_naval_condition(w, host);
    if w.naval.condition_runtime.last_hour.is_some_and(|last| last >= hour) {
        return;
    }
    let engaged: BTreeSet<_> = w
        .naval
        .engagements
        .values()
        .filter(|e| e.last_hour.is_some_and(|h| h as u64 + 1 >= hour))
        .flat_map(|e| e.participants.iter().flatten().copied())
        .collect();
    let recovery = w.st.defines.naval_condition.recovery_per_hour;
    let mut support_cache = NavalSupportBatchCache::new(w);
    let mut morale_by_owner = BTreeMap::new();
    // One read-only pass, one row per condition in the same order. Keep
    // multiplication order unchanged when the two modifiers are applied.
    let prepared: Vec<_> = w
        .naval
        .condition_runtime
        .ships
        .iter()
        .map(|row| {
            let ship = w.naval.runtime.ship(ShipId(row.ship))?;
            let max = max_organisation_for_ship(w, ship)?;
            if engaged.contains(&row.ship) {
                return Some((max, row.organisation));
            }
            let support = support_cache.ship_effects(w, host, ship);
            let scale =
                aoww_types::cast::f64_to_f32((1.0 + support.morale).max(0.0) / (1.0 + support.organisation).max(f32::EPSILON as f64));
            let morale = *morale_by_owner.entry(ship.owner).or_insert_with(|| {
                // Half recovery speed with no supply, full speed with all.
                let supply =
                    0.5 + 0.5 * aoww_types::cast::f64_to_f32(crate::naval_ships::naval_supply_ratio(w, host, CountryId(ship.owner)));
                (1.0 + w.countries.country_mods.get(ship.owner as usize).map_or(0.0, |m| m.naval_morale)).max(0.0) * supply
            });
            let next = (row.organisation + hour.saturating_sub(row.changed_hour) as f32 * recovery * scale * morale).min(max);
            Some((max, next))
        })
        .collect();
    let mut prepared = prepared.into_iter();
    w.naval.condition_runtime.ships.retain_mut(|r| {
        let update = prepared.next().flatten();
        if let Some((_, value)) = update {
            r.organisation = value;
            r.changed_hour = hour;
        }
        if w.naval.repair_returns.get(&r.ship).is_some_and(|r| r.phase == VoyagePhase::Docked) {
            r.retreat_started = None;
            r.escape_micro = 0;
            r.battle_started = 0;
            r.battle_zone = 0;
        }
        r.retreat_started.is_some() || update.is_some_and(|(max, value)| value < max)
    });
    w.naval.condition_runtime.last_hour =
        if w.naval.condition_runtime.ships.is_empty() && w.naval.condition_runtime.chases.is_empty() { None } else { Some(hour) };
}

/// HP damage is already mitigated in the producer. Native damage-to-ORG
/// and damage-to-STR convert the same post-mitigation attack budget.
pub fn apply_naval_organisation_damage(w: &mut World, host: &dyn NavalAirHost, damage: &[(u64, f32)], hour: u64, air: bool) {
    let conversion = if air { w.st.defines.naval_condition.air_damage_to_org } else { w.st.defines.naval_condition.damage_to_org };
    let strength = if air { w.st.defines.port_strike_damage_to_str } else { w.st.defines.naval_damage_to_str };
    if strength <= 0.0 || conversion <= 0.0 {
        return;
    }
    let mut amounts = BTreeMap::<u64, f32>::new();
    for &(ship, hp) in damage {
        if hp.is_finite() && hp > 0.0 {
            *amounts.entry(ship).or_default() += hp;
        }
    }
    // Maxima and support scales never read the condition rows written below,
    // so read them first against the unchanged World with one support cache.
    let scaled: Vec<(u64, f32, f32, f32)> = {
        let world: &World = w;
        let mut support = None;
        amounts
            .into_iter()
            .filter_map(|(ship, hp)| {
                let max = naval_max_organisation(world, ship)?;
                Some((ship, hp, max, support.get_or_insert_with(|| NavalSupportBatchCache::new(world)).org_scale(world, host, ship)))
            })
            .collect()
    };
    for (ship, hp, max, org_scale) in scaled {
        let rows = &mut w.naval.condition_runtime.ships;
        let i = match rows.binary_search_by_key(&ship, |r| r.ship) {
            Ok(i) => i,
            Err(i) => {
                rows.insert(i, ShipCondition { ship, organisation: max, changed_hour: hour, ..Default::default() });
                i
            }
        };
        if let Some(row) = rows.get_mut(i) {
            row.organisation = (row.organisation - hp * conversion / strength / org_scale).max(0.0);
            row.changed_hour = hour;
        }
    }
    if !w.naval.condition_runtime.ships.is_empty() {
        w.naval.condition_runtime.last_hour = Some(hour);
    }
    prune_naval_condition(w, host);
}

pub fn naval_ship_escaped_battle(w: &World, ship: u64, zone: u16, start: u32) -> bool {
    w.naval.condition_runtime.ships.binary_search_by_key(&ship, |r| r.ship).ok().is_some_and(|i| {
        w.naval.condition_runtime.ships.get(i).is_some_and(|r| {
            r.retreat_started.is_some() && r.escape_micro == 1_000_000 && r.battle_zone == zone && r.battle_started == start
        })
    })
}

/// Use explicit fleet policies, otherwise the documented player/AI default.
pub fn naval_side_aggression(w: &World, side: &[CombatShip], weaker: bool) -> f32 {
    side.iter()
        .filter(|s| s.hp > 0.0)
        .map(|ship| w.st.defines.naval_aggression.values.get(naval_ship_aggression_level(w, ship.id, weaker)).copied().unwrap_or(0.0))
        .fold(0.0, f32::max)
}

/// Decisions and speed-derived escape accumulate per actual battle hour.
/// The 20% organisation trigger is an explicit user policy.
pub fn naval_retreat_hour(
    w: &mut World,
    host: &dyn NavalAirHost,
    hour: u32,
    zone: u16,
    start: u32,
    sides: &[Vec<CombatShip>],
    detected: [&BTreeSet<ShipId>; 2],
) -> BTreeSet<ShipId> {
    let rules = w.st.defines.naval_condition.clone();
    let mut escaped = BTreeSet::new();
    if (hour.saturating_sub(start) as u64) < rules.minimum_combat_hours {
        return escaped;
    }
    let outmatched = crate::naval_assessment::naval_engagement_will_at(w, host, sides, zone, hour as u64).map(|(_, out)| out);
    // Support scales read fleets, voyages, crews and positions, never the
    // condition rows written below. Only a repair departure changes them, so
    // one table serves every ship until `begin_combat_repair_return` runs.
    let mut org_scales: Option<BTreeMap<u64, f32>> = None;
    for (side, ships) in sides.iter().enumerate() {
        for ship in ships.iter().filter(|s| s.hp > 0.0) {
            let Some((base_org, base_max)) = naval_base_organisation(w, ship.id.0) else {
                continue;
            };
            let scale = if w.naval.support_runtime.crews.is_empty() {
                1.0
            } else {
                org_scales
                    .get_or_insert_with(|| naval_support_org_scales(w, host, sides.iter().flatten().filter(|s| s.hp > 0.0).map(|s| s.id.0)))
                    .get(&ship.id.0)
                    .copied()
                    .unwrap_or_else(|| naval_support_org_scale(w, host, ship.id.0))
            };
            let (org, max) = (base_org * scale, base_max * scale);
            let existing = w.naval.condition_runtime.ships.binary_search_by_key(&ship.id.0, |r| r.ship).ok();
            let already = existing.is_some_and(|i| {
                w.naval
                    .condition_runtime
                    .ships
                    .get(i)
                    .is_some_and(|r| r.retreat_started.is_some() && r.battle_zone == zone && r.battle_started == start)
            });
            let Some(instance) = w.naval.runtime.ship(ship.id) else {
                continue;
            };
            let policy = instance
                .fleet
                .filter(|_| !w.naval.fleet_repair_policies.is_empty())
                .and_then(|rt| w.naval.fleets.iter().find(|(_, id)| **id == rt).map(|(&id, _)| id))
                .and_then(|id| w.naval.fleet_repair_policies.get(&id))
                .filter(|p| p.priority > 0);
            let hp_trigger = policy.is_some_and(|p| {
                let threshold = rules.retreat_strength.get((p.priority - 1) as usize).copied().unwrap_or(0.0)
                    * if ship.role == ShipRole::Capital || ship.is_carrier { rules.capital_retreat } else { 1.0 };
                ship.hp / instance.hp_max < threshold || ship.hp / instance.hp_max <= w.st.defines.naval_repair_dying_strength
            });
            // The submarine check only reads the World, so it runs only when nothing else triggers.
            let triggered = already
                || org / max <= 0.2
                || hp_trigger
                || outmatched.get(side).copied().unwrap_or(false)
                || (ship.role == ShipRole::Submarine && naval_submarine_escape_trigger_at(w, host, ship.id, ships, zone, hour as u64));
            if !triggered {
                continue;
            }
            if !already {
                let draw = aoww_types::rng::unit(aoww_types::rng::Stream::NavalRetreat, &[u64::from(hour), ship.id.0, u64::from(zone)]);
                let later = if hour as u64 > start as u64 {
                    w.countries.country_mods.get(ship.owner as usize).map_or(0.0, |m| m.naval_retreat_chance_after_initial as f64)
                } else {
                    0.0
                };
                // The ships fighting this one can have a `naval_enemy_retreat_chance` that makes it fall back sooner.
                let foes = sides.get(1 - side).map(Vec::as_slice).unwrap_or(&[]);
                let enemy = if foes.is_empty() {
                    0.0
                } else {
                    foes.iter()
                        .map(|e| w.countries.country_mods.get(e.owner as usize).map_or(0.0, |m| f64::from(m.naval_enemy_retreat_chance)))
                        .sum::<f64>()
                        / foes.len() as f64
                };
                let chance_factor = (1.0
                    + w.countries.country_mods.get(ship.owner as usize).map_or(0.0, |m| m.naval_retreat_chance as f64)
                    + later
                    + enemy)
                    .max(0.0);
                let chance = (rules.retreat_chance as f64 * chance_factor).clamp(0.0, 1.0);
                if draw >= chance {
                    continue;
                }
            }
            let Some((base_org, _)) = naval_base_organisation(w, ship.id.0) else {
                continue;
            };
            let rows = &mut w.naval.condition_runtime.ships;
            let i = match existing {
                Some(i) => i,
                None => match rows.binary_search_by_key(&ship.id.0, |r| r.ship) {
                    Ok(i) => i,
                    Err(i) => {
                        rows.insert(
                            i,
                            ShipCondition { ship: ship.id.0, organisation: base_org, changed_hour: hour as u64, ..Default::default() },
                        );
                        i
                    }
                },
            };
            if !already && let Some(row) = rows.get_mut(i) {
                row.retreat_started = Some(hour as u64);
                row.escape_micro = 0;
                row.battle_zone = zone;
                row.battle_started = start;
            }
            if rows.get(i).is_some_and(|r| r.escape_micro == 1_000_000) {
                if begin_combat_repair_return(w, host, ship.id.0, hour) {
                    escaped.insert(ship.id);
                }
                // A departure changes fleet membership and voyages.
                org_scales = None;
                continue;
            }
            let base = if ship.role == ShipRole::Submarine {
                if detected.get(1 - side).is_some_and(|d| d.contains(&ship.id)) { rules.escape_sub } else { rules.escape_hidden_sub }
            } else {
                rules.escape_base
            };
            let speed_mod = if ship.role == ShipRole::Submarine {
                w.countries.country_mods.get(ship.owner as usize).map_or(0.0, |m| m.sub_retreat_speed)
            } else if ship.role == ShipRole::Other {
                w.countries.country_mods.get(ship.owner as usize).map_or(0.0, |m| m.convoy_retreat_speed + m.naval_retreat_speed)
            } else {
                w.countries.country_mods.get(ship.owner as usize).map_or(0.0, |m| m.naval_retreat_speed)
            };
            let later_speed = if hour as u64 > start as u64 {
                w.countries.country_mods.get(ship.owner as usize).map_or(0.0, |m| m.naval_retreat_speed_after_initial)
            } else {
                0.0
            };
            let speed_factor = (1.0 + speed_mod + later_speed).max(0.0);
            let daily = (base
                + ship.stats.naval_speed.max(0.0) * rules.escape_speed / 100.0
                + ((hour - start) as f32 / 24.0 * rules.escape_per_day).min(rules.escape_duration_cap))
                * speed_factor;
            let work = aoww_types::cast::f64_to_u32((daily as f64 / 24.0 * 1_000_000.0).round().clamp(0.0, 1_000_000.0));
            let escaped_now = if let Some(row) = rows.get_mut(i) {
                row.escape_micro = row.escape_micro.saturating_add(work).min(1_000_000);
                row.changed_hour = hour as u64;
                row.escape_micro == 1_000_000
            } else {
                false
            };
            w.naval.condition_runtime.last_hour = Some(hour as u64);
            if escaped_now {
                if begin_combat_repair_return(w, host, ship.id.0, hour) {
                    escaped.insert(ship.id);
                }
                org_scales = None;
            }
        }
    }
    escaped
}

pub fn state_naval_condition(world: &mut World, b: &mut Bin) {
    b.item(&mut world.naval.condition_runtime);
    if b.is_err() {
        return;
    }
    let r = &world.naval.condition_runtime;
    let limit = world.day as u64 * 24 + 24;
    let mut chase_ships = BTreeSet::new();
    let chase_targets = r.chases.iter().map(|c| c.target).collect::<BTreeSet<_>>();
    let valid_chases = r.chases.windows(2).all(|p| matches!(p, [a, b] if a.target < b.target))
        && r.chases.iter().all(|c| {
            let Some(target) = world.naval.runtime.ship(ShipId(c.target)).filter(|s| s.status != ShipStatus::Sunk && s.hp > 0.0) else {
                return false;
            };
            if b.writing() && naval_chase_target_voyage(world, c.target).is_none() {
                return false;
            }
            if c.chasers.is_empty()
                || c.started_hour as u64 > limit
                || c.last_hour.is_some_and(|h| h < c.started_hour || h as u64 > limit)
                || c.clock.started_hour > c.started_hour
                || c.clock.last_hour != c.last_hour
                || !c.chasers.windows(2).all(|p| matches!(p, [a, b] if a.ship < b.ship))
                || c.clock.positioning_join_work.iter().any(|&work| work > world.st.defines.naval_position.joining_work(u32::MAX, 0, 0))
                || c.clock.zone as usize >= world.st.num_sea_zones
                || !c.clock.ships.windows(2).all(|p| matches!(p, [a, b] if a.ship < b.ship))
                || c.clock.ships.iter().any(|s| {
                    !(s.ship == c.target || c.chasers.binary_search_by_key(&s.ship, |v| v.ship).is_ok())
                        || s.shot_work.iter().any(|&w| w >= 1_000_000)
                })
                || c.clock.participants[1] != vec![c.target]
                || c.clock.participants[0] != c.chasers.iter().map(|v| v.ship).collect::<Vec<_>>()
            {
                return false;
            }
            c.chasers.iter().all(|v| {
                let Some(ship) = world.naval.runtime.ship(ShipId(v.ship)).filter(|s| s.status != ShipStatus::Sunk && s.hp > 0.0) else {
                    return false;
                };
                if chase_targets.contains(&v.ship)
                    || !chase_ships.insert(v.ship)
                    || !world.wars.at_war(ship.owner, target.owner)
                    || v.route.is_empty()
                    || v.leg as usize >= v.route.len()
                    || v.route.iter().any(|&p| p as usize >= world.st.map.num_provinces())
                    // Like a repair return, only an unfinished first edge
                    // may revisit its origin. The suffix must be simple.
                    || !crate::naval_repair_return::repair_navigation_valid(world, &v.route, v.leg, v.progress_mm)
                {
                    return false;
                }
                if v.leg as usize + 1 == v.route.len() {
                    return v.progress_mm == 0;
                }
                let (Some(&a), Some(&z)) = (v.route.get(v.leg as usize), v.route.get(v.leg as usize + 1)) else {
                    return false;
                };
                let Some(edge) = world.st.map.neighbors(a as usize).iter().position(|&p| p == z) else {
                    return false;
                };
                let Some(start) = world.st.map.adj_start.get(a as usize).copied() else {
                    return false;
                };
                let Some(&len_m) = world.st.map.adj_len_m.get(start as usize + edge) else {
                    return false;
                };
                v.progress_mm < len_m.max(1) as u64 * 1000
            })
        });
    if !valid_chases
        || r.last_hour.is_some_and(|h| h > limit)
        || ((!r.ships.is_empty() || !r.chases.is_empty()) && r.last_hour.is_none())
        || !r.ships.windows(2).all(|p| matches!(p, [a, b] if a.ship < b.ship))
        || r.ships.iter().any(|s| {
            s.changed_hour > limit
                || r.last_hour.is_none_or(|h| s.changed_hour > h)
                || !s.organisation.is_finite()
                || s.organisation < 0.0
                || s.escape_micro > 1_000_000
                || s.retreat_started.is_some_and(|h| h > s.changed_hour || h < s.battle_started as u64)
                || (s.retreat_started.is_none() && (s.escape_micro != 0 || s.battle_started != 0 || s.battle_zone != 0))
                || (s.retreat_started.is_some() && s.battle_zone as usize >= world.st.num_sea_zones)
                || naval_max_organisation(world, s.ship).is_none_or(|max| s.organisation > max)
        })
    {
        b.fail("invalid actual ship organisation");
    }
}
