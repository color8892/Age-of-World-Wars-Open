//! Widest-path work is independent across owners before shared rail capacity
//! is spent. Only this read-only projection can be reused. Allocation still
//! competes for the same edges, with the original global request order.
use super::distribution::{Edge, Graph, Root, Routes, SupplyProfiler};
use aoww_world::state::supply::{OwnerRoutes, RoutePartitions};
use rayon::prelude::*;
use std::collections::BTreeSet;
use std::sync::Arc;

#[derive(Default)]
struct RouteChanges {
    controllers: BTreeSet<u16>,
    private: BTreeSet<u16>,
    borders: BTreeSet<(u16, u16)>,
}

/// Edges are in canonical order, including owner-specific capital links.
/// An insertion shifts compact edge indices but never changes the relative
/// traversal order of surviving edges. No cached result contains edge indices.
fn changed_controllers(old: &Graph, new: &Graph) -> RouteChanges {
    let mut borders = BTreeSet::new();
    let mut private = BTreeSet::new();
    let mut changed = BTreeSet::new();
    if old.controller != new.controller {
        for (&a, &b) in old.controller.iter().zip(&new.controller) {
            if a != b {
                changed.extend([a, b]);
            }
        }
    }
    let mut touch = |graph: &Graph, e: &Edge| {
        // A private bootstrap link is never traversable by another owner,
        // even if that owner has transit rights at both endpoints.
        if let Some(owner) = e.owner {
            private.insert(owner);
            return;
        }
        // A shared edge requires permission at both ends, including the
        // root. Keep old and new endpoint pairs for removals and additions.
        if let (Some(&a), Some(&b)) = (graph.controller.get(e.a as usize), graph.controller.get(e.b as usize)) {
            if a == b {
                changed.insert(a);
            } else {
                borders.insert((a.min(b), a.max(b)));
            }
        }
    };
    let key = |e: &Edge| (e.a.min(e.b), e.a.max(e.b), e.owner);
    let mut before = old.edges.iter().peekable();
    let mut after = new.edges.iter().peekable();
    while let (Some(&a), Some(&b)) = (before.peek(), after.peek()) {
        if a == b {
            before.next();
            after.next();
        } else if key(a) <= key(b) {
            touch(old, a);
            before.next();
        } else {
            touch(new, b);
            after.next();
        }
    }
    for e in before {
        touch(old, e);
    }
    for e in after {
        touch(new, e);
    }
    RouteChanges { controllers: changed, private, borders }
}

/// A route can use a changed controller only if its owner has access.
/// Compare both old and new control and the complete permission row. This
/// covers newly reachable paths as well as cuts through allied territory.
pub(super) fn inherit(old: &Arc<Graph>, new: &Arc<Graph>, parts: &RoutePartitions) -> RoutePartitions {
    if Arc::ptr_eq(old, new) {
        return parts.clone();
    }
    if old.controller.len() != new.controller.len() || old.allowed.len() != new.allowed.len() {
        return Default::default();
    }
    let RouteChanges { controllers: changed, private, borders } = changed_controllers(old, new);
    let mut inherited = parts.lock().unwrap_or_else(|e| e.into_inner()).clone();
    for (i, row) in inherited.iter_mut().enumerate() {
        if private.contains(&aoww_types::cast::to_u16(i))
            || old.train_scale.get(i) != new.train_scale.get(i)
            || old.allowed.get(i) != new.allowed.get(i)
            || new.allowed.get(i).is_none_or(|countries| {
                countries.iter().any(|c| changed.contains(c)) || borders.iter().any(|(a, b)| countries.contains(a) && countries.contains(b))
            })
        {
            row.clear();
        }
    }
    Arc::new(std::sync::Mutex::new(inherited))
}

#[derive(Default)]
struct Scratch {
    work: Routes,
    slots: Vec<Option<usize>>,
}

