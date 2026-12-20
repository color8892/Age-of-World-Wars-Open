//! Capital capacities, the supply distribution graph, domestic plans, nodes and demand ratios.

use super::{Arc, CachedNetwork, GroundSupplyPlan, World, distribution};
use crate::EconomyHost;
use crate::hub_trucks::hub_motorization_actual_bonus;
use crate::supply::network::{network_nodes_with_potential, supply_network};
use aoww_world::state::supply::{NodeReachBase, NodeReachEntry, NodeReachMemo, SupplyDefinesSnapshot};
use aoww_world::supply_disruption_throughput_factor;
use aoww_world::{Flow, FlowReach, LogisticsState, NONE, RAIL_LAND, SOURCE_CAPITAL, SOURCE_HUB, SOURCE_NAVAL, spread_flow};

#[cfg(any(test, feature = "test-support"))]
pub fn capital_supply_capacity100(w: &World, owner: aoww_types::CountryId) -> u32 {
    let is_active = w.alive.get(owner.index()) == Some(&true)
        && w.capital.get(owner.index()).is_some_and(|&capital| w.controller.get(capital.index()) == Some(&owner));
    if !is_active {
        return 0;
    }
    let d = &w.st.defines;
    let state_holders: Vec<u16> = (0..w.state_owner.len()).map(|s| aoww_world::state_holder(w, s)).collect();
    aoww_logistics::supply::capital_supply_capacity100(
        true,
        owner.raw(),
        &state_holders,
        &w.buildings.state_civ,
        &w.buildings.state_mil,
        &w.buildings.state_dock,
        aoww_logistics::supply::CapitalSupplyDefines {
            base: d.capital_supply_base,
            civilian_factories: d.capital_supply_civilian_factories,
            military_factories: d.capital_supply_military_factories,
            dockyards: d.capital_supply_dockyards,
        },
    )
}

pub fn capital_supply_capacities100(w: &World) -> Vec<u32> {
    let active: Vec<_> = (0..aoww_types::cast::to_u16(w.st.n_countries))
        .map(|owner| {
            w.alive.get(owner as usize) == Some(&true)
                && w.capital.get(owner as usize).is_some_and(|&p| w.controller.get(p.index()) == Some(&aoww_types::CountryId(owner)))
        })
        .collect();
    let d = &w.st.defines;
    let state_holders: Vec<u16> = (0..w.state_owner.len()).map(|s| aoww_world::state_holder(w, s)).collect();
    aoww_logistics::supply::capital_supply_capacities100(
        &active,
        &state_holders,
        &w.buildings.state_civ,
        &w.buildings.state_mil,
        &w.buildings.state_dock,
        aoww_logistics::supply::CapitalSupplyDefines {
            base: d.capital_supply_base,
            civilian_factories: d.capital_supply_civilian_factories,
            military_factories: d.capital_supply_military_factories,
            dockyards: d.capital_supply_dockyards,
        },
    )
}

use aoww_world::helpers::port_capacity100;

fn supply_edge_capacity100(w: &World, a: u32, b: u32) -> u32 {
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
        ((d.railway_base_flow + d.railway_flow_per_level * f32::from(level.saturating_add(damage).saturating_sub(1))
            - d.railway_flow_penalty_per_damaged * f32::from(damage))
        .max(d.railway_min_flow)
        .max(0.0)
            * 100.0)
            .round()
            .max(0.0),
    )
}

pub fn supply_distribution_graph_with_capacities(w: &World, host: &dyn EconomyHost, capital_capacity: &[u32]) -> distribution::Graph {
    graph_with_permissions(w, host, capital_capacity, None)
}

