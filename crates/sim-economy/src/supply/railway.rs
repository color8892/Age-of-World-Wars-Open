//! Air supply delivery, railway damage/repair/build routing and hub motorisation.

use super::World;
use crate::EconomyHost;
use crate::hub_trucks::resize_hub_trucks;
use crate::supply::refresh_nuclear_supply;
use aoww_types::{CountryId, Pairs};
use aoww_world::{DISRUPTION_SCALE, HUB_MOTORIZATION_LEVELS, NONE, RAILWAY_SPILL_SCALE, province_has_core};

// railway_edge_index moved to aoww_world::LogisticsState

/// Actual air-supply sorties add province capacity for the configured lifetime.
/// Sources, allied recipients, unmet-need priority and saved flight deduplication
/// are implemented in air_transport.rs; the ground-flow calculation stays here.
pub fn deliver_air_supply(w: &mut World, host: &dyn EconomyHost) {
    host.deliver_persistent_air_supply(w);
}

/// Effective level of one segment. A fully damaged segment remains in
/// the graph at level zero so its repair project can restore it.
pub fn railway_edge_level(w: &World, a: u32, b: u32) -> u8 {
    w.logistics.railway_edge_index(a, b).and_then(|i| w.logistics.railway_levels.get(i)).copied().unwrap_or(0)
}

pub fn railway_edge_damage(w: &World, a: u32, b: u32) -> u8 {
    w.logistics.railway_edge_index(a, b).and_then(|i| w.logistics.railway_damage.get(i)).copied().unwrap_or(0)
}

/// Raise every segment of an explicit path once. Used by scripted instant
/// railways and by completed construction projects.
pub fn raise_railway_path(w: &mut World, path: &[u32], increment: u8) -> bool {
    let (mut econ, read) = crate::world_view::split(w);
    raise_railway_path_in(&mut econ, &read, path, increment)
}

