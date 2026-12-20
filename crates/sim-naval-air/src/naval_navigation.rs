//! Saved fleet navigation over a real physical province route (v165).
use crate::NavalAirHost;
use crate::naval_admiral_traits::naval_ship_trait_modifiers;
use crate::naval_construction::designs::ServiceDesignCache;
use crate::naval_hold::{prepare_fleet_hold_navigation, prune_naval_hold_orders};
use aoww_data::map::{MapData, ProvKind};
use aoww_navy::naval_ship_runtime::{FleetId, ShipId, ShipStatus};
use aoww_navy::naval_ships::{NavalSpeedTraits, movement_speed};
use aoww_types::{CountryId, NONE};
use aoww_world::World;
use aoww_world::types::{Fleet, NavalMission};
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub use aoww_navy::naval_navigation::{FleetNavigation, NavalNavigationRuntime};

pub fn reconcile_naval_navigation(w: &mut World) {
    let rows = &w.naval.navigation_runtime.fleets;
    // The ordinary hour has the same roster, runtime identities and titles.
    // Any discrepancy requires the full capture/deletion reconciliation.
    let aligned = rows.len() == w.naval.fleet_registry.fleets.len()
        && rows.iter().zip(&w.naval.fleet_registry.fleets).all(|(row, order)| {
            row.owner == order.owner
                && w.alive.get(row.owner as usize) == Some(&true)
                && w.naval.fleets.get(&order.id) == Some(&FleetId(row.fleet))
                && w.naval.runtime.fleet(FleetId(row.fleet)).is_some_and(|f| f.owner == row.owner)
        });
    if !rows.is_empty() && !aligned {
        let mut live_fleets = HashSet::with_capacity(w.naval.fleets.len());
        live_fleets.extend(
            w.naval
                .fleet_registry
                .fleets
                .iter()
                .filter(|f| w.alive.get(f.owner as usize) == Some(&true))
                .filter_map(|f| w.naval.fleets.get(&f.id).map(|id| (id.0, f.owner))),
        );
        w.naval.navigation_runtime.fleets.retain_mut(|row| {
            let id = FleetId(row.fleet);
            let Some(real) = w.naval.runtime.fleet(id) else {
                return false;
            };
            if w.alive.get(real.owner as usize) != Some(&true) || !live_fleets.contains(&(row.fleet, real.owner)) {
                return false;
            }
            // An extant empty formation retains its last observed cursor until
            // deletion. It cannot move, produce presence or draw fuel without
            // actual hulls, but may be the physical target of an immediate join.
            // Capturing a live fleet changes title, not its physical location.
            row.owner = real.owner;
            true
        });
    }
    prune_naval_hold_orders(w);
}

pub fn naval_fleet_province(w: &World, fleet: FleetId) -> Option<u32> {
    w.naval
        .navigation_runtime
        .fleets
        .binary_search_by_key(&fleet.0, |f| f.fleet)
        .ok()
        .and_then(|i| w.naval.navigation_runtime.fleets.get(i).and_then(|f| f.province()))
}

pub fn naval_order_zone(w: &World, fleet: &Fleet) -> Option<u16> {
    if let Some(&id) = w.naval.fleets.get(&fleet.id) { runtime_order_zone(w, id) } else { fleet.target_zone }
}

pub(crate) fn runtime_order_zone(w: &World, id: FleetId) -> Option<u16> {
    let p = naval_fleet_province(w, id)? as usize;
    (w.st.map.defs.get(p)?.kind == ProvKind::Sea).then(|| w.st.prov_sea_zone.get(p).copied()).flatten().filter(|&z| z != NONE)
}

pub fn naval_effective_ship_speed(w: &World, host: &dyn NavalAirHost, id: u64, province: u32) -> f64 {
    naval_effective_ship_speed_with(
        w,
        host,
        id,
        province,
        |id| naval_ship_trait_modifiers(w, host, id),
        |id| crate::repair_ship_fuel::naval_ship_fuel_ratio(w, host, id),
    )
}

