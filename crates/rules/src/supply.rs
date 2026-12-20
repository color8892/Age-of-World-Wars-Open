//! Deterministic multi-source allocation with shared source, node and physical-rail budgets.
//!
//! Demand-proportional rounds and residual widest paths are engine interpretations;
//! native defines specify capacities, not this allocation algorithm.
//!
//! Callers provide valid province/owner indices, aligned budget arrays, and sorted
//! allowed-owner/reach lists. The core adapter builds these inputs from World;
//! rules preserve their iteration order and use no World or data-loader access.
/// Identifies a measured operation in supply allocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SupplyEvent {
    Widest,
    Allocate,
    AllocSetup,
    AllocRoutes,
    AllocPropose,
    AllocSettle,
    AllocInvalidate,
    AllocRound,
    RouteBuilt,
    Proposal,
}

/// Static instrumentation hook; guards end their scope when dropped.
pub trait SupplyProfiler {
    type Guard;
    fn start(event: SupplyEvent) -> Self::Guard;
    fn count(event: SupplyEvent);
}

/// Instrumentation-free implementation for standalone rule consumers.
pub struct NoopProfiler;
impl SupplyProfiler for NoopProfiler {
    type Guard = ();
    #[inline]
    fn start(_: SupplyEvent) {}
    #[inline]
    fn count(_: SupplyEvent) {}
}

/// Stable identity of a recipient's fractional supply credit.
pub type FairnessKey = (u16, u32, u32, u32);

use std::cmp::Reverse;

mod graph;
pub use graph::export::{ExportHistory, ExportReplay, ExportRequest};
pub use graph::{Edge, Graph, Node, Root};
use graph::{MaxHeap4, add_at, at, idx_u32, link_at, put, sat_u32, span, sub_at};

#[derive(Default)]
pub struct Routes {
    pub capacity: Vec<u32>,
    pub previous: Vec<Option<(u32, usize)>>,
    pub level: Vec<u8>,
    /// Provinces with a nonzero capacity, in the order first reached.
    touched: Vec<u32>,
    heap: MaxHeap4,
    max_child_cap: u32,
    prev_compact: Vec<(u32, u32)>,
}
impl Routes {
    fn reset(&mut self, n: usize) {
        if self.capacity.len() != n || self.previous.len() != n || self.level.len() != n {
            *self = Routes { capacity: vec![0; n], previous: vec![None; n], level: vec![0; n], ..Routes::default() };
            return;
        }
        for &p in &self.touched {
            let p = p as usize;
            put(&mut self.capacity, p, 0);
            put(&mut self.previous, p, None);
            put(&mut self.level, p, 0);
        }
        self.touched.clear();
        self.heap.clear();
        self.max_child_cap = 0;
    }

    fn reset_compact(&mut self, n: usize) {
        if self.capacity.len() != n || self.prev_compact.len() != n {
            self.capacity.clear();
            self.capacity.resize(n, 0);
            self.prev_compact.resize(n, (u32::MAX, u32::MAX));
            self.touched.clear();
            self.heap.clear();
            self.max_child_cap = 0;
            return;
        }
        for &p in &self.touched {
            put(&mut self.capacity, p as usize, 0);
        }
        self.touched.clear();
        self.heap.clear();
        self.max_child_cap = 0;
    }

    #[inline]
    fn push_compact_path(&self, root: u32, mut p: u32, out: &mut Vec<usize>) {
        debug_assert!(at(&self.capacity, p as usize) > 0);
        while p != root {
            let Some(&(prev, edge)) = self.prev_compact.get(p as usize) else {
                break;
            };
            debug_assert_ne!(prev, u32::MAX);
            out.push(edge as usize);
            p = prev;
        }
    }

    /// Every province with a nonzero capacity; all others are zero.
    pub fn reached(&self) -> &[u32] {
        &self.touched
    }

