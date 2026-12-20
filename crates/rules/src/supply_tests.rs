//! Behavior fixtures for shared budgets, multiple sources and residual rail paths.
#![allow(clippy::missing_const_for_thread_local)]
use super::*;

#[test]
fn instrumentation_preserves_allocation_and_balances_nested_scopes() {
    #[derive(Clone, Copy)]
    enum Event {
        Start(SupplyEvent),
        End(SupplyEvent),
        Count(SupplyEvent),
    }
    thread_local! { static EVENTS: std::cell::RefCell<Vec<Event>> = const { std::cell::RefCell::new(Vec::new()) }; }
    struct Guard(SupplyEvent);
    impl Drop for Guard {
        fn drop(&mut self) {
            EVENTS.with_borrow_mut(|events| events.push(Event::End(self.0)));
        }
    }
    struct Recording;
    impl SupplyProfiler for Recording {
        type Guard = Guard;
        fn start(event: SupplyEvent) -> Guard {
            EVENTS.with_borrow_mut(|events| events.push(Event::Start(event)));
            Guard(event)
        }
        fn count(event: SupplyEvent) {
            EVENTS.with_borrow_mut(|events| events.push(Event::Count(event)));
        }
    }
    let graph = graph(4, vec![edge(0, 1, 10)]);
    let roots = [root(0, 20)];
    let nodes = [node(1, 20, vec![(2, 100), (3, 100)])];
    let demand = [0, 0, 13, 7];
    let plain = allocate(&graph, &roots, &nodes, &demand, &[0], &[0], &[vec![0, 0]]);
    let recorded = allocate_with_carry::<Recording>(&graph, &roots, &nodes, &demand, &[0], &[0], &[vec![0, 0]], &mut Default::default());
    assert_eq!(
        (&plain.delivered, &plain.root_used, &plain.edge_used, &plain.node_used, &plain.link_used),
        (&recorded.delivered, &recorded.root_used, &recorded.edge_used, &recorded.node_used, &recorded.link_used)
    );
    let events = EVENTS.with_borrow_mut(std::mem::take);
    let mut stack = Vec::new();
    let mut starts = Vec::new();
    let mut counts = Vec::new();
    for event in events {
        match event {
            Event::Start(event) => {
                starts.push(event);
                stack.push(event);
            }
            Event::End(event) => assert_eq!(stack.pop(), Some(event), "guard scope/order changed"),
            Event::Count(event) => counts.push(event),
        }
    }
    assert!(stack.is_empty());
    assert_eq!(starts.first(), Some(&SupplyEvent::Allocate));
    for event in [
        SupplyEvent::AllocSetup,
        SupplyEvent::AllocRoutes,
        SupplyEvent::Widest,
        SupplyEvent::AllocPropose,
        SupplyEvent::AllocSettle,
        SupplyEvent::AllocInvalidate,
    ] {
        assert!(starts.contains(&event), "missing scope {event:?}");
    }
    for event in [SupplyEvent::AllocRound, SupplyEvent::RouteBuilt, SupplyEvent::Proposal] {
        assert!(counts.contains(&event), "missing counter {event:?}");
    }
}

fn edge(a: u32, b: u32, capacity: u32) -> Edge {
    Edge { a, b, capacity, level: 1, owner: None }
}
fn graph(n: usize, edges: Vec<Edge>) -> Graph {
    Graph::new(vec![0; n], vec![vec![0]], edges)
}
fn root(province: u32, capacity: u32) -> Root {
    Root { owner: 0, province, capacity }
}
fn node(province: u32, capacity: u32, reach: Vec<(u32, u32)>) -> Node {
    Node { owner: 0, province, capacity, reach, truck_paths: None }
}