pub fn naval_effective_ship_speed_with(
    w: &World,
    _host: &dyn NavalAirHost,
    id: u64,
    province: u32,
    traits: impl FnOnce(u64) -> BTreeMap<String, f32>,
    ratio: impl FnOnce(u64) -> Option<u16>,
) -> f64 {
    let Some(ship) = w.naval.runtime.ship(ShipId(id)) else { return 0.0 };
    // Custom readers can observe order, including a subsequently invalid fit.
    let modifiers =
        w.countries.country_mods.get(CountryId(ship.owner).index()).map(|m| (m, NavalSpeedTraits::read(&traits(id)), ratio(id)));
    let Ok(design) = crate::naval_construction::designs::shared_service_design(w, ship) else { return 0.0 };
    speed_from_design(w, id, province, &design, modifiers)
}

/// A speed pass ends before payments or changes to crews, fleets or leaders.
/// Ship-specific equipment and weather are still applied for each movement.
pub(crate) struct SpeedInputs {
    fuel: crate::repair_ship_fuel::NavalFuelRatioMemo,
    traits: std::collections::HashMap<(u16, u64), NavalSpeedTraits>,
}

impl SpeedInputs {
    pub(crate) fn new(host: &dyn NavalAirHost) -> Self {
        Self { fuel: crate::repair_ship_fuel::NavalFuelRatioMemo::new(host), traits: Default::default() }
    }

    pub(crate) fn read(&mut self, w: &World, host: &dyn NavalAirHost, id: u64, province: u32, designs: &mut ServiceDesignCache) -> f64 {
        let Some(ship) = w.naval.runtime.ship(ShipId(id)) else { return 0.0 };
        let Ok(design) = designs.get_or_insert_with(ship, || crate::naval_construction::designs::shared_service_design(w, ship)) else {
            return 0.0;
        };
        let modifiers = w.countries.country_mods.get(CountryId(ship.owner).index()).map(|m| {
            let traits = match ship.fleet {
                Some(fleet) => *self
                    .traits
                    .entry((ship.owner, fleet.0))
                    .or_insert_with(|| NavalSpeedTraits::read(&naval_ship_trait_modifiers(w, host, id))),
                None => Default::default(),
            };
            (m, traits, self.fuel.ship_with_design(w, host, ship, design))
        });
        speed_from_design(w, id, province, design, modifiers)
    }
}

fn speed_from_design(
    w: &World,
    id: u64,
    province: u32,
    design: &aoww_navy::naval_ship_catalog::ResolvedDesign,
    modifiers: Option<(&aoww_data::modifiers::CountryMods, NavalSpeedTraits, Option<u16>)>,
) -> f64 {
    let mut stats = design.stats.clone();
    if let Some(snapshot) = w.naval.equipment_snapshots.get(&id) {
        stats.apply_movement_equipment_bonus(|key| snapshot.bonus(key));
    }
    let fuel = modifiers.and_then(|(m, traits, fuel)| {
        traits.apply(&mut stats, m);
        fuel
    });
    let weather = match w.state_grid.weather.get(province as usize).copied().unwrap_or_default() {
        aoww_types::WeatherCondition::MonsoonRain => w.st.defines.naval_rain_weather,
        aoww_types::WeatherCondition::DeepSnow => w.st.defines.naval_blizzard_weather,
        _ => Default::default(),
    };
    let speed = movement_speed(&stats, fuel, w.st.defines.supply_routing.navy_out_of_fuel_speed_factor, weather);
    let speed = f64::from(speed) * crate::naval_support::naval_support_crew_ratio(w, id);
    if speed.is_finite() { speed.max(0.0) } else { 0.0 }
}

fn sailing_members(w: &World, id: FleetId, fleet_owner: u16, ships: &mut Vec<u64>) {
    ships.clear();
    if let Some(rt) = w.naval.runtime.fleet(id) {
        for &sid in &rt.members {
            if let Some(s) = w.naval.runtime.ship(ShipId(sid))
                && s.fleet == Some(id)
                && s.owner == fleet_owner
                && s.status == ShipStatus::Available
                && s.hp > 0.0
                && !crate::naval_condition::naval_ship_in_chase(w, s.id.0)
            {
                ships.push(s.id.0);
            }
        }
    }
}

// Mirror naval_ship_parent's first match, including a first task force
// without a parent. The registry and hierarchy are fixed for this call.
#[derive(Default)]
struct MovementParents(std::sync::OnceLock<std::collections::HashMap<(u16, u64), Option<u32>>>);