    pub fn path(&self, root: u32, mut p: u32) -> Option<Vec<usize>> {
        if at(&self.capacity, p as usize) == 0 {
            return None;
        }
        let mut path = Vec::new();
        while p != root {
            let (prev, edge) = self.previous.get(p as usize).copied().flatten()?;
            path.push(edge);
            p = prev;
        }
        path.reverse();
        Some(path)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Allocation {
    pub delivered: Vec<u32>,
    pub root_used: Vec<u32>,
    pub edge_used: Vec<u32>,
    pub node_used: Vec<u32>,
    pub link_used: Vec<Vec<u32>>,
}
struct Proposal {
    recipient: usize,
    root: usize,
    node: usize,
    active_link: usize,
    amount: u32,
    granted: u32,
    credit: i64,
    key: FairnessKey,
    path_idx: u32,
}
struct ActivePath {
    root: u32,
    node: u32,
    path_start: u32,
    path_len: u32,
    rail_charge: u64,
    has_bottleneck: bool,
    min_left: u32,
    min_total: u64,
}
impl ActivePath {
    /// This path's rail edges in `pool`.
    #[inline]
    fn path<'a>(&self, pool: &'a [usize]) -> &'a [usize] {
        span(pool, self.path_start as usize, (self.path_start + self.path_len) as usize)
    }
}
#[derive(Clone, Copy)]
struct RecipLink {
    node: u32,
    link: u32,
    left: u32,
    next: u32,
}
#[derive(Clone, Copy)]
struct Watcher {
    root: u32,
    generation: u32,
    child_cap: u32,
    next: u32,
}
#[derive(Default)]
struct AllocWorkspace {
    edge_head: Vec<u32>,
    watched_edges: Vec<u32>,
    watchers: Vec<Watcher>,
    free_watcher: u32,
    target_stamp: Vec<u32>,
    cur_target_stamp: u32,
    tree_stamp: Vec<u32>,
    cur_tree_stamp: u32,
    rail_stamp: Vec<u32>,
    cur_rail_stamp: u32,
    node_active_stamp: Vec<u32>,
    node_root_stamp: Vec<u32>,
    node_root_ranked: Vec<Vec<(u32, u32, usize)>>,
    node_root_smallest: Vec<Vec<usize>>,
    node_path_stamp: Vec<u32>,
    node_path_ri: Vec<u32>,
    node_path_idx: Vec<u32>,
    /// Lookup only, never iterated: path indices are assigned in proposal order.
    extra_path_cache: std::collections::HashMap<(u32, u32), u32>,
    cur_round_stamp: u32,
    path_pool: Vec<usize>,
    active_paths: Vec<ActivePath>,
    proposals: Vec<Proposal>,
    proposal_order: Vec<(Reverse<i64>, FairnessKey, u32)>,
    owner_targets: Vec<u32>,
    changed_rails: Vec<usize>,
    rails: Vec<u32>,
    root_left: Vec<u32>,
    node_left: Vec<u32>,
    fresh: Vec<bool>,
    route_gen: Vec<u32>,
    root_requested: Vec<u64>,
    node_requested: Vec<u64>,
    rail_requested: Vec<u64>,
    recip_head: Vec<u32>,
    recip_links: Vec<RecipLink>,
    active_recipients: Vec<u32>,
    owner_root_head: Vec<u32>,
    owner_root_count: Vec<u32>,
    root_next: Vec<u32>,
    owner_node_head: Vec<u32>,
    node_next: Vec<u32>,
    wanted_owner_stamp: Vec<u32>,
    wanted_owners: Vec<u16>,
    /// Membership only, never iterated, so its hash order cannot reach results.
    feasible: std::collections::HashSet<FairnessKey>,
}
impl AllocWorkspace {
    fn prepare(&mut self, n_provinces: usize, n_edges: usize, n_nodes: usize, n_roots: usize, n_demand: usize, num_owners: usize) {
        if self.edge_head.len() < n_edges {
            self.edge_head.resize(n_edges, u32::MAX);
        }
        if self.target_stamp.len() < n_provinces {
            self.target_stamp.resize(n_provinces, 0);
        }
        if self.tree_stamp.len() < n_provinces {
            self.tree_stamp.resize(n_provinces, 0);
        }
        if self.rail_stamp.len() < n_edges {
            self.rail_stamp.resize(n_edges, 0);
        }
        if self.rail_requested.len() < n_edges {
            self.rail_requested.resize(n_edges, 0);
        }
        if self.node_active_stamp.len() < n_nodes {
            self.node_active_stamp.resize(n_nodes, 0);
        }
        if self.node_root_stamp.len() < n_nodes {
            self.node_root_stamp.resize(n_nodes, 0);
            self.node_root_ranked.resize_with(n_nodes, Vec::new);
            self.node_root_smallest.resize_with(n_nodes, Vec::new);
        }
        if self.node_path_stamp.len() < n_nodes {
            self.node_path_stamp.resize(n_nodes, 0);
            self.node_path_ri.resize(n_nodes, 0);
            self.node_path_idx.resize(n_nodes, 0);
        }
        if self.node_requested.len() < n_nodes {
            self.node_requested.resize(n_nodes, 0);
        }
        if self.root_requested.len() < n_roots {
            self.root_requested.resize(n_roots, 0);
        }
        if self.recip_head.len() < n_demand {
            self.recip_head.resize(n_demand, u32::MAX);
        }
        if self.owner_root_head.len() < num_owners {
            self.owner_root_head.resize(num_owners, u32::MAX);
            self.owner_root_count.resize(num_owners, 0);
            self.owner_node_head.resize(num_owners, u32::MAX);
            self.wanted_owner_stamp.resize(num_owners, 0);
        }
        self.free_watcher = u32::MAX;
    }

    fn reset_for_pool(&mut self) {
        for &e in &self.watched_edges {
            put(&mut self.edge_head, e as usize, u32::MAX);
        }
        self.watched_edges.clear();
        self.watchers.clear();
        self.free_watcher = u32::MAX;
        self.proposals.clear();
        self.proposal_order.clear();
        self.active_paths.clear();
        self.extra_path_cache.clear();
        self.path_pool.clear();
        self.owner_targets.clear();
        self.changed_rails.clear();
        self.recip_links.clear();
        self.active_recipients.clear();
        self.wanted_owners.clear();
        self.feasible.clear();
    }