pub fn raise_railway_path_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    path: &[u32],
    increment: u8,
) -> bool {
    let n = read.controller.len();
    if path.len() < 2
        || increment == 0
        || econ.logistics.railway_start.len() != n + 1
        || econ.logistics.railway_adj.len() != econ.logistics.railway_levels.len()
        || econ.logistics.railway_adj.len() != econ.logistics.railway_damage.len()
        || econ.logistics.railway_start.last().copied().unwrap_or(0) as usize != econ.logistics.railway_adj.len()
    {
        return false;
    }
    let mut path_edges = std::collections::BTreeSet::new();
    for pair in path.pairs() {
        let (a, b) = (pair[0] as usize, pair[1] as usize);
        if a >= n || b >= n || a == b || !read.st.is_land(a) || !read.st.is_land(b) || !read.st.map.neighbors(a).contains(&pair[1]) {
            return false;
        }
        path_edges.insert((pair[0].min(pair[1]), pair[0].max(pair[1])));
    }
    let max_level = read.st.defines.max_railway_level;

    // Every segment already exists: only levels change, so update them in
    // place instead of rebuilding the whole graph.
    let existing: Option<Vec<(usize, usize)>> = path_edges
        .iter()
        .map(|&(u, v)| Some((econ.logistics.railway_edge_index(u, v)?, econ.logistics.railway_edge_index(v, u)?)))
        .collect();
    if let Some(indexes) = existing {
        let mut changed = false;
        for (i, j) in indexes {
            let lvl = econ.logistics.railway_levels.get(i).copied().unwrap_or(0);
            let dmg = econ.logistics.railway_damage.get(i).copied().unwrap_or(0);
            let room = max_level.saturating_sub(lvl.saturating_add(dmg));
            let add = increment.min(room);
            if add > 0 {
                if let Some(slot) = econ.logistics.railway_levels.get_mut(i) {
                    *slot += add;
                }
                if let Some(slot) = econ.logistics.railway_levels.get_mut(j) {
                    *slot += add;
                }
                changed = true;
            }
        }
        return changed;
    }

    let mut edges = std::collections::BTreeMap::<(u32, u32), (u8, u8)>::new();
    for u in 0..n {
        let start = econ.logistics.railway_start.get(u).copied().unwrap_or(0) as usize;
        let end = econ.logistics.railway_start.get(u + 1).copied().unwrap_or(0) as usize;
        for index in start..end {
            let Some(&v_u32) = econ.logistics.railway_adj.get(index) else { continue };
            let v = v_u32 as usize;
            if v < n && u < v {
                let lvl = econ.logistics.railway_levels.get(index).copied().unwrap_or(0);
                let dmg = econ.logistics.railway_damage.get(index).copied().unwrap_or(0);
                edges.insert((aoww_types::cast::to_u32(u), v_u32), (lvl, dmg));
            }
        }
    }
    let mut changed = false;
    for edge in path_edges {
        let (live, damaged) = edges.entry(edge).or_insert((0, 0));
        let room = max_level.saturating_sub(live.saturating_add(*damaged));
        let add = increment.min(room);
        *live += add;
        changed |= add > 0;
    }
    if !changed {
        return false;
    }
    let mut directed = std::collections::BTreeMap::<(u32, u32), (u8, u8)>::new();
    for ((u, v), levels) in edges {
        directed.insert((u, v), levels);
        directed.insert((v, u), levels);
    }
    let mut starts = vec![0u32; n + 1];
    for &(u, _) in directed.keys() {
        if let Some(slot) = starts.get_mut(u as usize + 1) {
            *slot += 1;
        }
    }
    for province in 0..n {
        let prev = starts.get(province).copied().unwrap_or(0);
        if let Some(slot) = starts.get_mut(province + 1) {
            *slot += prev;
        }
    }
    let mut adjacent = Vec::with_capacity(directed.len());
    let mut levels = Vec::with_capacity(directed.len());
    let mut damage = Vec::with_capacity(directed.len());
    for (&(_, v), &(level, damaged)) in &directed {
        adjacent.push(v);
        levels.push(level);
        damage.push(damaged);
    }
    econ.logistics.railway_start = starts;
    econ.logistics.railway_adj = adjacent;
    econ.logistics.railway_levels = levels;
    econ.logistics.railway_damage = damage;
    true
}

/// A player or its eligible overlord may build through intact land held
/// by one territory owner. Cross-country border segments need separate
/// ownership rules and are not offered by the construction picker.
pub fn railway_build_allowed(w: &World, host: &dyn EconomyHost, builder: u16, province: u32, territory_owner: u16) -> bool {
    let p = province as usize;
    let Some(&state) = w.st.state_for_province.get(p) else { return false };
    !state.is_none()
        && w.st.is_land(p)
        && w.state_owner.get(state.index()).copied() == Some(aoww_types::CountryId(territory_owner))
        && w.controller.get(p).copied() == Some(aoww_types::CountryId(territory_owner))
        && host.master_build_allowed(w, aoww_types::CountryId(builder), state.raw())
}

/// Shortest valid land route between the two clicked provinces.
pub fn railway_build_route(w: &World, host: &dyn EconomyHost, builder: u16, start: u32, target: u32) -> Option<Vec<u32>> {
    let n = w.controller.len();
    let (a, b) = (start as usize, target as usize);
    if a >= n || b >= n || a == b {
        return None;
    }
    let &territory_owner = w.controller.get(a)?;
    if territory_owner == NONE
        || !railway_build_allowed(w, host, builder, start, territory_owner.raw())
        || !railway_build_allowed(w, host, builder, target, territory_owner.raw())
    {
        return None;
    }
    let mut previous = vec![u32::MAX; n];
    let mut queue = std::collections::VecDeque::new();
    if let Some(slot) = previous.get_mut(a) {
        *slot = start;
    }
    queue.push_back(start);
    while let Some(u) = queue.pop_front() {
        if u == target {
            break;
        }
        for &v in w.st.map.neighbors(u as usize) {
            if previous.get(v as usize).copied() == Some(u32::MAX)
                && railway_build_allowed(w, host, builder, v, territory_owner.raw())
                && let Some(slot) = previous.get_mut(v as usize)
            {
                *slot = u;
                queue.push_back(v);
            }
        }
    }
    if previous.get(b).copied() == Some(u32::MAX) {
        return None;
    }
    let mut path = vec![target];
    while *path.last()? != start {
        let prev = previous.get(*path.last()? as usize).copied().unwrap_or(u32::MAX);
        path.push(prev);
    }
    path.reverse();
    Some(path)
}

