//! Deterministic joint tasking through the same orders used by players.
//! Intent never grants naval presence: physical navigation and launch preflight do.

use crate::ai_airborne::ai_airborne_operation_targets;
use crate::ai_naval::{ai_naval_operation_targets, player_managed};
use crate::{AI_RULES_NAVAL, AiHost, AiJointOrder};
use aoww_data::map::ProvKind;
use aoww_logistics::shipments::SeaRoute;
use aoww_navy::naval_ship_runtime::ShipStatus;
use aoww_types::{CountryId, NONE};
use aoww_world::types::{AirMission, AirWing, AirWingType, Fleet, NavalMission};
use aoww_world::{Static, World};
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

mod lanes;

#[derive(Clone, Copy, Debug, Default)]
pub struct SeaPriority {
    pub operation: u64,
    pub escort: u64,
    pub raid: u64,
    /// Escort demand backed by funded, navigable shipments or troops at sea.
    pub live: u64,
}

fn add_route(st: &Static, priorities: &mut BTreeMap<u16, SeaPriority>, route: &SeaRoute, operation: u64, escort: u64) {
    let zones: BTreeSet<_> = route
        .provinces
        .iter()
        .filter(|&&p| st.map.defs.get(p as usize).is_some_and(|d| d.kind == ProvKind::Sea))
        .filter_map(|&p| st.prov_sea_zone.get(p as usize).copied())
        .filter(|&z| (z as usize) < st.num_sea_zones)
        .collect();
    for zone in zones {
        let p = priorities.entry(zone).or_default();
        p.operation = p.operation.saturating_add(operation);
        p.escort = p.escort.saturating_add(escort);
    }
}

pub fn ai_joint_partners(w: &World, host: &dyn AiHost, owner: CountryId) -> Vec<u16> {
    let enemies: Vec<_> = w.wars.enemies(owner.raw()).collect();
    (0..aoww_types::cast::to_u16(w.st.n_countries))
        .filter(|&ally| {
            ally == owner
                || w.alive.get(ally as usize) == Some(&true)
                    && host.is_ally(w, owner, CountryId(ally))
                    && enemies.iter().any(|&enemy| w.wars.at_war(ally, enemy))
        })
        .collect()
}

pub fn ai_joint_sea_priorities(w: &World, host: &dyn AiHost, owner: CountryId) -> BTreeMap<u16, SeaPriority> {
    let known = lanes::known_lanes(w, host);
    let partners = ai_joint_partners(w, host, owner);
    let active = lanes::merge(&known, owner, &partners);
    sea_priorities(w, host, owner, &partners, active.sea)
}

fn sea_priorities(
    w: &World,
    host: &dyn aoww_ai_api::AiOperationsHost,
    owner: CountryId,
    partners: &[u16],
    mut result: BTreeMap<u16, SeaPriority>,
) -> BTreeMap<u16, SeaPriority> {
    for partner in partners.iter().copied() {
        for target in ai_naval_operation_targets(w, CountryId(partner)) {
            let mut ports: Vec<_> =
                w.st.naval_base_provinces
                    .iter()
                    .copied()
                    .filter(|&p| host.is_port_of(w, p as usize, CountryId(partner)) && aoww_world::helpers::naval_base_level(w, p) > 0)
                    .collect();
            ports.sort_by(|&a, &b| {
                host.naval_km(w, a as usize, target as usize).total_cmp(&host.naval_km(w, b as usize, target as usize)).then(a.cmp(&b))
            });
            ports.dedup();
            // A bounded set of actual embarkation alternatives, never all port pairs.
            for port in ports.into_iter().take(4) {
                if let Some(route) = host.convoy_route(w, CountryId(partner), &[port], &[target], true) {
                    add_route(&w.st, &mut result, &route, 300, 100);
                    break;
                }
            }
        }
    }
    // Public coastal control is sufficient to patrol home approaches and
    // choose enemy approaches for raiding; hidden convoy positions are unused.
    for &port in &w.st.naval_base_provinces {
        let Some(&holder) = w.controller.get(port as usize) else {
            continue;
        };
        let Some(&zone) = w.st.coastal_sea_zone.get(port as usize).filter(|&&z| (z as usize) < w.st.num_sea_zones) else {
            continue;
        };
        let p = result.entry(zone).or_default();
        if partners.contains(&holder.raw()) {
            p.escort = p.escort.saturating_add(10);
        } else if holder != NONE && w.wars.at_war(owner.raw(), holder.raw()) {
            p.raid = p.raid.saturating_add(30 + aoww_types::cast::to_u64(aoww_world::helpers::vp_of(w, port as usize).max(0)));
        }
    }
    result.retain(|_, p| p.operation + p.escort + p.raid > 0);
    result
}

pub fn ai_joint_fleet_route(w: &World, host: &dyn AiHost, fleet: &Fleet, zone: u16) -> bool {
    host.sea_zone_reached(w, fleet, zone, &mut None) && ai_joint_fleet_navigable(w, host, fleet, zone)
}