fn search<P: SupplyProfiler>(graph: &Graph, capacities: &[u32], roots: Vec<Root>, prefix: Option<Arc<OwnerRoutes>>) -> Arc<OwnerRoutes> {
    thread_local! {
        static SCRATCH: std::cell::Cell<Scratch> = std::cell::Cell::default();
    }
    let mut scratch = SCRATCH.take();
    scratch.slots.resize(graph.controller.len(), None);
    // Only append to a validated ordered prefix. Its winners already have
    // priority over every new root, including when capacities tie.
    let mut reached = Vec::new();
    let mut pending = roots.as_slice();
    if let Some(base) = prefix
        && let Some(tail) = pending.strip_prefix(base.roots.as_slice())
    {
        pending = tail;
        reached.clone_from(&base.reached);
        for (index, &(p, _, _)) in reached.iter().enumerate() {
            if let Some(slot) = scratch.slots.get_mut(p as usize) {
                *slot = Some(index);
            }
        }
    }
    for root in pending {
        graph.widest_into::<P>(root, capacities, &mut scratch.work);
        for &p in scratch.work.reached() {
            let i = p as usize;
            if graph.controller.get(i) != Some(&root.owner) {
                continue;
            }
            let Some(slot) = scratch.slots.get_mut(i) else {
                continue;
            };
            let capacity = scratch.work.capacity.get(i).copied().unwrap_or(0);
            let level = scratch.work.level.get(i).copied().unwrap_or(0);
            if let Some(j) = *slot {
                // Strictly better only: earlier roots win a tie.
                if let Some(hit) = reached.get_mut(j)
                    && capacity > hit.1
                {
                    *hit = (p, capacity, level);
                }
            } else {
                *slot = Some(reached.len());
                reached.push((p, capacity, level));
            }
        }
    }
    for &(p, _, _) in &reached {
        if let Some(slot) = scratch.slots.get_mut(p as usize) {
            *slot = None;
        }
    }
    SCRATCH.set(scratch);
    Arc::new(OwnerRoutes { roots, reached })
}

pub(super) fn project<P: SupplyProfiler>(graph: &Graph, parts: &RoutePartitions, roots: &[Root], max_level: u8) -> (Vec<u32>, Vec<u8>) {
    let mut groups = vec![Vec::new(); graph.allowed.len()];
    for root in roots {
        if let Some(group) = groups.get_mut(root.owner as usize) {
            group.push(root.clone());
        }
    }
    let mut ready = Vec::new();
    let mut misses = Vec::new();
    {
        let saved = parts.lock().unwrap_or_else(|e| e.into_inner());
        for (i, group) in groups.into_iter().enumerate().filter(|(_, group)| !group.is_empty()) {
            let best = saved
                .get(i)
                .into_iter()
                .flatten()
                .filter(|entry| group.starts_with(&entry.roots))
                .max_by_key(|entry| entry.roots.len())
                .cloned();
            match best {
                Some(hit) if hit.roots.len() == group.len() => ready.push(hit),
                prefix => misses.push((i, group, prefix)),
            }
        }
    }
    if !misses.is_empty() {
        let capacities: Vec<_> = graph.edges.iter().map(|e| e.capacity).collect();
        let build = |(i, group, prefix)| (i, search::<P>(graph, &capacities, group, prefix));
        let built: Vec<_> =
            if aoww_types::parallel::ROUTE_UPDATE_MISSES.open(misses.len()) && (2..=8).contains(&rayon::current_num_threads()) {
                // A few large owners can dominate a partial refresh. Keep
                // enough independent ranges for all workers on a small miss set.
                let grain = (misses.len() / (2 * rayon::current_num_threads())).clamp(1, 4);
                misses.into_par_iter().with_min_len(grain).map(build).collect()
            } else {
                misses.into_iter().map(build).collect()
            };
        let mut saved = parts.lock().unwrap_or_else(|e| e.into_inner());
        saved.resize_with(graph.allowed.len(), Vec::new);
        for (i, part) in built {
            if let Some(row) = saved.get_mut(i)
                && !row.iter().any(|p| p.roots == part.roots)
            {
                // Domestic and imported roots alternate. Bound retained history
                // even during a long sequence of different convoy deliveries.
                if row.len() >= 3 {
                    row.remove(0);
                }
                row.push(part.clone());
            }
            ready.push(part);
        }
    }
    let mut capacity = vec![0; graph.controller.len()];
    let mut levels = vec![0; graph.controller.len()];
    // Each province has exactly one controller. Different owners never write
    // the same slot, irrespective of which entries were hits or misses.
    for part in ready {
        for &(p, cap, level) in &part.reached {
            if let (Some(c), Some(l)) = (capacity.get_mut(p as usize), levels.get_mut(p as usize)) {
                *c = cap;
                *l = level.min(max_level);
            }
        }
    }
    (capacity, levels)
}

#[cfg(test)]
mod tests {
    use super::{Arc, Edge, Graph, Root, RoutePartitions, inherit, project};
    use aoww_rules::supply::NoopProfiler;

    fn graph() -> Graph {
        Graph::new(
            vec![0, 1, 0, 2, 2, 2],
            vec![vec![0, 1], vec![1], vec![2]],
            vec![
                Edge { a: 0, b: 1, capacity: 40, level: 2, owner: None },
                Edge { a: 1, b: 2, capacity: 40, level: 3, owner: None },
                Edge { a: 3, b: 4, capacity: 50, level: 4, owner: None },
                Edge { a: 4, b: 5, capacity: 50, level: 1, owner: None },
            ],
        )
    }

