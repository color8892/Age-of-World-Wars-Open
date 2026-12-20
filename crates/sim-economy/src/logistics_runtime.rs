//! Persistent province logistics construction and route-qualified equipment delivery.
use crate::EconomyHost;
use crate::supply::railway::railway_edge_level;
use aoww_country::ai::{BuildingKind, Project};
use aoww_data::defines::Defines;
use aoww_types::{CountryId, NONE};
pub use aoww_world::state::logistics_runtime::LogisticsBuilding;
use aoww_world::types::Division;
use aoww_world::{Bin, FULL, World};
use rayon::prelude::{IntoParallelRefIterator, ParallelIterator};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap};

// Nonnegative finite f64 bit patterns sort by numeric value. Keeping integer leg
// counts avoids path-dependent floating-point additions during the rail search.
pub type ReinforcementLeg = (u64, u32, u32, u64, u32, u32);
pub fn reinforcement_leg(rail: u32, sea: u32, distance_m: u64, source: u32, target: u32, d: &Defines) -> ReinforcementLeg {
    let days = rail as f64 * d.reinforce_rail_days as f64 + sea as f64 * d.reinforce_naval_days as f64;
    (if days == 0.0 { 0 } else { days.to_bits() }, rail, sea, distance_m, source, target)
}

pub use aoww_world::{built_naval_base_level, built_supply_hub_level};
/// Includes newly constructed ports, including damaged ports retained for repair.
pub fn naval_base_provinces(w: &World) -> Vec<u32> {
    let mut ports = w.st.naval_base_provinces.clone();
    ports.extend(w.logistics.logistics_buildings.iter().filter(|v| v.naval_extra > 0).map(|v| v.province));
    ports.sort_unstable();
    ports.dedup();
    ports
}

pub fn complete_logistics_building(w: &mut World, host: &dyn EconomyHost, c: u16, p: Project) -> bool {
    let q = p.province as usize;
    let s = p.state as usize;
    if !w.st.states.get(s).is_some_and(|v| v.provinces.contains(&p.province))
        || !w.st.land.get(q).copied().unwrap_or(false)
        || !host.master_build_allowed(w, CountryId(c), p.state)
        || !w.controller.get(q).is_some_and(|&owner| owner == c || Some(owner) == w.state_owner.get(s).copied())
    {
        return false;
    }
    let available = match p.kind {
        BuildingKind::NavalBase => w.st.map.defs.get(q).is_some_and(|d| d.coastal) && built_naval_base_level(w, p.province) < 10,
        BuildingKind::SupplyHub => built_supply_hub_level(w, p.province) == 0,
        _ => false,
    };
    if !available {
        return false;
    }
    let i = match w.logistics.logistics_buildings.binary_search_by_key(&p.province, |v| v.province) {
        Ok(i) => i,
        Err(i) => {
            w.logistics.logistics_buildings.insert(i, LogisticsBuilding { province: p.province, ..Default::default() });
            i
        }
    };
    if let Some(slot) = w.logistics.logistics_buildings.get_mut(i) {
        if p.kind == BuildingKind::NavalBase {
            slot.naval_extra += 1;
        } else {
            slot.hub_extra = 1;
        }
    }
    host.refresh_nuclear_supply(w);
    true
}

/// Delivery speed after `days` of travel: 1 at the capital, falling linearly
/// to `REINFORCEMENT_DELIVERY_SPEED_MIN` at the longest travel.
pub fn reinforcement_speed(days: f32, d: &Defines) -> f64 {
    let max = d.reinforce_max_days.max(f32::MIN_POSITIVE) as f64;
    1.0 - (1.0 - d.reinforce_delivery_min as f64) * (days as f64 / max).clamp(0.0, 1.0)
}

/// Local province supply cannot deliver equipment from an isolated national stockpile.
/// Present supply coverage scales the engine's existing daily reinforcement
/// rate. Native batch timing/speed and equipment-to-rail freight conversion
/// are unresolved; this route gate does not implement those formulas.
pub fn equipment_delivery_ratio(w: &World, host: &dyn EconomyHost, d: &Division) -> u16 {
    equipment_delivery_ratio_with_reach(w, host, d, &host.airport_fuel_reach(w))
}