pub(super) fn graph_with_permissions(
    w: &World,
    host: &dyn EconomyHost,
    capital_capacity: &[u32],
    permissions: Option<Vec<Vec<u16>>>,
) -> distribution::Graph {
    let _hot = host.hot_profile_timed(crate::SupplyHotSlot::Graph);
    let mut edges = Vec::new();
    let rail_range = |p: usize| {
        let start = w.logistics.railway_start.get(p).copied().unwrap_or(0) as usize;
        let end = w.logistics.railway_start.get(p + 1).copied().unwrap_or(0) as usize;
        start..end
    };
    for a in 0..w.controller.len() {
        for i in rail_range(a) {
            let Some(&b) = w.logistics.railway_adj.get(i) else { continue };
            if aoww_types::cast::to_u32(a) >= b {
                continue;
            }
            let capacity = supply_edge_capacity100(w, aoww_types::cast::to_u32(a), b);
            if capacity > 0 {
                edges.push(distribution::Edge {
                    a: aoww_types::cast::to_u32(a),
                    b,
                    capacity,
                    level: w.logistics.railway_levels.get(i).copied().unwrap_or(0),
                    owner: None,
                });
            }
        }
    }
    let on_rail = |p: usize| {
        rail_range(p).any(|i| {
            w.logistics.railway_levels.get(i).copied().unwrap_or(0).saturating_add(w.logistics.railway_damage.get(i).copied().unwrap_or(0))
                > 0
        })
    };
    for c in 0..w.st.n_countries {
        let Some(&p) = w.capital.get(c) else { continue };
        let capacity = capital_capacity.get(c).copied().unwrap_or(0);
        if capacity == 0 || on_rail(p.index()) || w.logistics.railway_conversion_cooldown.get(p.index()).copied().unwrap_or(0) > 0 {
            continue;
        }
        for &q in w.st.map.neighbors(p.index()) {
            if on_rail(q as usize) && w.logistics.railway_conversion_cooldown.get(q as usize).copied() == Some(0) {
                let best = rail_range(q as usize)
                    .map(|i| {
                        let adj = w.logistics.railway_adj.get(i).copied().unwrap_or(0);
                        let lvl = w.logistics.railway_levels.get(i).copied().unwrap_or(0);
                        (supply_edge_capacity100(w, q, adj), lvl)
                    })
                    .max()
                    .unwrap_or((0, 0));
                if best.0 > 0 {
                    edges.push(distribution::Edge {
                        a: p.raw(),
                        b: q,
                        capacity: capacity.min(best.0),
                        level: best.1,
                        owner: Some(aoww_types::cast::to_u16(c)),
                    });
                }
            }
        }
    }
    edges.sort_by_key(|e| (e.a.min(e.b), e.a.max(e.b), e.owner));
    let allowed = permissions.unwrap_or_else(|| transit_permissions(w));
    let mut graph = distribution::Graph::new(w.controller.iter().map(|c| c.raw()).collect(), allowed, edges);
    update_train_scales(w, &mut graph);
    graph
}

pub(super) fn transit_permissions(w: &World) -> Vec<Vec<u16>> {
    let n = aoww_types::cast::to_u16(w.st.n_countries);
    (0..n).map(|c| (0..n).filter(|&o| aoww_world::is_ally(w, c, o)).collect()).collect()
}

pub(super) fn update_train_scales(w: &World, graph: &mut distribution::Graph) {
    for c in 0..w.st.n_countries {
        let need = w.logistics.train_need.get(c).copied().unwrap_or(0.0);
        let d = &w.st.defines;
        let factor = if need <= d.min_train_requirement {
            1.0
        } else {
            (w.equipment.train_stockpiles.get(c).copied().unwrap_or(0) as f32 / need).clamp(d.min_train_supply_factor, 1.0)
        };
        if let Some(scale) = graph.train_scale.get_mut(c) {
            *scale = aoww_types::cast::f64_to_u32((f64::from(factor) * 1_000_000.0).round().clamp(0.0, 1_000_000.0));
        }
    }
}

pub fn domestic_supply_plan<P: distribution::SupplyProfiler>(w: &World, host: &dyn EconomyHost) -> GroundSupplyPlan {
    domestic_supply_plan_for_demand::<P>(w, host, &w.logistics.supply_demand, true)
}

pub fn current_domestic_supply_plan<P: distribution::SupplyProfiler>(w: &World, host: &dyn EconomyHost) -> GroundSupplyPlan {
    domestic_supply_plan_for_demand::<P>(w, host, &supply_demand_now(w, host), true)
}

pub fn domestic_supply_plan_for_demand<P: distribution::SupplyProfiler>(
    w: &World,
    host: &dyn EconomyHost,
    current_demand: &[i32],
    allocate: bool,
) -> GroundSupplyPlan {
    domestic_supply_plan_for_demand_with_capacities::<P>(
        w,
        host,
        current_demand,
        allocate,
        &crate::supply::domestic_plan::capital_supply_capacities100(w),
    )
}