/// The sailing half of [`ai_joint_fleet_route`], for a zone already known to be in range.
fn ai_joint_fleet_navigable(w: &World, host: &dyn aoww_ai_api::AiOperationsHost, fleet: &Fleet, zone: u16) -> bool {
    let Some(&runtime) = w.naval.fleets.get(&fleet.id) else {
        return false;
    };
    let from = host.naval_fleet_province(w, runtime).unwrap_or(fleet.base_prov);
    if let Some(route) = w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == runtime.0).and_then(|r| r.route.get(r.leg as usize..))
        && route.last().is_some_and(|&p| {
            w.st.map.defs.get(p as usize).is_some_and(|d| d.kind == ProvKind::Sea)
                && w.st.prov_sea_zone.get(p as usize).copied() == Some(zone)
        })
        && route.iter().zip(route.iter().skip(1)).all(|(&a, &b)| host.sea_edge_allowed(w, CountryId(fleet.owner), a, b, true))
    {
        return true;
    }
    let sea = |&p: &usize| w.st.map.defs.get(p).is_some_and(|d| d.kind == ProvKind::Sea);
    let targets: Vec<_> = w.st.prov_sea_zone.provinces(zone).iter().copied().filter(sea).map(aoww_types::cast::to_u32).collect();
    host.has_sea_navigation(w, CountryId(fleet.owner), from, &targets)
}

pub fn ai_joint_fleet_available(world: &World, host: &dyn aoww_ai_api::AiOperationsHost, fleet: &Fleet) -> bool {
    let Some(&id) = world.naval.fleets.get(&fleet.id) else {
        return false;
    };
    if host.refit_fleet_locked(world, fleet.id) || host.naval_fleet_in_combat_hour(world, fleet, world.day as u64 * 24) {
        return false;
    }
    let ships: Vec<_> = world.naval.runtime.fleet_active_ships(id).collect();
    !ships.is_empty()
        && ships.iter().all(|s| {
            s.owner == fleet.owner
                && s.status == ShipStatus::Available
                && s.hp > 0.0
                && !host.raid_ship_busy(world, s.id.0)
                && !host.naval_ship_in_chase(world, s.id.0)
                && !world.naval.engagements.values().any(|e| e.participants.iter().any(|side| side.contains(&s.id.0)))
                && !world.naval.work.iter().any(|w| w.status != "completed" && w.ship == Some(s.id.0))
        })
}

pub fn ai_joint_naval_orders(w: &World, host: &dyn AiHost, owner: CountryId, priorities: &BTreeMap<u16, SeaPriority>) -> Vec<AiJointOrder> {
    joint_orders(w, host, owner, priorities).orders
}

#[derive(Default)]
struct NavalPlan {
    orders: Vec<AiJointOrder>,
    // Includes ongoing unchanged missions. Coverage planned here grants
    // neither control nor actual presence until navigation succeeds.
    surface: BTreeSet<u16>,
}

fn joint_orders(w: &World, host: &dyn AiHost, owner: CountryId, priorities: &BTreeMap<u16, SeaPriority>) -> NavalPlan {
    if priorities.is_empty() {
        return NavalPlan::default();
    }
    let mut fleets: Vec<_> =
        w.naval.fleet_registry.fleets.iter().filter(|f| f.owner == owner && ai_joint_fleet_available(w, host, f)).collect();
    fleets.sort_by_key(|f| f.id);
    let mut assigned = BTreeMap::<(u16, bool), u64>::new();
    let mut plan = NavalPlan::default();
    let mut paths = BTreeMap::<(u32, u16), bool>::new();
    if fleets.is_empty() {
        return plan;
    }
    for fleet in fleets {
        let submarine = fleet.submarines > 0 && fleet.capitals + fleet.screens == 0;
        let mut choices: Vec<_> = priorities
            .iter()
            .map(|(&z, p)| {
                let weight = if submarine { p.raid } else { p.operation.saturating_mul(2) + p.escort + p.raid / 4 };
                let load = assigned.get(&(z, submarine)).copied().unwrap_or(0) + 1;
                (weight / load, z, *p)
            })
            .filter(|&(weight, _, _)| weight > 0)
            .collect();
        choices.sort_by_key(|&(weight, z, _)| (std::cmp::Reverse(weight), z));
        // The fleet's range, computed at the first zone that needs it.
        let mut range = None;
        // Search only priority regions, in deterministic score order.
        let target = choices.into_iter().take(8).find(|&(_, z, _)| {
            // Path access depends on owner/from/zone, while range remains
            // a per-task-force check. Identical harbours share one search.
            let provinces = w.st.prov_sea_zone.provinces(z);
            let reached = host.sea_zone_reached_in(w, fleet, provinces, &mut range);
            debug_assert_eq!(reached, host.sea_zone_reached(w, fleet, z, &mut None));
            if !reached {
                return false;
            }
            let from = w.naval.fleets.get(&fleet.id).and_then(|&id| host.naval_fleet_province(w, id)).unwrap_or(fleet.base_prov);
            *paths.entry((from, z)).or_insert_with(|| ai_joint_fleet_navigable(w, host, fleet, z))
        });
        let Some((_, zone, p)) = target else {
            continue;
        };
        let load = assigned.entry((zone, submarine)).or_default();
        let mission = if submarine {
            NavalMission::ConvoyRaiding
        } else if p.live > 0 && fleet.screens > 0 && (*load == 0 || fleet.capitals == 0) {
            NavalMission::ConvoyEscort
        } else if p.operation > 0 && fleet.capitals > 0 {
            NavalMission::NavalInvasionSupport
        } else if p.escort >= 100 && fleet.screens > 0 && *load > 0 {
            NavalMission::ConvoyEscort
        } else {
            NavalMission::Patrol
        };
        *load += 1;
        if !submarine {
            plan.surface.insert(zone);
        }
        if fleet.mission != mission || fleet.target_zone != Some(zone) {
            plan.orders.push(AiJointOrder::SetFleetMission { owner, fleet_id: fleet.id, mission, target_zone: Some(zone) });
        }
    }
    plan
}