#[test]
fn supply_distribution_combines_two_sources_in_one_province() {
    let g = graph(3, vec![edge(0, 2, 100), edge(1, 2, 100)]);
    let a = allocate(&g, &[root(0, 100), root(1, 100)], &[node(2, 200, vec![(2, 200)])], &[0, 0, 200], &[], &[], &[]);
    assert_eq!(a.delivered, vec![0, 0, 200]);
    assert_eq!(a.root_used, vec![100, 100]);
    assert_eq!(a.edge_used, vec![100, 100]);
}
#[test]
fn supply_distribution_shared_source_is_demand_proportional() {
    let g = graph(3, vec![edge(0, 1, 1000), edge(0, 2, 1000)]);
    let a = allocate(&g, &[root(0, 100)], &[node(1, 1000, vec![(1, 1000)]), node(2, 1000, vec![(2, 1000)])], &[0, 100, 300], &[], &[], &[]);
    assert_eq!(a.delivered, vec![0, 25, 75]);
    assert_eq!(a.root_used, vec![100]);
}
#[test]
fn supply_distribution_branch_hubs_share_one_physical_bottleneck() {
    let g = graph(4, vec![edge(0, 1, 100), edge(1, 2, 1000), edge(1, 3, 1000)]);
    let a =
        allocate(&g, &[root(0, 1000)], &[node(2, 1000, vec![(2, 1000)]), node(3, 1000, vec![(3, 1000)])], &[0, 0, 100, 100], &[], &[], &[]);
    assert_eq!(a.delivered, vec![0, 0, 50, 50]);
    assert_eq!(a.edge_used[0], 100);
    assert_eq!(a.root_used[0], 100);
}
#[test]
fn supply_distribution_uses_alternate_path_after_widest_is_exhausted() {
    let g = graph(4, vec![edge(0, 1, 80), edge(1, 3, 80), edge(0, 2, 60), edge(2, 3, 60)]);
    let a = allocate(&g, &[root(0, 140)], &[node(3, 200, vec![(3, 200)])], &[0, 0, 0, 140], &[], &[], &[]);
    assert_eq!(a.delivered[3], 140);
    assert_eq!(a.edge_used, vec![80, 80, 60, 60]);
}
#[test]
fn active_links_preserve_original_indices_through_sparse_reservations_and_workspace_reuse() {
    let g = graph(6, vec![edge(0, 1, 100), edge(0, 2, 100)]);
    let nodes = [node(1, 5, vec![(0, 1), (2, 9)]), node(2, 100, vec![(0, 20), (1, 30), (2, 40), (3, 50), (4, 60), (5, 70)])];
    for p in [5, 1, 3, 4, 2, 0, 5] {
        let mut wanted = [0; 6];
        wanted[p] = 90;
        let mut reserved = vec![100; 6];
        reserved[p] = nodes[1].reach[p].1 - 7;
        let a = allocate(&g, &[root(0, 100)], &nodes, &wanted, &[], &[5], &[vec![], reserved]);
        let mut used = vec![0; 6];
        used[p] = 7;
        assert_eq!(a.delivered, used);
        assert_eq!(a.edge_used, [0, 7]);
        assert_eq!(a.link_used, [vec![0; 2], used]);
    }
}

#[test]
fn supply_distribution_respects_domestic_export_and_last_mile_reservations() {
    let g = graph(2, vec![edge(0, 1, 150)]);
    let a = allocate(&g, &[root(0, 1000)], &[node(1, 120, vec![(1, 100)])], &[0, 1000], &[70], &[60], &[vec![55]]);
    assert_eq!(a.delivered[1], 45);
    assert_eq!(a.node_used[0], 45);
    assert_eq!(a.edge_used[0], 45);
    assert_eq!(a.link_used, vec![vec![45]]);
}
#[test]
fn supply_distribution_opposite_directions_share_the_same_rail() {
    let g = Graph::new(vec![0, 1, 0, 1], vec![vec![0, 1], vec![0, 1]], vec![edge(0, 1, 100), edge(1, 2, 1000), edge(0, 3, 1000)]);
    let a = allocate(
        &g,
        &[Root { owner: 0, province: 0, capacity: 1000 }, Root { owner: 1, province: 1, capacity: 1000 }],
        &[
            Node { owner: 0, province: 2, capacity: 1000, reach: vec![(2, 1000)], truck_paths: None },
            Node { owner: 1, province: 3, capacity: 1000, reach: vec![(3, 1000)], truck_paths: None },
        ],
        &[0, 0, 100, 100],
        &[],
        &[],
        &[],
    );
    assert_eq!(a.delivered, vec![0, 0, 50, 50]);
    assert_eq!(a.edge_used[0], 100);
}
#[test]
fn supply_distribution_path_bottleneck_level_excludes_large_incident_branch() {
    let mut edges = vec![edge(0, 1, 100), edge(1, 2, 300), edge(2, 3, 300)];
    edges[1].level = 5;
    edges[2].level = 5;
    let g = graph(4, edges);
    let routes = g.widest(&root(0, 300), &[100, 300, 300]);
    assert_eq!(routes.level[2], 1);
    assert_eq!(routes.capacity[2], 100);
}
#[test]
fn supply_distribution_blocked_or_unallied_path_delivers_zero() {
    let g = Graph::new(vec![0, 1, 0], vec![vec![0], vec![1]], vec![edge(0, 1, 100), edge(1, 2, 100)]);
    let a = allocate(&g, &[root(0, 100)], &[node(2, 100, vec![(2, 100)])], &[0, 0, 100], &[], &[], &[]);
    assert_eq!(a.delivered[2], 0);
    assert_eq!(a.root_used[0], 0);
    let g = graph(2, vec![edge(0, 1, 100)]);
    let a = allocate(&g, &[root(0, 100)], &[node(1, 100, vec![(1, 100)])], &[0, 100], &[100], &[], &[]);
    assert_eq!(a.delivered[1], 0);
}
#[test]
fn supply_distribution_train_shortage_limits_cargo_on_the_actual_bottleneck() {
    let mut g = graph(3, vec![edge(0, 1, 1000), edge(1, 2, 1000)]);
    g.train_scale[0] = 500_000;
    let a = allocate(&g, &[root(0, 2000)], &[node(2, 1000, vec![(2, 1000)])], &[0, 0, 1000], &[], &[], &[]);
    assert_eq!(a.delivered[2], 500);
    assert_eq!(a.root_used[0], 500);
    assert_eq!(a.edge_used, vec![1000, 1000]);
}