    #[inline]
    fn next_target_stamp(&mut self) -> u32 {
        if self.cur_target_stamp == u32::MAX {
            self.target_stamp.fill(0);
            self.cur_target_stamp = 0;
        }
        self.cur_target_stamp += 1;
        self.cur_target_stamp
    }

    #[inline]
    fn next_tree_stamp(&mut self) -> u32 {
        if self.cur_tree_stamp == u32::MAX {
            self.tree_stamp.fill(0);
            self.cur_tree_stamp = 0;
        }
        self.cur_tree_stamp += 1;
        self.cur_tree_stamp
    }

    #[inline]
    fn next_rail_stamp(&mut self) -> u32 {
        if self.cur_rail_stamp == u32::MAX {
            self.rail_stamp.fill(0);
            self.cur_rail_stamp = 0;
        }
        self.cur_rail_stamp += 1;
        self.cur_rail_stamp
    }

    #[inline]
    fn next_round_stamp(&mut self) -> u32 {
        if self.cur_round_stamp == u32::MAX {
            self.node_active_stamp.fill(0);
            self.node_root_stamp.fill(0);
            self.node_path_stamp.fill(0);
            self.wanted_owner_stamp.fill(0);
            self.cur_round_stamp = 0;
        }
        self.cur_round_stamp += 1;
        self.cur_round_stamp
    }

    #[inline]
    fn add_watcher(&mut self, edge: u32, root: u32, generation: u32, child_cap: u32) {
        let Some(&head) = self.edge_head.get(edge as usize) else {
            return;
        };
        if head == u32::MAX {
            self.watched_edges.push(edge);
        }
        let watcher = Watcher { root, generation, child_cap, next: head };
        // The free list ends at u32::MAX, which is never a valid watcher index.
        let idx = if let Some(slot) = self.watchers.get_mut(self.free_watcher as usize) {
            let idx = self.free_watcher;
            self.free_watcher = slot.next;
            *slot = watcher;
            idx
        } else {
            let idx = idx_u32(self.watchers.len());
            self.watchers.push(watcher);
            idx
        };
        put(&mut self.edge_head, edge as usize, idx);
    }

    /// Registers one watcher per tree edge on the union of paths from `root_prov`
    /// to `targets`, stopping early at vertices already stamped for this route.
    fn watch_active_tree(&mut self, ri: usize, generation: u32, route: &Routes, root_prov: u32, targets: &[u32]) {
        if at(&route.capacity, root_prov as usize) == 0 {
            return;
        }
        let stamp = self.next_tree_stamp();
        put(&mut self.tree_stamp, root_prov as usize, stamp);
        for &t in targets {
            let mut p = t;
            if at(&route.capacity, p as usize) == 0 {
                continue;
            }
            while self.tree_stamp.get(p as usize).is_some_and(|&s| s != stamp) {
                put(&mut self.tree_stamp, p as usize, stamp);
                let Some(&(prev, edge)) = route.prev_compact.get(p as usize) else {
                    break;
                };
                if prev == u32::MAX {
                    break;
                }
                let child_cap = at(&route.capacity, p as usize);
                self.add_watcher(edge, idx_u32(ri), generation, child_cap);
                p = prev;
            }
        }
    }

    /// Appends the root-to-node rail path to the pool and returns its new `active_paths` index.
    fn push_active_path(&mut self, routes: &Routes, root: usize, node: usize, root_province: u32, node_province: u32) -> u32 {
        let path_start = idx_u32(self.path_pool.len());
        routes.push_compact_path(root_province, node_province, &mut self.path_pool);
        let path_len = idx_u32(self.path_pool.len()) - path_start;
        let idx = idx_u32(self.active_paths.len());
        self.active_paths.push(ActivePath {
            root: idx_u32(root),
            node: idx_u32(node),
            path_start,
            path_len,
            rail_charge: 0,
            has_bottleneck: false,
            min_left: 0,
            min_total: 1,
        });
        idx
    }

    fn invalidate_changed_rails(&mut self, graph: &Graph, roots: &[Root], changed_rails: &[usize]) {
        for &e in changed_rails {
            let mut prev_idx = u32::MAX;
            let mut idx = link_at(&self.edge_head, e);
            while idx != u32::MAX {
                let Some(&w) = self.watchers.get(idx as usize) else {
                    break;
                };
                let next = w.next;
                let r = w.root as usize;
                let remove = if self.route_gen.get(r) != Some(&w.generation) || !at(&self.fresh, r) {
                    true
                } else if roots.get(r).is_some_and(|root| graph.rail_cargo_capacity(root.owner, at(&self.rails, e)) < w.child_cap) {
                    put(&mut self.fresh, r, false);
                    true
                } else {
                    false
                };
                if remove {
                    if prev_idx == u32::MAX {
                        put(&mut self.edge_head, e, next);
                    } else if let Some(prev) = self.watchers.get_mut(prev_idx as usize) {
                        prev.next = next;
                    }
                    if let Some(cur) = self.watchers.get_mut(idx as usize) {
                        cur.next = self.free_watcher;
                    }
                    self.free_watcher = idx;
                } else {
                    prev_idx = idx;
                }
                idx = next;
            }
        }
    }
}