pub fn equipment_delivery_ratio_with_reach(w: &World, host: &dyn EconomyHost, d: &Division, reach: &[bool]) -> u16 {
    if d.strength <= 0 || aoww_world::shared_reads::division_at_sea(&w.logistics.transit.sailings, d.id) {
        return 0;
    }
    let Some(&holder) = w.controller.get(d.loc as usize) else {
        return 0;
    };
    let belligerent = host.volunteer_belligerent(w, d);
    if holder != belligerent && (holder == NONE || !aoww_world::is_ally(w, belligerent, holder.raw())) {
        return 0;
    }
    if !reach.get(d.loc as usize).copied().unwrap_or(false) {
        return 0;
    }
    w.logistics.supply_ratio.get(d.loc as usize).copied().unwrap_or(0).min(1000)
}

pub fn equipment_delivery_ratios(w: &World, host: &dyn EconomyHost) -> HashMap<u32, u16> {
    let needing: Vec<&Division> = w
        .divisions
        .iter()
        .filter(|d| {
            !aoww_world::shared_reads::division_at_sea(&w.logistics.transit.sailings, d.id)
                && !aoww_world::shared_reads::division_in_airborne_transit(&w.air.airborne_runtime.flights, d.id)
                && d.supply_lack < 1000
                && (d.strength < FULL || w.equipment.equipment_deficits.contains_key(&d.id))
        })
        .collect();
    if needing.is_empty() {
        return HashMap::new();
    }
    let reach = host.airport_fuel_reach(w);
    let sea = host.funded_sea_supply_routes(w);
    let owners: Vec<u16> = needing.iter().map(|d| host.volunteer_belligerent(w, d)).collect::<BTreeSet<_>>().into_iter().collect();
    // Independent read-only searches; the map is keyed, so the order of completion does not matter.
    let routes: BTreeMap<u16, Vec<f32>> =
        owners.par_iter().map(|&c| (c, reinforcement_route_days_with_sea(w, host, CountryId(c), &sea))).collect();
    let d = &w.st.defines;
    needing
        .into_iter()
        .map(|div| {
            let ratio = equipment_delivery_ratio_with_reach(w, host, div, &reach);
            let days = routes
                .get(&host.volunteer_belligerent(w, div))
                .and_then(|r| r.get(div.loc as usize))
                .copied()
                .unwrap_or(d.reinforce_max_days);
            let speed = reinforcement_speed(days, d);
            (div.id, aoww_types::cast::f64_to_u16((f64::from(ratio) * speed).floor().clamp(0.0, 1000.0)))
        })
        .collect()
}

/// Engine rule (docs/economy-supply.md#reinforcement-distance): days a
/// reinforcement travels to each province: railway provinces from the
/// capital to a supply hub, then truck provinces from the hub, through
/// land `owner` or its allies control. Domestic routes retain their previous
/// priority. Disconnected land may use a currently funded sea-supply voyage,
/// then receiving railways and the last truck leg. No separate freight is
/// reserved: availability still comes from the live supply projection.
pub fn reinforcement_route_days(w: &World, host: &dyn EconomyHost, owner: CountryId) -> Vec<f32> {
    reinforcement_route_days_with_sea(w, host, owner, &host.funded_sea_supply_routes(w))
}