pub fn domestic_supply_plan_for_demand_with_capacities<P: distribution::SupplyProfiler>(
    w: &World,
    host: &dyn EconomyHost,
    current_demand: &[i32],
    allocate: bool,
    capital_capacity: &[u32],
) -> GroundSupplyPlan {
    domestic_supply_plan_with_potential::<P>(w, host, current_demand, allocate, capital_capacity).0
}

pub fn domestic_supply_plan_with_potential<P: distribution::SupplyProfiler>(
    w: &World,
    host: &dyn EconomyHost,
    current_demand: &[i32],
    allocate: bool,
    capital_capacity: &[u32],
) -> (GroundSupplyPlan, Arc<Vec<i32>>) {
    let (plan, potential, _) = domestic_supply_plan_with_network_and_potential::<P>(w, host, current_demand, allocate, capital_capacity);
    (plan, potential)
}

pub fn domestic_supply_plan_with_network_and_potential<P: distribution::SupplyProfiler>(
    w: &World,
    host: &dyn EconomyHost,
    current_demand: &[i32],
    allocate: bool,
    capital_capacity: &[u32],
) -> (GroundSupplyPlan, Arc<Vec<i32>>, Arc<CachedNetwork>) {
    let network = supply_network(w, host, capital_capacity);
    let graph = network.graph.clone();
    let roots: Vec<_> = (0..aoww_types::cast::to_u16(w.st.n_countries))
        .filter_map(|owner| {
            let capacity = capital_capacity.get(owner as usize).copied().unwrap_or(0);
            let province = w.capital.get(owner as usize).map_or(u32::MAX, |c| c.raw());
            (capacity > 0).then_some(distribution::Root { owner, province, capacity })
        })
        .collect();
    let (nodes, potential) = network_nodes_with_potential::<P>(w, host, &network, &roots, capital_capacity);
    let allocation = if allocate {
        let local_supply = host.effective_local_supply(w);
        let demand: Vec<_> = current_demand
            .iter()
            .enumerate()
            .map(|(p, &n)| aoww_types::cast::to_u32(n.max(0).saturating_sub(local_supply.get(p).copied().unwrap_or(0).max(0)).max(0)))
            .collect();
        let hour = aoww_world::military_hour(w);
        let hit = w
            .logistics
            .supply_network_cache
            .ground_refresh
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .filter(|c| {
                Arc::ptr_eq(&graph, &c.graph)
                    && Arc::ptr_eq(&nodes, &c.domestic_nodes)
                    && roots == c.domestic_roots
                    && demand == c.domestic_demand
                    && w.logistics.supply_fairness_runtime.0.matches_domestic(hour, &c.settlement)
            })
            .map(|c| c.domestic_allocation.clone());
        if let Some(allocation) = hit {
            allocation
        } else {
            let mut preview = w.logistics.supply_fairness_runtime.clone();
            Arc::new(preview.allocate_uncached::<P>(hour, 0, &graph, &roots, &nodes, &demand, &[], &[], &[]))
        }
    } else {
        Default::default()
    };
    (GroundSupplyPlan { graph, roots, nodes, allocation }, potential, network)
}

