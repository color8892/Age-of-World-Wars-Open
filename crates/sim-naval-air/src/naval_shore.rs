//! Real local shore firepower, frozen after naval work and before land combat.
//! No anonymous national ship-count estimate, supremacy proxy or borrowed
//! admiral is a physical source. Full trait composition/collateral is pending.
use crate::NavalAirHost;
use aoww_data::defines::ShoreBombardmentRules;
use aoww_data::map::{MapData, ProvKind};
use aoww_navy::naval_navigation::FleetNavigation;
use aoww_navy::naval_ship_catalog::ShipRole;
use aoww_navy::naval_ship_combat::CombatShip;
use aoww_navy::naval_ship_runtime::{ShipId, ShipStatus};
use aoww_world::World;
use aoww_world::types::NavalMission;
use aoww_world::wars::Wars;
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Debug, Default)]
pub struct NavalShoreSource {
    pub ship: u64,
    pub owner: u16,
    pub fleet: u32,
    pub province: u32,
    pub heavy: f32,
    pub light: f32,
    pub power: f64,
}

#[derive(Clone, Debug, Default)]
pub struct NavalShoreSnapshot {
    pub sources: Vec<NavalShoreSource>,
}

impl NavalShoreSnapshot {
    pub fn penalty(&self, map: &MapData, wars: &Wars, province: u32, victim: u16, opponents: &[u16], rules: &ShoreBombardmentRules) -> f32 {
        if map.defs.get(province as usize).is_none_or(|d| d.kind != ProvKind::Land) || opponents.is_empty() {
            return 0.0;
        }
        let mut total = 0.0;
        for s in &self.sources {
            // A three-way hostile navy cannot be attributed to either side.
            // This exclusion is a stated engine policy, not a native tie rule.
            if !wars.at_war(s.owner, victim) || opponents.iter().any(|&c| wars.at_war(s.owner, c)) {
                continue;
            }
            if map.neighbors(province as usize).contains(&s.province) {
                total += s.power;
            }
        }
        aoww_types::cast::f64_to_f32(total.clamp(0.0, rules.cap))
    }
}

fn valid_navigation_fleet(f: &FleetNavigation, map: &MapData, countries: usize, zones: usize, now: u64) -> bool {
    (f.owner as usize) < countries
        && f.last_hour <= now
        && f.destination_zone.is_none_or(|z| (z as usize) < zones)
        && (aoww_world::sea_paths::valid_navigation(map, &f.route)
            || (f.leg == 0
                && f.progress_mm > 0
                && f.route.len() >= 2
                && f.route.get(..2).is_some_and(|head| aoww_world::sea_paths::valid_navigation(map, head))
                && f.route.get(1..).is_some_and(|tail| aoww_world::sea_paths::valid_navigation(map, tail))))
        && (f.leg as usize) < f.route.len()
        && (if let Some(&next) = f.route.get(f.leg as usize + 1)
            && let Some(&cur) = f.route.get(f.leg as usize)
        {
            let p = cur as usize;
            map.neighbors(p)
                .iter()
                .position(|&q| q == next)
                .and_then(|offset| map.adj_start.get(p).and_then(|&start| map.adj_len_m.get(start as usize + offset)))
                .is_some_and(|&length| f.progress_mm < length.max(1) as u64 * 1000)
        } else {
            f.progress_mm == 0
        })
}

pub fn naval_shore_snapshot(w: &World, host: &dyn NavalAirHost, hour: u64) -> NavalShoreSnapshot {
    naval_shore_snapshot_inner(w, host, hour, false)
}

/// Same sources as `naval_shore_snapshot` minus fleets in sea provinces without a land neighbour:
/// `NavalShoreSnapshot::penalty` only counts sources adjacent to the battle's land province, so the
/// dropped sources can never change a result (the front may grow inside a batch, so no front filter).
pub fn naval_shore_snapshot_coastal(w: &World, host: &dyn NavalAirHost, hour: u64) -> NavalShoreSnapshot {
    naval_shore_snapshot_inner(w, host, hour, true)
}

