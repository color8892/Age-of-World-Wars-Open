//! Pure parallel land-rail supply solver, independent of `World`.
use aoww_types::CountryId;
use rayon::iter::IntoParallelIterator;
use rayon::iter::ParallelIterator;
use std::cell::RefCell;

const HUB_MOTORIZATION_LEVELS: u8 = 2;
const RAIL_NONE: u8 = 0;
const RAIL_LAND: u8 = 1;
const NONE: u16 = u16::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RailLogisticsBuilding {
    pub province: u32,
    pub naval_extra: u8,
    pub hub_extra: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RailNuclearDamageKind {
    NavalBase,
    SupplyHub,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RailNuclearDamage {
    pub province: u32,
    pub kind: RailNuclearDamageKind,
    pub levels: u16,
}

#[derive(PartialEq, Eq)]
pub struct RailInputs {
    pub n_countries: usize,
    pub output_lengths: [usize; 3],
    pub controller: Vec<CountryId>,
    pub capital: Vec<u32>,
    pub alive: Vec<bool>,
    pub capital_capacity: Vec<u32>,
    pub overlord: Vec<Option<u16>>,
    pub faction_leader: Vec<Option<u16>>,
    pub railway_start: Vec<u32>,
    pub railway_adj: Vec<u32>,
    pub railway_levels: Vec<u8>,
    pub railway_damage: Vec<u8>,
    pub railway_conversion_cooldown: Vec<u16>,
    pub train_stockpiles: Vec<i64>,
    pub st_naval_bases: Vec<u8>,
    pub st_hub: Vec<bool>,
    pub logistics_buildings: Vec<RailLogisticsBuilding>,
    pub nuclear_building_damage: Vec<RailNuclearDamage>,
    pub hub_motorization: Vec<u8>,
    pub hub_motorization_owner: Vec<u16>,
    pub hub_truck_allocations: Vec<(u32, u16, i64)>,
    // Only capital neighbors are read by this solver. Capture the actual lists
    // each call, so unique Arc in-place map edits also invalidate correctly.
    pub capital_neighbors: Vec<Vec<u32>>,
    pub rules: [u32; 13],
    pub max_railway_level: u8,
}

struct RailRules {
    railway_base_flow: f32,
    railway_flow_per_level: f32,
    railway_flow_penalty_per_damaged: f32,
    railway_min_flow: f32,
    node_initial_supply_flow: f32,
    node_flow_bonus_per_rail_level: f32,
    supply_points_per_train: f32,
    num_railways_train_factor: f32,
    min_train_requirement: f32,
    min_train_supply_factor: f32,
    supply_hub_full_motorization_truck_cost: f32,
    supply_hub_motorization_marginal_effect_decay: f32,
    supply_hub_full_motorization_bonus: f32,
    max_railway_level: u8,
}

impl RailRules {
    fn from_inputs(i: &RailInputs) -> Self {
        Self {
            railway_base_flow: f32::from_bits(i.rules[0]),
            railway_flow_per_level: f32::from_bits(i.rules[1]),
            railway_flow_penalty_per_damaged: f32::from_bits(i.rules[2]),
            railway_min_flow: f32::from_bits(i.rules[3]),
            node_initial_supply_flow: f32::from_bits(i.rules[4]),
            node_flow_bonus_per_rail_level: f32::from_bits(i.rules[5]),
            supply_points_per_train: f32::from_bits(i.rules[6]),
            num_railways_train_factor: f32::from_bits(i.rules[7]),
            min_train_requirement: f32::from_bits(i.rules[8]),
            min_train_supply_factor: f32::from_bits(i.rules[9]),
            supply_hub_full_motorization_truck_cost: f32::from_bits(i.rules[10]),
            supply_hub_motorization_marginal_effect_decay: f32::from_bits(i.rules[11]),
            supply_hub_full_motorization_bonus: f32::from_bits(i.rules[12]),
            max_railway_level: i.max_railway_level,
        }
    }

    fn motorization_truck_cost(&self, level: u8) -> i64 {
        let level = level.min(HUB_MOTORIZATION_LEVELS) as f32;
        aoww_types::cast::f32_to_i64(
            (self.supply_hub_full_motorization_truck_cost.max(0.0) * level / HUB_MOTORIZATION_LEVELS as f32).round(),
        )
    }

    fn motorization_bonus(&self, level: u8) -> f32 {
        let level = level.min(HUB_MOTORIZATION_LEVELS) as usize;
        if level == 0 {
            return 0.0;
        }
        let decay = self.supply_hub_motorization_marginal_effect_decay.max(1.0);
        let weights = [1.0, 1.0 / decay];
        let total: f32 = weights.iter().sum();
        let selected: f32 = weights.iter().take(level).sum();
        self.supply_hub_full_motorization_bonus.max(0.0) * selected / total
    }
}

pub struct RailOutputs {
    pub hub_supply: Vec<f32>,
    pub rail_connected: Vec<u8>,
    pub train_need: Vec<f32>,
}

// Canonical solver moved from rail_capacity_land_with_capacities. The existing
// per-country ordering, TLS scratch and single-writer safety contract are retained.
pub fn solve_into(inputs: &RailInputs, hub_supply: &mut [f32], rail_connected: &mut [u8], train_need: &mut [f32]) {
    #[derive(Default)]
    struct RailScratch {
        dist: Vec<u32>,
        kind: Vec<u8>,
        visited: Vec<u32>,
        heap: std::collections::BinaryHeap<(u32, u32)>,
        hops: Vec<u32>,
        hop_visited: Vec<u32>,
        queue: Vec<u32>,
        levels: Vec<u8>,
        port_levels: Vec<u8>,
        working_hubs: Vec<bool>,
        hub_motorization_bonus: Vec<f32>,
    }
    thread_local! {
        static RAIL_BUFFERS: RefCell<RailScratch> = RefCell::new(RailScratch::default());
    }
    let n = inputs.controller.len();
    let defs = &RailRules::from_inputs(inputs);
    let (mut port_levels, mut working_hubs, mut hub_motorization_bonus) = RAIL_BUFFERS.with(|cell| {
        let mut s = cell.borrow_mut();
        (std::mem::take(&mut s.port_levels), std::mem::take(&mut s.working_hubs), std::mem::take(&mut s.hub_motorization_bonus))
    });
    port_levels.clear();
    port_levels.resize(n, 0);
    for (dst, &base) in port_levels.iter_mut().zip(&inputs.st_naval_bases) {
        *dst = base.min(10);
    }
    working_hubs.clear();
    working_hubs.resize(n, false);
    for (dst, &has_hub) in working_hubs.iter_mut().zip(&inputs.st_hub) {
        *dst = has_hub;
    }
    for b in &inputs.logistics_buildings {
        let p = b.province as usize;
        if let Some(port) = port_levels.get_mut(p) {
            *port = port.saturating_add(b.naval_extra).min(10);
        }
        if b.hub_extra > 0
            && let Some(hub) = working_hubs.get_mut(p)
        {
            *hub = true;
        }
    }
    for (i, dmg) in inputs.nuclear_building_damage.iter().enumerate() {
        let p = dmg.province as usize;
        if p >= n {
            continue;
        }
        if inputs
            .nuclear_building_damage
            .get(..i)
            .is_some_and(|prevs| prevs.iter().any(|prev| prev.province == dmg.province && prev.kind == dmg.kind))
        {
            continue;
        }
        match dmg.kind {
            RailNuclearDamageKind::NavalBase => {
                if let Some(port) = port_levels.get_mut(p) {
                    *port = aoww_types::cast::to_u8((*port as u16).saturating_sub(dmg.levels));
                }
            }
            RailNuclearDamageKind::SupplyHub if dmg.levels >= 1 => {
                if let Some(hub) = working_hubs.get_mut(p) {
                    *hub = false;
                }
            }
            _ => {}
        }
    }
    hub_motorization_bonus.clear();
    hub_motorization_bonus.resize(n, 0.0);
    for (p, bonus) in hub_motorization_bonus.iter_mut().enumerate() {
        let level = inputs.hub_motorization.get(p).copied().unwrap_or(0);
        let target = defs.motorization_truck_cost(level);
        if target > 0 && inputs.hub_motorization_owner.get(p).copied() == inputs.controller.get(p).map(|c| c.raw()) {
            *bonus = defs.motorization_bonus(level);
        }
    }
    for &(province, owner, raw_held) in &inputs.hub_truck_allocations {
        let p = province as usize;
        if let Some(bonus) = hub_motorization_bonus.get_mut(p) {
            let level = inputs.hub_motorization.get(p).copied().unwrap_or(0);
            let target = defs.motorization_truck_cost(level);
            if target <= 0 {
                *bonus = 0.0;
            } else {
                let held = if inputs.controller.get(p) == Some(&CountryId(owner)) { raw_held } else { 0 };
                *bonus = defs.motorization_bonus(level) * (held as f32 / target as f32).clamp(0.0, 1.0);
            }
        }
    }
    let port_levels_slice = port_levels.as_slice();
    let working_hubs_slice = working_hubs.as_slice();
    let hub_motorization_bonus_slice = hub_motorization_bonus.as_slice();
    let railway_start = inputs.railway_start.as_slice();
    let railway_adj = inputs.railway_adj.as_slice();
    let railway_levels = inputs.railway_levels.as_slice();
    let railway_damage = inputs.railway_damage.as_slice();
    let railway_conversion_cooldown = inputs.railway_conversion_cooldown.as_slice();
    let capital_capacity = inputs.capital_capacity.as_slice();
    // Keep the original designated-output reset and partial-write contract
    // if a worker panics; the caller must discard a failed simulation batch.
    hub_supply.fill(0.0);
    rail_connected.fill(RAIL_NONE);
    train_need.fill(0.0);
    // A damaged level reduces flow by the vanilla penalty, but an existing
    // physical railway keeps at least RAILWAY_MIN_FLOW until it is removed.
    let rail_edge_flow = |level: u8, damage: u8| -> u32 {
        let built_level = level.saturating_add(damage);
        if built_level == 0 {
            return 0;
        }
        let flow = defs.railway_base_flow + defs.railway_flow_per_level * built_level.saturating_sub(1) as f32
            - defs.railway_flow_penalty_per_damaged * damage as f32;
        aoww_types::cast::f32_to_u32((flow.max(defs.railway_min_flow).max(0.0) * 100.0).round())
    };

    let controller = inputs.controller.as_slice();
    let train_stockpiles = inputs.train_stockpiles.as_slice();
    let hub_motorization_owner = inputs.hub_motorization_owner.as_slice();
    let alive = inputs.alive.as_slice();
    let capital = inputs.capital.as_slice();
    let overlord = inputs.overlord.as_slice();
    let faction_leader = inputs.faction_leader.as_slice();

    let rail_range = |p: usize| -> std::ops::Range<usize> {
        let s = railway_start.get(p).copied().unwrap_or(0) as usize;
        let e = railway_start.get(p + 1).copied().unwrap_or(0) as usize;
        s..e
    };

    let on_rail = |p: usize| {
        railway_conversion_cooldown.get(p).copied() == Some(0)
            && rail_range(p)
                .any(|i| railway_levels.get(i).copied().unwrap_or(0).saturating_add(railway_damage.get(i).copied().unwrap_or(0)) > 0)
    };

    // A country writes its own `train_need` slot and the entries of the provinces it controls (a
    // province has one controller), so tasks return their writes and the join applies them.
    type CountryWrites = (usize, f32, Vec<(u32, Option<u8>, Option<f32>)>);
    let per_country: Vec<CountryWrites> = (0..inputs.n_countries)
        .into_par_iter()
        .filter_map(|c| {
            if !alive.get(c).copied().unwrap_or(false) {
                return None;
            }
            let is_ally = |other: u16| -> bool {
                if other == aoww_types::cast::to_u16(c) {
                    return true;
                }
                let is_pup = |p: u16, m: u16| overlord.get(p as usize).copied().flatten() == Some(m);
                let same_fac = |a: u16, b: u16| {
                    let la = faction_leader.get(a as usize).copied().flatten();
                    let lb = faction_leader.get(b as usize).copied().flatten();
                    la.is_some() && la == lb
                };
                let master = |k: u16| overlord.get(k as usize).copied().flatten();
                is_pup(aoww_types::cast::to_u16(c), other)
                    || is_pup(other, aoww_types::cast::to_u16(c))
                    || (master(aoww_types::cast::to_u16(c)).is_some() && master(aoww_types::cast::to_u16(c)) == master(other))
                    || same_fac(aoww_types::cast::to_u16(c), other)
            };

            let can_traverse = |p: usize| {
                let ctrl = controller.get(p).copied().unwrap_or(CountryId::NONE);
                ctrl != NONE && is_ally(ctrl.raw())
            };

            // Per-thread buffers, reset through `visited` below instead of
            // clearing whole-map arrays for every country.
            RAIL_BUFFERS.with(|cell| {
                let RailScratch { dist, kind, visited, heap, hops, hop_visited, queue, levels, .. } = &mut *cell.borrow_mut();
                if dist.len() != n {
                    *dist = vec![0u32; n];
                    *kind = vec![0u8; n];
                    *hops = vec![u32::MAX; n];
                    *levels = vec![0u8; n];
                }

                // 1. Land widest-path search from capital
                let cap = capital.get(c).copied().unwrap_or(u32::MAX);
                let max_flow = capital_capacity.get(c).copied().unwrap_or(0);

                if max_flow > 0 && cap != u32::MAX && can_traverse(cap as usize) {
                    if let Some(d) = dist.get_mut(cap as usize) {
                        *d = max_flow;
                    }
                    if let Some(l) = levels.get_mut(cap as usize) {
                        *l = defs.max_railway_level;
                    }
                    if let Some(k) = kind.get_mut(cap as usize) {
                        *k = RAIL_LAND;
                    }
                    visited.push(cap);
                    heap.push((max_flow, cap));

                    if !on_rail(cap as usize) && railway_conversion_cooldown.get(cap as usize).copied() == Some(0) {
                        for &q in inputs.capital_neighbors.get(c).into_iter().flatten() {
                            let q = q as usize;
                            if on_rail(q) && can_traverse(q) {
                                let best = rail_range(q)
                                    .filter(|&i| {
                                        railway_adj.get(i).and_then(|&adj| railway_conversion_cooldown.get(adj as usize)).copied()
                                            == Some(0)
                                    })
                                    .map(|i| {
                                        let lvl = railway_levels.get(i).copied().unwrap_or(0);
                                        let dmg = railway_damage.get(i).copied().unwrap_or(0);
                                        (rail_edge_flow(lvl, dmg), lvl)
                                    })
                                    .max()
                                    .unwrap_or((0, 0));
                                let e_cap = max_flow.min(best.0);
                                if e_cap == 0 {
                                    continue;
                                }
                                let dist_q = dist.get(q).copied().unwrap_or(0);
                                if e_cap > dist_q {
                                    if dist_q == 0 {
                                        visited.push(aoww_types::cast::to_u32(q));
                                    }
                                    if let Some(d) = dist.get_mut(q) {
                                        *d = e_cap;
                                    }
                                    if let Some(l) = levels.get_mut(q) {
                                        *l = best.1;
                                    }
                                    if let Some(k) = kind.get_mut(q) {
                                        *k = RAIL_LAND;
                                    }
                                    heap.push((e_cap, aoww_types::cast::to_u32(q)));
                                }
                            }
                        }
                    }

                    while let Some((flow, u)) = heap.pop() {
                        let u = u as usize;
                        if flow < dist.get(u).copied().unwrap_or(0) {
                            continue;
                        }
                        let lvl_u = levels.get(u).copied().unwrap_or(0);
                        for idx in rail_range(u) {
                            let Some(&v_u32) = railway_adj.get(idx) else { continue };
                            let v = v_u32 as usize;
                            if can_traverse(v)
                                && railway_conversion_cooldown.get(u).copied() == Some(0)
                                && railway_conversion_cooldown.get(v).copied() == Some(0)
                            {
                                let lvl = railway_levels.get(idx).copied().unwrap_or(0);
                                let dmg = railway_damage.get(idx).copied().unwrap_or(0);
                                let e_cap = rail_edge_flow(lvl, dmg);
                                if e_cap == 0 {
                                    continue;
                                }
                                let next_flow = flow.min(e_cap);
                                let dist_v = dist.get(v).copied().unwrap_or(0);
                                if next_flow > dist_v {
                                    if dist_v == 0 {
                                        visited.push(v_u32);
                                    }
                                    if let Some(d) = dist.get_mut(v) {
                                        *d = next_flow;
                                    }
                                    if let Some(l) = levels.get_mut(v) {
                                        *l = lvl_u.min(lvl);
                                    }
                                    if let Some(k) = kind.get_mut(v) {
                                        *k = RAIL_LAND;
                                    }
                                    heap.push((next_flow, v_u32));
                                }
                            }
                        }
                    }
                }

                // Shortest rail hops from the capital provide the distance term
                // used by vanilla's NUM_RAILWAYS_TRAIN_FACTOR.
                hop_visited.clear();
                queue.clear();
                let mut head = 0;
                if cap != u32::MAX && can_traverse(cap as usize) {
                    let cap = cap as usize;
                    if on_rail(cap) {
                        if let Some(h) = hops.get_mut(cap) {
                            *h = 0;
                        }
                        hop_visited.push(aoww_types::cast::to_u32(cap));
                        queue.push(aoww_types::cast::to_u32(cap));
                    } else if railway_conversion_cooldown.get(cap).copied() == Some(0) {
                        for &q in inputs.capital_neighbors.get(c).into_iter().flatten() {
                            let q = q as usize;
                            if on_rail(q) && can_traverse(q) && hops.get(q).copied() == Some(u32::MAX) {
                                if let Some(h) = hops.get_mut(q) {
                                    *h = 1;
                                }
                                hop_visited.push(aoww_types::cast::to_u32(q));
                                queue.push(aoww_types::cast::to_u32(q));
                            }
                        }
                    }
                    while let Some(&u_u32) = queue.get(head) {
                        head += 1;
                        let u = u_u32 as usize;
                        let next = hops.get(u).copied().unwrap_or(u32::MAX).saturating_add(1);
                        for idx in rail_range(u) {
                            let Some(&v_u32) = railway_adj.get(idx) else { continue };
                            let v = v_u32 as usize;
                            let lvl = railway_levels.get(idx).copied().unwrap_or(0);
                            let dmg = railway_damage.get(idx).copied().unwrap_or(0);
                            if lvl.saturating_add(dmg) > 0
                                && railway_conversion_cooldown.get(u).copied() == Some(0)
                                && railway_conversion_cooldown.get(v).copied() == Some(0)
                                && can_traverse(v)
                                && hops.get(v).copied() == Some(u32::MAX)
                            {
                                if let Some(h) = hops.get_mut(v) {
                                    *h = next;
                                }
                                hop_visited.push(v_u32);
                                queue.push(v_u32);
                            }
                        }
                    }
                }

                let mut need = 0.0f32;
                let points_per_train = defs.supply_points_per_train.max(0.01);
                for &p_u32 in visited.iter() {
                    let p = p_u32 as usize;
                    let h = hops.get(p).copied().unwrap_or(u32::MAX);
                    if working_hubs_slice.get(p).copied().unwrap_or(false)
                        && controller.get(p).copied() == Some(CountryId(aoww_types::cast::to_u16(c)))
                        && kind.get(p).copied() == Some(RAIL_LAND)
                        && h != u32::MAX
                    {
                        let best_level = levels.get(p).copied().unwrap_or(0);
                        let motorization = if hub_motorization_owner.get(p).copied() == Some(aoww_types::cast::to_u16(c)) {
                            hub_motorization_bonus_slice.get(p).copied().unwrap_or(0.0)
                        } else {
                            0.0
                        };
                        let source_flow =
                            defs.node_initial_supply_flow + defs.node_flow_bonus_per_rail_level * best_level as f32 + motorization;
                        let flow = source_flow.min(dist.get(p).copied().unwrap_or(0) as f32 / 100.0);
                        need += flow * h as f32 * defs.num_railways_train_factor / points_per_train;
                    }
                }
                let train_factor = if need <= defs.min_train_requirement {
                    1.0
                } else {
                    (train_stockpiles.get(c).copied().unwrap_or(0) as f32 / need).clamp(defs.min_train_supply_factor, 1.0)
                };
                // 3. Collect writes for own provinces and hubs only
                let mut writes = Vec::new();
                for &p_u32 in visited.iter() {
                    let p = p_u32 as usize;
                    if controller.get(p).copied() == Some(CountryId(aoww_types::cast::to_u16(c))) {
                        let port_lvl = port_levels_slice.get(p).copied().unwrap_or(0);
                        let connected = (on_rail(p) || port_lvl > 0).then(|| kind.get(p).copied().unwrap_or(RAIL_NONE));
                        let supply = (working_hubs_slice.get(p).copied().unwrap_or(false) || port_lvl > 0)
                            .then(|| dist.get(p).copied().unwrap_or(0) as f32 / 100.0 * train_factor);
                        if connected.is_some() || supply.is_some() {
                            writes.push((p_u32, connected, supply));
                        }
                    }
                }
                for &p in visited.iter() {
                    if let Some(d) = dist.get_mut(p as usize) {
                        *d = 0;
                    }
                    if let Some(k) = kind.get_mut(p as usize) {
                        *k = RAIL_NONE;
                    }
                    if let Some(l) = levels.get_mut(p as usize) {
                        *l = 0;
                    }
                }
                for &p in hop_visited.iter() {
                    if let Some(h) = hops.get_mut(p as usize) {
                        *h = u32::MAX;
                    }
                }
                visited.clear();
                hop_visited.clear();
                queue.clear();
                heap.clear();
                Some((c, need, writes))
            })
        })
        .collect();
    RAIL_BUFFERS.with(|cell| {
        let mut s = cell.borrow_mut();
        s.port_levels = port_levels;
        s.working_hubs = working_hubs;
        s.hub_motorization_bonus = hub_motorization_bonus;
    });
    for (c, need, writes) in per_country {
        if let Some(tn) = train_need.get_mut(c) {
            *tn = need;
        }
        for (p, connected, supply) in writes {
            if let Some(kind) = connected
                && let Some(rc) = rail_connected.get_mut(p as usize)
            {
                *rc = kind;
            }
            if let Some(value) = supply
                && let Some(hs) = hub_supply.get_mut(p as usize)
            {
                *hs = value;
            }
        }
    }
}

pub fn solve(inputs: &RailInputs) -> RailOutputs {
    let mut out = RailOutputs {
        hub_supply: vec![0.0; inputs.output_lengths[0]],
        rail_connected: vec![RAIL_NONE; inputs.output_lengths[1]],
        train_need: vec![0.0; inputs.output_lengths[2]],
    };
    solve_into(inputs, &mut out.hub_supply, &mut out.rail_connected, &mut out.train_need);
    out
}