pub fn supply_route_bottlenecks<P: distribution::SupplyProfiler>(
    w: &World,
    graph: &distribution::Graph,
    roots: &[distribution::Root],
) -> (Vec<u32>, Vec<u8>) {
    let capacities: Vec<_> = graph.edges.iter().map(|e| e.capacity).collect();
    let n = w.controller.len();
    let max_rail_lvl = w.st.defines.max_railway_level;
    let accumulate = |chunk: &[distribution::Root], track: bool| {
        let mut touched = Vec::new();
        let mut level = vec![0u8; n];
        let mut route_capacity = vec![0u32; n];
        thread_local! {
            static SCRATCH: std::cell::Cell<distribution::Routes> = std::cell::Cell::default();
        }
        // widest_into clears touched vertices, including across graph changes,
        // and reallocates all columns when the number of provinces changes.
        let mut routes = SCRATCH.take();
        for root in chunk {
            graph.widest_into::<P>(root, &capacities, &mut routes);
            // Unreached provinces have zero capacity and never win below.
            for &p in routes.reached() {
                let p = p as usize;
                let r_cap = routes.capacity.get(p).copied().unwrap_or(0);
                if w.controller.get(p).copied() == Some(aoww_types::CountryId(root.owner))
                    && let Some(rc_slot) = route_capacity.get_mut(p)
                    && r_cap > *rc_slot
                {
                    if track && *rc_slot == 0 {
                        touched.push(p);
                    }
                    *rc_slot = r_cap;
                    if let Some(lvl_slot) = level.get_mut(p) {
                        *lvl_slot = routes.level.get(p).copied().unwrap_or(0).min(max_rail_lvl);
                    }
                }
            }
        }
        SCRATCH.set(routes);
        (route_capacity, level, touched)
    };
    // A chunk owns two province-sized arrays. Small import lists cost less
    // to walk once than to allocate and merge one set for every worker.
    let workers = aoww_types::parallel::DOMESTIC_ROOTS_PER_WORKER.workers(rayon::current_num_threads().min(8), roots.len()).max(1);
    if workers == 1 {
        let (cap, level, _) = accumulate(roots, false);
        return (cap, level);
    }
    use rayon::prelude::*;
    // Merge only positive entries, in root order so ties keep the earlier level.
    let chunk_size = roots.len().div_ceil(workers);
    let parts: Vec<_> = roots.par_chunks(chunk_size).enumerate().map(|(i, chunk)| accumulate(chunk, i != 0)).collect();
    let mut parts = parts.into_iter();
    let Some((mut route_capacity, mut level, _)) = parts.next() else {
        return (vec![0; n], vec![0; n]);
    };
    for (cap, lvl, touched) in parts {
        for p in touched {
            if let (Some(current), Some(&candidate)) = (route_capacity.get_mut(p), cap.get(p))
                && candidate > *current
            {
                *current = candidate;
                if let (Some(slot), Some(&value)) = (level.get_mut(p), lvl.get(p)) {
                    *slot = value;
                }
            }
        }
    }
    (route_capacity, level)
}

pub fn supply_distribution_node(
    w: &World,
    p: usize,
    level_p: u8,
    capital_capacity: &[u32],
    reach: &mut FlowReach,
) -> Option<distribution::Node> {
    supply_distribution_node_memo(w, p, level_p, capital_capacity, reach, None).0
}