impl MovementParents {
    fn traits(&self, w: &World, host: &dyn NavalAirHost, id: u64) -> NavalSpeedTraits {
        let Some(ship) = w.naval.runtime.ship(ShipId(id)) else { return Default::default() };
        let Some(fleet) = ship.fleet else { return Default::default() };
        let parents = self.0.get_or_init(|| {
            let mut by_task = std::collections::HashMap::new();
            for parent in &w.naval.organization.parents {
                for &tf in &parent.taskforces {
                    by_task.entry(tf).or_insert(parent.id);
                }
            }
            let mut result = std::collections::HashMap::with_capacity(w.naval.fleets.len());
            for tf in &w.naval.fleet_registry.fleets {
                if let Some(rt) = w.naval.fleets.get(&tf.id) {
                    result.entry((tf.owner, rt.0)).or_insert_with(|| by_task.get(&tf.id).copied());
                }
            }
            result
        });
        let parent = parents.get(&(ship.owner, fleet.0)).copied().flatten();
        debug_assert_eq!(parent, crate::naval_admiral_skills::naval_ship_parent(w, host, id).map(|p| p.1));
        parent
            .and_then(|p| crate::naval_admiral_traits::naval_parent_trait_modifiers(w, CountryId(ship.owner), p))
            .map(|r| NavalSpeedTraits::read(&r.modifiers))
            .unwrap_or_default()
    }
}

fn fleet_speed(
    w: &World,
    host: &dyn NavalAirHost,
    ships: &[u64],
    from: u32,
    designs: &mut ServiceDesignCache,
    fuel_ratios: &mut crate::repair_ship_fuel::NavalFuelRatioMemo,
    parents: &MovementParents,
) -> f64 {
    // Every ship here shares (owner, runtime fleet), hence one taskforce
    // parent and one trait set; nothing writes World inside this map.
    let mut fleet_traits = None;
    // Within one fleet (same owner and traits, same sea province) a ship's speed reads only its
    // hull and variant, its fuel ratio and its support-crew ratio, unless it carries its own
    // equipment snapshot: ships alike in those share one computation.
    let mut speed_memo: Vec<(&str, Option<&(String, String)>, Option<u16>, u64, f64)> = Vec::new();
    ships
        .iter()
        .map(|&ship| {
            let Some(s) = w.naval.runtime.ship(ShipId(ship)) else { return 0.0 };
            let Ok(design) = designs.get_or_insert_with(s, || crate::naval_construction::designs::shared_service_design(w, s)) else {
                return 0.0;
            };
            let fuel_ratio = fuel_ratios.ship_with_design(w, host, s, design);
            let mut compute = || {
                let modifiers = w
                    .countries
                    .country_mods
                    .get(CountryId(s.owner).index())
                    .map(|m| (m, *fleet_traits.get_or_insert_with(|| parents.traits(w, host, ship)), fuel_ratio));
                speed_from_design(w, ship, from, design, modifiers)
            };
            if w.naval.equipment_snapshots.contains_key(&ship) {
                return compute();
            }
            let key = (s.hull.as_str(), s.variant.as_ref(), fuel_ratio, crate::naval_support::naval_support_crew_ratio(w, ship).to_bits());
            if let Some(&(.., known)) = speed_memo.iter().find(|m| (m.0, m.1, m.2, m.3) == key) {
                debug_assert_eq!(known.to_bits(), compute().to_bits());
                return known;
            }
            let speed = compute();
            speed_memo.push((key.0, key.1, key.2, key.3, speed));
            speed
        })
        .reduce(f64::min)
        .unwrap_or(0.0)
}