fn target_matches_full(g: &Graph, root: &Root, remaining: &[u32], target: u32, scratch: &mut Routes) -> Option<(u32, Vec<usize>)> {
    let full = g.widest(root, remaining);
    let expected = full.path(root.province, target).map(|path| (full.capacity[target as usize], path));
    let actual = g.widest_path_into::<NoopProfiler>(root, remaining, target, scratch);
    assert_eq!(actual, expected, "root {root:?}, target {target}, graph {g:?}");
    assert_eq!(scratch.capacity[target as usize], full.capacity[target as usize]);
    assert_eq!(scratch.level[target as usize], full.level[target as usize]);
    actual
}

#[test]
fn targeted_widest_exhaustive_small_graphs_match_complete_search() {
    let pairs = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];
    let mut scratch = Routes::default();
    // All four-vertex undirected graphs with each edge absent or capacity 1/3.
    for mut configuration in 0..3usize.pow(pairs.len() as u32) {
        let mut edges = Vec::new();
        for (index, &(a, b)) in pairs.iter().enumerate() {
            let capacity = [0, 1, 3][configuration % 3];
            configuration /= 3;
            let mut value = edge(a, b, capacity);
            value.level = index as u8 + 1;
            edges.push(value);
        }
        let remaining: Vec<_> = edges.iter().map(|e| e.capacity).collect();
        let g = graph(4, edges);
        for province in 0..4 {
            for capacity in [0, 2, 5] {
                for target in 0..4 {
                    target_matches_full(&g, &root(province, capacity), &remaining, target, &mut scratch);
                }
            }
        }
    }
}

#[test]
fn targeted_widest_preserves_fixed_equal_width_ties_levels_and_stale_heap_paths() {
    let mut edges =
        vec![edge(0, 1, 10), edge(0, 2, 10), edge(1, 3, 10), edge(2, 3, 10), edge(0, 4, 4), edge(1, 4, 8), edge(3, 4, 8), edge(4, 5, 2)];
    edges[0].level = 3;
    edges[2].level = 4;
    edges[5].level = 2;
    edges[7].level = 6;
    let remaining: Vec<_> = edges.iter().map(|e| e.capacity).collect();
    let g = graph(6, edges);
    let mut scratch = Routes::default();
    assert_eq!(target_matches_full(&g, &root(0, 10), &remaining, 3, &mut scratch), Some((10, vec![0, 2])));
    assert_eq!(scratch.level[3], 3, "lower province wins the equal-width parent tie");
    assert_eq!(target_matches_full(&g, &root(0, 10), &remaining, 4, &mut scratch), Some((8, vec![0, 5])));
    assert_eq!(scratch.level[4], 2);
    assert!(!scratch.heap.is_empty(), "the obsolete width-4 target entry is still pending");
    assert_eq!(target_matches_full(&g, &root(0, 10), &remaining, 5, &mut scratch), Some((2, vec![0, 5, 7])));
    assert_eq!(scratch.level[5], 2, "stale entries before a farther target cannot replace its settled chain");
}

