//! Exact cache-input regression witnesses; all mutations use valid synthetic inputs.
//! Warm/cold, mutation, and true-hit contracts for the corrected NetworkKey.
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::{EquipmentType, NONE};
use aoww_core::testkit::scenarios::loss_hub_trucks;
use aoww_core::testkit::scenarios::set_hub_motorization;
use aoww_core::testkit::steps::normalize_for_save;
use aoww_rules::supply as distribution;
use aoww_save::Bin;
use aoww_sim_economy::hub_trucks::hub_motorization_actual_bonus;
use aoww_sim_economy::hub_trucks::hub_trucks_valid;
use aoww_sim_economy::supply::domestic_plan::supply_distribution_graph_with_capacities;
use aoww_sim_economy::supply::domestic_plan::supply_distribution_nodes;
use aoww_sim_economy::supply::network::network_key;
use aoww_sim_economy::supply::network::network_nodes;
use aoww_sim_economy::supply::network::supply_network;
use std::sync::Arc;

fn world() -> World {
    let data = aoww_core::testkit::grid_data(24, 6, &["GER", "POL"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    let st = Arc::make_mut(&mut w.st);
    st.hub.fill(false);
    st.naval_bases.fill(0);
    let d = Arc::make_mut(&mut st.defines);
    d.capital_supply_base = 1000.0;
    d.capital_supply_civilian_factories = 0.0;
    d.capital_supply_military_factories = 0.0;
    d.capital_supply_dockyards = 0.0;
    d.capital_initial_supply_flow = 4.0;
    d.capital_starting_penalty_per_province = 1.0;
    d.capital_added_penalty_per_province = 0.0;
    d.node_initial_supply_flow = 4.0;
    d.node_flow_bonus_per_rail_level = 0.0;
    d.node_starting_penalty_per_province = 1.0;
    d.node_added_penalty_per_province = 0.0;
    d.supply_flow_penalty_crossing_rivers = 100.0;
    d.river_small_start = 0;
    d.river_small_stop = 127;
    d.supply_hub_full_motorization_truck_cost = 100.0;
    d.supply_hub_full_motorization_bonus = 0.0;
    w.buildings.supply_drop.fill(1000);
    w.equipment.train_stockpiles.fill(10000);
    w.event_queue.script_military_hour = Some(0);
    w.logistics.supply_network_cache = Default::default();
    w
}
fn roots(w: &World, caps: &[u32]) -> Vec<distribution::Root> {
    (0..w.st.n_countries as u16)
        .filter_map(|owner| {
            (caps[owner as usize] > 0).then_some(distribution::Root {
                owner,
                province: w.capital[owner as usize].raw(),
                capacity: caps[owner as usize],
            })
        })
        .collect()
}
fn own_neighbor(w: &World) -> u32 {
    let p = w.capital[0];
    *w.st
        .map
        .neighbors(p.index())
        .iter()
        .find(|&&q| w.controller[q as usize] == 0 && w.st.is_land(q as usize) && q != p && !w.capital.contains(&aoww_types::ProvinceId(q)))
        .expect("existing same-owner land border")
}
fn cold(w: &World, caps: &[u32], roots: &[distribution::Root]) -> (World, distribution::Graph, Vec<distribution::Node>) {
    let mut w = w.clone();
    // The oracle owns a separate World/cache and calls the uncached builders,
    // not a second lookup in either world's cached NetworkKey.
    w.logistics.supply_network_cache = Default::default();
    let graph = supply_distribution_graph_with_capacities(&w, aoww_core::sim::economy_rules(), caps);
    let nodes = supply_distribution_nodes::<aoww_rules::supply::NoopProfiler>(&w, &graph, roots, caps);
    (w, graph, nodes)
}
fn complete_reader_gate(w: &World) {
    let mut copy = w.clone();
    normalize_for_save(&mut copy);
    let bytes = aoww_core::testkit::encode_world_with_header(&copy).expect("full Header and state serialization");
    let mut loaded = copy.clone();
    let caps = aoww_sim_economy::supply::domestic_plan::capital_supply_capacities100(&loaded);
    let _ = supply_network(&loaded, aoww_core::sim::economy_rules(), &caps);
    assert!(!loaded.logistics.supply_network_cache.networks.lock().unwrap().is_empty());
    aoww_core::testkit::load_complete(&mut loaded, bytes.clone()).expect("complete reader validates fixture");
    assert!(loaded.logistics.supply_network_cache.networks.lock().unwrap().is_empty());
    let mut out = Bin::writer();
    out.header(&mut aoww_core::testkit::steps::save_header(&loaded));
    aoww_core::testkit::steps::state_all(&mut loaded, &mut out);
    assert_eq!(out.written().unwrap(), bytes, "complete Header roundtrip");
}

fn assert_live_truck_projection(w: &World) {
    let caps = aoww_sim_economy::supply::domestic_plan::capital_supply_capacities100(w);
    let expected: Vec<bool> = (0..w.controller.len()).map(|p| aoww_sim_economy::hub_trucks::live_hub_trucks_at(w, p as u32) > 0).collect();
    assert_eq!(
        network_key(w, aoww_core::sim::economy_rules(), &caps).inputs.live_hub_trucks,
        expected,
        "sparse candidate mask must equal original helper projection"
    );
}

#[test]
fn cached_network_shares_domestic_routes_and_refreshes_diplomatic_permissions() {
    let mut w = world();
    w.diplomacy.subjects.overlord.fill(None);
    w.diplomacy.factions.leader.fill(None);
    let caps = aoww_sim_economy::supply::domestic_plan::capital_supply_capacities100(&w);
    let roots = roots(&w, &caps);
    let original = supply_network(&w, aoww_core::sim::economy_rules(), &caps);
    assert_eq!(original.graph.allowed[0], vec![0]);
    network_nodes::<aoww_rules::supply::NoopProfiler>(&w, aoww_core::sim::economy_rules(), &original, &roots, &caps);
    assert!(original.routes.lock().unwrap().iter().any(|(key, _)| *key == roots));

    w.logistics.railway_conversion_cooldown[0] = 2;
    let rebuilt = supply_network(&w, aoww_core::sim::economy_rules(), &caps);
    assert!(!Arc::ptr_eq(&original.graph, &rebuilt.graph));
    assert_eq!(rebuilt.graph.allowed, original.graph.allowed);
    for (master, leader, allowed) in [(Some(0), None, true), (None, Some(0), true), (None, None, false)] {
        w.diplomacy.subjects.overlord[1] = master;
        w.diplomacy.factions.leader[0] = leader;
        w.diplomacy.factions.leader[1] = leader;
        let current = supply_network(&w, aoww_core::sim::economy_rules(), &caps);
        assert_eq!(current.graph.allowed[0].contains(&1), allowed);
        assert_eq!(*current.graph, supply_distribution_graph_with_capacities(&w, aoww_core::sim::economy_rules(), &caps));
    }
}

#[test]
fn cached_network_unique_map_river_edit_must_invalidate_nodes() {
    let mut w = world();
    let (p, q) = (w.capital[0], own_neighbor(&w));
    assert_eq!(w.st.map.river_index(p.raw(), q), None, "choose a real border without a preexisting river");
    let caps = aoww_sim_economy::supply::domestic_plan::capital_supply_capacities100(&w);
    let roots = roots(&w, &caps);
    let network = supply_network(&w, aoww_core::sim::economy_rules(), &caps);
    let before_nodes = network_nodes::<aoww_rules::supply::NoopProfiler>(&w, aoww_core::sim::economy_rules(), &network, &roots, &caps);
    let before_st = Arc::as_ptr(&w.st);
    let before_map = Arc::as_ptr(&w.st.map);
    let map = &mut Arc::get_mut(&mut w.st).expect("warm key must not retain Static").map;
    let map = Arc::get_mut(map).expect("legal in-place mutation requires unique Map Arc");
    let mut edges = map.river_edges.to_vec();
    edges.push((p.min(aoww_types::ProvinceId(q)).raw(), p.max(aoww_types::ProvinceId(q)).raw(), 1));
    edges.sort_unstable_by_key(|r| (r.0, r.1));
    map.set_river_edges(edges);
    assert_eq!(Arc::as_ptr(&w.st), before_st);
    assert_eq!(Arc::as_ptr(&w.st.map), before_map);
    assert!(w.st.defines.river_class(w.st.map.river_index(p.raw(), q)).is_some());
    assert!(
        !aoww_sim_economy::supply::network_cache::network_key_eq_inputs(
            &network.key,
            &network_key(&w, aoww_core::sim::economy_rules(), &caps)
        ),
        "owned river inputs must invalidate the warm key"
    );
    let (cold_world, cold_graph, cold_nodes) = cold(&w, &caps, &roots);
    assert!(*network.graph == cold_graph, "river penalty changes spread nodes, not rail graph");
    assert_ne!(*before_nodes, cold_nodes, "cold nodes must actually exercise the changed river border");
    complete_reader_gate(&cold_world);
    eprintln!("SUPPLY_CACHE_WITNESS_GATE river complete_reader=ok cold_difference=ok key_miss=ok");
    let refreshed = supply_network(&w, aoww_core::sim::economy_rules(), &caps);
    assert!(!Arc::ptr_eq(&network, &refreshed), "changed inputs must select a rebuilt network");
    let actual = network_nodes::<aoww_rules::supply::NoopProfiler>(&w, aoww_core::sim::economy_rules(), &refreshed, &roots, &caps);
    assert_eq!(*actual, cold_nodes);
}

#[test]
fn cached_network_zero_motorization_bonus_still_tracks_last_live_truck() {
    let mut w = world();
    let (p, q) = (w.capital[0], own_neighbor(&w));
    Arc::make_mut(&mut w.st).hub[q as usize] = true;
    assert!(aoww_sim_economy::supply::railway::raise_railway_path(&mut w, &[p.raw(), q], 2));
    w.equipment.stockpiles[0][EquipmentType::Motorized as usize] = 1000;
    aoww_sim_economy::hub_trucks::hub_motorization_check(&w, aoww_core::sim::economy_rules(), CountryId(0), q, 2)
        .expect("ordinary owned working hub command is legal");
    set_hub_motorization(&mut w, CountryId(0), q, 2);
    assert!(hub_trucks_valid(&w));
    let held = aoww_sim_economy::hub_trucks::live_hub_trucks_at(&w, q);
    assert!(held > 0);
    assert_live_truck_projection(&w);
    let owner = w.logistics.hub_motorization_owner[q as usize];
    let bonus = hub_motorization_actual_bonus(&w, q).to_bits();
    assert_eq!(bonus, 0.0f32.to_bits());
    w.logistics.supply_network_cache = Default::default();
    let caps = aoww_sim_economy::supply::domestic_plan::capital_supply_capacities100(&w);
    let roots = roots(&w, &caps);
    let network = supply_network(&w, aoww_core::sim::economy_rules(), &caps);
    let before_nodes = network_nodes::<aoww_rules::supply::NoopProfiler>(&w, aoww_core::sim::economy_rules(), &network, &roots, &caps);
    assert!(before_nodes.iter().find(|n| n.province == q).expect("noncapital hub node").truck_paths.is_some());
    assert!(held > 1, "exercise a nonzero-to-nonzero partial loss before the final truck");
    assert_eq!(loss_hub_trucks(&mut w, q, 1), 1);
    assert_eq!(aoww_sim_economy::hub_trucks::live_hub_trucks_at(&w, q), held - 1);
    assert_live_truck_projection(&w);
    assert_eq!(hub_motorization_actual_bonus(&w, q).to_bits(), bonus);
    assert!(
        aoww_sim_economy::supply::network_cache::network_key_eq_inputs(
            &network.key,
            &network_key(&w, aoww_core::sim::economy_rules(), &caps)
        ),
        "positive counts with unchanged zero bonus must still hit"
    );
    let partial = supply_network(&w, aoww_core::sim::economy_rules(), &caps);
    assert!(Arc::ptr_eq(&network, &partial));
    assert!(Arc::ptr_eq(
        &before_nodes,
        &network_nodes::<aoww_rules::supply::NoopProfiler>(&w, aoww_core::sim::economy_rules(), &partial, &roots, &caps)
    ));
    let (partial_world, partial_graph, partial_nodes) = cold(&w, &caps, &roots);
    assert!(*network.graph == partial_graph);
    assert_eq!(*before_nodes, partial_nodes);
    complete_reader_gate(&partial_world);
    assert_eq!(loss_hub_trucks(&mut w, q, held - 1), held - 1, "ordinary physical-loss API removes the final held truck");
    assert_eq!(aoww_sim_economy::hub_trucks::live_hub_trucks_at(&w, q), 0);
    assert_live_truck_projection(&w);
    assert_eq!(w.logistics.hub_motorization_owner[q as usize], owner);
    assert_eq!(hub_motorization_actual_bonus(&w, q).to_bits(), bonus);
    assert!(hub_trucks_valid(&w));
    assert!(
        !aoww_sim_economy::supply::network_cache::network_key_eq_inputs(
            &network.key,
            &network_key(&w, aoww_core::sim::economy_rules(), &caps)
        ),
        "last live truck changes the physical-path requirement"
    );
    let (cold_world, cold_graph, cold_nodes) = cold(&w, &caps, &roots);
    assert!(*network.graph == cold_graph);
    assert!(cold_nodes.iter().find(|n| n.province == q).unwrap().truck_paths.is_none());
    assert_ne!(*before_nodes, cold_nodes);
    complete_reader_gate(&cold_world);
    eprintln!("SUPPLY_CACHE_WITNESS_GATE trucks complete_reader=ok cold_difference=ok partial_hit=ok zero_miss=ok");
    let refreshed = supply_network(&w, aoww_core::sim::economy_rules(), &caps);
    assert!(!Arc::ptr_eq(&network, &refreshed), "zero live trucks must select a rebuilt network");
    let actual = network_nodes::<aoww_rules::supply::NoopProfiler>(&w, aoww_core::sim::economy_rules(), &refreshed, &roots, &caps);
    assert_eq!(*actual, cold_nodes);
}

#[test]
fn cached_network_unchanged_inputs_reuse_network_and_nodes() {
    let w = world();
    assert_live_truck_projection(&w);
    // Component-only projection matrix: some deliberately isolated ledger/owner
    // combinations are NOT complete save-valid Worlds. No Header claim applies
    // to this block; the untouched `w` below retains its complete reader gate.
    {
        let mut component = w.clone();
        let q = own_neighbor(&component);
        for (level, motor_owner, record_owner, held) in [
            (0, NONE, None, 0),    // no record, no fallback cost
            (2, 0, None, 0),       // legacy physical-debit fallback
            (2, 1, None, 0),       // foreign motorization owner
            (0, NONE, Some(0), 5), // record must be queried even at level zero
            (2, 0, Some(0), 0),    // zero-held record suppresses fallback
            (2, 0, Some(1), 5),    // current controller differs from record owner
            (2, 0, Some(0), 5),    // owned positive record with zero full bonus
        ] {
            component.logistics.hub_motorization[q as usize] = level;
            component.logistics.hub_motorization_owner[q as usize] = motor_owner;
            component.logistics.hub_truck_allocations.clear();
            if let Some(owner) = record_owner {
                component.logistics.hub_truck_allocations.push(aoww_sim_economy::hub_trucks::HubTruckAllocation {
                    province: q,
                    owner,
                    held,
                    ..Default::default()
                });
            }
            assert_live_truck_projection(&component);
        }
    }
    let caps = aoww_sim_economy::supply::domestic_plan::capital_supply_capacities100(&w);
    let roots = roots(&w, &caps);
    let first = supply_network(&w, aoww_core::sim::economy_rules(), &caps);
    let nodes = network_nodes::<aoww_rules::supply::NoopProfiler>(&w, aoww_core::sim::economy_rules(), &first, &roots, &caps);
    let again = supply_network(&w, aoww_core::sim::economy_rules(), &caps);
    assert!(aoww_sim_economy::supply::network_cache::network_key_eq_inputs(
        &first.key,
        &network_key(&w, aoww_core::sim::economy_rules(), &caps)
    ));
    assert!(Arc::ptr_eq(&first, &again), "correctness fix must not disable true network hits");
    assert!(Arc::ptr_eq(
        &nodes,
        &network_nodes::<aoww_rules::supply::NoopProfiler>(&w, aoww_core::sim::economy_rules(), &again, &roots, &caps)
    ));
    let (cold_world, graph, cold_nodes) = cold(&w, &caps, &roots);
    assert!(*first.graph == graph);
    assert_eq!(*nodes, cold_nodes);
    complete_reader_gate(&cold_world);
}

#[test]
fn cached_network_unique_map_neighbor_order_edit_misses_without_changing_physical_edges() {
    let mut w = world();
    let p = w.capital[0].index();
    let caps = aoww_sim_economy::supply::domestic_plan::capital_supply_capacities100(&w);
    let roots = roots(&w, &caps);
    let first = supply_network(&w, aoww_core::sim::economy_rules(), &caps);
    let before_nodes = network_nodes::<aoww_rules::supply::NoopProfiler>(&w, aoww_core::sim::economy_rules(), &first, &roots, &caps);
    let address = Arc::as_ptr(&w.st.map);
    let map = &mut Arc::get_mut(&mut w.st).expect("unique Static").map;
    let map = Arc::get_mut(map).expect("unique physical Map");
    let (a, b) = (map.adj_start[p] as usize, map.adj_start[p + 1] as usize);
    assert!(b - a > 1);
    // Preserve reciprocal edges, CSR row lengths, and each edge's exact length.
    // Only enumeration order changes: no non-physical replacement edge is made.
    map.adj[a..b].reverse();
    map.adj_len_m[a..b].reverse();
    assert_eq!(Arc::as_ptr(&w.st.map), address);
    assert!(!aoww_sim_economy::supply::network_cache::network_key_eq_inputs(
        &first.key,
        &network_key(&w, aoww_core::sim::economy_rules(), &caps)
    ));
    let (cold_world, graph, nodes) = cold(&w, &caps, &roots);
    assert!(*first.graph == graph, "this order-only case does not claim a changed sorted graph");
    assert_eq!(*before_nodes, nodes);
    complete_reader_gate(&cold_world);
    let refreshed = supply_network(&w, aoww_core::sim::economy_rules(), &caps);
    assert!(!Arc::ptr_eq(&first, &refreshed));
    assert!(*refreshed.graph == graph);
    assert_eq!(*network_nodes::<aoww_rules::supply::NoopProfiler>(&w, aoww_core::sim::economy_rules(), &refreshed, &roots, &caps), nodes);
}

/// The flows of the spread kept for node source `p`.
fn node_reach_flows(w: &World, p: usize) -> Option<Vec<(u32, i32)>> {
    let memo = w.logistics.supply_network_cache.node_reach.lock().unwrap_or_else(|e| e.into_inner());
    memo.entries.get(p).and_then(Option::as_ref).map(|e| e.flows.clone())
}

/// Spare capacity marks a kept entry: a spread builds its list at its exact
/// length, so a marked list proves the entry was reused, not spread again.
const NODE_REACH_MARK: usize = 64;
fn mark_node_reach(w: &World, p: usize) {
    let mut memo = w.logistics.supply_network_cache.node_reach.lock().unwrap_or_else(|e| e.into_inner());
    memo.entries.get_mut(p).and_then(Option::as_mut).expect("kept spread").flows.reserve_exact(NODE_REACH_MARK);
}
fn node_reach_marked(w: &World, p: usize) -> bool {
    let memo = w.logistics.supply_network_cache.node_reach.lock().unwrap_or_else(|e| e.into_inner());
    memo.entries.get(p).and_then(Option::as_ref).is_some_and(|e| e.flows.capacity() >= e.flows.len() + NODE_REACH_MARK)
}

#[test]
fn node_reach_memo_reuses_unchanged_spreads_and_drops_the_ones_a_change_touches() {
    use aoww_sim_economy::supply::domestic_plan::supply_distribution_nodes_reusing;
    let mut w = world();
    let build = |w: &World, scale: u32| {
        let caps: Vec<u32> = aoww_sim_economy::supply::domestic_plan::capital_supply_capacities100(w).iter().map(|c| c / scale).collect();
        let roots = roots(w, &caps);
        let graph = supply_distribution_graph_with_capacities(w, aoww_core::sim::economy_rules(), &caps);
        let nodes = supply_distribution_nodes_reusing::<aoww_rules::supply::NoopProfiler>(w, &graph, &roots, &caps);
        assert_eq!(nodes, cold(w, &caps, &roots).2, "reused spreads must equal the plain rebuild");
        assert!(!nodes.is_empty());
    };
    let (ger, pol) = (w.capital[0].index(), w.capital[1].index());
    build(&w, 1);
    let ger_flows = node_reach_flows(&w, ger).expect("the capital's spread is kept");
    let pol_flows = node_reach_flows(&w, pol).expect("the capital's spread is kept");
    assert!(ger_flows.len() > 1, "the fixture's capital flow reaches its neighbours");
    assert!(!node_reach_marked(&w, ger), "a fresh spread is built at its exact length");
    mark_node_reach(&w, ger);
    mark_node_reach(&w, pol);

    // Unchanged inputs, then a lower cap only: both spreads are reused.
    build(&w, 1);
    build(&w, 2);
    assert!(node_reach_marked(&w, ger), "a cap change only clamps values");
    assert!(node_reach_marked(&w, pol));

    // A province the German spread reached changes hands: only that spread runs again.
    let q = own_neighbor(&w);
    assert!(ger_flows.iter().any(|&(r, _)| r == q));
    w.controller[q as usize] = CountryId(1);
    build(&w, 1);
    assert!(!node_reach_marked(&w, ger));
    let ger_after = node_reach_flows(&w, ger).expect("respread");
    assert!(!ger_after.iter().any(|&(r, _)| r == q));
    assert!(node_reach_marked(&w, pol), "a distant change keeps the Polish spread");
    mark_node_reach(&w, ger);

    // A supply drop change next to the Polish capital drops that spread only.
    let pol_q = *w.st.map.neighbors(pol).iter().find(|&&r| w.controller[r as usize] == CountryId(1)).expect("own neighbour");
    w.buildings.supply_drop[pol_q as usize] = 2000;
    build(&w, 1);
    assert!(!node_reach_marked(&w, pol));
    assert_ne!(node_reach_flows(&w, pol), Some(pol_flows));
    assert!(node_reach_marked(&w, ger));

    // Static data edited in place drops every spread.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).capital_starting_penalty_per_province = 2.0;
    build(&w, 1);
    assert!(!node_reach_marked(&w, ger));
    assert_ne!(node_reach_flows(&w, ger), Some(ger_after));
}

#[test]
fn supply_range_invalidates_warm_network_and_matches_cold_nodes() {
    let mut w = world();
    let caps = aoww_sim_economy::supply::domestic_plan::capital_supply_capacities100(&w);
    let roots = roots(&w, &caps);
    let first = supply_network(&w, aoww_core::sim::economy_rules(), &caps);
    let _ = network_nodes::<aoww_rules::supply::NoopProfiler>(&w, aoww_core::sim::economy_rules(), &first, &roots, &caps);
    w.countries.country_mods[0].supply_node_range += 5.0;
    let changed = supply_network(&w, aoww_core::sim::economy_rules(), &caps);
    assert!(!Arc::ptr_eq(&first, &changed));
    assert!(!aoww_sim_economy::supply::network_cache::network_key_eq_inputs(
        &first.key,
        &network_key(&w, aoww_core::sim::economy_rules(), &caps)
    ));
    assert_eq!(
        *network_nodes::<aoww_rules::supply::NoopProfiler>(&w, aoww_core::sim::economy_rules(), &changed, &roots, &caps),
        cold(&w, &caps, &roots).2
    );
    assert!(Arc::ptr_eq(&changed, &supply_network(&w, aoww_core::sim::economy_rules(), &caps)));
}

#[test]
fn node_reach_memo_reopens_an_unreached_target_on_a_one_way_border() {
    use aoww_sim_economy::supply::domestic_plan::{capital_supply_capacities100, supply_distribution_nodes_reusing};
    let mut w = world();
    let capital = w.capital[0].index();
    let target = own_neighbor(&w) as usize;
    // Keep incoming links to this province, remove its outgoing row.
    let map = Arc::make_mut(&mut Arc::make_mut(&mut w.st).map);
    let start = map.adj_start[target] as usize;
    let end = map.adj_start[target + 1] as usize;
    map.adj.drain(start..end);
    map.adj_len_m.drain(start..end);
    for offset in &mut map.adj_start[target + 1..] {
        *offset -= u32::try_from(end - start).unwrap();
    }
    assert!(map.neighbors(capital).contains(&(target as u32)));
    assert!(map.neighbors(target).is_empty());
    let sample = |w: &World| {
        let caps = capital_supply_capacities100(w);
        let roots = roots(w, &caps);
        let graph = supply_distribution_graph_with_capacities(w, aoww_core::sim::economy_rules(), &caps);
        let nodes = supply_distribution_nodes_reusing::<aoww_rules::supply::NoopProfiler>(w, &graph, &roots, &caps);
        assert_eq!(nodes, cold(w, &caps, &roots).2);
        node_reach_flows(w, capital).unwrap().iter().any(|&(q, _)| q as usize == target)
    };
    w.controller[target] = CountryId(1);
    assert!(!sample(&w));
    mark_node_reach(&w, capital);
    w.controller[target] = CountryId(0);
    assert!(sample(&w));
    assert!(!node_reach_marked(&w, capital));
    w.buildings.supply_drop[target] = 100_000;
    assert!(!sample(&w));
}

#[test]
fn cloned_world_has_independent_supply_memos() {
    let w = world();
    let caps = aoww_sim_economy::supply::domestic_plan::capital_supply_capacities100(&w);
    let original = supply_network(&w, aoww_core::sim::economy_rules(), &caps);
    let copy = w.clone();
    let other = supply_network(&copy, aoww_core::sim::economy_rules(), &caps);
    assert!(!std::sync::Arc::ptr_eq(&original.routes, &other.routes));
    assert!(!std::sync::Arc::ptr_eq(&original.route_partitions, &other.route_partitions));
    assert_eq!(original.graph.allowed, other.graph.allowed);
}