    fn roots() -> Vec<Root> {
        vec![
            Root { owner: 0, province: 0, capacity: 80 },
            Root { owner: 1, province: 1, capacity: 90 },
            Root { owner: 2, province: 3, capacity: 80 },
            Root { owner: 2, province: 5, capacity: 90 },
        ]
    }

    #[test]
    fn appending_roots_preserves_order_and_reuses_unclamped_routes() {
        let g = graph();
        let parts = RoutePartitions::default();
        let mut inputs = roots();
        let extra = inputs.pop().unwrap();
        project::<NoopProfiler>(&g, &parts, &inputs, 0);
        use aoww_rules::supply::{SupplyEvent, SupplyProfiler};
        use std::sync::atomic::{AtomicUsize, Ordering};
        static SEARCHES: AtomicUsize = AtomicUsize::new(0);
        struct Count;
        impl SupplyProfiler for Count {
            type Guard = ();
            fn start(event: SupplyEvent) {
                if matches!(event, SupplyEvent::Widest) {
                    SEARCHES.fetch_add(1, Ordering::Relaxed);
                }
            }
            fn count(_: SupplyEvent) {}
        }
        inputs.push(extra);
        assert_eq!(project::<Count>(&g, &parts, &inputs, 5), full(&g, &inputs, 5));
        assert_eq!(SEARCHES.load(Ordering::Relaxed), 1);
        inputs.swap(2, 3);
        assert_eq!(project::<NoopProfiler>(&g, &parts, &inputs, 5), full(&g, &inputs, 5));
        inputs[2].capacity = 1;
        assert_eq!(project::<NoopProfiler>(&g, &parts, &inputs, 5), full(&g, &inputs, 5));
    }

    #[test]
    fn border_changes_keep_readers_with_only_one_endpoint() {
        let old = Arc::new(graph());
        let mut edges = old.edges.clone();
        edges[0].capacity = 7;
        let new = Arc::new(Graph::new(old.controller.clone(), old.allowed.clone(), edges));
        let parts = RoutePartitions::default();
        let roots = roots();
        project::<NoopProfiler>(&old, &parts, &roots, 5);
        let prior = parts.lock().unwrap()[1][0].clone();
        let next = inherit(&old, &new, &parts);
        assert!(next.lock().unwrap()[0].is_empty());
        assert!(Arc::ptr_eq(&prior, &next.lock().unwrap()[1][0]));
        assert_eq!(project::<NoopProfiler>(&new, &next, &roots, 5), full(&new, &roots, 5));
    }

    #[test]
    fn private_capacity_change_keeps_other_transit_readers() {
        let base = graph();
        let mut edges = base.edges.clone();
        edges[0].owner = Some(0);
        let old = Arc::new(Graph::new(base.controller.clone(), base.allowed.clone(), edges.clone()));
        edges[0].capacity = 7;
        let new = Arc::new(Graph::new(base.controller, base.allowed, edges));
        let parts = RoutePartitions::default();
        let roots = roots();
        project::<NoopProfiler>(&old, &parts, &roots, 5);
        let prior = parts.lock().unwrap()[1][0].clone();
        let next = inherit(&old, &new, &parts);
        assert!(next.lock().unwrap()[0].is_empty());
        assert!(Arc::ptr_eq(&prior, &next.lock().unwrap()[1][0]));
        assert_eq!(project::<NoopProfiler>(&new, &next, &roots, 5), full(&new, &roots, 5));
    }

    #[test]
    fn allied_transit_changes_clear_readers_but_preserve_disjoint_owners() {
        let old = Arc::new(graph());
        let parts = RoutePartitions::default();
        let roots = roots();
        let fresh = project::<NoopProfiler>(&old, &parts, &roots, 5);
        assert_eq!(fresh.0, [80, 90, 40, 80, 50, 90]);
        let isolated = parts.lock().unwrap()[2][0].clone();
        let mut removed = old.edges.clone();
        removed.remove(1);
        let mut reduced = (*old).clone();
        reduced.train_scale[0] = 500_000;
        let mut closed = old.allowed.clone();
        closed[0] = vec![0];
        for graph in [
            Graph::new(vec![0, u16::MAX, 0, 2, 2, 2], old.allowed.clone(), old.edges.clone()),
            Graph::new(old.controller.clone(), closed, old.edges.clone()),
            Graph::new(old.controller.clone(), old.allowed.clone(), removed),
            reduced,
        ] {
            let graph = Arc::new(graph);
            let carried = inherit(&old, &graph, &parts);
            assert!(carried.lock().unwrap()[0].is_empty());
            assert!(Arc::ptr_eq(&isolated, &carried.lock().unwrap()[2][0]));
            let actual = project::<NoopProfiler>(&graph, &carried, &roots, 5);
            assert_ne!(actual, fresh);
            assert_eq!(actual, project::<NoopProfiler>(&graph, &Default::default(), &roots, 5));
            let restored = inherit(&graph, &old, &carried);
            assert_eq!(project::<NoopProfiler>(&old, &restored, &roots, 5), fresh);
        }
    }