#[derive(Default)]
struct AirPlan {
    priorities: BTreeMap<u16, u64>,
    airborne: BTreeMap<u16, BTreeSet<usize>>,
    lanes: BTreeMap<u16, Vec<usize>>,
    land: BTreeMap<u16, Vec<usize>>,
    raids: BTreeMap<u16, Raid>,
    bombing: BTreeMap<u16, BombingZone>,
}

/// Enemy industry in one air zone: its factories, and the state capitals a raid has to reach.
#[derive(Default)]
struct BombingZone {
    factories: u64,
    capitals: Vec<usize>,
}

/// Where `owner`'s strategic bombers go when no front is in reach: the air zones holding enemy
/// states with factories (docs/ai.md#air-strategic-targets). Empty for a country without bombers.
fn bombing_zones(w: &World, owner: CountryId) -> BTreeMap<u16, BombingZone> {
    let mut zones = BTreeMap::<u16, BombingZone>::new();
    if !w.air.wings.iter().any(|a| a.owner == owner && a.wing_type == AirWingType::StrategicBomber && a.count > 0) {
        return zones;
    }
    for (s, state) in w.st.states.iter().enumerate() {
        let of = |counts: &[i32]| u64::try_from(counts.get(s).copied().unwrap_or(0)).unwrap_or(0);
        let factories = of(&w.buildings.state_civ) + of(&w.buildings.state_mil);
        let holder = aoww_world::state_holder(w, s);
        let zone = w.st.state_air_zone.get(s).copied().filter(|&z| usize::from(z) < w.st.num_air_zones);
        if let Some(zone) = zone
            && factories > 0
            && holder != NONE
            && w.wars.at_war(owner.raw(), holder)
        {
            let row = zones.entry(zone).or_default();
            row.factories += factories;
            row.capitals.push(state.capital as usize);
        }
    }
    zones
}

/// An air zone holding industry of the country, and the enemy strategic bombers raiding it.
struct Raid {
    bombers: u64,
    capitals: Vec<usize>,
}

/// The zones where `owner` holds states with factories, with the planes of the enemy bomber wings
/// that flew a raid there (docs/ai.md#air-home-defence). Empty for a country without fighters.
fn raided_zones(w: &World, owner: CountryId) -> BTreeMap<u16, Raid> {
    let mut zones = BTreeMap::<u16, Raid>::new();
    if !w.air.wings.iter().any(|a| a.owner == owner && a.wing_type == AirWingType::Fighter && a.count > 0) {
        return zones;
    }
    for (s, state) in w.st.states.iter().enumerate() {
        let of = |counts: &[i32]| counts.get(s).copied().unwrap_or(0);
        if aoww_world::state_holder(w, s) == owner.raw()
            && of(&w.buildings.state_civ) + of(&w.buildings.state_mil) > 0
            && let Some(&zone) = w.st.state_air_zone.get(s)
        {
            zones.entry(zone).or_insert_with(|| Raid { bombers: 0, capitals: Vec::new() }).capitals.push(state.capital as usize);
        }
    }
    let flew = |zone: u16, c: u16| {
        w.war.zones.bombers.get(usize::from(zone)).and_then(|row| row.get(usize::from(c))).is_some_and(|&sorties| sorties > 0)
    };
    for wing in w.air.wings.iter().filter(|a| a.mission == AirMission::StrategicBombing && a.count > 0) {
        if let Some(zone) = wing.target_zone
            && let Some(raid) = zones.get_mut(&zone)
            && w.wars.at_war(owner.raw(), wing.owner)
            && flew(zone, wing.owner)
        {
            raid.bombers += u64::from(wing.count);
        }
    }
    zones
}

pub fn ai_joint_air_priorities(w: &World, host: &dyn AiHost, owner: CountryId, sea: &BTreeMap<u16, SeaPriority>) -> BTreeMap<u16, u64> {
    let partners = ai_joint_partners(w, host, owner);
    let lanes = lanes::merge(&lanes::known_lanes(w, host), owner, &partners);
    let fronts = lanes::land_fronts(w, host);
    air_plan(w, host, &partners, sea, lanes.air, &BTreeSet::new(), allied_fronts(&fronts, owner, &partners)).priorities
}

/// The land fronts `owner`'s air wings serve: its own at full weight, plus every partner's (an ally
/// at war with a common enemy, `ai_joint_partners`) at half weight, so wings with no front of their
/// own move to an allied airfield in range and fight the common enemy (docs/ai.md#air-allied-fronts).
fn allied_fronts(fronts: &[BTreeMap<u16, lanes::Front>], owner: CountryId, partners: &[u16]) -> BTreeMap<u16, lanes::Front> {
    let mut merged = fronts.get(owner.index()).cloned().unwrap_or_default();
    for &partner in partners.iter().filter(|&&partner| partner != owner.raw()) {
        for (&zone, front) in fronts.get(usize::from(partner)).into_iter().flatten() {
            let row = merged.entry(zone).or_default();
            row.weight = row.weight.saturating_add(front.weight / 2);
            row.provinces.extend(front.provinces.iter().copied());
        }
    }
    merged
}