pub fn reinforcement_route_days_with_sea(
    w: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    sea: &[(CountryId, u32, u32, u32, u64, u32)],
) -> Vec<f32> {
    let d = &w.st.defines;
    let n = w.controller.len();
    let mut days = vec![d.reinforce_max_days; n];
    let Some(&capital) = w.capital.get(owner.index()) else {
        return days;
    };
    let capital = capital.index();
    if capital >= n {
        return days;
    }
    let friendly = |p: usize| {
        w.st.land.get(p).copied().unwrap_or(false)
            && w.controller.get(p).is_some_and(|&c| c == owner || (c != NONE && aoww_world::is_ally(w, owner.raw(), c.raw())))
    };
    if !friendly(capital) {
        return days;
    }
    // Railway hops from the capital.
    let mut rail = vec![u32::MAX; n];
    if let Some(slot) = rail.get_mut(capital) {
        *slot = 0;
    }
    let mut queue = std::collections::VecDeque::from([capital]);
    while let Some(p) = queue.pop_front() {
        let rail_p = rail.get(p).copied().unwrap_or(u32::MAX);
        for &q in w.st.map.neighbors(p) {
            let q = q as usize;
            if rail.get(q).copied() != Some(u32::MAX)
                || !friendly(q)
                || railway_edge_level(w, aoww_types::cast::to_u32(p), aoww_types::cast::to_u32(q)) == 0
            {
                continue;
            }
            if let Some(slot) = rail.get_mut(q) {
                *slot = rail_p + 1;
            }
            queue.push_back(q);
        }
    }
    // Truck hops from the rail-connected hubs (and the capital), level by
    // level so a province takes the shortest railway leg among its nearest hubs.
    let mut truck = vec![u32::MAX; n];
    let mut leg = vec![u32::MAX; n];
    let mut frontier: Vec<usize> = (0..n)
        .filter(|&p| {
            rail.get(p).copied() != Some(u32::MAX)
                && (p == capital || aoww_world::helpers::supply_hub_level(w, aoww_types::cast::to_u32(p)) > 0)
        })
        .collect();
    for &p in &frontier {
        if let Some(slot) = truck.get_mut(p) {
            *slot = 0;
        }
        if let Some(rp) = rail.get(p).copied()
            && let Some(slot) = leg.get_mut(p)
        {
            *slot = rp;
        }
    }
    let mut level = 0u32;
    while !frontier.is_empty() {
        frontier.sort_by_key(|&p| (leg.get(p).copied().unwrap_or(u32::MAX), p));
        let mut next = Vec::new();
        for &p in &frontier {
            let leg_p = leg.get(p).copied().unwrap_or(u32::MAX);
            for &q in w.st.map.neighbors(p) {
                let q = q as usize;
                if truck.get(q).copied() != Some(u32::MAX) || !friendly(q) {
                    continue;
                }
                if let Some(slot) = truck.get_mut(q) {
                    *slot = level + 1;
                }
                if let Some(slot) = leg.get_mut(q) {
                    *slot = leg_p;
                }
                next.push(q);
            }
        }
        frontier = next;
        level += 1;
    }
    for p in 0..n {
        if let (Some(&t), Some(&l)) = (truck.get(p), leg.get(p))
            && t != u32::MAX
            && let Some(slot) = days.get_mut(p)
        {
            *slot = (l as f32 * d.reinforce_rail_days + t as f32 * d.reinforce_truck_days).min(d.reinforce_max_days);
        }
    }
    if !sea.iter().any(|&(r_owner, _, _, _, _, cap)| r_owner == owner && cap > 0) {
        return days;
    }
    // Overseas freight uses the same live rail-capacity gate as its
    // funded supply voyage. A built but fully damaged track may retain
    // RAILWAY_MIN_FLOW; an absent track or conversion cooldown cannot.
    // Keep the older active-level-only domestic rule unchanged above.
    let mut export_rail = vec![u32::MAX; n];
    if let Some(slot) = export_rail.get_mut(capital) {
        *slot = 0;
    }
    let mut export_queue = std::collections::VecDeque::from([capital]);
    while let Some(p) = export_queue.pop_front() {
        let export_p = export_rail.get(p).copied().unwrap_or(u32::MAX);
        for &q in w.st.map.neighbors(p) {
            let q = q as usize;
            if export_rail.get(q).copied() != Some(u32::MAX)
                || !friendly(q)
                || host.supply_edge_capacity100(w, aoww_types::cast::to_u32(p), aoww_types::cast::to_u32(q)) == 0
            {
                continue;
            }
            if let Some(slot) = export_rail.get_mut(q) {
                *slot = export_p + 1;
            }
            export_queue.push_back(q);
        }
    }
    // The sea ledger already checked current hulls, passage, blockade,
    // export rail capacity and both ports. Only voyages whose export port
    // is still on the capital's physical railway can carry replacements.
    let mut overseas = vec![None::<ReinforcementLeg>; n];
    let mut queue = BinaryHeap::new();
    let mut landings = BTreeSet::new();
    for &(_r_owner, r_source, r_target, r_sea_zones, r_distance_m, _r_cap) in sea.iter().filter(|r| r.0 == owner && r.5 > 0) {
        let source = r_source as usize;
        let target = r_target as usize;
        let Some(&src_rail) = export_rail.get(source) else {
            continue;
        };
        if target >= n || src_rail == u32::MAX || !friendly(target) {
            continue;
        }
        let label = reinforcement_leg(src_rail, r_sea_zones, r_distance_m, r_source, r_target, d);
        landings.insert(target);
        if overseas.get(target).is_some_and(|o| o.is_none_or(|old| label < old)) {
            if let Some(slot) = overseas.get_mut(target) {
                *slot = Some(label);
            }
            queue.push(Reverse((label, target)));
        }
    }
    while let Some(Reverse((label, p))) = queue.pop() {
        if overseas.get(p).copied().flatten() != Some(label) {
            continue;
        }
        for &q in w.st.map.neighbors(p) {
            let q = q as usize;
            if !friendly(q) || host.supply_edge_capacity100(w, aoww_types::cast::to_u32(p), aoww_types::cast::to_u32(q)) == 0 {
                continue;
            }
            let next = reinforcement_leg(label.1.saturating_add(1), label.2, label.3, label.4, label.5, d);
            if overseas.get(q).is_some_and(|o| o.is_none_or(|old| next < old)) {
                if let Some(slot) = overseas.get_mut(q) {
                    *slot = Some(next);
                }
                queue.push(Reverse((next, q)));
            }
        }
    }
    // As with domestic routing, the nearest final hub wins. Long-distance
    // time, railway/sea leg counts, sea distance and stable port identities
    // break equal-hop ties.
    let mut last_mile = vec![u32::MAX; n];
    let mut last_leg = vec![None::<ReinforcementLeg>; n];
    let mut frontier: Vec<usize> = (0..n)
        .filter(|&p| {
            overseas.get(p).copied().flatten().is_some()
                && (landings.contains(&p) || aoww_world::helpers::supply_hub_level(w, aoww_types::cast::to_u32(p)) > 0)
        })
        .collect();
    for &p in &frontier {
        if let Some(slot) = last_mile.get_mut(p) {
            *slot = 0;
        }
        if let Some(ov) = overseas.get(p).copied()
            && let Some(slot) = last_leg.get_mut(p)
        {
            *slot = ov;
        }
    }
    let mut level = 0u32;
    while !frontier.is_empty() {
        frontier.sort_by_key(|&p| (last_leg.get(p).copied().flatten(), p));
        let mut next = Vec::new();
        for &p in &frontier {
            let ll_p = last_leg.get(p).copied().flatten();
            for &q in w.st.map.neighbors(p) {
                let q = q as usize;
                if last_mile.get(q).copied() != Some(u32::MAX) || !friendly(q) {
                    continue;
                }
                if let Some(slot) = last_mile.get_mut(q) {
                    *slot = level + 1;
                }
                if let Some(slot) = last_leg.get_mut(q) {
                    *slot = ll_p;
                }
                next.push(q);
            }
        }
        frontier = next;
        level += 1;
    }
    for p in 0..n {
        if truck.get(p).copied() == Some(u32::MAX)
            && let Some(Some(label)) = last_leg.get(p)
            && let Some(&lm) = last_mile.get(p)
            && let Some(slot) = days.get_mut(p)
        {
            *slot = aoww_types::cast::f64_to_f32(
                (f64::from_bits(label.0) + f64::from(lm) * f64::from(d.reinforce_truck_days)).min(f64::from(d.reinforce_max_days)),
            );
        }
    }
    days
}

pub fn state_logistics_buildings(w: &mut World, b: &mut Bin) {
    let (mut econ, read) = crate::world_view::split(w);
    state_logistics_buildings_in(&mut econ, &read, b)
}

pub fn state_logistics_buildings_in(econ: &mut crate::world_view::EconomyMut<'_>, read: &crate::world_view::EconomyRead<'_>, b: &mut Bin) {
    b.vec(&mut econ.logistics.logistics_buildings);
    if b.is_err() {
        return;
    }
    let mut previous = None;
    for v in &econ.logistics.logistics_buildings {
        let p = v.province as usize;
        if previous.is_some_and(|old| old >= v.province)
            || !read.st.land.get(p).copied().unwrap_or(false)
            || v.naval_extra == 0 && v.hub_extra == 0
            || v.hub_extra > 1
            || v.naval_extra > 0
                && (!read.st.map.defs.get(p).is_some_and(|d| d.coastal)
                    || v.naval_extra as u16 + read.st.naval_bases.get(p).copied().unwrap_or(0) as u16 > 10)
            || v.hub_extra > 0 && read.st.hub.get(p).copied().unwrap_or(false)
        {
            b.fail("invalid dynamic logistics building");
            return;
        }
        previous = Some(v.province);
    }
}