// Only continuing voyages have a known origin and a guaranteed next leg.
// Registry order, hold orders, routing and mine records stay on the caller.
fn continuing_speeds(
    w: &World,
    host: &dyn NavalAirHost,
    rows: &[FleetNavigation],
    hour: u64,
    combat: &BTreeSet<u32>,
    refitting: &HashSet<u32>,
    parents: &MovementParents,
) -> Vec<Option<(Vec<u64>, f64)>> {
    use rayon::prelude::*;
    let fleets = &w.naval.fleet_registry.fleets;
    let workers = rayon::current_num_threads().min(8);
    if workers < 2
        || !aoww_types::parallel::NAVAL_ROUTE_FLEETS.open(fleets.len())
        || !host.independent_modifier_reads()
        || host.cache_mode_bypassed()
    {
        return Vec::new();
    }
    let mut work = Vec::new();
    for (index, f) in fleets.iter().enumerate() {
        let Some(&id) = w.naval.fleets.get(&f.id) else { continue };
        let row = rows
            .get(index)
            .filter(|r| r.fleet == id.0)
            .or_else(|| rows.binary_search_by_key(&id.0, |r| r.fleet).ok().and_then(|i| rows.get(i)));
        let Some(row) = row else { continue };
        if row.last_hour < hour
            && row.route.get(row.leg as usize + 1).is_some()
            && w.alive.get(f.owner as usize) == Some(&true)
            && !w.naval.hold_orders.contains_key(&f.id)
            && !combat.contains(&f.id)
            && !refitting.contains(&f.id)
        {
            work.push((index, id, f.owner, row.province().unwrap_or(f.base_prov)));
        }
    }
    if work.len() < 16 {
        return Vec::new();
    }
    let _profile = host.hot_profile_named("nav continuing speeds");
    // A normal roster has about 150 fleets and only some are underway.
    // Leave spare batches for uneven fleet sizes while sharing local caches.
    let batches: Vec<_> = work
        .par_chunks(work.len().div_ceil(workers * 2).max(4))
        .map(|batch| {
            let _worker = host.hot_profile_named("nav continuing workers");
            let mut designs = ServiceDesignCache::default();
            let mut fuel = crate::repair_ship_fuel::NavalFuelRatioMemo::new(host);
            batch
                .iter()
                .map(|&(index, id, owner, from)| {
                    let mut members = Vec::new();
                    sailing_members(w, id, owner, &mut members);
                    let speed = fleet_speed(w, host, &members, from, &mut designs, &mut fuel, parents);
                    (index, members, speed)
                })
                .collect::<Vec<_>>()
        })
        .collect();
    let mut prepared = vec![None; fleets.len()];
    for (index, members, speed) in batches.into_iter().flatten() {
        if let Some(slot) = prepared.get_mut(index) {
            *slot = Some((members, speed));
        }
    }
    prepared
}

/// Physical movement uses the slowest live participating ship. A mission
/// change waits for the current route endpoint rather than teleporting an
/// interpolated ship to a new route origin. Movement does not grant output.
pub fn advance_naval_navigation(w: &mut World, host: &dyn NavalAirHost, hour: u64) {
    advance_naval_navigation_checked(w, host, hour);
}

fn naval_navigation_hour_settled(w: &World, hour: u64, combat_fleets: &BTreeSet<u32>, refitting: &HashSet<u32>) -> bool {
    if !combat_fleets.is_empty() || !w.naval.fuel_activity.iter().any(|r| r.hour >= hour) {
        return false;
    }
    let rows = &w.naval.navigation_runtime.fleets;
    for fleet in &w.naval.fleet_registry.fleets {
        let Some(&id) = w.naval.fleets.get(&fleet.id) else {
            return false;
        };
        if refitting.contains(&fleet.id) || w.alive.get(fleet.owner as usize) != Some(&true) {
            continue;
        }
        match rows.binary_search_by_key(&id.0, |r| r.fleet) {
            Ok(i) if rows.get(i).is_some_and(|r| r.last_hour >= hour) => {}
            _ => return false,
        }
    }
    true
}

