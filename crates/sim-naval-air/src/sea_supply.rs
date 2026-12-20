//! Daily shared-capacity overseas supply; v158 permits multiple source ports per destination.
use crate::NavalAirHost;
use crate::airborne_flight::division_in_airborne_transit;
use crate::naval_invasion::{division_at_sea, free_convoys};
use crate::sea_access::{SeaBalanceMemo, route_blockaded_memo, sea_edge_allowed};
pub use aoww_logistics::shipments::SeaSupplyShipment;
use aoww_rules::supply::{Graph, Node, NoopProfiler, Root, Routes, allocate};
use aoww_types::CountryId;
use aoww_world::{Bin, NONE, RAIL_LAND, World, naval_base_level, supply_disruption_throughput_factor};
use std::collections::{BTreeMap, BinaryHeap, HashMap};

#[path = "sea_supply/funding.rs"]
pub mod funding;

pub use aoww_world::state::supply::GroundSupplyPlan as SupplyPlanSnapshot;

#[derive(Default)]
pub struct SeaSupplyFunding {
    pub deliveries: Vec<(u16, u32, u32)>,
    /// Actual voyages that retain hulls and win the shared rail/port budget.
    /// Derived with the deliveries, never saved or charged a second time.
    pub routes: Vec<FundedSeaSupplyRoute>,
    /// Export rail usage in addition to the domestic allocation.
    pub edge_used: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FundedSeaSupplyRoute {
    pub owner: u16,
    pub source: u32,
    pub target: u32,
    pub distance_m: u64,
    pub sea_zones: u32,
    pub capacity100: u32,
}

fn apportion(total: u64, needs: &[u64]) -> Vec<u64> {
    let demand: u64 = needs.iter().sum();
    if demand == 0 {
        return vec![0; needs.len()];
    }
    let total = total.min(demand);
    let mut values: Vec<_> = needs.iter().map(|&n| aoww_types::cast::to_u64(total as u128 * n as u128 / demand as u128)).collect();
    let mut left = total - values.iter().sum::<u64>();
    let mut order: Vec<_> = (0..needs.len()).collect();
    order.sort_by_key(|&i| (std::cmp::Reverse(total as u128 * needs.get(i).copied().unwrap_or(0) as u128 % demand as u128), i));
    for i in order {
        if left > 0
            && let (Some(v), Some(&need)) = (values.get_mut(i), needs.get(i))
            && *v < need
        {
            *v += 1;
            left -= 1;
        }
    }
    debug_assert_eq!(left, 0);
    values
}

#[derive(Clone)]
struct CachedExportPath {
    path: Vec<usize>,
    branch_bound: u32,
}

/// The export ledger's rail use, each edge's residual capacity kept in step
/// with it, and a reused widest-route buffer.
pub struct ExportRails {
    pub used: Vec<u32>,
    remaining: Vec<u32>,
    routes: Routes,
    /// Cached `(path, branch_bound)` per `(owner, source)` port.
    /// `path` is guaranteed to remain the unique widest path while its current
    /// bottleneck capacity (capped by country budget) strictly exceeds `branch_bound`.
    cached_paths: HashMap<(u16, u32), CachedExportPath>,
    path_stamp: Vec<u32>,
    stamp: u32,
}
impl ExportRails {
    pub fn new(domestic: &SupplyPlanSnapshot) -> Self {
        let used = domestic.allocation.edge_used.clone();
        let remaining = domestic.graph.edges.iter().zip(&used).map(|(e, &u)| e.capacity.saturating_sub(u)).collect();
        ExportRails { used, remaining, routes: Default::default(), cached_paths: Default::default(), path_stamp: Vec::new(), stamp: 0 }
    }
}

/// Lazy export ledger for `funded_sea_supply_with_balance_memo`: avoids cloning
/// `domestic.allocation.edge_used` and subtracting it back out at the end.
pub struct FundingRails {
    remaining: Vec<u32>,
    export_used: Vec<u32>,
    replay: Option<aoww_rules::supply::ExportReplay>,
    routes: Routes,
    cached_paths: HashMap<(u16, u32), CachedExportPath>,
    path_stamp: Vec<u32>,
    stamp: u32,
}
impl FundingRails {
    pub fn new() -> Self {
        Self {
            remaining: Vec::new(),
            export_used: Vec::new(),
            replay: None,
            routes: Default::default(),
            cached_paths: Default::default(),
            path_stamp: Vec::new(),
            stamp: 0,
        }
    }
    fn ensure_init(&mut self, domestic: &SupplyPlanSnapshot) {
        if self.remaining.is_empty() && !domestic.graph.edges.is_empty() {
            self.remaining =
                domestic.graph.edges.iter().zip(&domestic.allocation.edge_used).map(|(e, &u)| e.capacity.saturating_sub(u)).collect();
            self.export_used = vec![0; domestic.graph.edges.len()];
        }
    }
    pub fn into_edge_used(self, n_edges: usize) -> Vec<u32> {
        if self.export_used.is_empty() { vec![0; n_edges] } else { self.export_used }
    }
}

impl Default for FundingRails {
    fn default() -> Self {
        Self::new()
    }
}

#[inline]
fn rail_cargo_cap(remaining: u32, scale: u64) -> u32 {
    if scale == 1_000_000 { remaining } else { aoww_types::cast::to_u32(remaining as u64 * scale / 1_000_000) }
}

fn branch_peninsula_dead_end(
    graph: &Graph,
    remaining: &[u32],
    owner: CountryId,
    allowed: &[u16],
    scale: u64,
    path_stamp: &[u32],
    stamp: u32,
    start: u32,
    entry_edge: usize,
    spur_prefix: &[u32],
) -> bool {
    if spur_prefix.len() > 8 {
        return false;
    }
    let mut visited = [0u32; 16];
    let mut visited_len = 0usize;
    for &p in spur_prefix {
        let Some(slot) = visited.get_mut(visited_len) else {
            return false;
        };
        *slot = p;
        visited_len += 1;
    }
    if visited.get(..visited_len).is_none_or(|v| !v.contains(&start)) {
        let Some(slot) = visited.get_mut(visited_len) else {
            return false;
        };
        *slot = start;
        visited_len += 1;
    }
    let mut stack = [0u32; 16];
    stack[0] = start;
    let mut sp = 1usize;
    while let Some(next_sp) = sp.checked_sub(1) {
        sp = next_sp;
        let Some(&u) = stack.get(sp) else {
            return false;
        };
        for (r, e2) in graph.neighbors(u) {
            if u == start && e2 == entry_edge {
                continue;
            }
            let rem = remaining.get(e2).copied().unwrap_or(0);
            if rem == 0 || rail_cargo_cap(rem, scale) == 0 {
                continue;
            }
            let Some(edge) = graph.edges.get(e2) else {
                continue;
            };
            let Some(&ctrl) = graph.controller.get(r as usize) else {
                continue;
            };
            if edge.owner.is_some_and(|o| o != owner) || allowed.binary_search(&ctrl).is_err() {
                continue;
            }
            if path_stamp.get(r as usize).copied() == Some(stamp) {
                return false;
            }
            if visited.get(..visited_len).is_none_or(|v| !v.contains(&r)) {
                let (Some(v_slot), Some(s_slot)) = (visited.get_mut(visited_len), stack.get_mut(sp)) else {
                    return false;
                };
                *v_slot = r;
                visited_len += 1;
                *s_slot = r;
                sp += 1;
            }
        }
    }
    true
}

fn branch_effective_cap(
    graph: &Graph,
    remaining: &[u32],
    owner: CountryId,
    allowed: &[u16],
    scale: u64,
    path_stamp: &[u32],
    stamp: u32,
    q: u32,
    edge_idx: usize,
    initial_cap: u32,
) -> u32 {
    let mut min_cap = initial_cap;
    let mut cur_v = q;
    let mut via_edge = edge_idx;
    let mut spur_visited = [0u32; 16];
    let mut spur_len = 0usize;
    loop {
        let mut open_count = 0u32;
        let mut first_q = 0u32;
        let mut first_e = 0usize;
        let mut first_cap = 0u32;
        let mut max_cap = 0u32;
        for (nq, ne) in graph.neighbors(cur_v) {
            if ne == via_edge {
                continue;
            }
            let rem = remaining.get(ne).copied().unwrap_or(0);
            if rem == 0 {
                continue;
            }
            let cap = rail_cargo_cap(rem, scale);
            if cap == 0 {
                continue;
            }
            let Some(edge) = graph.edges.get(ne) else {
                continue;
            };
            let Some(&ctrl) = graph.controller.get(nq as usize) else {
                continue;
            };
            if edge.owner.is_some_and(|o| o != owner) || allowed.binary_search(&ctrl).is_err() {
                continue;
            }
            open_count += 1;
            if open_count == 1 {
                first_q = nq;
                first_e = ne;
                first_cap = cap;
            }
            max_cap = max_cap.max(cap);
        }
        if open_count == 0 {
            return 0;
        }
        if open_count >= 2 {
            if branch_peninsula_dead_end(
                graph,
                remaining,
                owner,
                allowed,
                scale,
                path_stamp,
                stamp,
                cur_v,
                via_edge,
                spur_visited.get(..spur_len).unwrap_or(&[]),
            ) {
                return 0;
            }
            return min_cap.min(max_cap);
        }
        min_cap = min_cap.min(first_cap);
        if path_stamp.get(first_q as usize).copied() == Some(stamp) {
            return min_cap;
        }
        if spur_visited.get(..spur_len).is_none_or(|v| v.contains(&first_q)) {
            return min_cap;
        }
        let Some(slot) = spur_visited.get_mut(spur_len) else {
            return min_cap;
        };
        *slot = cur_v;
        spur_len += 1;
        cur_v = first_q;
        via_edge = first_e;
    }
}

fn compute_branch_bound(
    graph: &Graph,
    remaining: &[u32],
    owner: CountryId,
    root_prov: u32,
    path: &[usize],
    path_stamp: &mut Vec<u32>,
    stamp: &mut u32,
) -> u32 {
    if path.is_empty() {
        return 0;
    }
    let scale = graph.train_scale.get(owner.index()).copied().unwrap_or(0) as u64;
    if scale == 0 {
        return 0;
    }
    if path_stamp.len() < graph.controller.len() {
        path_stamp.resize(graph.controller.len(), 0);
    }
    *stamp = stamp.wrapping_add(1);
    if *stamp == 0 {
        path_stamp.fill(0);
        *stamp = 1;
    }
    let s = *stamp;
    let k = path.len();
    let mut verts_stack = [0u32; 64];
    let mut verts_heap = Vec::new();
    let mut v = root_prov;
    if let Some(slot) = path_stamp.get_mut(v as usize) {
        *slot = s;
    }
    if k < verts_stack.len() {
        verts_stack[0] = v;
        for (idx, &e_idx) in path.iter().enumerate() {
            let Some(e) = graph.edges.get(e_idx) else {
                return 0;
            };
            v = if e.a == v { e.b } else { e.a };
            if let Some(slot) = path_stamp.get_mut(v as usize) {
                *slot = s;
            }
            if let Some(slot) = verts_stack.get_mut(idx + 1) {
                *slot = v;
            }
        }
    } else {
        verts_heap.reserve(k + 1);
        verts_heap.push(v);
        for &e_idx in path {
            let Some(e) = graph.edges.get(e_idx) else {
                return 0;
            };
            v = if e.a == v { e.b } else { e.a };
            if let Some(slot) = path_stamp.get_mut(v as usize) {
                *slot = s;
            }
            verts_heap.push(v);
        }
    }
    let verts = if k < verts_stack.len() { verts_stack.get(..=k).unwrap_or(&[]) } else { verts_heap.as_slice() };
    let path_stamp: &[u32] = path_stamp;
    let allowed = graph.allowed.get(owner.index()).map(Vec::as_slice).unwrap_or(&[]);
    let mut out_branch_max = 0u32;
    let mut in_branch_max = 0u32;

    let visit_vertex = |j: usize, out_max: &mut u32, in_max: &mut u32| {
        let Some(&v) = verts.get(j) else {
            return;
        };
        let prev_e = j.checked_sub(1).and_then(|idx| path.get(idx).copied());
        let next_e = path.get(j).copied();
        for (q, i) in graph.neighbors(v) {
            if Some(i) == prev_e || Some(i) == next_e {
                continue;
            }
            let rem = remaining.get(i).copied().unwrap_or(0);
            if rem == 0 {
                continue;
            }
            let cargo = rail_cargo_cap(rem, scale);
            if cargo == 0 {
                continue;
            }
            let need_out = j < k && cargo > *out_max;
            let need_in = j > 0 && cargo > *in_max;
            if !need_out && !need_in {
                continue;
            }
            let Some(edge) = graph.edges.get(i) else {
                continue;
            };
            let Some(&ctrl) = graph.controller.get(q as usize) else {
                continue;
            };
            if edge.owner.is_some_and(|o| o != owner) || allowed.binary_search(&ctrl).is_err() {
                continue;
            }
            let eff_cargo = if path_stamp.get(q as usize).copied() == Some(s) {
                cargo
            } else {
                branch_effective_cap(graph, remaining, owner, allowed, scale, path_stamp, s, q, i, cargo)
            };
            if j < k {
                *out_max = (*out_max).max(eff_cargo);
            }
            if j > 0 {
                *in_max = (*in_max).max(eff_cargo);
            }
        }
    };

    visit_vertex(0, &mut out_branch_max, &mut in_branch_max);
    visit_vertex(k, &mut out_branch_max, &mut in_branch_max);
    for j in 1..k {
        visit_vertex(j, &mut out_branch_max, &mut in_branch_max);
    }
    out_branch_max.min(in_branch_max)
}

pub fn remaining_export_budget(owner: CountryId, domestic: &SupplyPlanSnapshot) -> u32 {
    aoww_world::state::supply::remaining_export_budget(owner.raw(), &domestic.roots, &domestic.allocation)
}

fn export_port_budget(world: &World, owner: CountryId, source: u32, domestic: &SupplyPlanSnapshot) -> u32 {
    aoww_world::state::supply::export_port_budget(world, owner.raw(), source, &domestic.nodes, &domestic.allocation)
}

#[allow(clippy::too_many_arguments)]
fn fund_export_core(
    world: &World,
    owner: CountryId,
    source: u32,
    request: u32,
    domestic: &SupplyPlanSnapshot,
    country: &mut u32,
    port: &mut u32,
    remaining: &mut [u32],
    routes: &mut Routes,
    cached_paths: &mut HashMap<(u16, u32), CachedExportPath>,
    path_stamp: &mut Vec<u32>,
    stamp: &mut u32,
    mut charge_edge: impl FnMut(&mut [u32], usize, u32),
) -> u32 {
    let wanted = request.min(*country).min(*port);
    if wanted == 0 {
        return 0;
    }
    let owner_raw = owner.raw();
    let mut funded = 0u32;
    let Some(&root_prov) = world.capital.get(owner.index()) else {
        return 0;
    };
    let scale = domestic.graph.train_scale.get(owner.index()).copied().unwrap_or(0) as u64;
    while funded < wanted {
        let cached = cached_paths.get(&(owner_raw, source)).and_then(|entry| {
            let mut path_bottleneck = u32::MAX;
            for &e in &entry.path {
                path_bottleneck = path_bottleneck.min(rail_cargo_cap(remaining.get(e).copied().unwrap_or(0), scale));
            }
            let cur_cap = (*country).min(path_bottleneck);
            (cur_cap > entry.branch_bound).then_some(cur_cap)
        });
        let amount = if let Some(capacity) = cached {
            #[cfg(test)]
            {
                let root = Root { owner: owner_raw, province: root_prov.raw(), capacity: *country };
                let expected = domestic.graph.widest_path_into::<NoopProfiler>(&root, remaining, source, routes);
                if let Some(entry) = cached_paths.get(&(owner_raw, source)) {
                    assert_eq!(expected.as_ref().map(|(c, p)| (*c, p.as_slice())), Some((capacity, entry.path.as_slice())));
                }
            }
            let amount = (wanted - funded).min(capacity).min(*country);
            if amount == 0 {
                break;
            }
            let Some(entry) = cached_paths.get(&(owner_raw, source)) else {
                break;
            };
            // A capital port consumes no rail slots, including with zero trains.
            if !entry.path.is_empty() {
                let slots = aoww_types::cast::to_u32(domestic.graph.rail_slot_charge(owner_raw, amount));
                for &e in &entry.path {
                    charge_edge(remaining, e, slots);
                }
            }
            amount
        } else {
            let root = Root { owner: owner_raw, province: root_prov.raw(), capacity: *country };
            let Some((capacity, path)) = domestic.graph.widest_path_into::<NoopProfiler>(&root, remaining, source, routes) else {
                cached_paths.remove(&(owner_raw, source));
                break;
            };
            let amount = (wanted - funded).min(capacity).min(*country);
            if amount == 0 {
                break;
            }
            // A capital port consumes no rail slots, including with zero trains.
            if !path.is_empty() {
                let slots = aoww_types::cast::to_u32(domestic.graph.rail_slot_charge(owner_raw, amount));
                for &e in &path {
                    charge_edge(remaining, e, slots);
                }
            }
            let branch_bound =
                compute_branch_bound(&domestic.graph, remaining, CountryId(owner_raw), root_prov.raw(), &path, path_stamp, stamp);
            cached_paths.insert((owner_raw, source), CachedExportPath { path, branch_bound });
            amount
        };
        *country -= amount;
        *port -= amount;
        funded += amount;
    }
    funded
}

/// Domestic recipients and convoy exports consume the same source/rail/port
/// ledger. A depleted widest path is replaced by another residual path.
#[allow(clippy::too_many_arguments)]
pub fn fund_export(
    world: &World,
    owner: CountryId,
    source: u32,
    request: u32,
    domestic: &SupplyPlanSnapshot,
    country: &mut u32,
    ports: &mut BTreeMap<u32, u32>,
    rails: &mut ExportRails,
) -> u32 {
    if world.logistics.rail_connected.get(source as usize).copied() != Some(RAIL_LAND) {
        return 0;
    }
    let port = ports.entry(source).or_insert_with(|| export_port_budget(world, owner, source, domestic));
    let edges = &domestic.graph.edges;
    let used = &mut rails.used;
    fund_export_core(
        world,
        owner,
        source,
        request,
        domestic,
        country,
        port,
        &mut rails.remaining,
        &mut rails.routes,
        &mut rails.cached_paths,
        &mut rails.path_stamp,
        &mut rails.stamp,
        |remaining, e, slots| {
            if let Some(u) = used.get_mut(e) {
                *u = u.saturating_add(slots);
                if let Some(rem) = remaining.get_mut(e) {
                    *rem = edges.get(e).map_or(0, |edge| edge.capacity).saturating_sub(*u);
                }
            }
        },
    )
}

/// Daily trade and supply claims belong to the country that provided the
/// hulls. Once that country ceases to exist its fleet stock has already
/// been settled. Do not debit the recipient or erase a live owner's claims.
pub fn retire_inactive_shipments(w: &mut World) {
    let active = |owner: u16| w.alive.get(owner as usize) != Some(&false);
    w.naval.sea_shipments.retain(|s| active(s.owner));
    w.naval.sea_supply_shipments.retain(|s| active(s.owner));
    w.naval.sea_supply_funded.retain(|&(owner, _, _)| active(owner));
    if w.naval.sea_supply_shipments.is_empty() {
        w.naval.sea_supply_day = u32::MAX;
    }
}

pub fn sea_supply_convoys(w: &World, owner: CountryId) -> i64 {
    w.naval.sea_supply_shipments.iter().filter(|s| s.owner == owner).map(|s| s.convoys as i64).sum()
}

pub use aoww_world::helpers::port_capacity100;

pub fn supply_edge_capacity100(w: &World, a: u32, b: u32) -> u32 {
    let Some(i) = w.logistics.railway_edge_index(a, b) else {
        return 0;
    };
    if w.logistics.railway_conversion_cooldown.get(a as usize).copied().unwrap_or(0) > 0
        || w.logistics.railway_conversion_cooldown.get(b as usize).copied().unwrap_or(0) > 0
    {
        return 0;
    }
    let level = w.logistics.railway_levels.get(i).copied().unwrap_or(0);
    let damage = w.logistics.railway_damage.get(i).copied().unwrap_or(0);
    if level.saturating_add(damage) == 0 {
        return 0;
    }
    let d = &w.st.defines;
    aoww_types::cast::f32_to_u32(
        ((d.railway_base_flow + d.railway_flow_per_level * level.saturating_add(damage).saturating_sub(1) as f32
            - d.railway_flow_penalty_per_damaged * damage as f32)
            .max(d.railway_min_flow)
            .max(0.0)
            * 100.0)
            .round(),
    )
}

/// Engine rule (docs/economy-supply.md#allied-ports): an ally's port that
/// the ally does not itself supply by sea receives other allies' convoys
/// when their troops stand in that ally's territory and the two countries
/// are not joined by land. The port controller comes first: a port it
/// supplies by sea is not shared. The other users split the port's
/// unloading capacity by their troops' supply need in the controller's
/// territory (largest remainder, lower country index first), never more
/// than that need, so the users together never exceed the port.
pub fn allied_port_allowances(w: &World, host: &dyn NavalAirHost) -> BTreeMap<(u16, u32), u32> {
    let _timer = host.hot_profile_named("sea allied allowances");
    let mut allowances = BTreeMap::new();
    let mut need = BTreeMap::<(u16, u16), u64>::new();
    let mut consumption = None;
    for d in &w.divisions {
        let Some(&holder) = w.controller.get(d.loc as usize) else { continue };
        if holder == d.owner
            || holder == NONE
            || d.strength <= 0
            || !host.is_ally(w, d.owner, holder)
            || division_at_sea(w, d.id)
            || division_in_airborne_transit(w, d.id)
        {
            continue;
        }
        let province = consumption.get_or_insert_with(|| host.province_modifier_values(w, "supply_consumption_factor"));
        let n = aoww_types::cast::to_u64(host.division_supply_need(w, d, province, host.army_ability_hour(w)).max(0));
        *need.entry((holder.raw(), d.owner.raw())).or_default() += n;
    }
    if need.is_empty() {
        return allowances;
    }
    for port in host.naval_base_provinces(w) {
        let p = port as usize;
        let Some(&holder) = w.controller.get(p) else {
            continue;
        };
        if holder == NONE
            || !w.st.map.defs.get(p).is_some_and(|d| d.coastal)
            || !w.st.is_land(p)
            || naval_base_level(w, port) == 0
            || w.logistics.rail_connected.get(p).copied() != Some(RAIL_LAND)
        {
            continue;
        }
        let users: Vec<_> = need
            .range((holder.raw(), 0)..=(holder.raw(), u16::MAX))
            .filter(|&(&(_, user), &n)| {
                n > 0
                    && w.alive.get(user as usize).copied().unwrap_or(false)
                    && !host.land_connected_cached(w, CountryId(user), holder.raw())
            })
            .map(|(&(_, user), &n)| (user, n))
            .collect();
        if users.is_empty() {
            continue;
        }
        let shares = apportion(port_capacity100(w, port) as u64, &users.iter().map(|&(_, n)| n).collect::<Vec<_>>());
        for (&(user, _), share) in users.iter().zip(shares) {
            if share > 0 {
                allowances.insert((user, port), aoww_types::cast::to_u32(share));
            }
        }
    }
    allowances
}

pub fn fund_export_with_port(
    w: &World,
    owner: CountryId,
    source: u32,
    request: u32,
    domestic: &SupplyPlanSnapshot,
    country: &mut u32,
    port: &mut u32,
    rails: &mut FundingRails,
) -> u32 {
    if w.logistics.rail_connected.get(source as usize).copied() != Some(RAIL_LAND) {
        return 0;
    }
    rails.ensure_init(domestic);
    let export_used = &mut rails.export_used;
    let mut charge = |remaining: &mut [u32], e: usize, slots: u32| {
        if let Some(u) = export_used.get_mut(e) {
            *u = u.saturating_add(slots);
        }
        if let Some(rem) = remaining.get_mut(e) {
            *rem = rem.saturating_sub(slots);
        }
    };
    let key = aoww_rules::supply::ExportRequest { source, budget: *country, wanted: request.min(*port).min(*country) };
    if let Some(replay) = &mut rails.replay
        && let Some(amount) = replay.pay(key, |e, slots| charge(&mut rails.remaining, e, slots))
    {
        *port -= amount;
        *country -= amount;
        return amount;
    }
    let amount = fund_export_core(
        w,
        owner,
        source,
        request,
        domestic,
        country,
        port,
        &mut rails.remaining,
        &mut rails.routes,
        &mut rails.cached_paths,
        &mut rails.path_stamp,
        &mut rails.stamp,
        |remaining, e, slots| {
            charge(remaining, e, slots);
            if let Some(replay) = &mut rails.replay
                && !replay.record_charge(e, slots)
            {
                rails.replay = None;
            }
        },
    );
    if let Some(replay) = &mut rails.replay {
        replay.record_payment(key, amount);
    }
    amount
}

pub fn prepare_sea_supply(world: &mut World, host: &dyn NavalAirHost) {
    // Domestic reservations must describe today's actual demand, including
    // province/country modifiers, rather than yesterday's static proxy. The
    // demand cache is not saved, so refresh it even when today's plan is reused:
    // a continued and a reloaded world then enter the day identically.
    host.refresh_supply_demand(world);
    if world.naval.sea_supply_day == world.day {
        return;
    }
    world.naval.sea_supply_shipments.clear();
    world.naval.sea_supply_day = u32::MAX;
    host.rail_capacity_land(world);
    let domestic = host.domestic_supply_plan(world);
    let factor = world.st.defines.supply_convoy_factor as f64;
    if !factor.is_finite() || factor <= 0.0 {
        return;
    }
    let mut rails = ExportRails::new(&domestic);
    // Fleets do not change while the day's shipments are planned: one blockade memo serves
    // every (owner, route) instead of rescanning all fleets for each sea zone of each route.
    let mut balance_memo = SeaBalanceMemo::default();
    let allied = allied_port_allowances(world, host);
    // A target's receiving capacity: the whole own port, or its allied share.
    let receive = |w: &World, owner: u16, target: u32| allied.get(&(owner, target)).copied().unwrap_or_else(|| port_capacity100(w, target));
    for owner in 0..aoww_types::cast::to_u16(world.st.n_countries) {
        let owner_id = CountryId(owner);
        let budget = remaining_export_budget(owner_id, &domestic);
        if budget == 0 {
            continue;
        }
        let mut sources = Vec::new();
        let mut targets = Vec::new();
        let mut capacity = 0u32;
        // A single port snapshot is valid through this owner's planning
        // pass. Preserve source order when splitting exports from imports.
        for p in host.sea_trade_ports(world, owner_id) {
            if world.logistics.rail_connected.get(p as usize).copied() == Some(RAIL_LAND) {
                let available = export_port_budget(world, owner_id, p, &domestic);
                if available > 0 {
                    sources.push((p, available));
                    capacity = capacity.saturating_add(available);
                }
            } else {
                targets.push(p);
            }
        }
        targets.extend(allied.range((owner, 0)..=(owner, u32::MAX)).map(|(&(_, port), _)| port));
        targets.sort_unstable();
        let initial_budget = budget.min(capacity);
        if initial_budget == 0 || sources.is_empty() || targets.is_empty() {
            continue;
        }
        let mut routes = BTreeMap::<(u32, u32), aoww_logistics::shipments::SeaRoute>::new();
        let mut export_nodes = Vec::new();
        // Each source has its own search scratch. Consume the indexed
        // results in source order so the blockade memo and rail ledgers
        // remain serial. Bound temporary routes even on large modded maps.
        let search = |&(source, capacity): &(u32, u32)| {
            let found = aoww_world::sea_paths::find_each_with(&world.st.map, &[source], &targets, |a, b| {
                sea_edge_allowed(world, host, owner_id, a, b, false)
            });
            (source, capacity, found)
        };
        let mut record = |(source, capacity, found): (u32, u32, Vec<Option<aoww_logistics::shipments::SeaRoute>>)| {
            let mut reach = Vec::new();
            #[cfg(test)]
            for (&target, route) in targets.iter().zip(&found) {
                assert_eq!(*route, crate::sea_access::convoy_route(world, host, CountryId(owner), &[source], &[target], false));
            }
            for (&target, route) in targets.iter().zip(found) {
                if let Some(route) = route.filter(|r| !route_blockaded_memo(world, host, CountryId(owner), r, &mut balance_memo)) {
                    reach.push((target, receive(world, owner, target)));
                    routes.insert((source, target), route);
                }
            }
            reach.sort_unstable();
            if !reach.is_empty() {
                export_nodes.push(Node { owner, province: source, truck_paths: None, capacity, reach });
            }
        };
        if sources.len() >= 2 && rayon::current_num_threads() > 1 && host.independent_modifier_reads() {
            use rayon::prelude::*;
            for batch in sources.chunks(16) {
                let rows: Vec<_> = batch.par_iter().map(search).collect();
                rows.into_iter().for_each(&mut record);
            }
        } else {
            sources.iter().map(search).for_each(record);
        }
        let mut demand = vec![0u32; world.controller.len()];
        for &target in &targets {
            if let Some(slot) = demand.get_mut(target as usize) {
                *slot = receive(world, owner, target);
            }
        }
        let Some(&cap_prov) = world.capital.get(owner as usize) else {
            continue;
        };
        let root = Root { owner, province: cap_prov.raw(), capacity: initial_budget };
        // Receiving-port demand and source-port nodes form the same shared
        // residual allocation as domestic supply. Overlapping routes cannot
        // multiply a destination's unloading capacity.
        let trial = allocate(&domestic.graph, &[root], &export_nodes, &demand, &rails.used, &[], &[]);
        let mut funded = Vec::new();
        for (i, node) in export_nodes.iter().enumerate() {
            for (j, &(target, _)) in node.reach.iter().enumerate() {
                let capacity = trial.link_used.get(i).and_then(|row| row.get(j).copied()).unwrap_or(0);
                if capacity > 0
                    && let Some(route) = routes.remove(&(node.province, target))
                {
                    funded.push((route, capacity));
                }
            }
        }
        funded.sort_by_key(|(r, _)| (r.provinces.last().copied().unwrap_or(u32::MAX), r.provinces.first().copied().unwrap_or(u32::MAX)));
        let mut ports = BTreeMap::new();
        let needs: Vec<_> = funded.iter().map(|(_, n)| aoww_types::cast::f64_to_u64((*n as f64 / 100.0 * factor).ceil())).collect();
        let trade: i64 = world.naval.sea_shipments.iter().filter(|s| s.owner == owner).map(|s| s.convoys as i64).sum();
        let hulls = apportion(aoww_types::cast::to_u64((free_convoys(world, host, CountryId(owner)) - trade).max(0)), &needs);
        let mut budget = initial_budget;
        let mut receiving = BTreeMap::<u32, u32>::new();
        for ((route, capacity), convoys) in funded.into_iter().zip(hulls) {
            let Some(&target) = route.provinces.last() else {
                continue;
            };
            let target_left = receiving.entry(target).or_insert_with(|| receive(world, owner, target));
            let backed = capacity.min(aoww_types::cast::f64_to_u32((convoys as f64 * 100.0 / factor).floor())).min(*target_left);
            if backed == 0 || convoys == 0 {
                continue;
            }
            let Some(&source_prov) = route.provinces.first() else {
                continue;
            };
            let capacity = fund_export(world, owner_id, source_prov, backed, &domestic, &mut budget, &mut ports, &mut rails);
            if capacity == 0 {
                continue;
            }
            *target_left -= capacity;
            // Unused trial hulls are released; only the live capacity is reserved.
            let used = aoww_types::cast::f64_to_u32((capacity as f64 / 100.0 * factor).ceil().min(convoys as f64));
            world.naval.sea_supply_shipments.push(SeaSupplyShipment {
                owner,
                capacity100: capacity,
                initial_convoys: used,
                convoys: used,
                route,
            });
        }
    }
    world.naval.sea_supply_shipments.sort_by_key(|s| {
        (s.owner, s.route.provinces.last().copied().unwrap_or(u32::MAX), s.route.provinces.first().copied().unwrap_or(u32::MAX))
    });
    if !world.naval.sea_supply_shipments.is_empty() {
        world.naval.sea_supply_day = world.day;
    }
}

/// Revalidate surviving voyages against one current domestic/export ledger.
/// Multiple source ports share receiving-port capacity; loss never allocates
/// replacement convoys or manufactures a new daily shipment.
pub fn funded_sea_supply(w: &World, host: &dyn NavalAirHost, domestic: &SupplyPlanSnapshot) -> SeaSupplyFunding {
    funding::funded_sea_supply_with_balance_memo(w, host, domestic, &mut SeaBalanceMemo::default())
}

pub fn sea_supply_deliveries(w: &World, host: &dyn NavalAirHost) -> Vec<(u16, u32, u32)> {
    funding::delivery_allocation(w, host, &host.current_domestic_supply_plan(w)).0
}

pub fn deliver_sea_supply_to_hubs(w: &mut World, host: &dyn NavalAirHost) {
    let deliveries = sea_supply_deliveries(w, host);
    deliver_sea_supply_projection(w, host, &deliveries);
}

pub fn deliver_sea_supply_projection(w: &mut World, host: &dyn NavalAirHost, deliveries: &[(u16, u32, u32)]) {
    let mut grouped = BTreeMap::<(u16, u32), u32>::new();
    for &(owner, port, capacity) in deliveries {
        let n = grouped.entry((owner, port)).or_default();
        *n = n.saturating_add(capacity);
    }
    let mut best = Vec::<u32>::new();
    let mut touched = Vec::<usize>::new();
    let mut heap = BinaryHeap::new();
    for ((owner, port), capacity) in grouped {
        if best.is_empty() {
            best.resize(w.controller.len(), 0);
        }
        // Every prior nonzero slot was recorded on its first write. Reset
        // only that frontier while preserving a fresh search for each port.
        for p in touched.drain(..) {
            if let Some(slot) = best.get_mut(p) {
                *slot = 0;
            }
        }
        heap.clear();
        if let Some(slot) = best.get_mut(port as usize) {
            *slot = capacity;
        }
        touched.push(port as usize);
        heap.push((capacity, std::cmp::Reverse(port)));
        while let Some((flow, std::cmp::Reverse(p))) = heap.pop() {
            let i = p as usize;
            if best.get(i).copied() != Some(flow) {
                continue;
            }
            if w.controller.get(i).is_some_and(|&c| c == owner) && w.logistics.rail_connected.get(i).copied() != Some(RAIL_LAND) {
                // The destination port was already disrupted when funded.
                // Downstream nodes still suffer their own local disruption;
                // do not reduce the through-flow again at each rail vertex.
                let factor = if p == port {
                    1.0
                } else {
                    supply_disruption_throughput_factor(w.logistics.supply_disruption.get(i).copied().unwrap_or_default())
                };
                w.logistics.supply_by_sea(i, flow as f32 / 100.0 * factor);
            }
            let (Some(&start), Some(&end)) = (w.logistics.railway_start.get(i), w.logistics.railway_start.get(i + 1)) else {
                continue;
            };
            for edge in start as usize..end as usize {
                let Some(&q_raw) = w.logistics.railway_adj.get(edge) else {
                    continue;
                };
                let q = q_raw as usize;
                if w.logistics.rail_connected.get(q).copied() == Some(RAIL_LAND)
                    || !w.controller.get(q).is_some_and(|&c| c == owner || host.is_ally(w, CountryId(owner), c))
                {
                    continue;
                }
                let next = flow.min(supply_edge_capacity100(w, p, aoww_types::cast::to_u32(q)));
                if best.get(q).copied().is_some_and(|old| next > old) {
                    if best.get(q).copied() == Some(0) {
                        touched.push(q);
                    }
                    if let Some(slot) = best.get_mut(q) {
                        *slot = next;
                    }
                    heap.push((next, std::cmp::Reverse(aoww_types::cast::to_u32(q))));
                }
            }
        }
    }
}

pub fn state_sea_supply(w: &mut World, b: &mut Bin) {
    b.num(&mut w.naval.sea_supply_day);
    b.vec(&mut w.naval.sea_supply_shipments);
    b.vec(&mut w.naval.sea_supply_funded);
    if b.is_err() {
        return;
    }
    if w.naval.sea_supply_funded.iter().any(|&(owner, port, _)| owner as usize >= w.st.n_countries || port as usize >= w.controller.len()) {
        b.fail("invalid funded sea supply");
        return;
    }
    if w.naval.sea_supply_shipments.is_empty() && w.naval.sea_supply_day != u32::MAX
        || !w.naval.sea_supply_shipments.is_empty() && (w.naval.sea_supply_day == u32::MAX || w.naval.sea_supply_day > w.day)
    {
        b.fail("invalid sea supply day");
        return;
    }
    let mut keys = std::collections::BTreeSet::new();
    let mut reserved = vec![0u64; w.st.n_countries];
    for s in &w.logistics.transit.sailings {
        if let Some(slot) = reserved.get_mut(s.owner as usize) {
            *slot += s.convoys as u64;
        }
    }
    for s in &w.naval.sea_shipments {
        if let Some(slot) = reserved.get_mut(s.owner as usize) {
            *slot += s.convoys as u64;
        }
    }
    let mut previous = None;
    for s in &w.naval.sea_supply_shipments {
        let key = (s.owner, s.route.provinces.last().copied().unwrap_or(u32::MAX), s.route.provinces.first().copied().unwrap_or(u32::MAX));
        if previous.is_some_and(|old| old >= key) {
            b.fail("unordered sea supply shipments");
            return;
        }
        previous = Some(key);
        if s.owner as usize >= w.st.n_countries
            || s.capacity100 == 0
            || s.initial_convoys == 0
            || s.convoys > s.initial_convoys
            || !aoww_world::sea_paths::valid(&w.st.map, &s.route)
            || s.route.provinces.first().is_none_or(|&p| aoww_world::helpers::built_naval_base_level(w, p) == 0)
            || s.route.provinces.last().is_none_or(|&p| aoww_world::helpers::built_naval_base_level(w, p) == 0)
            || !keys.insert(key)
            || w.st.defines.supply_convoy_factor <= 0.0
            || !w.st.defines.supply_convoy_factor.is_finite()
            || s.capacity100 as f64 > s.initial_convoys as f64 * 100.0 / w.st.defines.supply_convoy_factor as f64
        {
            b.fail("invalid or duplicate sea supply shipment");
            return;
        }
        if let Some(slot) = reserved.get_mut(s.owner as usize) {
            *slot += s.convoys as u64;
        }
    }
    if reserved.iter().zip(&w.pools.convoys).any(|(&n, &stock)| n > aoww_types::cast::to_u64(stock.max(0))) {
        b.fail("sea supply reservations exceed convoy stock");
    }
}