fn air_plan(
    w: &World,
    host: &dyn AiHost,
    partners: &[u16],
    sea: &BTreeMap<u16, SeaPriority>,
    lanes: BTreeMap<(u16, u16), BTreeSet<usize>>,
    surface: &BTreeSet<u16>,
    mut fronts: BTreeMap<u16, lanes::Front>,
) -> AirPlan {
    for &partner in partners {
        for target in
            ai_airborne_operation_targets(w, CountryId(partner)).into_iter().chain(ai_naval_operation_targets(w, CountryId(partner)))
        {
            if let Some(&zone) = w.st.prov_air_zone.get(target as usize).filter(|&&z| (z as usize) < w.st.num_air_zones) {
                let target_front = fronts.entry(zone).or_default();
                target_front.weight = target_front.weight.saturating_add(400);
                target_front.provinces.insert(target as usize);
            }
        }
    }

    let mut result: BTreeMap<_, _> = fronts.iter().map(|(&z, f)| (z, f.weight)).collect();
    let land = fronts.into_iter().map(|(z, f)| (z, f.provinces.into_iter().collect())).collect();
    let airborne = air_corridor(w, host, partners);
    for zone in airborne.keys() {
        *result.entry(*zone).or_default() += 400;
    }
    let mut points = BTreeMap::<u16, BTreeSet<usize>>::new();
    let mut routed = BTreeSet::new();
    for ((zone, air), witnesses) in lanes {
        let Some(p) = sea.get(&zone).filter(|p| p.live > 0) else { continue };
        routed.insert(zone);
        // A second service can now support the same planned mission.
        // Never award this bonus for a submarine raiding that region.
        let escort = if surface.contains(&zone) { p.live.saturating_add(p.live / 2) } else { p.live };
        *result.entry(air).or_default() += escort;
        points.entry(air).or_default().extend(witnesses);
    }
    for (&zone, p) in sea {
        let base = if routed.contains(&zone) { p.escort.saturating_sub(p.live) } else { p.escort };
        if let Some(&air) = w.st.sea_zone_air_zone.get(zone as usize).filter(|&&z| (z as usize) < w.st.num_air_zones) {
            *result.entry(air).or_default() += p.operation.saturating_add(base);
        }
    }
    result.retain(|_, value| *value > 0);
    let lanes = points.into_iter().map(|(z, points)| (z, points.into_iter().collect())).collect();
    AirPlan { priorities: result, airborne, lanes, land, raids: BTreeMap::new(), bombing: BTreeMap::new() }
}

pub fn ai_joint_air_corridor(world: &World, host: &dyn AiHost, owner: CountryId) -> BTreeMap<u16, BTreeSet<usize>> {
    air_corridor(world, host, &ai_joint_partners(world, host, owner))
}

fn air_corridor(world: &World, host: &dyn aoww_ai_api::AiOperationsHost, partners: &[u16]) -> BTreeMap<u16, BTreeSet<usize>> {
    let mut result = BTreeMap::<u16, BTreeSet<usize>>::new();
    for &partner in partners {
        let Some(operation) = world.army_command.ai_airborne_operations.get(&partner) else {
            continue;
        };
        for wing in world.air.wings.iter().filter(|w| w.owner == partner && w.wing_type == AirWingType::Transport && w.count > 0) {
            let Some(base) = host.air_base_location(world, wing.base_state as usize) else {
                continue;
            };
            if !operation.staged.is_empty() && !operation.staged.iter().any(|s| s.base == base.province) {
                continue;
            }
            if let Some(provinces) = host.paradrop_air_route_provinces(world, wing.base_state, operation.target as usize) {
                for p in provinces {
                    if let Some(&zone) = world.st.prov_air_zone.get(p) {
                        result.entry(zone).or_default().insert(p);
                    }
                }
            }
        }
    }
    result
}

pub fn ai_joint_air_base_load(w: &World) -> BTreeMap<u16, u64> {
    let mut base_load = BTreeMap::new();
    for wing in &w.air.wings {
        if !w.naval.carrier_air_wings.iter().any(|r| r.wing == wing.id && r.ship.is_some()) {
            *base_load.entry(wing.base_state).or_default() += wing.count as u64;
        }
    }
    base_load
}

pub fn ai_joint_air_orders(
    world: &World,
    host: &dyn AiHost,
    owner: CountryId,
    priorities: &BTreeMap<u16, u64>,
    base_load: &mut BTreeMap<u16, u64>,
) -> Vec<AiJointOrder> {
    let plan = AirPlan { priorities: priorities.clone(), airborne: ai_joint_air_corridor(world, host, owner), ..Default::default() };
    air_orders(world, host, owner, &plan, base_load, None)
}

/// Prefer the current airport. A move must improve actual reach and leave
/// enough shared slots for every previously planned order.
/// Days a wing keeps its region before the AI may move it to another one.
const AIR_ZONE_MIN_STAY_DAYS: u16 = 20;