pub fn railway_queueable_levels(w: &World, host: &dyn EconomyHost, builder: u16, a: u32, b: u32) -> u8 {
    let n = w.controller.len();
    let ctrl_a = w.controller.get(a as usize).copied().unwrap_or(aoww_types::CountryId::NONE);
    if a as usize >= n
        || b as usize >= n
        || a == b
        || !w.st.map.neighbors(a as usize).contains(&b)
        || ctrl_a == NONE
        || !railway_build_allowed(w, host, builder, a, ctrl_a.raw())
        || !railway_build_allowed(w, host, builder, b, ctrl_a.raw())
    {
        return 0;
    }
    let queued = w.production.build_queue.get(builder as usize).map_or(0, |queue| {
        queue
            .iter()
            .filter(|p| {
                p.kind == aoww_country::ai::BuildingKind::Railway
                    && !p.repair
                    && ((p.province == a && p.target_province == b) || (p.province == b && p.target_province == a))
            })
            .count()
    });
    let hard = w.st.defines.max_railway_level as i32;
    let limit = [a, b]
        .into_iter()
        .filter_map(|p| {
            aoww_world::state_of_province(w, p)
                .map(|state| crate::catalog_buildings::catalog_building_limit(w, host, state, p, "rail_way", hard))
        })
        .min()
        .unwrap_or(0);
    aoww_types::cast::to_u8(
        usize::try_from(limit)
            .unwrap_or(0)
            .saturating_sub(railway_edge_level(w, a, b) as usize + railway_edge_damage(w, a, b) as usize + queued),
    )
}

/// Apply the vanilla post-capture railway lockout before today's supply
/// calculation. The controller snapshot also catches scripted transfers.
pub fn tick_railway_conversion_cooldowns(w: &mut World, host: &dyn EconomyHost) {
    let normal = w.st.defines.railway_conversion_cooldown;
    let core = w.st.defines.railway_conversion_cooldown_core;
    let civil = w.st.defines.railway_conversion_cooldown_civilwar;
    for p in 0..w.controller.len() {
        let Some(cd) = w.logistics.railway_conversion_cooldown.get_mut(p) else { continue };
        *cd = cd.saturating_sub(1);
        let previous = w.logistics.railway_controller_snapshot.get(p).copied().unwrap_or(NONE);
        let current = w.controller.get(p).copied().unwrap_or(aoww_types::CountryId::NONE);
        if previous == current {
            continue;
        }
        if previous != NONE && current != NONE && current.index() < w.st.n_countries && w.wars.at_war(previous, current.raw()) {
            // Native civil-war duration is known; its precedence over
            // core conversion is not. Keep the existing core branch.
            let duration = if province_has_core(w, current, p) {
                core
            } else if host.civil_war_between(w, previous, current.raw()).is_some() {
                civil
            } else {
                normal
            };
            if let Some(cd_mut) = w.logistics.railway_conversion_cooldown.get_mut(p) {
                *cd_mut = (*cd_mut).max(duration);
            }
        }
        if let Some(snap) = w.logistics.railway_controller_snapshot.get_mut(p) {
            *snap = current.raw();
        }
    }
}

/// Supply nodes recover the vanilla daily amount of accumulated disruption.
pub fn tick_supply_disruption<P: crate::supply::distribution::SupplyProfiler>(w: &mut World, _host: &dyn EconomyHost) {
    aoww_logistics::supply::recover_supply_disruption(
        &mut w.logistics.supply_disruption,
        w.st.defines.supply_disruption_daily_recovery,
        DISRUPTION_SCALE,
    );
}