/// `supply_distribution_node`. With a `memo` already synced to `w`
/// (`sync_node_reach_memo`), a source whose entry has this seed's flow, steps
/// and kind reuses that spread, and a source that spreads returns its spread
/// for the memo. A spread's provinces and flows do not depend on the seed's
/// cap: every flow in it carries that cap, and `Flow::max_by_value` between
/// two such flows picks the larger flow (then fewer steps) whatever the cap.
fn supply_distribution_node_memo(
    w: &World,
    p: usize,
    level_p: u8,
    capital_capacity: &[u32],
    reach: &mut FlowReach,
    memo: Option<&NodeReachMemo>,
) -> (Option<distribution::Node>, Option<NodeReachEntry>) {
    let owner = w.controller.get(p).copied().unwrap_or(aoww_types::CountryId::NONE);
    if owner == NONE {
        return (None, None);
    }
    let d = &w.st.defines;
    let hundredths = |v: f32| aoww_types::cast::f32_to_i32((v.max(0.0) * 100.0).round().min(i32::MAX as f32));
    let capital = w.capital.get(owner.index()).is_some_and(|c| c.raw() == aoww_types::cast::to_u32(p));
    let port = aoww_world::naval_base_level(w, aoww_types::cast::to_u32(p));
    let hub = aoww_world::supply_hub_level(w, aoww_types::cast::to_u32(p)) > 0;
    if !capital && port == 0 && !hub {
        return (None, None);
    }
    let budget = capital_capacity.get(owner.index()).copied().unwrap_or(0);
    let need = w.logistics.train_need.get(owner.index()).copied().unwrap_or(0.0);
    let train = if need <= d.min_train_requirement {
        1.0
    } else {
        (w.equipment.train_stockpiles.get(owner.index()).copied().unwrap_or(0) as f32 / need).clamp(d.min_train_supply_factor, 1.0)
    };
    let disruption = supply_disruption_throughput_factor(w.logistics.supply_disruption.get(p).copied().unwrap_or(0));
    let train = if w.logistics.rail_connected.get(p).copied() == Some(RAIL_LAND) { train } else { 1.0 };
    let capacity = if capital { budget } else { aoww_types::cast::f32_to_u32((budget as f32 * train * disruption).round().max(0.0)) };
    let mut seed = Flow::NONE;
    if port > 0 {
        seed = Flow {
            flow: hundredths(d.naval_base_initial_supply_flow),
            cap: aoww_types::cast::to_i32(capacity.min(port_capacity100(w, aoww_types::cast::to_u32(p))).min(i32::MAX as u32)),
            steps: 0,
            kind: SOURCE_NAVAL,
        };
    }
    if hub {
        let node_range = w.countries.country_mods.get(owner.index()).map_or(0.0, |m| m.supply_node_range);
        let motorization = if w.logistics.hub_motorization_owner.get(p).copied() == Some(owner.raw()) {
            hub_motorization_actual_bonus(w, aoww_types::cast::to_u32(p))
        } else {
            0.0
        };
        seed = seed.max_by_value(Flow {
            flow: hundredths(d.node_initial_supply_flow + d.node_flow_bonus_per_rail_level * level_p as f32 + motorization + node_range),
            cap: aoww_types::cast::to_i32(capacity.min(i32::MAX as u32)),
            steps: 0,
            kind: SOURCE_HUB,
        });
    }
    if capital {
        seed = seed.max_by_value(Flow {
            flow: hundredths(d.capital_initial_supply_flow),
            cap: aoww_types::cast::to_i32(budget.min(i32::MAX as u32)),
            steps: 0,
            kind: SOURCE_CAPITAL,
        });
    }
    if seed.value() <= 0 {
        return (None, None);
    }
    let province = aoww_types::cast::to_u32(p);
    // Truck paths follow the spread's predecessor links, so such a source always spreads.
    let wants_truck_paths = seed.kind == SOURCE_HUB && crate::hub_trucks::live_hub_trucks_at(w, province) > 0;
    let key = (seed.flow, seed.steps, seed.kind);
    let hit = memo.filter(|_| !wants_truck_paths).and_then(|m| m.entries.get(p)).and_then(Option::as_ref).filter(|e| e.seed == key);
    // seed.value() > 0, so the cap is positive and unsigned_abs is the cast.
    let capacity = seed.cap.unsigned_abs();
    if let Some(entry) = hit {
        let reach = last_mile_from_flows(&entry.flows, seed.cap);
        return (Some(distribution::Node { owner: owner.raw(), province, capacity, reach, truck_paths: None }), None);
    }
    spread_flow(&w.st, &w.buildings.supply_drop, &w.controller, province, seed, reach);
    let entry = memo.map(|_| {
        let mut flows: Vec<(u32, i32)> = reach.iter().map(|&(q, f)| (q, f.flow)).collect();
        flows.sort_unstable();
        NodeReachEntry { seed: key, flows }
    });
    let last_mile = match &entry {
        Some(entry) => last_mile_from_flows(&entry.flows, seed.cap),
        None => {
            // Sized up front: the filter only drops, so the collect never reallocates.
            let mut last_mile = Vec::with_capacity(reach.len());
            last_mile.extend(reach.iter().filter_map(|&(q, f)| u32::try_from(f.value()).ok().filter(|&v| v > 0).map(|v| (q, v))));
            last_mile.sort_unstable();
            last_mile
        }
    };
    let truck_paths = wants_truck_paths.then(|| last_mile.iter().filter_map(|&(q, _)| reach.physical_path(province, q)).collect());
    (Some(distribution::Node { owner: owner.raw(), province, capacity, reach: last_mile, truck_paths }), entry)
}

/// A spread's last mile from its (province, flow) list sorted by province:
/// each flow's `Flow::value` under the source's cap, which all its flows carry.
/// A spread reaches each province once, so this is the sorted list the spread gives.
fn last_mile_from_flows(flows: &[(u32, i32)], cap: i32) -> Vec<(u32, u32)> {
    let mut last_mile = Vec::with_capacity(flows.len());
    last_mile.extend(flows.iter().filter_map(|&(q, flow)| {
        let value = Flow { flow, cap, steps: 0, kind: 0 }.value();
        (value > 0).then_some((q, value.unsigned_abs()))
    }));
    last_mile
}