/// Whether a wing on a mission stays in its region: it took the region less than
/// `AIR_ZONE_MIN_STAY_DAYS` days ago, the plan still has a priority for the region, and its
/// current order is still legal (checked last, it is the costly test).
pub fn air_wing_keeps_region(days_in_zone: u16, plan_wants_region: bool, order_legal: impl FnOnce() -> bool) -> bool {
    days_in_zone < AIR_ZONE_MIN_STAY_DAYS && plan_wants_region && order_legal()
}

fn air_base_for_objective(
    world: &World,
    host: &dyn AiHost,
    wing: &AirWing,
    witnesses: &[usize],
    base_load: &BTreeMap<u16, u64>,
    owner_bases: &[(u16, u64, (f32, f32))],
) -> Option<u16> {
    if host.air_mission_order_allowed(world, CountryId(wing.owner), wing.id, wing.mission, wing.target_zone)
        && ai_joint_airport_available(world, host, wing)
        && host.aircraft_wing_any_coverage(world, wing, witnesses)
    {
        return Some(wing.base_state);
    }
    // Rebase only when the current base cannot execute this order.
    // Planned moves share the real 200-planes-per-level capacity.
    let range_bound_px2 = host.aircraft_wing_range_bound_px2(world, wing);
    let width = world.st.map.width.max(1) as f64;
    let mut best: Option<(f64, u16)> = None;
    for &(base, capacity, (bx, by)) in owner_bases {
        if base == wing.base_state {
            continue;
        }
        if base_load.get(&base).copied().unwrap_or(0).saturating_add(wing.count as u64) > capacity {
            continue;
        }
        if let Some(max_px2) = range_bound_px2 {
            let any_in_range = witnesses.iter().any(|&p| {
                world.st.map.centroid.get(p).is_some_and(|&(x, y)| {
                    let dx = (x as f64 - bx as f64).abs().rem_euclid(width);
                    let dx = dx.min(width - dx);
                    let dy = y as f64 - by as f64;
                    dx * dx + dy * dy <= max_px2
                })
            });
            if !any_in_range {
                continue;
            }
        }
        let proposed = AirWing { base_state: base, ..*wing };
        if !ai_joint_airport_available(world, host, &proposed) {
            continue;
        }
        if !host.aircraft_wing_mission_supported(world, &proposed).unwrap_or_else(|| host.air_mission_allowed(wing.wing_type, wing.mission))
        {
            continue;
        }
        let coverage = host.aircraft_wing_total_coverage(world, &proposed, witnesses);
        if coverage > 0.0 && best.is_none_or(|(score, previous)| coverage > score || (coverage == score && base < previous)) {
            best = Some((coverage, base));
        }
    }
    best.map(|(_, base)| base)
}