/// Changes a hub's motorization level. Each level costs half the original
/// full-motorization truck amount; lowering it refunds those trucks.
pub fn set_hub_motorization<P: crate::supply::distribution::SupplyProfiler>(
    w: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    province: u32,
    level: u8,
) {
    if crate::hub_trucks::hub_motorization_check(w, host, owner, province, level).is_err() {
        return;
    }
    let c = owner.index();
    let p = province as usize;
    if c >= w.equipment.stockpiles.len() || w.controller.get(p).copied() != Some(owner) || aoww_world::supply_hub_level(w, province) == 0 {
        return;
    }
    let level = level.min(HUB_MOTORIZATION_LEVELS);
    if !resize_hub_trucks(w, owner, province, level) {
        return;
    }
    if let Some(slot) = w.logistics.hub_motorization.get_mut(p) {
        *slot = level;
    }
    if let Some(slot) = w.logistics.hub_motorization_owner.get_mut(p) {
        *slot = if level > 0 { owner.raw() } else { NONE };
    }
    refresh_nuclear_supply::<P>(w, host);
}

/// Damage and repair update both directed copies of the physical track.
/// Supply reads the effective level on its next daily recalculation.
pub fn damage_railway_edge<P: crate::supply::distribution::SupplyProfiler>(w: &mut World, _host: &dyn EconomyHost, a: u32, b: u32) -> bool {
    let (Some(i), Some(j)) = (w.logistics.railway_edge_index(a, b), w.logistics.railway_edge_index(b, a)) else {
        return false;
    };
    if w.logistics.railway_levels.get(i).copied().unwrap_or(0) == 0
        || w.logistics.railway_levels.get(i) != w.logistics.railway_levels.get(j)
        || w.logistics.railway_damage.get(i).is_none()
        || w.logistics.railway_damage.get(i) != w.logistics.railway_damage.get(j)
    {
        return false;
    }
    if let Some(slot) = w.logistics.railway_levels.get_mut(i) {
        *slot -= 1;
    }
    if let Some(slot) = w.logistics.railway_levels.get_mut(j) {
        *slot -= 1;
    }
    if let Some(slot) = w.logistics.railway_damage.get_mut(i) {
        *slot += 1;
    }
    if let Some(slot) = w.logistics.railway_damage.get_mut(j) {
        *slot += 1;
    }
    true
}

/// Apply the vanilla fraction of logistics-strike train damage to a
/// controlled railway segment in the selected state. The small fractional
/// amount is accumulated per state so repeated strikes eventually damage
/// a level without rounding every individual strike up to a full level.
pub fn spill_logistics_railway_damage<P: crate::supply::distribution::SupplyProfiler>(
    w: &mut World,
    host: &dyn EconomyHost,
    state_idx: usize,
    owner: CountryId,
    day: u32,
    zone: usize,
    train_damage_micro: u64,
) {
    let Some(state) = w.st.states.get(state_idx) else { return };
    let mut segments = Vec::new();
    for &a in &state.provinces {
        let ai = a as usize;
        if w.controller.get(ai).copied() != Some(owner) {
            continue;
        }
        let (Some(&start), Some(&end)) = (w.logistics.railway_start.get(ai), w.logistics.railway_start.get(ai + 1)) else {
            continue;
        };
        if start > end || end as usize > w.logistics.railway_adj.len() {
            continue;
        }
        for i in start as usize..end as usize {
            let Some(&b) = w.logistics.railway_adj.get(i) else { continue };
            if a >= b
                || w.controller.get(b as usize).copied() != Some(owner)
                || w.logistics.railway_levels.get(i).copied().unwrap_or(0) == 0
            {
                continue;
            }
            let Some(reverse) = w.logistics.railway_edge_index(b, a) else { continue };
            if w.logistics.railway_levels.get(i) != w.logistics.railway_levels.get(reverse)
                || w.logistics.railway_damage.get(i) != w.logistics.railway_damage.get(reverse)
            {
                continue;
            }
            segments.push((a, b));
        }
    }
    if segments.is_empty() || state_idx >= w.logistics.railway_spill_carry.len() {
        return;
    }

    let spill = aoww_types::cast::f64_to_u64(
        (train_damage_micro as f64 * f64::from(w.st.defines.air_logistics_railway_damage_spill_factor)).round().clamp(0.0, u64::MAX as f64),
    );
    let mut carry = w.logistics.railway_spill_carry.get(state_idx).copied().unwrap_or(0).saturating_add(spill);
    let offset = (day as usize + zone) % segments.len();
    for step in 0..segments.len() {
        let Some(&(a, b)) = segments.get((offset + step) % segments.len()) else { break };
        while carry >= RAILWAY_SPILL_SCALE {
            if !damage_railway_edge::<P>(w, host, a, b) {
                break;
            }
            carry -= RAILWAY_SPILL_SCALE;
        }
        if carry < RAILWAY_SPILL_SCALE {
            break;
        }
    }
    if let Some(slot) = w.logistics.railway_spill_carry.get_mut(state_idx) {
        *slot = carry % RAILWAY_SPILL_SCALE;
    }
}