/// The provinces a node may stand on for these roots, with their bottleneck rail level.
fn active_node_sources((route_capacity, level): &(Vec<u32>, Vec<u8>)) -> Vec<(usize, u8)> {
    route_capacity.iter().zip(level.iter()).enumerate().filter_map(|(p, (&rc, &lvl))| (rc > 0).then_some((p, lvl))).collect()
}

/// Moves `memo` to `w`. A spread reads the controller and supply drop only of
/// its reached provinces and their neighbours, so an entry none of whose
/// reached provinces is or borders a province whose controller or drop changed
/// since `memo.base` would spread the same again and is kept; the others are
/// dropped. Different static data or defines (tests edit them in place) drop all.
fn sync_node_reach_memo(memo: &mut NodeReachMemo, w: &World) {
    let n = w.controller.len();
    let same_static = memo.base.as_ref().is_some_and(|b| {
        memo.entries.len() == n
            && b.st == Arc::as_ptr(&w.st) as usize
            && b.map == Arc::as_ptr(&w.st.map) as usize
            && b.controller.len() == n
            && b.supply_drop.len() == n
            && w.buildings.supply_drop.len() == n
            && b.map_adj_start == w.st.map.adj_start
            && b.map_adj == w.st.map.adj
            && b.map_river_edges.as_slice() == w.st.map.river_edges.as_slice()
            && b.land == w.st.land
            && b.defines.eq_defines(&w.st.defines)
    });
    match memo.base.as_mut().filter(|_| same_static) {
        Some(base) => {
            if base.supply_drop == w.buildings.supply_drop && base.controller.iter().zip(&w.controller).all(|(&a, b)| a == b.raw()) {
                return;
            }
            // Changes affect a reached province and any province with an
            // outgoing edge to it. Do not assume edges are bidirectional.
            // Mark the union once even when many catchments overlap.
            if base.incoming.is_empty() {
                base.incoming.resize_with(n, Vec::new);
                for p in 0..n {
                    for &q in w.st.map.neighbors(p) {
                        if let Some(readers) = base.incoming.get_mut(q as usize) {
                            readers.push(aoww_types::cast::to_u32(p));
                        }
                    }
                }
            }
            if base.spread_readers.is_empty() {
                base.spread_readers.resize_with(n, Vec::new);
                for (source, entry) in memo.entries.iter().enumerate() {
                    if let Some(entry) = entry {
                        for &(p, _) in &entry.flows {
                            if let Some(readers) = base.spread_readers.get_mut(p as usize) {
                                readers.push(source);
                            }
                        }
                    }
                }
            }
            let mut affected = Vec::new();
            for (p, ((was, now), (drop_was, &drop_now))) in
                base.controller.iter_mut().zip(&w.controller).zip(base.supply_drop.iter_mut().zip(&w.buildings.supply_drop)).enumerate()
            {
                if *was == now.raw() && *drop_was == drop_now {
                    continue;
                }
                *was = now.raw();
                *drop_was = drop_now;
                for q in std::iter::once(p).chain(base.incoming.get(p).into_iter().flatten().map(|&q| q as usize)) {
                    if let Some(readers) = base.spread_readers.get(q) {
                        affected.extend_from_slice(readers);
                    }
                }
            }
            affected.sort_unstable();
            affected.dedup();
            for source in affected {
                if let Some(slot) = memo.entries.get_mut(source) {
                    replace_spread(slot, &mut base.spread_readers, source, None);
                }
            }
        }
        None => {
            memo.entries.clear();
            memo.base = Some(NodeReachBase {
                incoming: Vec::new(),
                spread_readers: Vec::new(),
                st: Arc::as_ptr(&w.st) as usize,
                map: Arc::as_ptr(&w.st.map) as usize,
                map_adj_start: w.st.map.adj_start.clone(),
                map_adj: w.st.map.adj.clone(),
                map_river_edges: w.st.map.river_edges.to_vec(),
                land: w.st.land.clone(),
                defines: SupplyDefinesSnapshot::from_defines(&w.st.defines),
                controller: w.controller.iter().map(|c| c.raw()).collect(),
                supply_drop: w.buildings.supply_drop.clone(),
            });
        }
    }
    memo.entries.resize_with(n, || None);
}