fn naval_shore_snapshot_inner(world: &World, host: &dyn NavalAirHost, hour: u64, coastal_only: bool) -> NavalShoreSnapshot {
    if world.naval.fleet_registry.fleets.is_empty() || world.naval.navigation_runtime.fleets.is_empty() {
        return NavalShoreSnapshot { sources: Vec::new() };
    }
    let nav_fleets = &world.naval.navigation_runtime.fleets;
    let nav_sorted = nav_fleets.windows(2).all(|w| matches!(w, [a, b] if a.fleet < b.fleet));
    let fleets = world
        .naval
        .fleet_registry
        .fleets
        .iter()
        .filter(|f| {
            matches!(f.mission, NavalMission::Hold | NavalMission::NavalInvasionSupport)
                && world.alive.get(f.owner as usize) == Some(&true)
                && !crate::naval_refit_voyages::refit_fleet_locked(world, f.id)
        })
        .filter_map(|f| {
            let &id = world.naval.fleets.get(&f.id)?;
            world.naval.runtime.fleet(id).filter(|real| real.owner == f.owner)?;
            let row = if nav_sorted {
                nav_fleets
                    .binary_search_by_key(&id.0, |r| r.fleet)
                    .ok()
                    .and_then(|idx| nav_fleets.get(idx))
                    .filter(|r| r.owner == f.owner && r.last_hour <= hour)?
            } else {
                nav_fleets.iter().find(|r| r.fleet == id.0 && r.owner == f.owner && r.last_hour <= hour)?
            };
            let province = row.province()?;
            if world.st.map.defs.get(province as usize)?.kind != ProvKind::Sea {
                return None;
            }
            if coastal_only
                && !world
                    .st
                    .map
                    .neighbors(province as usize)
                    .iter()
                    .any(|&q| world.st.map.defs.get(q as usize).is_some_and(|d| d.kind == ProvKind::Land))
            {
                return None;
            }
            if !valid_navigation_fleet(row, &world.st.map, world.st.n_countries, world.st.num_sea_zones, hour) {
                return None;
            }
            Some((id, (f.id, f.owner, province)))
        })
        .collect::<BTreeMap<_, _>>();
    if fleets.is_empty() {
        return NavalShoreSnapshot { sources: Vec::new() };
    }
    let busy_work_ships: HashSet<u64> = world.naval.work.iter().filter(|w| w.status != "completed").filter_map(|w| w.ship).collect();
    let mut designs = crate::naval_support::NavalSupportBatchCache::new(world);
    let mut pending_ships = Vec::new();
    let mut pending_meta = Vec::new();
    let mut combats = Vec::new();
    for (&fleet_id, &(fleet, owner, province)) in &fleets {
        let Some(real) = world.naval.runtime.fleet(fleet_id) else {
            continue;
        };
        for &ship_id in &real.members {
            let Some(ship) = world.naval.runtime.ship(ShipId(ship_id)) else {
                continue;
            };
            if ship.status != ShipStatus::Available
                || ship.fleet != Some(fleet_id)
                || ship.owner != owner
                || !ship.hp.is_finite()
                || ship.hp <= 0.0
                || !matches!(ship.role, ShipRole::Capital | ShipRole::Screen)
                || busy_work_ships.contains(&ship.id.0)
                || crate::naval_condition::naval_ship_in_chase(world, ship.id.0)
                || host.raid_ship_busy(world, ship.id.0)
                || world.naval.repair_returns.contains_key(&ship.id.0)
                || world.naval.refit_voyages.contains_key(&ship.id.0)
                || world.naval.transfer_voyages.contains_key(&ship.id.0)
            {
                continue;
            }
            let Ok(design) = designs.service_design(world, host, ship) else {
                continue;
            };
            let mut combat = CombatShip::from_shared_design(ship, &world.st.naval_catalog, design);
            if let Some(equipment) = world.naval.equipment_snapshots.get(&ship.id.0) {
                combat.stats.apply_equipment_bonus(&equipment.combined_bonus());
            }
            pending_ships.push(ship);
            pending_meta.push((ship.id.0, owner, fleet, province));
            combats.push(combat);
        }
    }
    if !combats.is_empty() {
        let mut index = crate::naval_ships::NavalLiveStatsIndex::new(world);
        let mut fuel = crate::repair_ship_fuel::NavalFuelRatioMemo::new(host);
        for (ship, combat) in pending_ships.iter().zip(combats.iter_mut()) {
            crate::naval_ships::naval_country_modifiers_with_index(world, host, &mut index, ship, combat, |id| fuel.ship(world, host, id));
        }
    }
    let mut sources = Vec::new();
    for ((ship_id, owner, fleet, province), combat) in pending_meta.into_iter().zip(combats) {
        let (heavy, light) = (combat.stats.hg_attack, combat.stats.lg_attack);
        let Some(power) = world.st.defines.naval_shore.power(heavy, light).filter(|&v| v > 0.0) else {
            continue;
        };
        sources.push(NavalShoreSource { ship: ship_id, owner, fleet, province, heavy, light, power });
    }
    sources.sort_by_key(|s| s.ship);
    NavalShoreSnapshot { sources }
}

pub fn naval_shore_hourly_work(w: &World) -> bool {
    // Cheap scheduling guard also observes a Hold fleet still travelling.
    // Actual eligibility/power is recomputed after this hour's navigation.
    let mut eligible_fleets = HashSet::new();
    for f in &w.naval.fleet_registry.fleets {
        if f.mission == NavalMission::Hold
            && w.alive.get(f.owner as usize) == Some(&true)
            && let Some(&id) = w.naval.fleets.get(&f.id)
        {
            eligible_fleets.insert(id.0);
        }
    }
    if eligible_fleets.is_empty() {
        return false;
    }
    let mut nav_ok_fleets = HashSet::new();
    for r in &w.naval.navigation_runtime.fleets {
        if eligible_fleets.contains(&r.fleet)
            && (r.province().is_some_and(|p| w.st.map.defs.get(p as usize).is_some_and(|d| d.kind == ProvKind::Sea))
                || r.route.get(r.leg as usize + 1).is_some())
        {
            nav_ok_fleets.insert(r.fleet);
        }
    }
    if nav_ok_fleets.is_empty() {
        return false;
    }
    w.naval.runtime.active_ships().any(|s| {
        s.fleet.is_some_and(|id| nav_ok_fleets.contains(&id.0))
            && s.status == ShipStatus::Available
            && s.hp > 0.0
            && matches!(s.role, ShipRole::Capital | ShipRole::Screen)
    })
}