#[test]
fn targeted_widest_reuses_partial_scratch_across_targets_then_complete_search() {
    let g = graph(7, (1..7).map(|p| edge(0, p, 10)).collect());
    let remaining = vec![10; g.edges.len()];
    let mut scratch = Routes::default();
    for target in [1, 6, 0, 2, 5] {
        target_matches_full(&g, &root(0, 10), &remaining, target, &mut scratch);
    }
    let expected = g.widest(&root(0, 10), &remaining);
    g.widest_into::<NoopProfiler>(&root(0, 10), &remaining, &mut scratch);
    assert_eq!(scratch.capacity, expected.capacity);
    assert_eq!(scratch.previous, expected.previous);
    assert_eq!(scratch.level, expected.level);
    assert_eq!(scratch.reached(), expected.reached());
    assert!(scratch.heap.is_empty());
    // Resizing the reused arrays also clears pending partial-search state.
    let smaller = graph(2, vec![edge(0, 1, 3)]);
    assert_eq!(target_matches_full(&smaller, &root(0, 5), &[3], 1, &mut scratch), Some((3, vec![0])));
    assert_eq!(scratch.capacity.len(), 2);
}

#[test]
fn targeted_widest_invalid_zero_unreachable_and_disallowed_roots_reset_scratch() {
    let g = Graph::new(vec![0, 0, 1, 0, 0], vec![vec![0], vec![1]], vec![edge(0, 1, 5), edge(1, 2, 5)]);
    let mut scratch = Routes::default();
    assert_eq!(target_matches_full(&g, &root(0, 9), &[5, 5], 1, &mut scratch), Some((5, vec![0])));
    assert_eq!(target_matches_full(&g, &root(0, 9), &[5, 5], 0, &mut scratch), Some((9, vec![])));
    for (r, target) in [(root(0, 0), 1), (root(99, 9), 1), (root(0, 9), 2), (root(0, 9), 4)] {
        assert_eq!(target_matches_full(&g, &r, &[5, 5], target, &mut scratch), None);
    }
    for (r, target) in
        [(root(0, 9), u32::MAX), (Root { owner: u16::MAX, province: 0, capacity: 9 }, 0), (Root { owner: 1, province: 0, capacity: 9 }, 1)]
    {
        assert_eq!(g.widest_path_into::<NoopProfiler>(&r, &[5, 5], target, &mut scratch), None);
        assert!(scratch.capacity.iter().all(|&n| n == 0));
        assert!(scratch.previous.iter().all(Option::is_none));
        assert!(scratch.reached().is_empty() && scratch.heap.is_empty());
    }
    let empty = graph(0, vec![]);
    assert_eq!(empty.widest_path_into::<NoopProfiler>(&root(0, 1), &[], 0, &mut scratch), None);
    assert!(scratch.capacity.is_empty());
}

#[test]
fn targeted_widest_matches_train_residual_and_foreign_edge_rules() {
    let mut foreign = edge(0, 1, 12);
    foreign.owner = Some(1);
    let mut owned = edge(3, 1, 8);
    owned.owner = Some(0);
    let mut g = Graph::new(vec![0, 0, 1, 0], vec![vec![0, 1], vec![1]], vec![foreign, edge(0, 2, 12), edge(2, 3, 10), owned]);
    let mut scratch = Routes::default();
    for scale in [0, 250_000, 500_000, 1_000_000] {
        g.train_scale[0] = scale;
        for remaining in [[12, 12, 10, 8], [12, 12, 0, 8], [0, 2, 10, 8]] {
            for target in 0..4 {
                target_matches_full(&g, &root(0, 20), &remaining, target, &mut scratch);
            }
        }
    }
    g.train_scale[0] = 500_000;
    assert_eq!(target_matches_full(&g, &root(0, 20), &[12, 12, 10, 8], 1, &mut scratch), Some((4, vec![1, 2, 3])));
    let foreign_root = Root { owner: 1, province: 2, capacity: 20 };
    assert_eq!(target_matches_full(&g, &foreign_root, &[12, 12, 10, 8], 1, &mut scratch), None);
}

#[test]
fn targeted_widest_stops_with_pending_work_and_discovers_fewer_provinces() {
    let mut edges = vec![edge(0, 1, 100), edge(0, 2, 100)];
    edges.extend((2..31).map(|p| edge(p, p + 1, 100)));
    let g = graph(32, edges);
    let remaining = vec![100; g.edges.len()];
    let full = g.widest(&root(0, 100), &remaining);
    let mut scratch = Routes::default();
    assert_eq!(target_matches_full(&g, &root(0, 100), &remaining, 1, &mut scratch), Some((100, vec![0])));
    // The first neighbor already attains the upper bound. The other
    // branch need not even be enqueued.
    assert_eq!(scratch.reached(), &[0, 1]);
    assert!(scratch.heap.is_empty());
    // Reverse the target order to exercise clearing a partially used heap.
    assert_eq!(target_matches_full(&g, &root(0, 100), &remaining, 2, &mut scratch), Some((100, vec![1])));
    assert!(!scratch.heap.is_empty(), "the non-target branch remains queued");
    assert_eq!(scratch.reached(), &[0, 1, 2]);
    assert!(scratch.reached().len() < full.reached().len(), "this must not be an always-full implementation");
    assert_eq!(target_matches_full(&g, &root(0, 100), &remaining, 1, &mut scratch), Some((100, vec![0])));
    assert!(scratch.heap.is_empty());
    assert_eq!(scratch.reached(), &[0, 1]);
}