pub fn repair_railway_edge(w: &mut World, a: u32, b: u32) -> bool {
    let (mut econ, _) = crate::world_view::split(w);
    repair_railway_edge_in(&mut econ, a, b)
}

pub fn repair_railway_edge_in(econ: &mut crate::world_view::EconomyMut<'_>, a: u32, b: u32) -> bool {
    let (Some(i), Some(j)) = (econ.logistics.railway_edge_index(a, b), econ.logistics.railway_edge_index(b, a)) else {
        return false;
    };
    if econ.logistics.railway_damage.get(i).copied().unwrap_or(0) == 0
        || econ.logistics.railway_damage.get(i) != econ.logistics.railway_damage.get(j)
        || econ.logistics.railway_levels.get(i).is_none()
        || econ.logistics.railway_levels.get(i) != econ.logistics.railway_levels.get(j)
    {
        return false;
    }
    if let Some(slot) = econ.logistics.railway_damage.get_mut(i) {
        *slot -= 1;
    }
    if let Some(slot) = econ.logistics.railway_damage.get_mut(j) {
        *slot -= 1;
    }
    if let Some(slot) = econ.logistics.railway_levels.get_mut(i) {
        *slot += 1;
    }
    if let Some(slot) = econ.logistics.railway_levels.get_mut(j) {
        *slot += 1;
    }
    true
}

/// Each damaged physical segment once, only when both endpoints remain
/// owned and controlled by this country. The caller can use the first
/// endpoint's state for its construction queue entry.
pub fn repairable_railway_segments(w: &World, host: &dyn EconomyHost, owner: CountryId) -> Vec<(u32, u32, u32, u8)> {
    let mut segments = Vec::new();
    for a in 0..w.controller.len() {
        if !crate::supply::railway::railway_build_allowed(w, host, owner.raw(), aoww_types::cast::to_u32(a), owner.raw()) {
            continue;
        }
        let start = w.logistics.railway_start.get(a).copied().unwrap_or(0) as usize;
        let end = w.logistics.railway_start.get(a + 1).copied().unwrap_or(0) as usize;
        for i in start..end {
            let Some(&b) = w.logistics.railway_adj.get(i) else { continue };
            let dmg = w.logistics.railway_damage.get(i).copied().unwrap_or(0);
            let a_u32 = aoww_types::cast::to_u32(a);
            if a_u32 < b && dmg > 0 && crate::supply::railway::railway_build_allowed(w, host, owner.raw(), b, owner.raw()) {
                let state = w.st.state_for_province.get(a).copied().unwrap_or(aoww_types::StateId::NONE).raw();
                segments.push((state, a_u32, b, dmg));
            }
        }
    }
    segments
}