/// Keep the reverse index in step with removals and seed changes. The
/// cold start has no index until the first controller or drop edit.
fn replace_spread(slot: &mut Option<NodeReachEntry>, readers: &mut [Vec<usize>], source: usize, next: Option<NodeReachEntry>) {
    if !readers.is_empty() {
        if let Some(old) = slot {
            for &(p, _) in &old.flows {
                if let Some(row) = readers.get_mut(p as usize) {
                    row.retain(|&id| id != source);
                }
            }
        }
        if let Some(entry) = &next {
            for &(p, _) in &entry.flows {
                if let Some(row) = readers.get_mut(p as usize) {
                    row.push(source);
                }
            }
        }
    }
    *slot = next;
}

/// `supply_distribution_nodes`, reusing each source's last spread
/// (`NetworkCache::node_reach`) while its seed and every province it read are
/// unchanged. Equal to the rebuild, which test builds compare whenever an
/// entry was reused.
pub fn supply_distribution_nodes_reusing<P: distribution::SupplyProfiler>(
    w: &World,
    graph: &distribution::Graph,
    roots: &[distribution::Root],
    capital_capacity: &[u32],
) -> Vec<distribution::Node> {
    let routes = supply_route_bottlenecks::<P>(w, graph, roots);
    nodes_from_active(w, graph, roots, capital_capacity, &active_node_sources(&routes))
}

pub(super) fn nodes_from_active(
    w: &World,
    #[allow(unused_variables)] graph: &distribution::Graph,
    #[allow(unused_variables)] roots: &[distribution::Root],
    capital_capacity: &[u32],
    active: &[(usize, u8)],
) -> Vec<distribution::Node> {
    let nodes = nodes_from_sources(w, capital_capacity, active);
    #[cfg(any(test, feature = "test-support"))]
    assert!(
        nodes == supply_distribution_nodes::<aoww_rules::supply::NoopProfiler>(w, graph, roots, capital_capacity),
        "reused supply node spreads must equal their rebuild"
    );
    nodes
}

/// Both domestic and imported supply use the same spread rules. Only the
/// winning rail level and the rail-connected state can differ between passes.
pub(super) fn nodes_from_sources(w: &World, capital_capacity: &[u32], active: &[(usize, u8)]) -> Vec<distribution::Node> {
    if active.is_empty() {
        return Vec::new();
    }
    let cache = &w.logistics.supply_network_cache.node_reach;
    // Taken out so no lock is held across the build; a concurrent build finds
    // an empty memo and spreads every source, which gives the same nodes.
    let mut memo = std::mem::take(&mut *cache.lock().unwrap_or_else(|e| e.into_inner()));
    sync_node_reach_memo(&mut memo, w);
    let build = |reach: &mut FlowReach, a: &(usize, u8)| supply_distribution_node_memo(w, a.0, a.1, capital_capacity, reach, Some(&memo));
    let built: Vec<(Option<distribution::Node>, Option<NodeReachEntry>)> =
        if rayon::current_num_threads() <= 1 || !aoww_types::parallel::DOMESTIC_MEMO_SOURCES.open(active.len()) {
            let mut reach = FlowReach::default();
            active.iter().map(|a| build(&mut reach, a)).collect()
        } else {
            use rayon::iter::{IndexedParallelIterator, IntoParallelRefIterator, ParallelIterator};
            // Cached nodes are often cheap. Bound repeated scratch initialisation
            // without changing indexed collection or the serial memo publication.
            let grain = active.len().div_ceil(rayon::current_num_threads().min(8) * 2).max(64);
            active.par_iter().with_min_len(grain).map_init(FlowReach::default, &build).collect()
        };
    let mut nodes = Vec::with_capacity(built.len());
    for (&(p, _), (node, entry)) in active.iter().zip(built) {
        if let (Some(entry), Some(slot), Some(base)) = (entry, memo.entries.get_mut(p), memo.base.as_mut()) {
            replace_spread(slot, &mut base.spread_readers, p, Some(entry));
        }
        nodes.extend(node);
    }
    *cache.lock().unwrap_or_else(|e| e.into_inner()) = memo;
    nodes
}