/// The base with room for the whole wing nearest to the wing's region (or to its lost base when it has
/// no region), among the usable bases of the country and its allies.
fn air_refuge_base(world: &World, wing: &AirWing, base_load: &BTreeMap<u16, u64>, owner_bases: &[(u16, u64, (f32, f32))]) -> Option<u16> {
    let from = wing
        .target_zone
        .and_then(|zone| world.st.prov_air_zone.provinces(zone).first().copied())
        .and_then(|province| world.st.map.centroid.get(province).copied())
        .map(|(x, y)| (x as f64, y as f64))?;
    let width = world.st.map.width.max(1) as f64;
    owner_bases
        .iter()
        .filter(|&&(base, capacity, _)| base_load.get(&base).copied().unwrap_or(0).saturating_add(wing.count as u64) <= capacity)
        .map(|&(base, _, (bx, by))| {
            let dx = (from.0 - bx as f64).abs().rem_euclid(width);
            let dx = dx.min(width - dx);
            let dy = from.1 - by as f64;
            (dx * dx + dy * dy, base)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
        .map(|(_, base)| base)
}

/// Moves `wing` to `base` and gives it `mission` over `zone`, with the orders that still change something.
fn station(
    orders: &mut Vec<AiJointOrder>,
    base_load: &mut BTreeMap<u16, u64>,
    wing: &AirWing,
    (zone, mission, base): (u16, AirMission, u16),
) {
    let owner = CountryId(wing.owner);
    if base != wing.base_state {
        let old = base_load.entry(wing.base_state).or_default();
        *old = old.saturating_sub(wing.count as u64);
        *base_load.entry(base).or_default() += wing.count as u64;
        orders.push(AiJointOrder::RebaseAirWing { owner, wing_id: wing.id, new_base_state: base });
    }
    if wing.mission != mission || wing.target_zone != Some(zone) {
        orders.push(AiJointOrder::SetAirMission { owner, wing_id: wing.id, mission, target_zone: Some(zone) });
    }
}

/// The part of a country's fighters on a front that home defence may take.
const HOME_DEFENCE_SHARE: u64 = 3;

/// Sends fighters to intercept the raids on the country's industry, until each raided zone has as
/// many planes as the bombers over it, and returns the wings it uses. Standby wings go first; the
/// others give at most one plane in `HOME_DEFENCE_SHARE`, and none from a wing that just moved
/// (docs/ai.md#air-home-defence).
fn home_defence(
    world: &World,
    host: &dyn AiHost,
    wings: &[&AirWing],
    raids: &BTreeMap<u16, Raid>,
    base_load: &mut BTreeMap<u16, u64>,
    owner_bases: &[(u16, u64, (f32, f32))],
    orders: &mut Vec<AiJointOrder>,
) -> BTreeSet<u32> {
    let fighters: Vec<_> = wings.iter().copied().filter(|w| w.wing_type == AirWingType::Fighter).collect();
    let mut left = fighters.iter().map(|w| u64::from(w.count)).sum::<u64>() / HOME_DEFENCE_SHARE;
    let mut used = BTreeSet::new();
    let mut cover = BTreeMap::<u16, u64>::new();
    // An interceptor stays while its zone is raided, and through a pause shorter than the usual stay.
    for wing in fighters.iter().filter(|w| w.mission == AirMission::Interception) {
        if let Some(zone) = wing.target_zone
            && raids.get(&zone).is_some_and(|raid| raid.bombers > 0 || wing.days_in_zone < AIR_ZONE_MIN_STAY_DAYS)
            && host.air_mission_order_allowed(world, CountryId(wing.owner), wing.id, wing.mission, Some(zone))
        {
            *cover.entry(zone).or_default() += u64::from(wing.count);
            left = left.saturating_sub(u64::from(wing.count));
            used.insert(wing.id);
        }
    }
    let standby = |w: &AirWing| w.mission == AirMission::None;
    let mut ready: Vec<_> =
        fighters.into_iter().filter(|w| !used.contains(&w.id) && (standby(w) || w.days_in_zone >= AIR_ZONE_MIN_STAY_DAYS)).collect();
    ready.sort_by_key(|w| (!standby(w), w.id));
    let mut raided: Vec<_> = raids.iter().filter(|(_, raid)| raid.bombers > 0).collect();
    raided.sort_by_key(|&(&zone, raid)| (std::cmp::Reverse(raid.bombers), zone));
    let mission = AirMission::Interception;
    for (&zone, raid) in raided {
        for &wing in &ready {
            let planes = u64::from(wing.count);
            if cover.get(&zone).copied().unwrap_or(0) >= raid.bombers {
                break;
            }
            if used.contains(&wing.id) || (!standby(wing) && planes > left) {
                continue;
            }
            let order = AirWing { mission, target_zone: Some(zone), ..*wing };
            let Some(base) = air_base_for_objective(world, host, &order, &raid.capitals, base_load, owner_bases) else { continue };
            if !standby(wing) {
                left -= planes;
            }
            *cover.entry(zone).or_default() += planes;
            used.insert(wing.id);
            station(orders, base_load, wing, (zone, mission, base));
        }
    }
    used
}

impl AirPlan {
    /// Whether the plan still has work for `wing` in `zone`.
    fn wants(&self, wing: &AirWing, zone: u16) -> bool {
        self.priorities.contains_key(&zone) || wing.mission == AirMission::StrategicBombing && self.bombing.contains_key(&zone)
    }
}

/// The raid for a strategic bomber wing that no front can use: the zone with the most enemy
/// factories for each wing already sent there, among those it reaches from a base with room.
fn bombing_objective(
    world: &World,
    host: &dyn AiHost,
    wing: &AirWing,
    plan: &AirPlan,
    assigned: &BTreeMap<(u16, u8), u64>,
    base_load: &BTreeMap<u16, u64>,
    owner_bases: &[(u16, u64, (f32, f32))],
) -> Option<(u16, AirMission, u16)> {
    let share = |zone: u16, factories: u64| factories / (assigned.get(&(zone, wing.wing_type as u8)).copied().unwrap_or(0) + 1);
    let mut zones: Vec<_> = plan.bombing.iter().map(|(&z, row)| (share(z, row.factories), z, row)).collect();
    zones.sort_by_key(|&(factories, z, _)| (std::cmp::Reverse(factories), z));
    let mission = AirMission::StrategicBombing;
    zones.into_iter().find_map(|(_, zone, row)| {
        let raid = AirWing { mission, target_zone: Some(zone), ..*wing };
        air_base_for_objective(world, host, &raid, &row.capitals, base_load, owner_bases).map(|base| (zone, mission, base))
    })
}

fn air_orders(
    world: &World,
    host: &dyn AiHost,
    owner: CountryId,
    plan: &AirPlan,
    base_load: &mut BTreeMap<u16, u64>,
    watch: Option<&mut BTreeSet<u16>>,
) -> Vec<AiJointOrder> {
    let mut wings: Vec<_> = world
        .air
        .wings
        .iter()
        .filter(|w| {
            w.owner == owner
                && w.count > 0
                && w.wing_type != AirWingType::Transport
                && !world.naval.carrier_air_wings.iter().any(|r| r.wing == w.id && r.ship.is_some())
                && !host.raid_wing_busy(world, w.id)
                && !host.carrier_recovery_busy(world, w.id)
        })
        .collect();
    wings.sort_by_key(|w| w.id);
    // With no front to serve, only a wing that lost its base still needs an order.
    let homeless = |w: &AirWing| !host.is_air_base_of(world, w.base_state as usize, owner);
    if wings.is_empty()
        || (plan.priorities.is_empty() && plan.raids.is_empty() && plan.bombing.is_empty() && !wings.iter().any(|w| homeless(w)))
    {
        return Vec::new();
    }
    let owner_bases: Vec<(u16, u64, (f32, f32))> = (0..world.buildings.state_air_base.len())
        .filter_map(|base| {
            let level = world.buildings.state_air_base.get(base).copied().unwrap_or(0);
            if level == 0 || !host.is_air_base_of(world, base, owner) {
                return None;
            }
            let loc = host.air_base_location(world, base)?;
            let host_c = *world.controller.get(loc.province as usize)?;
            if host_c != owner && (host_c == NONE || !host.is_ally(world, owner, host_c)) {
                return None;
            }
            Some((aoww_types::cast::to_u16(base), level as u64 * 200, loc.position))
        })
        .collect();
    if let Some(watch) = watch {
        // An earlier move can free a base that was too full to select, or
        // change an origin's load even if it is no longer an eligible base.
        watch.extend(owner_bases.iter().map(|&(base, _, _)| base));
        watch.extend(wings.iter().map(|w| w.base_state));
    }
    // Complementary air roles can support the same lane without counting
    // a scout or a bomber as a fighter already covering it.
    let mut assigned = BTreeMap::<(u16, u8), u64>::new();
    let mut orders = Vec::new();
    let mut stayed = home_defence(world, host, &wings, &plan.raids, base_load, &owner_bases, &mut orders);
    // A wing that took its region less than `AIR_ZONE_MIN_STAY_DAYS` ago keeps it while the plan
    // still wants the region and the order stays legal: every move restarts the region-change
    // recovery that cuts its sorties (docs/ai.md#air-zone-stability).
    for wing in &wings {
        let Some(zone) = wing.target_zone else { continue };
        if !stayed.contains(&wing.id)
            && !matches!(wing.mission, AirMission::None | AirMission::Interception)
            && air_wing_keeps_region(wing.days_in_zone, plan.wants(wing, zone), || {
                host.air_mission_order_allowed(world, owner, wing.id, wing.mission, Some(zone))
            })
        {
            *assigned.entry((zone, wing.wing_type as u8)).or_default() += 1;
            stayed.insert(wing.id);
        }
    }
    for wing in wings {
        if stayed.contains(&wing.id) {
            continue;
        }
        let mut candidates: Vec<_> = plan
            .priorities
            .iter()
            .map(|(&z, &weight)| (weight / (assigned.get(&(z, wing.wing_type as u8)).copied().unwrap_or(0) + 1), z))
            .collect();
        candidates.sort_by_key(|&(weight, z)| (std::cmp::Reverse(weight), z));
        let mut chosen = None;
        'zones: for (_, zone) in candidates.into_iter().take(8) {
            let province_list = world.st.prov_air_zone.provinces(zone);
            let lane = plan.lanes.get(&zone);
            let corridor = plan
                .airborne
                .get(&zone)
                .filter(|_| wing.wing_type == AirWingType::Fighter)
                .map(|points| points.iter().copied().collect::<Vec<_>>());
            // A mixed region may contain two independent requests. A naval
            // objective requires real route coverage. Falling back to land
            // requires a real land objective, not just a nearby coastline.
            let first = if let Some(points) = &corridor {
                (false, points.as_slice())
            } else if let Some(points) = lane {
                (true, points.as_slice())
            } else {
                (province_list.iter().all(|&p| world.st.map.defs.get(p).is_some_and(|d| d.kind == ProvKind::Sea)), province_list)
            };
            let fallback = lane.and_then(|_| plan.land.get(&zone)).filter(|_| corridor.is_none()).map(|points| (false, points.as_slice()));
            for (sea, witnesses) in std::iter::once(first).chain(fallback) {
                let mission = match wing.wing_type {
                    AirWingType::Fighter => AirMission::AirSuperiority,
                    AirWingType::CAS if sea => AirMission::NavalStrike,
                    AirWingType::CAS => AirMission::CloseAirSupport,
                    AirWingType::Scout if sea => AirMission::NavalPatrol,
                    AirWingType::Scout => AirMission::Recon,
                    AirWingType::StrategicBomber if sea => AirMission::NavalStrike,
                    AirWingType::StrategicBomber => AirMission::StrategicBombing,
                    AirWingType::Transport => continue,
                };
                let current = AirWing { mission, target_zone: Some(zone), ..*wing };
                if let Some(base) = air_base_for_objective(world, host, &current, witnesses, base_load, &owner_bases) {
                    chosen = Some((zone, mission, base));
                    break 'zones;
                }
            }
        }
        if chosen.is_none() && wing.wing_type == AirWingType::StrategicBomber {
            chosen = bombing_objective(world, host, wing, plan, &assigned, base_load, &owner_bases);
        }
        let Some((zone, mission, base)) = chosen else {
            // A wing whose base was lost (captured, or no airfield) cannot fly at all: move it to the
            // nearest base of the country or an ally with room, whether or not a front wants it
            // (docs/ai.md#air-refuge-base).
            if !owner_bases.iter().any(|&(base, _, _)| base == wing.base_state)
                && let Some(base) = air_refuge_base(world, wing, base_load, &owner_bases)
            {
                let old = base_load.entry(wing.base_state).or_default();
                *old = old.saturating_sub(wing.count as u64);
                *base_load.entry(base).or_default() += wing.count as u64;
                orders.push(AiJointOrder::RebaseAirWing { owner, wing_id: wing.id, new_base_state: base });
            }
            continue;
        };
        *assigned.entry((zone, wing.wing_type as u8)).or_default() += 1;
        station(&mut orders, base_load, wing, (zone, mission, base));
    }
    orders
}

pub fn ai_joint_airport_available(w: &World, host: &dyn AiHost, wing: &AirWing) -> bool {
    host.carrier_aircraft_base_available(w, wing)
        && host.air_base_location(w, wing.base_state as usize).is_some_and(|base| {
            w.controller
                .get(base.province as usize)
                .is_some_and(|&host_c| host_c == wing.owner || host_c != NONE && host.is_ally(w, CountryId(wing.owner), host_c))
        })
}

/// A candidate assignment reads a snapshot of the shared airport slots.
/// Commit in country order only if every possible source and destination
/// still has its original load. A conflict discards the entire proposal.
struct AirProposal {
    orders: Vec<AiJointOrder>,
    loads: Vec<(u16, u64, u64)>,
}

impl AirProposal {
    fn preview(w: &World, host: &dyn AiHost, owner: CountryId, plan: &AirPlan, initial: &BTreeMap<u16, u64>) -> Self {
        let mut projected = initial.clone();
        let mut watched = BTreeSet::new();
        let orders = air_orders(w, host, owner, plan, &mut projected, Some(&mut watched));
        let loads = watched
            .into_iter()
            .map(|base| (base, initial.get(&base).copied().unwrap_or(0), projected.get(&base).copied().unwrap_or(0)))
            .collect();
        Self { orders, loads }
    }

    fn commit(self, current: &mut BTreeMap<u16, u64>) -> Option<Vec<AiJointOrder>> {
        if self.loads.iter().any(|&(base, before, _)| current.get(&base).copied().unwrap_or(0) != before) {
            return None;
        }
        for (base, before, after) in self.loads {
            if before != after {
                current.insert(base, after);
            }
        }
        Some(self.orders)
    }
}

/// Plans from both domains exist before tasking; actual sea/air presence
/// becomes effective only through the following normal hourly simulation.
pub fn ai_joint_operations(w: &mut World, host: &dyn AiHost) {
    let mut orders = Vec::new();
    let owners: Vec<_> = (0..aoww_types::cast::to_u16(w.st.n_countries))
        .filter(|&owner| {
            w.alive.get(owner as usize) == Some(&true)
                && !player_managed(w, owner as usize)
                && w.wars.any(owner)
                && w.st.ai_legacy.get(owner as usize).copied().unwrap_or(0) & AI_RULES_NAVAL == 0
        })
        .map(CountryId)
        .collect();
    // Indexed collection keeps country order. Only read-only planning can
    // overlap; shared capacity reservations below must see prior countries.
    if owners.is_empty() {
        return;
    }
    let parallel = owners.len() > 1 && rayon::current_num_threads() > 1 && host.independent_modifier_reads();
    let load = || {
        // Reserve physical airport slots across every country's deferred orders.
        // Rebuilding this projection per owner would double-book allied hosts.
        let _t = host.hot_profile_named("joint: air base load");
        ai_joint_air_base_load(w)
    };
    let (mut base_load, (known, fronts)) = if parallel {
        rayon::join(load, || rayon::join(|| lanes::known_lanes(w, host), || lanes::land_fronts(w, host)))
    } else {
        (load(), (lanes::known_lanes(w, host), lanes::land_fronts(w, host)))
    };
    let plan = |&owner: &CountryId| {
        let t = host.hot_profile_named("joint: sea priorities");
        let partners = ai_joint_partners(w, host, owner);
        let active = lanes::merge(&known, owner, &partners);
        let sea = sea_priorities(w, host, owner, &partners, active.sea);
        drop(t);
        let t = host.hot_profile_named("joint: naval orders");
        let naval = joint_orders(w, host, owner, &sea);
        drop(t);
        let t = host.hot_profile_named("joint: air priorities");
        let mut air = air_plan(w, host, &partners, &sea, active.air, &naval.surface, allied_fronts(&fronts, owner, &partners));
        air.raids = raided_zones(w, owner);
        air.bombing = bombing_zones(w, owner);
        drop(t);
        let preview = (parallel && !(air.priorities.is_empty() && air.raids.is_empty() && air.bombing.is_empty())).then(|| {
            let _t = host.hot_profile_named("joint: air orders");
            AirProposal::preview(w, host, owner, &air, &base_load)
        });
        (owner, air, naval.orders, preview)
    };
    let plans: Vec<_> = if parallel { owners.par_iter().with_min_len(2).map(plan).collect() } else { owners.iter().map(plan).collect() };
    for (owner, air, naval, preview) in plans {
        orders.extend(naval);
        let proposed = preview.is_some();
        let selected = preview.and_then(|candidate| candidate.commit(&mut base_load)).unwrap_or_else(|| {
            let _t = host.hot_profile_named(if proposed { "joint: replan shared base" } else { "joint: air orders" });
            air_orders(w, host, owner, &air, &mut base_load, None)
        });
        orders.extend(selected);
    }
    // Deferred AI orders are best-effort; earlier orders may consume capacity.
    let t = host.hot_profile_named("joint: apply commands");
    host.apply_joint_orders(w, &orders);
    drop(t);
}