/// Returns whether navigation or fuel state may have been changed.
pub fn advance_naval_navigation_checked(w: &mut World, host: &dyn NavalAirHost, hour: u64) -> bool {
    reconcile_naval_navigation(w);
    let combat_fleets: BTreeSet<_> = if w.naval.engagements.is_empty() { BTreeSet::new() } else { host.naval_combat_fleets(w, hour) };
    let refitting: HashSet<_> = w.naval.refit_voyages.values().map(|v| v.fleet).collect();
    if naval_navigation_hour_settled(w, hour, &combat_fleets, &refitting) {
        return false;
    }
    let mut rows = std::mem::take(&mut w.naval.navigation_runtime.fleets);
    let parents = MovementParents::default();
    let mut prepared = continuing_speeds(w, host, &rows, hour, &combat_fleets, &refitting, &parents);
    let mut ships = Vec::new();
    let mut designs = ServiceDesignCache::default();
    let mut fuel_ratios = crate::repair_ship_fuel::NavalFuelRatioMemo::new(host);
    // Only the static target lists are shared. Route permissions are
    // evaluated for each owner at the original point in the hour.
    let mut zone_targets = BTreeMap::new();
    let mut moved_fleets = BTreeSet::new();
    let mut any_advanced = false;
    let n_fleets = w.naval.fleet_registry.fleets.len();
    for fi in 0..n_fleets {
        let Some((fleet_id, fleet_owner, fleet_base_prov, fleet_mission, fleet_target_zone)) =
            w.naval.fleet_registry.fleets.get(fi).map(|f| (f.id, f.owner, f.base_prov, f.mission, f.target_zone))
        else {
            continue;
        };
        // Refit detachments move once, after their rendezvous targets.
        if refitting.contains(&fleet_id) {
            continue;
        }
        if w.alive.get(fleet_owner as usize) != Some(&true) {
            continue;
        }
        let Some(&id) = w.naval.fleets.get(&fleet_id) else {
            continue;
        };
        let position =
            if rows.get(fi).is_some_and(|row| row.fleet == id.0) { Ok(fi) } else { rows.binary_search_by_key(&id.0, |r| r.fleet) };
        let i = match position {
            Ok(i) => i,
            Err(i) => {
                rows.insert(
                    i,
                    FleetNavigation {
                        fleet: id.0,
                        owner: fleet_owner,
                        last_hour: hour,
                        route: vec![fleet_base_prov],
                        ..Default::default()
                    },
                );
                any_advanced = true;
                i
            }
        };
        let Some(r) = rows.get_mut(i) else {
            continue;
        };
        if r.last_hour >= hour {
            continue;
        }
        any_advanced = true;
        let from = r.province().unwrap_or(fleet_base_prov);
        let elapsed = hour - r.last_hour;
        r.last_hour = hour;
        let explicit_hold = prepare_fleet_hold_navigation(w, host, fleet_id, fleet_owner, r);
        if explicit_hold && w.naval.hold_orders.get(&fleet_id).is_some_and(|o| o.stay || o.port.is_none()) {
            continue;
        }
        // An actual combat hour consumes navigation time without sailing.
        if combat_fleets.contains(&fleet_id) {
            continue;
        }
        let destination = if fleet_mission == NavalMission::Hold { None } else { fleet_target_zone };
        let will_replan = !explicit_hold
            && r.leg as usize + 1 == r.route.len()
            && (destination != r.destination_zone || destination.is_none() && from != fleet_base_prov);
        if !will_replan && r.route.get(r.leg as usize + 1).is_none() {
            continue;
        }
        let prepared_speed = if let Some(Some((members, speed))) = prepared.get_mut(fi) {
            std::mem::swap(&mut ships, members);
            Some(*speed)
        } else {
            sailing_members(w, id, fleet_owner, &mut ships);
            None
        };
        if ships.is_empty() {
            continue;
        }
        if will_replan {
            let _route = host.hot_profile_named("nav new route");
            let targets: &[u32] = if let Some(zone) = destination {
                zone_targets.entry(zone).or_insert_with(|| {
                    w.st.prov_sea_zone
                        .provinces(zone)
                        .iter()
                        .copied()
                        .filter(|&p| w.st.map.defs.get(p).is_some_and(|d| d.kind == ProvKind::Sea))
                        .map(aoww_types::cast::to_u32)
                        .collect::<Vec<_>>()
                })
            } else {
                std::slice::from_ref(&fleet_base_prov)
            };
            if let Some((provinces, _)) = crate::sea_access::find_sea_navigation(w, host, CountryId(fleet_owner), from, targets, true) {
                r.route = provinces;
                r.leg = 0;
                r.progress_mm = 0;
                r.destination_zone = destination;
            }
        }
        // Speed only feeds the remaining legs: a fleet at its route end does not move.
        if r.route.get(r.leg as usize + 1).is_none() {
            continue;
        }
        let speed = prepared_speed.unwrap_or_else(|| fleet_speed(w, host, &ships, from, &mut designs, &mut fuel_ratios, &parents));
        // Actual map edges are metres; native ship speed is knots. This
        // unit conversion is distinct from mission production frequency.
        let mut work = aoww_types::cast::f64_to_u64((speed * 1_852_000.0 * elapsed as f64).round().clamp(0.0, u64::MAX as f64));
        while let Some(&to) = r.route.get(r.leg as usize + 1) {
            let Some(&from) = r.route.get(r.leg as usize) else {
                break;
            };
            if !crate::sea_access::sea_edge_allowed(w, host, CountryId(fleet_owner), from, to, true) {
                break;
            }
            let Some(offset) = w.st.map.neighbors(from as usize).iter().position(|&p| p == to) else {
                break;
            };
            let Some(length) =
                w.st.map
                    .adj_start
                    .get(from as usize)
                    .and_then(|&start| w.st.map.adj_len_m.get(start as usize + offset))
                    .map(|&len| len.max(1) as u64 * 1000)
            else {
                break;
            };
            let remaining = length.saturating_sub(r.progress_mm);
            if work.min(remaining) > 0 {
                moved_fleets.insert(fleet_id);
                for &ship in &ships {
                    crate::naval_mines::record_naval_mine_movement(w, ship, CountryId(fleet_owner), hour, from, to);
                }
            }
            if work < remaining {
                r.progress_mm += work;
                break;
            }
            work -= remaining;
            r.progress_mm = 0;
            r.leg += 1;
        }
        // Explicit replans may revisit the entered edge's old origin.
        // Drop traversed prefixes so only the current physical suffix is
        // retained, and the one permitted prefix repeat cannot become a loop.
        if r.leg > 0 && (explicit_hold || r.route.iter().collect::<BTreeSet<_>>().len() != r.route.len()) {
            r.route.drain(..r.leg as usize);
            r.leg = 0;
        }
    }
    w.naval.navigation_runtime.fleets = rows;
    let skip_fuel = !any_advanced
        && combat_fleets.is_empty()
        && w.naval.fuel_activity.iter().any(|r| r.hour >= hour)
        && w.naval.fleet_registry.fleets.iter().all(|f| w.naval.fleets.contains_key(&f.id));
    if !skip_fuel {
        host.naval_navigation_settle_fuel(w, hour, &moved_fleets);
    }
    any_advanced || !skip_fuel
}