/// Allocate unmet province demand. Every undirected edge has one shared budget,
/// including traffic in opposite directions and allied transit. Residual paths
/// are rebuilt after each proportional round so alternate roots/rails can help.
pub fn allocate(
    graph: &Graph,
    roots: &[Root],
    nodes: &[Node],
    demand: &[u32],
    edge_reserved: &[u32],
    node_reserved: &[u32],
    link_reserved: &[Vec<u32>],
) -> Allocation {
    allocate_with_carry::<NoopProfiler>(graph, roots, nodes, demand, edge_reserved, node_reserved, link_reserved, &mut Default::default())
}
pub fn allocate_with_carry<P: SupplyProfiler>(
    graph: &Graph,
    roots: &[Root],
    nodes: &[Node],
    demand: &[u32],
    edge_reserved: &[u32],
    node_reserved: &[u32],
    link_reserved: &[Vec<u32>],
    carry: &mut std::collections::BTreeMap<FairnessKey, i64>,
) -> Allocation {
    allocate_active::<P>(graph, roots, nodes, demand, edge_reserved, node_reserved, link_reserved, carry, &[])
}

/// Run complete rounds only for the selected owners. A missing bit means
/// enabled. The caller must prove disjoint budgets and recipients, and must
/// restore disabled owners' empty link rows and other saved grants afterwards.
/// Physical indices stay fixed for deterministic tie breaks and reservations.
pub fn allocate_active<P: SupplyProfiler>(
    graph: &Graph,
    roots: &[Root],
    nodes: &[Node],
    demand: &[u32],
    edge_reserved: &[u32],
    node_reserved: &[u32],
    link_reserved: &[Vec<u32>],
    carry: &mut std::collections::BTreeMap<FairnessKey, i64>,
    active: &[bool],
) -> Allocation {
    let _hot = P::start(SupplyEvent::Allocate);
    let section = P::start(SupplyEvent::AllocSetup);
    let mut result = Allocation {
        delivered: vec![0; demand.len()],
        root_used: vec![0; roots.len()],
        edge_used: vec![0; graph.edges.len()],
        node_used: vec![0; nodes.len()],
        link_used: Vec::with_capacity(nodes.len()),
    };
    let num_owners = graph
        .allowed
        .len()
        .max(roots.iter().map(|r| r.owner as usize + 1).max().unwrap_or(0))
        .max(nodes.iter().map(|n| n.owner as usize + 1).max().unwrap_or(0));
    // Widest routes of the current residual rails, built only for roots a recipient asks about.
    // A route stays valid until its root budget drops below max_child_cap (or to 0) or an
    // active tree rail drops below the child's capacity: `widest` reads nothing else, so a kept
    // route equals a rebuild on every active target. A stale route keeps its buffer for the rebuild.
    let (mut routes, mut ws) = take_pool(roots.len());
    ws.prepare(graph.controller.len(), graph.edges.len(), nodes.len(), roots.len(), demand.len(), num_owners);
    ws.rails.clear();
    ws.rails.extend(graph.edges.iter().enumerate().map(|(i, e)| e.capacity.saturating_sub(edge_reserved.get(i).copied().unwrap_or(0))));
    ws.root_left.clear();
    ws.root_left.extend(roots.iter().map(|r| r.capacity));
    ws.node_left.clear();
    ws.node_left.extend(nodes.iter().enumerate().map(|(i, n)| n.capacity.saturating_sub(node_reserved.get(i).copied().unwrap_or(0))));
    // Index roots first. The import pass sees every domestic node, but
    // only owners with a funded port can ever propose a grant. Keep the
    // original root indices, including holes for zero-capacity sources.
    ws.root_next.clear();
    ws.root_next.resize(roots.len(), u32::MAX);
    for ((ri, root), next) in roots.iter().enumerate().zip(ws.root_next.iter_mut()).rev() {
        if root.capacity == 0 {
            continue;
        }
        let o = root.owner as usize;
        if let (Some(head), Some(count)) = (ws.owner_root_head.get_mut(o), ws.owner_root_count.get_mut(o)) {
            *next = *head;
            *head = idx_u32(ri);
            *count += 1;
        }
    }
    ws.active_recipients.clear();
    ws.recip_links.clear();
    for (i, n) in nodes.iter().enumerate() {
        if active.get(usize::from(n.owner)) == Some(&false) {
            result.link_used.push(Vec::new());
            continue;
        }
        result.link_used.push(vec![0; n.reach.len()]);
        if at(&ws.node_left, i) == 0 || link_at(&ws.owner_root_head, usize::from(n.owner)) == u32::MAX {
            continue;
        }
        let reserved = link_reserved.get(i);
        // A province without demand cannot join a later round. Store the
        // residual budget only beside a link that can actually be proposed.
        for (j, &(p, limit)) in n.reach.iter().enumerate() {
            if at(demand, p as usize) == 0 {
                continue;
            }
            let res = reserved.and_then(|a| a.get(j)).copied().unwrap_or(0);
            let left = limit.saturating_sub(res);
            if left > 0
                && let Some(head_slot) = ws.recip_head.get_mut(p as usize)
            {
                let head = *head_slot;
                if head == u32::MAX {
                    ws.active_recipients.push(p);
                }
                let idx = idx_u32(ws.recip_links.len());
                ws.recip_links.push(RecipLink { node: idx_u32(i), link: idx_u32(j), left, next: head });
                *head_slot = idx;
            }
        }
    }
    ws.active_recipients.sort_unstable();
    ws.feasible.clear();
    ws.node_next.clear();
    ws.node_next.resize(nodes.len(), u32::MAX);
    for ((ni, node), next) in nodes.iter().enumerate().zip(ws.node_next.iter_mut()).rev() {
        let o = node.owner as usize;
        if let Some(head) = ws.owner_node_head.get_mut(o) {
            *next = *head;
            *head = idx_u32(ni);
        }
    }
    ws.fresh.clear();
    ws.fresh.resize(roots.len(), false);
    ws.route_gen.clear();
    ws.route_gen.resize(roots.len(), 0);
    let mut owner_targets = std::mem::take(&mut ws.owner_targets);
    let mut changed_rails = std::mem::take(&mut ws.changed_rails);
    drop(section);
    loop {
        P::count(SupplyEvent::AllocRound);
        let cur_round_stamp = ws.next_round_stamp();
        // Missing routes read only this round's rails and root budget. They build serially:
        // this allocator also runs inside thread-team phases, where nested work stealing is unsafe.
        {
            let _section = P::start(SupplyEvent::AllocRoutes);
            ws.wanted_owners.clear();
            let mut write = 0;
            for read in 0..ws.active_recipients.len() {
                let p = at(&ws.active_recipients, read);
                let p_usize = p as usize;
                let mut keep = false;
                if at(demand, p_usize) > at(&result.delivered, p_usize) {
                    let mut idx = link_at(&ws.recip_head, p_usize);
                    while idx != u32::MAX {
                        let Some(&rl) = ws.recip_links.get(idx as usize) else {
                            break;
                        };
                        let ni = rl.node as usize;
                        if at(&ws.node_left, ni) > 0
                            && rl.left > 0
                            && let Some(node) = nodes.get(ni)
                        {
                            put(&mut ws.node_active_stamp, ni, cur_round_stamp);
                            let owner = node.owner;
                            if let Some(stamp) = ws.wanted_owner_stamp.get_mut(owner as usize)
                                && *stamp != cur_round_stamp
                            {
                                *stamp = cur_round_stamp;
                                ws.wanted_owners.push(owner);
                            }
                            keep = true;
                        }
                        idx = rl.next;
                    }
                }
                if keep {
                    put(&mut ws.active_recipients, write, p);
                    write += 1;
                } else {
                    put(&mut ws.recip_head, p_usize, u32::MAX);
                }
            }
            ws.active_recipients.truncate(write);
            for i in 0..ws.wanted_owners.len() {
                let o = at(&ws.wanted_owners, i) as usize;
                let mut any_stale = false;
                let mut r_idx = link_at(&ws.owner_root_head, o);
                while r_idx != u32::MAX {
                    if !at(&ws.fresh, r_idx as usize) {
                        any_stale = true;
                        break;
                    }
                    r_idx = link_at(&ws.root_next, r_idx as usize);
                }
                if !any_stale {
                    continue;
                }
                owner_targets.clear();
                let cur_target_stamp = ws.next_target_stamp();
                let mut n_idx = link_at(&ws.owner_node_head, o);
                while n_idx != u32::MAX {
                    let ni = n_idx as usize;
                    if at(&ws.node_active_stamp, ni) == cur_round_stamp
                        && let Some(node) = nodes.get(ni)
                    {
                        let prov = node.province;
                        if let Some(stamp) = ws.target_stamp.get_mut(prov as usize)
                            && *stamp != cur_target_stamp
                        {
                            *stamp = cur_target_stamp;
                            owner_targets.push(prov);
                        }
                    }
                    n_idx = link_at(&ws.node_next, ni);
                }
                let mut r_idx = link_at(&ws.owner_root_head, o);
                while r_idx != u32::MAX {
                    let ri = r_idx as usize;
                    if !at(&ws.fresh, ri) {
                        let root_left = at(&ws.root_left, ri);
                        if root_left == 0 {
                            if let Some(generation) = ws.route_gen.get_mut(ri) {
                                *generation += 1;
                            }
                            put(&mut ws.fresh, ri, true);
                        } else if let (Some(source), Some(route)) = (roots.get(ri), routes.get_mut(ri)) {
                            P::count(SupplyEvent::RouteBuilt);
                            let root = Root { owner: source.owner, province: source.province, capacity: root_left };
                            graph.widest_targets_into::<P>(
                                &root,
                                &ws.rails,
                                route,
                                &ws.target_stamp,
                                cur_target_stamp,
                                owner_targets.len(),
                            );
                            if let Some(generation) = ws.route_gen.get_mut(ri) {
                                *generation += 1;
                            }
                            let generation = at(&ws.route_gen, ri);
                            ws.watch_active_tree(ri, generation, route, root.province, &owner_targets);
                            put(&mut ws.fresh, ri, true);
                        }
                    }
                    r_idx = link_at(&ws.root_next, ri);
                }
            }
        }
        let section = P::start(SupplyEvent::AllocPropose);
        ws.proposals.clear();
        ws.path_pool.clear();
        ws.active_paths.clear();
        if !ws.extra_path_cache.is_empty() {
            ws.extra_path_cache.clear();
        }
        // Per node and round: its owner's roots by route capacity (descending), then
        // (root province, index) ascending, with a running minimum of that pair. For a
        // link limit L the full scan's winner is the smallest pair among routes >= L
        // (capacity L), otherwise the widest route; both are found without a scan.
        for i in 0..ws.active_recipients.len() {
            let p32 = at(&ws.active_recipients, i);
            let p = p32 as usize;
            let needed = at(demand, p).saturating_sub(at(&result.delivered, p));
            if needed == 0 {
                continue;
            }
            let mut best: Option<((u32, Reverse<(u16, u32, u32, usize, usize, usize)>), usize, usize, usize)> = None;
            let mut r_link = link_at(&ws.recip_head, p);
            while r_link != u32::MAX {
                let Some(&rl) = ws.recip_links.get(r_link as usize) else {
                    break;
                };
                let active_link = r_link as usize;
                r_link = rl.next;
                let ni = rl.node as usize;
                let li = rl.link as usize;
                let Some(node) = nodes.get(ni) else {
                    continue;
                };
                let limit = at(&ws.node_left, ni).min(rl.left);
                if limit == 0 {
                    continue;
                }
                let owner = node.owner as usize;
                let root_count = at(&ws.owner_root_count, owner);
                let (capacity, ri) = if root_count == 1 {
                    let ri = link_at(&ws.owner_root_head, owner) as usize;
                    assert!(at(&ws.fresh, ri), "routes are built for every needed owner");
                    if at(&ws.root_left, ri) == 0 {
                        continue;
                    }
                    let cap = routes.get(ri).map_or(0, |route| at(&route.capacity, node.province as usize));
                    if cap == 0 {
                        continue;
                    }
                    (cap.min(limit), ri)
                } else {
                    if root_count == 0 {
                        continue;
                    }
                    if let Some(stamp) = ws.node_root_stamp.get_mut(ni)
                        && *stamp != cur_round_stamp
                        && let (Some(ranked), Some(smallest)) = (ws.node_root_ranked.get_mut(ni), ws.node_root_smallest.get_mut(ni))
                    {
                        *stamp = cur_round_stamp;
                        ranked.clear();
                        smallest.clear();
                        let mut r_idx = link_at(&ws.owner_root_head, owner);
                        while r_idx != u32::MAX {
                            let ri = r_idx as usize;
                            r_idx = link_at(&ws.root_next, ri);
                            assert!(at(&ws.fresh, ri), "routes are built for every needed owner");
                            if at(&ws.root_left, ri) == 0 {
                                continue;
                            }
                            let cap = routes.get(ri).map_or(0, |route| at(&route.capacity, node.province as usize));
                            if cap > 0
                                && let Some(root) = roots.get(ri)
                            {
                                ranked.push((cap, root.province, ri));
                            }
                        }
                        ranked.sort_by(|a, b| b.0.cmp(&a.0).then((a.1, a.2).cmp(&(b.1, b.2))));
                        let mut low = (u32::MAX, usize::MAX);
                        for &(_, root_prov, ri) in &*ranked {
                            low = low.min((root_prov, ri));
                            smallest.push(low.1);
                        }
                    }
                    let (Some(ranked), Some(smallest)) = (ws.node_root_ranked.get(ni), ws.node_root_smallest.get(ni)) else {
                        continue;
                    };
                    let wide = ranked.partition_point(|c| c.0 >= limit);
                    let pick = if wide > 0 { smallest.get(wide - 1).map(|&ri| (limit, ri)) } else { ranked.first().map(|c| (c.0, c.2)) };
                    let Some(pick) = pick else {
                        continue;
                    };
                    pick
                };
                let Some(root) = roots.get(ri) else {
                    continue;
                };
                let key = (capacity, Reverse((root.owner, root.province, node.province, ri, ni, li)));
                if best.as_ref().is_none_or(|(old, _, _, _)| key > *old) {
                    best = Some((key, ri, ni, active_link));
                }
            }
            let Some((_, ri, ni, active_link)) = best else {
                continue;
            };
            let (Some(root), Some(node), Some(route)) = (roots.get(ri), nodes.get(ni), routes.get(ri)) else {
                continue;
            };
            let (ri32, ni32) = (idx_u32(ri), idx_u32(ni));
            // One shared path per (root, node) and round: the node's first root is
            // stamped on the node, any further root of the same node goes to a map.
            let stamped = ws.node_path_stamp.get(ni) == Some(&cur_round_stamp);
            let path_idx = if stamped && ws.node_path_ri.get(ni) == Some(&ri32) {
                at(&ws.node_path_idx, ni)
            } else if stamped {
                if let Some(&idx) = ws.extra_path_cache.get(&(ri32, ni32)) {
                    idx
                } else {
                    let idx = ws.push_active_path(route, ri, ni, root.province, node.province);
                    ws.extra_path_cache.insert((ri32, ni32), idx);
                    idx
                }
            } else {
                let idx = ws.push_active_path(route, ri, ni, root.province, node.province);
                put(&mut ws.node_path_stamp, ni, cur_round_stamp);
                put(&mut ws.node_path_ri, ni, ri32);
                put(&mut ws.node_path_idx, ni, idx);
                idx
            };
            let link_left = ws.recip_links.get(active_link).map_or(0, |l| l.left);
            ws.proposals.push(Proposal {
                recipient: p,
                root: ri,
                node: ni,
                active_link,
                amount: needed.min(link_left),
                granted: 0,
                credit: 0,
                key: (root.owner, p32, root.province, node.province),
                path_idx,
            });
        }
        drop(section);
        if ws.proposals.is_empty() {
            break;
        }
        for _ in &ws.proposals {
            P::count(SupplyEvent::Proposal);
        }
        let section = P::start(SupplyEvent::AllocSettle);
        for p in &ws.proposals {
            if let Some(requested) = ws.root_requested.get_mut(p.root) {
                *requested += p.amount as u64;
            }
            if let Some(requested) = ws.node_requested.get_mut(p.node) {
                *requested += p.amount as u64;
            }
            let charge = graph.rail_slot_charge(p.key.0, p.amount);
            if let Some(ap) = ws.active_paths.get_mut(p.path_idx as usize) {
                ap.rail_charge = ap.rail_charge.saturating_add(charge);
            }
        }
        for ap in &ws.active_paths {
            if ap.rail_charge > 0 {
                for &e in ap.path(&ws.path_pool) {
                    if let Some(requested) = ws.rail_requested.get_mut(e) {
                        *requested = requested.saturating_add(ap.rail_charge);
                    }
                }
            }
        }
        for ap in &mut ws.active_paths {
            let path = ap.path(&ws.path_pool);
            let mut has_bottleneck = false;
            let mut min_left = 0u32;
            let mut min_total = 1u64;
            for &e in path {
                let left = at(&ws.rails, e);
                let total = at(&ws.rail_requested, e);
                if (left as u64) < total && (!has_bottleneck || (left as u128 * min_total as u128) < (min_left as u128 * total as u128)) {
                    has_bottleneck = true;
                    min_left = left;
                    min_total = total;
                }
            }
            ap.has_bottleneck = has_bottleneck;
            ap.min_left = min_left;
            ap.min_total = min_total;
        }
        ws.proposal_order.clear();
        for (idx, p) in ws.proposals.iter_mut().enumerate() {
            let max_ideal = p.amount as u64 * 1_000_000;
            let exact_share = |left: u32, total: u64| {
                // left < total, so the share is below max_ideal and fits u64.
                if (left as u64) >= total {
                    max_ideal
                } else {
                    u64::try_from(p.amount as u128 * left as u128 * 1_000_000 / total as u128).unwrap_or(max_ideal)
                }
            };
            let mut ideal = exact_share(at(&ws.root_left, p.root), at(&ws.root_requested, p.root))
                .min(exact_share(at(&ws.node_left, p.node), at(&ws.node_requested, p.node)));
            if let Some(ap) = ws.active_paths.get(p.path_idx as usize)
                && ap.has_bottleneck
            {
                ideal = ideal.min(exact_share(ap.min_left, ap.min_total));
            }
            // ideal <= amount * 1_000_000, so the whole part fits u32.
            p.granted = sat_u32(ideal / 1_000_000);
            let rem = (ideal % 1_000_000).cast_signed();
            p.credit = if rem != 0 {
                ws.feasible.insert(p.key);
                let credit = carry.entry(p.key).or_default();
                *credit = credit.saturating_add(rem);
                *credit
            } else if !carry.is_empty() {
                if let Some(&credit) = carry.get(&p.key) {
                    ws.feasible.insert(p.key);
                    credit
                } else {
                    0
                }
            } else {
                0
            };
            ws.proposal_order.push((Reverse(p.credit), p.key, idx_u32(idx)));
        }
        for ap in &ws.active_paths {
            put(&mut ws.root_requested, ap.root as usize, 0);
            put(&mut ws.node_requested, ap.node as usize, 0);
            for &e in ap.path(&ws.path_pool) {
                put(&mut ws.rail_requested, e, 0);
            }
        }
        // Carry belongs to this real network/source, not the nation-wide
        // stock total. Fractional debt determines residual order; stable
        // physical identities only break an exact credit tie.
        ws.proposal_order.sort_unstable();
        let mut progressed = false;
        let cur_rail_stamp = ws.next_rail_stamp();
        changed_rails.clear();
        for &(_, _, idx) in &ws.proposal_order {
            let Some(p) = ws.proposals.get(idx as usize) else {
                continue;
            };
            let owner = p.key.0;
            let proposed = p.granted;
            let mut amount = proposed.min(at(&ws.root_left, p.root)).min(at(&ws.node_left, p.node));
            let Some(ap) = ws.active_paths.get(p.path_idx as usize) else {
                continue;
            };
            let path = ap.path(&ws.path_pool);
            for &e in path {
                amount = amount.min(graph.rail_cargo_capacity(owner, at(&ws.rails, e)));
            }
            if amount == 0
                && at(&ws.root_left, p.root) > 0
                && at(&ws.node_left, p.node) > 0
                && path.iter().all(|&e| graph.rail_cargo_capacity(owner, at(&ws.rails, e)) > 0)
            {
                amount = 1;
            }
            if amount == 0 {
                continue;
            }
            if amount > proposed {
                ws.feasible.insert(p.key);
                let credit = carry.entry(p.key).or_default();
                *credit = credit.saturating_sub((amount - proposed) as i64 * 1_000_000);
            }
            progressed = true;
            add_at(&mut result.delivered, p.recipient, amount);
            sub_at(&mut ws.root_left, p.root, amount);
            add_at(&mut result.root_used, p.root, amount);
            let new_root_left = at(&ws.root_left, p.root);
            match routes.get_mut(p.root) {
                Some(route) if new_root_left != 0 && new_root_left >= route.max_child_cap => {
                    let root_province = roots.get(p.root).map_or(usize::MAX, |root| root.province as usize);
                    put(&mut route.capacity, root_province, new_root_left);
                }
                _ => put(&mut ws.fresh, p.root, false),
            }
            sub_at(&mut ws.node_left, p.node, amount);
            add_at(&mut result.node_used, p.node, amount);
            if let Some(rl) = ws.recip_links.get_mut(p.active_link) {
                rl.left -= amount;
                if let Some(links) = result.link_used.get_mut(p.node) {
                    add_at(links, rl.link as usize, amount);
                }
            }
            // amount fits every path rail's cargo capacity, so its slot charge fits u32;
            // on an empty path (or saturation) the charge touches no rail.
            let slots = sat_u32(graph.rail_slot_charge(owner, amount));
            if slots > 0 {
                for &e in path {
                    sub_at(&mut ws.rails, e, slots);
                    add_at(&mut result.edge_used, e, slots);
                    if let Some(stamp) = ws.rail_stamp.get_mut(e)
                        && *stamp != cur_rail_stamp
                    {
                        *stamp = cur_rail_stamp;
                        changed_rails.push(e);
                    }
                }
            }
        }
        drop(section);
        if !progressed {
            break;
        }
        let _section = P::start(SupplyEvent::AllocInvalidate);
        ws.invalidate_changed_rails(graph, roots, &changed_rails);
    }
    ws.owner_targets = owner_targets;
    ws.changed_rails = changed_rails;
    for &p in &ws.active_recipients {
        put(&mut ws.recip_head, p as usize, u32::MAX);
    }
    for r in roots {
        let o = r.owner as usize;
        put(&mut ws.owner_root_head, o, u32::MAX);
        put(&mut ws.owner_root_count, o, 0);
    }
    for n in nodes {
        put(&mut ws.owner_node_head, n.owner as usize, u32::MAX);
    }
    for value in carry.values_mut() {
        *value = (*value).clamp(-999_999, 999_999);
    }
    carry.retain(|key, value| ws.feasible.contains(key) && *value != 0);
    give_pool(routes, ws);
    result
}