#[test]
fn targeted_widest_repeated_source_funding_preserves_complete_residual_ledger() {
    #[derive(Debug, PartialEq, Eq)]
    struct Step {
        funded: u32,
        country: u32,
        ports: std::collections::BTreeMap<u32, u32>,
        used: Vec<u32>,
        remaining: Vec<u32>,
    }
    fn trace<const TARGET_ONLY: bool>(g: &Graph) -> Vec<Step> {
        let mut country = 11u32;
        let mut ports = std::collections::BTreeMap::from([(0u32, 4u32), (2, 12), (3, 20)]);
        let mut used = vec![0u32; g.edges.len()];
        let mut remaining: Vec<_> = g.edges.iter().map(|e| e.capacity).collect();
        let mut routes = Routes::default();
        let mut trace = Vec::new();
        for (source, request) in [(3u32, 7u32), (3, 7), (3, 1), (2, 3), (0, 1)] {
            let port = ports.get_mut(&source).unwrap();
            let wanted = request.min(country).min(*port);
            let mut funded = 0u32;
            while funded < wanted {
                let root = root(0, country);
                let found = if TARGET_ONLY {
                    g.widest_path_into::<NoopProfiler>(&root, &remaining, source, &mut routes)
                } else {
                    g.widest_into::<NoopProfiler>(&root, &remaining, &mut routes);
                    routes.path(root.province, source).map(|path| (routes.capacity[source as usize], path))
                };
                let Some((capacity, path)) = found else {
                    break;
                };
                let amount = (wanted - funded).min(capacity).min(country);
                if amount == 0 {
                    break;
                }
                let slots = g.rail_slot_charge(root.owner, amount) as u32;
                for edge in path {
                    used[edge] = used[edge].saturating_add(slots);
                    remaining[edge] = g.edges[edge].capacity.saturating_sub(used[edge]);
                }
                country -= amount;
                *port -= amount;
                funded += amount;
            }
            trace.push(Step { funded, country, ports: ports.clone(), used: used.clone(), remaining: remaining.clone() });
        }
        trace
    }
    let mut g = graph(4, vec![edge(0, 1, 4), edge(1, 3, 4), edge(0, 2, 5), edge(2, 3, 5)]);
    let full = trace::<false>(&g);
    assert_eq!(full.iter().map(|step| step.funded).collect::<Vec<_>>(), vec![7, 2, 0, 0, 1]);
    assert_eq!(trace::<true>(&g), full);
    g.train_scale[0] = 500_000;
    assert_eq!(trace::<true>(&g), trace::<false>(&g));
}

#[test]
fn import_allocation_preserves_zero_rows_and_clears_stale_credit_without_a_source() {
    let graph = Graph::new(vec![0, 1, 1], vec![vec![0], vec![1]], vec![edge(1, 2, 8)]);
    let local = node(0, 10, vec![(0, 10), (2, 10)]);
    let funded = Node { owner: 1, ..node(2, 9, vec![(2, 9)]) };
    let roots = [root(0, 0), Root { owner: 1, ..root(1, 9) }];
    let mut credit = std::collections::BTreeMap::from([((0, 0, 0, 0), 99_999)]);
    let result = allocate_with_carry::<NoopProfiler>(
        &graph,
        &roots,
        &[local.clone(), funded.clone()],
        &[20, 0, 12],
        &[2],
        &[0, 0],
        &[vec![0, 0], vec![1]],
        &mut credit,
    );
    assert!(credit.is_empty());
    assert_eq!(result.delivered, [0, 0, 6]);
    assert_eq!(result.root_used, [0, 6]);
    assert_eq!(result.link_used, [vec![0, 0], vec![6]]);
    let mut other = std::collections::BTreeMap::from([((1, 2, 1, 2), 111_111)]);
    let empty = allocate_with_carry::<NoopProfiler>(&graph, &[], &[local, funded], &[20, 0, 12], &[], &[], &[], &mut other);
    assert!(other.is_empty());
    assert_eq!(empty.link_used, [vec![0, 0], vec![0]]);
    assert_eq!(empty.delivered, [0, 0, 0]);
}