pub fn validate_naval_navigation_runtime(w: &World) -> bool {
    validate_navigation_runtime(&w.naval.navigation_runtime, &w.st.map, w.st.n_countries, w.st.num_sea_zones, w.day as u64 * 24 + 24)
        && w.naval.navigation_runtime.fleets.iter().all(|f| {
            w.naval.runtime.fleet(FleetId(f.fleet)).is_some_and(|real| real.owner == f.owner)
                && w.naval.fleets.values().any(|id| id.0 == f.fleet)
        })
}

fn validate_navigation_runtime(runtime: &NavalNavigationRuntime, map: &MapData, countries: usize, zones: usize, now: u64) -> bool {
    runtime.fleets.windows(2).all(|f| matches!(f, [a, b] if a.fleet < b.fleet))
        && runtime.fleets.iter().all(|f| {
            (f.owner as usize) < countries
                && f.last_hour <= now
                && f.destination_zone.is_none_or(|z| (z as usize) < zones)
                && (aoww_world::sea_paths::valid_navigation(map, &f.route)
                    || (f.leg == 0
                        && f.progress_mm > 0
                        && f.route.len() >= 2
                        && f.route.get(..2).is_some_and(|s| aoww_world::sea_paths::valid_navigation(map, s))
                        && f.route.get(1..).is_some_and(|s| aoww_world::sea_paths::valid_navigation(map, s))))
                && (f.leg as usize) < f.route.len()
                && (if let Some(&next) = f.route.get(f.leg as usize + 1) {
                    f.route.get(f.leg as usize).is_some_and(|&p| {
                        let p = p as usize;
                        map.neighbors(p)
                            .iter()
                            .position(|&q| q == next)
                            .and_then(|offset| map.adj_start.get(p).and_then(|&start| map.adj_len_m.get(start as usize + offset)))
                            .is_some_and(|&length| f.progress_mm < length.max(1) as u64 * 1000)
                    })
                } else {
                    f.progress_mm == 0
                })
        })
}