#[cfg(any(test, feature = "test-support"))]
pub fn supply_distribution_nodes<P: distribution::SupplyProfiler>(
    w: &World,
    graph: &distribution::Graph,
    roots: &[distribution::Root],
    capital_capacity: &[u32],
) -> Vec<distribution::Node> {
    let active = active_node_sources(&supply_route_bottlenecks::<P>(w, graph, roots));
    if rayon::current_num_threads() <= 1 || !aoww_types::parallel::DOMESTIC_NODE_SOURCES.open(active.len()) {
        let mut nodes = Vec::new();
        let mut reach = FlowReach::default();
        for (p, lvl) in active {
            if let Some(node) = supply_distribution_node(w, p, lvl, capital_capacity, &mut reach) {
                nodes.push(node);
            }
        }
        return nodes;
    }
    use rayon::prelude::*;
    let built: Vec<Option<distribution::Node>> = active
        .par_iter()
        .map_init(FlowReach::default, |reach, &(p, lvl)| supply_distribution_node(w, p, lvl, capital_capacity, reach))
        .collect();
    built.into_iter().flatten().collect()
}

// Preserve the engine's daily demand snapshot during an hourly building
// refresh. Recomputing all moved divisions here would change unrelated
// battles simply because a distant bomb or repair split the daily cursor.
pub fn refresh_supply_demand(w: &mut World, host: &dyn EconomyHost) {
    let mut demands = std::mem::take(&mut w.logistics.supply_demand);
    fill_supply_demand(w, host, &mut demands);
    w.logistics.supply_demand = demands;
}

pub fn supply_demand_now(w: &World, host: &dyn EconomyHost) -> Vec<i32> {
    let mut demands = Vec::new();
    fill_supply_demand(w, host, &mut demands);
    demands
}

pub fn fill_supply_demand(w: &World, host: &dyn EconomyHost, demands: &mut Vec<i32>) {
    demands.clear();
    demands.resize(w.controller.len(), 0);
    let province_consumption = host.province_modifier_values(w, "supply_consumption_factor");
    let ability_hour = host.army_ability_hour(w);
    let request = |d: &aoww_world::types::Division| {
        let need = if d.strength > 0
            && !aoww_world::shared_reads::division_at_sea(&w.logistics.transit.sailings, d.id)
            && !aoww_world::shared_reads::division_in_airborne_transit(&w.air.airborne_runtime.flights, d.id)
        {
            host.division_supply_need(w, d, &province_consumption, ability_hour)
        } else {
            0
        };
        (d.loc, need)
    };
    let mut add = |(province, need): (u32, i32)| {
        if let Some(demand) = demands.get_mut(province as usize) {
            *demand = demand.saturating_add(need);
        }
    };
    // Indexed collection retains division order, even for overfull stacks.
    // Avoid a per-worker map of every province and leave script scopes on the caller.
    if aoww_types::parallel::DOMESTIC_REQUEST_DIVISIONS.open(w.divisions.len())
        && rayon::current_num_threads() > 1
        && host.independent_modifier_reads()
    {
        use rayon::prelude::*;
        thread_local! {
            static REQUESTS: std::cell::Cell<Vec<(u32, i32)>> = const { std::cell::Cell::new(Vec::new()) };
        }
        let mut requests = REQUESTS.take();
        w.divisions.par_iter().with_min_len(256).map(request).collect_into_vec(&mut requests);
        requests.iter().copied().for_each(&mut add);
        REQUESTS.set(requests);
    } else {
        w.divisions.iter().map(request).for_each(add);
    }
}

pub fn refresh_supply_ratios(supply: &[i32], logistics: &mut LogisticsState) {
    let demand = &logistics.supply_demand;
    for (p, r) in logistics.supply_ratio.iter_mut().enumerate() {
        let d = demand.get(p).copied().unwrap_or(0);
        let s = supply.get(p).copied().unwrap_or(0);
        *r = if d <= 0 { 1000 } else { aoww_types::cast::to_u16((i64::from(s) * 1000 / i64::from(d)).clamp(0, 1000)) };
    }
}