    #[test]
    fn root_ties_keep_input_order_and_history_is_bounded() {
        let graph = graph();
        let parts = RoutePartitions::default();
        let mut roots = roots();
        assert_eq!(project::<NoopProfiler>(&graph, &parts, &roots, 5).1[4], 4);
        roots.reverse();
        assert_eq!(project::<NoopProfiler>(&graph, &parts, &roots, 5).1[4], 1);
        for capacity in 0..12 {
            roots[0].capacity = capacity;
            let actual = project::<NoopProfiler>(&graph, &parts, &roots, 3);
            assert_eq!(actual, project::<NoopProfiler>(&graph, &Default::default(), &roots, 3));
        }
        assert_eq!(parts.lock().unwrap()[2].len(), 3);
        assert_eq!(parts.lock().unwrap()[0].len(), 1);
    }

    // Deliberately use a dense scan of every fresh tree. This oracle neither
    // groups roots nor consults the incremental cache or its scratch buffers.
    fn full(graph: &Graph, roots: &[Root], max: u8) -> (Vec<u32>, Vec<u8>) {
        let edges: Vec<_> = graph.edges.iter().map(|e| e.capacity).collect();
        let mut cap = vec![0; graph.controller.len()];
        let mut level = vec![0; graph.controller.len()];
        let mut tree = super::Routes::default();
        for root in roots {
            graph.widest_into::<NoopProfiler>(root, &edges, &mut tree);
            for (i, &owner) in graph.controller.iter().enumerate() {
                if owner == root.owner && tree.capacity[i] > cap[i] {
                    cap[i] = tree.capacity[i];
                    level[i] = tree.level[i].min(max);
                }
            }
        }
        (cap, level)
    }

    #[test]
    fn changing_network_matches_full_trees_across_permission_words_and_thread_counts() {
        // Country 69 is an untouched island. Permissions straddle bits 63/64.
        for threads in [1, 8] {
            rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
                let mut roots = Vec::new();
                let mut owners = Vec::new();
                let mut access = Vec::new();
                let mut edges = Vec::new();
                for i in 0u16..70 {
                    let p = u32::from(i) * 4;
                    owners.extend([i; 4]);
                    access.push(if i < 68 { vec![i, i + 1] } else { vec![i] });
                    for j in 0..if i < 68 { 4 } else { 3 } {
                        edges.push(Edge { a: p + j, b: p + j + 1, level: (j + 1) as u8, capacity: 60, owner: None });
                    }
                    roots.push(Root { owner: i, province: p, capacity: 80 });
                    roots.push(Root { owner: i, province: p + 3, capacity: 90 });
                }
                let mut graph = Arc::new(Graph::new(owners, access, edges));
                let mut cache = RoutePartitions::default();
                assert_eq!(project::<NoopProfiler>(&graph, &cache, &roots, 5), full(&graph, &roots, 5));
                let island = cache.lock().unwrap()[69][0].clone();
                for step in 0usize..112 {
                    let owner = 57 + ((step / 7) * 7 % 11);
                    let p = owner * 4;
                    let mut next = (*graph).clone();
                    match step % 7 {
                        0 => next.controller[p + 1] = (owner + 1) as u16,
                        1 => {
                            let mut permissions = next.allowed.clone();
                            permissions[owner].truncate(1);
                            next.replace_permissions(permissions);
                        }
                        2 => next.train_scale[owner] = 350_000,
                        3 => {
                            let mut changed = next.edges.clone();
                            changed[p + 2].capacity = 1 + step as u32 % 50;
                            changed[p + 1].owner = Some(owner as u16);
                            let scale = next.train_scale;
                            next = Graph::new(next.controller, next.allowed, changed);
                            next.train_scale = scale;
                        }
                        4 => roots[2 * owner + 1].capacity = step as u32,
                        5 => roots.swap(2 * owner, 2 * owner + 1),
                        _ => next.controller[p + 1] = owner as u16,
                    }
                    let next = Arc::new(next);
                    cache = inherit(&graph, &next, &cache);
                    graph = next;
                    let max = (step % 5 + 1) as u8;
                    assert_eq!(
                        project::<NoopProfiler>(&graph, &cache, &roots, max),
                        full(&graph, &roots, max),
                        "step {step}, {threads} threads"
                    );
                    let saved = cache.lock().unwrap();
                    assert!(Arc::ptr_eq(&island, &saved[69][0]));
                    assert!(saved.iter().all(|row| row.len() <= 3));
                }
            });
        }
    }
}