/// Route buffers and allocation workspaces reused across allocations: a search resets only
/// what the previous one reached, instead of zeroing fresh whole-map arrays.
struct PoolState {
    routes: Vec<Routes>,
    workspaces: Vec<AllocWorkspace>,
}
impl PoolState {
    const fn new() -> Self {
        Self { routes: Vec::new(), workspaces: Vec::new() }
    }
}
static ROUTE_POOL: std::sync::Mutex<PoolState> = std::sync::Mutex::new(PoolState::new());
fn take_pool(n: usize) -> (Vec<Routes>, AllocWorkspace) {
    let mut pool = ROUTE_POOL.lock().unwrap_or_else(|e| e.into_inner());
    let keep = pool.routes.len().saturating_sub(n);
    let mut routes = pool.routes.split_off(keep);
    routes.resize_with(n, Routes::default);
    let ws = pool.workspaces.pop().unwrap_or_default();
    (routes, ws)
}
fn give_pool(routes: Vec<Routes>, mut ws: AllocWorkspace) {
    ws.reset_for_pool();
    let mut pool = ROUTE_POOL.lock().unwrap_or_else(|e| e.into_inner());
    // A buffer no search used has no arrays yet. Kept, it would take the place of a built one, and
    // split allocations hand back many of them: each thread takes a buffer per root.
    pool.routes.extend(routes.into_iter().filter(|r| !r.capacity.is_empty()));
    pool.routes.truncate(512);
    if pool.workspaces.len() < 64 {
        pool.workspaces.push(ws);
    }
}

#[cfg(test)]
#[path = "supply_tests.rs"]
mod tests;
