//! A domestic or import allocation can be replayed independently only when NO rail,
//! recipient, root, hub or fractional credit can cross its boundary. Treat
//! every permitted transit controller as potentially shared, even if the
//! previous winning path did not use it (a residual path might).
use super::{Allocation, FairnessKey, Graph, Node, Root, Settlement, SupplyFairnessRuntime, SupplyProfiler};
use std::collections::BTreeMap;
use std::sync::OnceLock;

const UNUSED: usize = usize::MAX;

/// Owned by a single immutable (graph, nodes) pair. Materialize only on a
/// refresh that can actually attempt a partial allocation.
#[derive(Default)]
pub struct DomesticIndex {
    same_controller: bool,
    groups: OnceLock<Option<Groups>>,
}

impl DomesticIndex {
    /// Fast path for nodes built by a same-controller spread. The caller
    /// guarantees every link in both snapshots ends in the owner's territory.
    /// Use Default when different owners can supply the same recipient.
    pub fn controlled() -> Self {
        Self { same_controller: true, ..Self::default() }
    }
}

#[derive(Clone, Copy)]
pub struct DomesticInputs<'a> {
    pub graph: &'a Graph,
    pub roots: &'a [Root],
    pub nodes: &'a [Node],
    pub demand: &'a [u32],
}

impl DomesticInputs<'_> {
    fn same_network(self, other: Self) -> bool {
        std::ptr::eq(self.graph, other.graph) && std::ptr::eq(self.nodes, other.nodes)
    }
}

/// The import pass starts after domestic and export grants. Previous
/// last-mile work is already merged for truck accounting. Subtract the
/// previous import grant exactly instead of retaining a second link table.
#[derive(Clone, Copy)]
pub struct ImportReservations<'a> {
    pub rails: &'a [u32],
    pub nodes: &'a [u32],
    pub links: &'a [Vec<u32>],
    pub prior_rails: &'a [u32],
    pub prior_merged_nodes: &'a [u32],
    pub prior_merged_links: &'a [Vec<u32>],
}

impl ImportReservations<'_> {
    fn unchanged_node(self, i: usize, j: usize, previous: &Allocation) -> Option<bool> {
        let imported = *previous.node_used.get(j)?;
        if self.prior_merged_nodes.get(j)?.checked_sub(imported)? != *self.nodes.get(i)? {
            return Some(false);
        }
        let links = self.links.get(i)?;
        let old = self.prior_merged_links.get(j)?;
        let extra = previous.link_used.get(j)?;
        // Every assigned link charges the same node. For the common empty
        // grant, the merged row already holds the exact old reservations.
        if imported == 0 {
            debug_assert!(extra.iter().all(|&n| n == 0));
            return Some(links.len() == extra.len() && links == old);
        }
        Some(
            links.len() == old.len()
                && links.len() == extra.len()
                && old.iter().zip(extra).zip(links).all(|((&total, &grant), &now)| total.checked_sub(grant) == Some(now)),
        )
    }
}

fn stage_rows(rows: &[super::SupplyFairnessCarry], stage: u8) -> &[super::SupplyFairnessCarry] {
    if stage == 0 {
        return super::domestic(rows);
    }
    let start = rows.partition_point(|r| r.stage < stage);
    let end = rows.partition_point(|r| r.stage <= stage);
    rows.get(start..end).unwrap_or_default()
}

struct Groups {
    transit: Vec<usize>,
    owner: Vec<usize>,
    recipient: Option<Vec<usize>>,
}

/// New slot -> previous slot. No allocation if indices stay aligned.
/// Matching preserves relative order, including duplicate keys. On unordered
/// input an unmatched row conservatively dirties its users on that side.
#[derive(Default)]
struct Slots(Vec<usize>);

impl Slots {
    fn before(&self, i: usize) -> Option<usize> {
        if self.0.is_empty() {
            return Some(i);
        }
        self.0.get(i).copied().filter(|&j| j != UNUSED)
    }

    fn compare<T, K: Ord>(
        now: &[T],
        before: &[T],
        key: impl Fn(&T) -> K,
        same: impl Fn(&T, &T) -> bool,
        mut touch: impl FnMut(bool, &T) -> Option<()>,
    ) -> Option<Self> {
        let mut slots = Vec::new();
        if std::ptr::eq(now, before) {
            return Some(Self(slots));
        }
        // A single insertion or deletion can leave a long, unchanged
        // suffix even when callers supply an unsorted list. Keep it out
        // of the ordered merge so an out-of-order prefix cannot dirty it.
        let suffix =
            if now.len() == before.len() { 0 } else { now.iter().rev().zip(before.iter().rev()).take_while(|(a, b)| same(a, b)).count() };
        let (head, _) = now.split_at(now.len() - suffix);
        let (before, _) = before.split_at(before.len() - suffix);
        let mut j = 0;
        for (i, row) in head.iter().enumerate() {
            let prior = loop {
                let Some(old) = before.get(j) else {
                    touch(true, row)?;
                    break UNUSED;
                };
                if same(row, old) {
                    j += 1;
                    break j - 1;
                }
                match key(row).cmp(&key(old)) {
                    std::cmp::Ordering::Less => {
                        touch(true, row)?;
                        break UNUSED;
                    }
                    std::cmp::Ordering::Greater => {
                        touch(false, old)?;
                        j += 1;
                    }
                    std::cmp::Ordering::Equal => {
                        touch(true, row)?;
                        touch(false, old)?;
                        j += 1;
                        break j - 1;
                    }
                }
            };
            if slots.is_empty() {
                if i == prior {
                    continue;
                }
                slots.reserve(now.len());
                slots.extend(0..i);
            }
            slots.push(prior);
        }
        for removed in before.get(j..)? {
            touch(false, removed)?;
        }
        if suffix > 0 {
            if slots.is_empty() {
                slots.reserve(now.len());
                slots.extend(0..head.len());
            }
            slots.extend(before.len()..before.len() + suffix);
        }
        Some(Self(slots))
    }
}

#[derive(Default)]
struct Remap {
    rails: Slots,
    roots: Slots,
    nodes: Slots,
}

fn root(parent: &[usize], mut i: usize) -> Option<usize> {
    loop {
        let &next = parent.get(i)?;
        if next == i {
            return Some(i);
        }
        i = next;
    }
}

fn join(parent: &mut [usize], first: &mut usize, owner: usize) -> Option<()> {
    if *first == UNUSED {
        *first = owner;
        return Some(());
    }
    let left = root(parent, *first)?;
    let right = root(parent, owner)?;
    *first = left.min(right);
    *parent.get_mut(left.max(right))? = *first;
    Some(())
}

fn flatten(owner: &mut [usize]) -> Option<()> {
    // Parents always decrease, so a forward pass flattens the forest.
    for i in 0..owner.len() {
        let parent = *owner.get(i)?;
        *owner.get_mut(i)? = *owner.get(parent)?;
    }
    Some(())
}

/// Exporters in different components cannot consume the same rail. A
/// shared transit country joins the entire component, including exporters
/// with no route in common today. Returns tags indexed by country ID.
pub fn transit_components(allowed: &[Vec<u16>], exporters: impl IntoIterator<Item = u16>) -> Option<Vec<usize>> {
    let mut owner: Vec<_> = (0..allowed.len()).collect();
    let mut transit = vec![UNUSED; allowed.len()];
    for exporter in exporters {
        let country = usize::from(exporter);
        for &through in allowed.get(country)? {
            join(&mut owner, transit.get_mut(usize::from(through))?, country)?;
        }
    }
    flatten(&mut owner)?;
    Some(owner)
}

impl Groups {
    fn build(now: DomesticInputs<'_>, before: DomesticInputs<'_>, same_controller: bool) -> Option<Self> {
        let graph = now.graph;
        let n = graph.allowed.len();
        let mut owner: Vec<_> = (0..n).collect();
        let mut transit = vec![UNUSED; n];
        let mut recipient = (!same_controller).then(|| vec![UNUSED; graph.controller.len()]);
        // Join BOTH snapshots. Losing a shared rail or recipient must also
        // release capacity to former competitors that are independent now.
        let inputs = std::iter::once(now).chain((!now.same_network(before)).then_some(before));
        for input in inputs {
            for (country, row) in input.graph.allowed.iter().enumerate() {
                for &through in row {
                    join(&mut owner, transit.get_mut(usize::from(through))?, country)?;
                }
            }
            for node in input.nodes {
                let country = usize::from(node.owner);
                owner.get(country)?;
                if let Some(targets) = &mut recipient {
                    for &(province, _) in &node.reach {
                        join(&mut owner, targets.get_mut(province as usize)?, country)?;
                    }
                } else {
                    debug_assert!(node.reach.iter().all(|&(p, _)| input.graph.controller.get(p as usize) == Some(&node.owner)));
                }
            }
        }
        flatten(&mut owner)?;
        let group = |i: usize| owner.get(i).copied().unwrap_or(UNUSED);
        for r in recipient.iter_mut().flatten().chain(&mut transit) {
            *r = group(*r);
        }
        Some(Self { owner, recipient, transit })
    }

    #[inline]
    fn receiver(&self, graph: &Graph, province: usize) -> usize {
        if let Some(targets) = &self.recipient {
            targets.get(province).copied().unwrap_or(UNUSED)
        } else {
            graph.controller.get(province).and_then(|&owner| self.owner.get(usize::from(owner))).copied().unwrap_or(UNUSED)
        }
    }

    fn reservation_changes(
        &self,
        dirty: &mut [bool],
        now: DomesticInputs<'_>,
        before: DomesticInputs<'_>,
        slots: &Remap,
        reserved: ImportReservations<'_>,
        previous: &Allocation,
    ) -> Option<()> {
        let (edges, old_edges) = (&now.graph.edges, &before.graph.edges);
        if reserved.rails.len() != edges.len()
            || reserved.prior_rails.len() != old_edges.len()
            || reserved.nodes.len() != now.nodes.len()
            || reserved.links.len() != now.nodes.len()
            || reserved.prior_merged_nodes.len() != before.nodes.len()
            || reserved.prior_merged_links.len() != before.nodes.len()
        {
            return None;
        }
        // Structural edits have already marked both owners in changes().
        // Only compare reservations on rows which still correspond.
        if !slots.rails.0.is_empty() || reserved.rails != reserved.prior_rails {
            for (i, (edge, used)) in edges.iter().zip(reserved.rails).enumerate() {
                let Some(j) = slots.rails.before(i) else { continue };
                if Some(used) != reserved.prior_rails.get(j)
                    && let Some(&ctrl) = now.graph.controller.get(edge.a as usize)
                    && let Some(&g) = self.transit.get(usize::from(ctrl))
                    && let Some(slot) = dirty.get_mut(g)
                {
                    *slot = true;
                }
            }
        }
        // Local reservations only constrain nodes with a positive source.
        // Root additions and removals are already dirty. A transit-only
        // controller still participates in the rail comparison above.
        let mut funded = vec![false; self.owner.len()];
        for root in now.roots {
            if root.capacity > 0 {
                *funded.get_mut(usize::from(root.owner))? = true;
            }
        }
        for (i, node) in now.nodes.iter().enumerate() {
            if !funded.get(usize::from(node.owner)).copied()? {
                continue;
            }
            let g = *self.owner.get(usize::from(node.owner))?;
            let slot = dirty.get_mut(g)?;
            if *slot {
                continue;
            }
            let j = slots.nodes.before(i)?;
            if !reserved.unchanged_node(i, j, previous)? {
                *slot = true;
            }
        }
        Some(())
    }

    fn changes(&self, now: DomesticInputs<'_>, before: DomesticInputs<'_>) -> Option<(Vec<bool>, Remap)> {
        let mut slots = Remap::default();
        let mut dirty = vec![false; self.owner.len()];
        if !std::ptr::eq(now.graph, before.graph) {
            let (a, b) = (now.graph, before.graph);
            for (i, (left, right)) in a.allowed.iter().zip(&b.allowed).enumerate() {
                if left != right || a.train_scale.get(i) != b.train_scale.get(i) {
                    *dirty.get_mut(*self.owner.get(i)?)? = true;
                }
            }
            let mut mark = |controller: u16| {
                if let Some(slot) = self.transit.get(usize::from(controller)).and_then(|&g| dirty.get_mut(g)) {
                    *slot = true;
                }
            };
            if a.controller != b.controller {
                for (&left, &right) in a.controller.iter().zip(&b.controller) {
                    if left != right {
                        mark(left);
                        mark(right);
                    }
                }
            }
            // All users of a rail need access at both ends. Mark the
            // transit group for its first endpoint in each affected snapshot.
            slots.rails = Slots::compare(
                &a.edges,
                &b.edges,
                |e| (e.a.min(e.b), e.a.max(e.b), e.owner),
                PartialEq::eq,
                |current, edge| {
                    let graph = if current { a } else { b };
                    if let Some(&ctrl) = graph.controller.get(edge.a as usize) {
                        mark(ctrl);
                    }
                    Some(())
                },
            )?;
        }
        let mut touch = |owner: u16| {
            *dirty.get_mut(*self.owner.get(usize::from(owner))?)? = true;
            Some(())
        };
        slots.roots = Slots::compare(now.roots, before.roots, |r| (r.owner, r.province), PartialEq::eq, |_, r| touch(r.owner))?;
        slots.nodes = Slots::compare(
            now.nodes,
            before.nodes,
            |n| (n.province, n.owner),
            // Truck paths affect wear after settlement, never link grants.
            |a, b| a.owner == b.owner && a.province == b.province && a.capacity == b.capacity && a.reach == b.reach,
            |_, n| touch(n.owner),
        )?;
        if now.demand != before.demand {
            for (p, (&d, &old)) in now.demand.iter().zip(before.demand).enumerate() {
                if d != old {
                    let g = self.receiver(now.graph, p);
                    if g != UNUSED {
                        *dirty.get_mut(g)? = true;
                    }
                }
            }
        }
        Some((dirty, slots))
    }
}

/// With fewer supply nodes than this the split has too little work to share (the synthetic
/// test world has 3 or 4; the full map has many more).
pub(super) const SPLIT_MIN_NODES: usize = 32;

/// The allocation `allocate_active` makes, computed on up to `bins` threads. Owners that can
/// share a rail, a recipient, a root or a credit are in one group (the same groups the partial
/// update uses), so each group's grants are independent of the others; each thread runs complete
/// rounds for its groups with the others disabled, on the full graph, so physical indices and tie
/// breaks are those of one pass. `active` selects owners as in `allocate_active` (a missing bit
/// is enabled). None, leaving `credit` untouched, when fewer than two groups have enabled nodes
/// or there are fewer than `SPLIT_MIN_NODES` of those.
fn allocate_split<P: SupplyProfiler>(
    inputs: DomesticInputs<'_>,
    groups: &Groups,
    active: &[bool],
    edges: &[u32],
    node_used: &[u32],
    links: &[Vec<u32>],
    credit: &BTreeMap<FairnessKey, i64>,
    bins: usize,
) -> Option<(Allocation, BTreeMap<FairnessKey, i64>)> {
    use rayon::prelude::*;
    let DomesticInputs { graph, roots, nodes, demand } = inputs;
    let n = graph.allowed.len();
    if bins < 2
        || roots.iter().any(|r| usize::from(r.owner) >= n)
        || nodes.iter().any(|x| usize::from(x.owner) >= n)
        || credit.keys().any(|k| usize::from(k.0) >= n)
    {
        return None;
    }
    let enabled = |owner: usize| active.get(owner) != Some(&false);
    if nodes.iter().filter(|x| enabled(usize::from(x.owner))).count() < SPLIT_MIN_NODES {
        return None;
    }
    let mut weight = vec![0usize; n];
    for node in nodes.iter().filter(|x| enabled(usize::from(x.owner))) {
        let g = *groups.owner.get(usize::from(node.owner))?;
        *weight.get_mut(g)? += 1 + node.reach.len();
    }
    let mut busy: Vec<usize> = (0..n).filter(|&g| groups.owner.get(g) == Some(&g) && weight.get(g).is_some_and(|&w| w > 0)).collect();
    if busy.len() < 2 {
        return None;
    }
    busy.sort_by_key(|&g| (std::cmp::Reverse(weight.get(g).copied().unwrap_or(0)), g));
    let bins = bins.min(busy.len());
    let mut load = vec![0usize; bins];
    let mut group_bin = vec![0usize; n];
    for g in busy {
        let b = (0..bins).min_by_key(|&b| (load.get(b).copied().unwrap_or(0), b))?;
        *load.get_mut(b)? += weight.get(g).copied().unwrap_or(0);
        *group_bin.get_mut(g)? = b;
    }
    let owner_bin: Vec<usize> = groups.owner.iter().map(|&g| group_bin.get(g).copied().unwrap_or(0)).collect();
    let bin_of = |owner: u16| owner_bin.get(usize::from(owner)).copied().unwrap_or(0);
    let parts: Vec<(Allocation, BTreeMap<FairnessKey, i64>)> = (0..bins)
        .into_par_iter()
        .map(|b| {
            let mine: Vec<bool> = owner_bin.iter().enumerate().map(|(o, &x)| x == b && enabled(o)).collect();
            let mut part: BTreeMap<_, _> = credit.iter().filter(|(k, _)| bin_of(k.0) == b).map(|(&k, &v)| (k, v)).collect();
            let alloc = aoww_rules::supply::allocate_active::<P>(graph, roots, nodes, demand, edges, node_used, links, &mut part, &mine);
            (alloc, part)
        })
        .collect();
    let mut out = Allocation {
        delivered: vec![0; demand.len()],
        root_used: vec![0; roots.len()],
        edge_used: vec![0; graph.edges.len()],
        node_used: vec![0; nodes.len()],
        link_used: vec![Vec::new(); nodes.len()],
    };
    let mut merged = BTreeMap::new();
    for (b, (alloc, part)) in parts.into_iter().enumerate() {
        // A disabled owner spends nothing, so each slot is filled by one part only.
        for (sum, rows) in [
            (&mut out.delivered, alloc.delivered),
            (&mut out.root_used, alloc.root_used),
            (&mut out.edge_used, alloc.edge_used),
            (&mut out.node_used, alloc.node_used),
        ] {
            if rows.len() != sum.len() {
                return None;
            }
            for (s, v) in sum.iter_mut().zip(rows) {
                debug_assert!(*s == 0 || v == 0, "split supply groups overlap");
                *s = s.saturating_add(v);
            }
        }
        for ((node, slot), row) in nodes.iter().zip(&mut out.link_used).zip(alloc.link_used) {
            if bin_of(node.owner) == b {
                *slot = row;
            }
        }
        merged.extend(part);
    }
    Some((out, merged))
}

impl SupplyFairnessRuntime {
    /// Reuse only independent regions. A failed attempt leaves the runtime
    /// untouched so that a full allocation can start from the same credits.
    pub fn try_update_domestic<P: SupplyProfiler>(
        &mut self,
        hour: u64,
        now: DomesticInputs<'_>,
        before: DomesticInputs<'_>,
        previous: &Allocation,
        settlement: &Settlement,
        index: &DomesticIndex,
    ) -> Option<Allocation> {
        self.try_update::<P>(hour, now, before, previous, settlement, index, None)
    }

    /// Run after stage zero has restored this hour's opening import credit.
    pub fn try_update_imports<P: SupplyProfiler>(
        &mut self,
        hour: u64,
        now: DomesticInputs<'_>,
        before: DomesticInputs<'_>,
        previous: &Allocation,
        settlement: &Settlement,
        index: &DomesticIndex,
        reserved: ImportReservations<'_>,
    ) -> Option<Allocation> {
        if !self.is_at_hour(hour) || stage_rows(&self.carry, 1) != stage_rows(&self.baseline, 1) {
            return None;
        }
        self.try_update::<P>(hour, now, before, previous, settlement, index, Some(reserved))
    }

    fn try_update<P: SupplyProfiler>(
        &mut self,
        hour: u64,
        now: DomesticInputs<'_>,
        before: DomesticInputs<'_>,
        previous: &Allocation,
        settlement: &Settlement,
        index: &DomesticIndex,
        reserved: Option<ImportReservations<'_>>,
    ) -> Option<Allocation> {
        let stage = u8::from(reserved.is_some());
        let DomesticInputs { graph, roots, nodes, demand } = now;
        if demand.len() != graph.controller.len()
            || demand.len() != before.demand.len()
            || graph.controller.len() != before.graph.controller.len()
            || graph.allowed.len() != before.graph.allowed.len()
            || previous.delivered.len() != demand.len()
            || previous.root_used.len() != before.roots.len()
            || previous.node_used.len() != before.nodes.len()
            || previous.link_used.len() != before.nodes.len()
            || previous.edge_used.len() != before.graph.edges.len()
            || roots.iter().chain(before.roots).any(|r| usize::from(r.owner) >= graph.allowed.len())
        {
            return None;
        }
        let transition;
        let groups = if now.same_network(before) {
            index.groups.get_or_init(|| Groups::build(now, before, index.same_controller)).as_ref()?
        } else {
            transition = Groups::build(now, before, index.same_controller)?;
            &transition
        };
        let (mut dirty, slots) = groups.changes(now, before)?;
        // Same-hour repeats start at the original baseline. New hours open
        // with the last carry, which can change grants without any movement.
        let opening = stage_rows(self.opening(hour), stage);
        let old = stage_rows(&settlement.baseline, stage);
        if opening != old {
            let (mut a, mut b) = (opening, old);
            while !a.is_empty() || !b.is_empty() {
                let c = a.first().map(|x| x.owner).into_iter().chain(b.first().map(|x| x.owner)).min()?;
                let (aa, rest_a) = a.split_at(a.partition_point(|x| x.owner == c));
                let (bb, rest_b) = b.split_at(b.partition_point(|x| x.owner == c));
                if aa != bb {
                    *dirty.get_mut(*groups.owner.get(usize::from(c))?)? = true;
                }
                (a, b) = (rest_a, rest_b);
            }
        }
        if let Some(r) = reserved {
            groups.reservation_changes(&mut dirty, now, before, &slots, r, previous)?;
        }
        let affected = |g: usize| dirty.get(g).copied().unwrap_or(true);
        let changed = |c: u16| groups.owner.get(usize::from(c)).is_some_and(|&g| affected(g));
        if !before.roots.iter().zip(&previous.root_used).any(|(r, &used)| used != 0 && !changed(r.owner)) {
            return None;
        }
        let mut credit = opening.iter().filter(|r| changed(r.owner)).map(|r| (r.key(), r.micro)).collect();
        // Keep all physical indices and the original recipient order. Independent
        // grants can interleave but cannot change each other's residual budgets.
        let active: Vec<_> = groups.owner.iter().map(|&g| affected(g)).collect();
        let (rails, node_used, links) = reserved.map(|r| (r.rails, r.nodes, r.links)).unwrap_or_default();
        // Dirty groups are independent of each other as well, so they can run side by side. Imports
        // stay on one thread: splitting them measured slower on the full map (x1 troops, 8 threads).
        let bins = if reserved.is_none() { rayon::current_num_threads().min(8) } else { 1 };
        let mut alloc = match allocate_split::<P>(now, groups, &active, rails, node_used, links, &credit, bins) {
            Some((split, merged)) => {
                credit = merged;
                split
            }
            None => aoww_rules::supply::allocate_active::<P>(graph, roots, nodes, demand, rails, node_used, links, &mut credit, &active),
        };
        // Inspect only nonzero grants. For a clean owner the old recipient
        // and rail still belong to its group; a changed controller dirties
        // both old and new users, including those losing all access.
        for (p, (&prev, out)) in previous.delivered.iter().zip(&mut alloc.delivered).enumerate() {
            if prev != 0 && !affected(groups.receiver(before.graph, p)) {
                *out = prev;
            }
        }
        // All users of an edge must have permission at both endpoints.
        for (i, out) in alloc.edge_used.iter_mut().enumerate() {
            let Some(j) = slots.rails.before(i) else { continue };
            let prev = *previous.edge_used.get(j)?;
            if prev != 0
                && let Some(edge) = before.graph.edges.get(j)
                && let Some(&ctrl) = before.graph.controller.get(edge.a as usize)
                && let Some(&g) = groups.transit.get(usize::from(ctrl))
                && !affected(g)
            {
                *out = prev;
            }
        }
        for (i, (r, used)) in roots.iter().zip(&mut alloc.root_used).enumerate() {
            if !changed(r.owner) {
                let old = slots.roots.before(i)?;
                *used = *previous.root_used.get(old)?;
            }
        }
        for (i, ((n, used), grants)) in nodes.iter().zip(&mut alloc.node_used).zip(&mut alloc.link_used).enumerate() {
            if !changed(n.owner) {
                let old = slots.nodes.before(i)?;
                *used = *previous.node_used.get(old)?;
                grants.clone_from(previous.link_used.get(old)?);
            }
        }
        credit.extend(stage_rows(&settlement.carry, stage).iter().filter(|r| !changed(r.owner)).map(|r| (r.key(), r.micro)));
        self.begin(hour, stage);
        self.apply_credit(stage, credit);
        Some(alloc)
    }
}

#[cfg(test)]
mod tests {
    use super::{DomesticIndex, DomesticInputs, Graph, ImportReservations, Node, Root, SupplyFairnessRuntime};
    use crate::fuel::SupplyFairnessCarry;
    use aoww_rules::supply::{Edge, NoopProfiler};

    fn node(owner: u16, province: u32, recipients: &[u32]) -> Node {
        Node { owner, province, capacity: 17, reach: recipients.iter().map(|&p| (p, 12)).collect(), truck_paths: None }
    }

    #[test]
    fn simultaneous_insertions_and_removals_reuse_interleaved_regions_in_both_passes() {
        let network = |owners: &[u16]| {
            let graph = Graph::new(
                (0..18u16).map(|p| p / 2).collect(),
                (0..9u16).map(|o| vec![o]).collect(),
                owners
                    .iter()
                    .map(|&o| Edge { a: u32::from(o) * 2, b: u32::from(o) * 2 + 1, capacity: 11, level: 2, owner: None })
                    .collect(),
            );
            let roots: Vec<_> = owners.iter().map(|&owner| Root { owner, province: u32::from(owner) * 2, capacity: 12 }).collect();
            let nodes: Vec<_> = owners
                .iter()
                .map(|&owner| {
                    let p = u32::from(owner) * 2 + 1;
                    node(owner, p, &[p])
                })
                .collect();
            (graph, roots, nodes)
        };
        // Even though every physical slot changes identity, the links
        // of 1, 4 and 5 are intact. A prefix/suffix comparison discards all.
        let (old, old_roots, old_nodes) = network(&[0, 1, 3, 4, 5, 8]);
        let (new, roots, nodes) = network(&[1, 2, 4, 5, 6, 7]);
        let demand = [12; 18];
        let before = DomesticInputs { graph: &old, roots: &old_roots, nodes: &old_nodes, demand: &demand };
        let now = DomesticInputs { graph: &new, roots: &roots, nodes: &nodes, demand: &demand };
        let groups = super::Groups::build(now, before, true).unwrap();
        let (dirty, slots) = groups.changes(now, before).unwrap();
        assert_eq!(dirty, [true, false, true, true, false, false, true, true, true]);
        for map in [&slots.rails, &slots.roots, &slots.nodes] {
            let matched: Vec<_> = (0..6).map(|i| map.before(i)).collect();
            assert_eq!(matched, [Some(1), None, Some(3), Some(4), None, None]);
        }
        let mut actual = SupplyFairnessRuntime::default();
        let index = DomesticIndex::controlled();
        let previous = actual.allocate_uncached::<NoopProfiler>(0, 0, &old, &old_roots, &old_nodes, &demand, &[], &[], &[]);
        let saved = actual.settlement();
        let mut oracle = actual.clone();
        let partial = actual.try_update_domestic::<NoopProfiler>(0, now, before, &previous, &saved, &index).unwrap();
        let full = oracle.allocate_uncached::<NoopProfiler>(0, 0, &new, &roots, &nodes, &demand, &[], &[], &[]);
        assert_eq!(partial, full);
        assert_eq!(partial.edge_used, [11; 6]);
        assert_eq!(actual.carry, oracle.carry);

        // Identical slot values can describe different reservations after
        // an edit. Owner 1 stays clean while 4 and 5 shift to new slots.
        {
            let old_rails = [3, 3, 0, 1, 2, 0];
            let rails = old_rails;
            let used = [0; 6];
            let old_links = vec![vec![0]; 6];
            let links = old_links.clone();
            let mut actual = SupplyFairnessRuntime::default();
            actual.begin(0, 0);
            let previous =
                actual.allocate_uncached::<NoopProfiler>(0, 1, &old, &old_roots, &old_nodes, &demand, &old_rails, &used, &old_links);
            let saved = actual.settlement();
            actual.begin(0, 0);
            let mut oracle = actual.clone();
            let booked = ImportReservations {
                rails: &rails,
                nodes: &used,
                links: &links,
                prior_rails: &old_rails,
                prior_merged_nodes: &previous.node_used,
                prior_merged_links: &previous.link_used,
            };
            let partial = actual.try_update_imports::<NoopProfiler>(0, now, before, &previous, &saved, &index, booked).unwrap();
            let full = oracle.allocate_uncached::<NoopProfiler>(0, 1, &new, &roots, &nodes, &demand, &rails, &used, &links);
            assert_eq!(partial, full);
            assert_eq!(actual.carry, oracle.carry);
        }

        // Keep 1's reservation, spend more rail budget in 4 and cap 5's
        // last mile. Read old work at the remapped indices, including grants.
        let old_rails = [0, 3, 0, 1, 2, 0];
        let rails = [3, 0, 6, 2, 0, 0];
        let used = [0; 6];
        let old_links = vec![vec![0]; 6];
        let mut links = old_links.clone();
        links[3][0] = 9;
        let mut actual = SupplyFairnessRuntime::default();
        actual.begin(0, 0);
        let previous = actual.allocate_uncached::<NoopProfiler>(0, 1, &old, &old_roots, &old_nodes, &demand, &old_rails, &used, &old_links);
        let saved = actual.settlement();
        actual.begin(0, 0);
        let mut oracle = actual.clone();
        let booked = ImportReservations {
            rails: &rails,
            nodes: &used,
            links: &links,
            prior_rails: &old_rails,
            prior_merged_nodes: &previous.node_used,
            prior_merged_links: &previous.link_used,
        };
        let partial = actual.try_update_imports::<NoopProfiler>(0, now, before, &previous, &saved, &index, booked).unwrap();
        let full = oracle.allocate_uncached::<NoopProfiler>(0, 1, &new, &roots, &nodes, &demand, &rails, &used, &links);
        assert_eq!(partial, full);
        assert_eq!(partial.edge_used, [8, 11, 5, 3, 11, 11]);
        assert_eq!(actual.carry, oracle.carry);
    }

    #[test]
    fn imports_replay_shared_rails_last_mile_and_credit_across_shifted_slots() {
        // Countries 0/1 share a rail. 1/2 serve the same province. 3 has
        // independent deliveries which must survive every insertion and removal.
        let network = |add: bool| {
            let mut edges = vec![(0, 1, 15), (1, 2, 8), (2, 3, 10), (4, 5, 7), (6, 7, 11)];
            if add {
                edges.insert(0, (0, 3, 3));
            }
            Graph::new(
                vec![0, 1, 1, 0, 2, 2, 3, 3],
                vec![vec![0, 1], vec![1], vec![2], vec![3]],
                edges.into_iter().map(|(a, b, capacity)| Edge { a, b, capacity, level: 2, owner: None }).collect(),
            )
        };
        let mut graph = network(false);
        let mut roots: Vec<_> =
            [0, 1, 4, 6].into_iter().enumerate().map(|(i, province)| Root { owner: i as u16, province, capacity: 13 }).collect();
        let mut nodes = vec![node(0, 3, &[0, 3]), node(1, 2, &[1, 2]), node(2, 5, &[5, 2]), node(3, 7, &[7])];
        let mut demand = [4, 3, 9, 5, 0, 7, 0, 6];
        let mut rails = vec![0; graph.edges.len()];
        let mut used = vec![0; nodes.len()];
        let mut links: Vec<Vec<u32>> = nodes.iter().map(|n| vec![0; n.reach.len()]).collect();
        let mut actual = SupplyFairnessRuntime::default();
        actual.carry.push(SupplyFairnessCarry { stage: 0, owner: 0, recipient: 3, source: 0, node: 3, micro: 222_222 });
        actual.begin(0, 0);
        let mut previous = actual.allocate_uncached::<NoopProfiler>(0, 1, &graph, &roots, &nodes, &demand, &rails, &used, &links);
        assert_eq!(previous.delivered[7], 6);
        assert!(actual.carry.iter().any(|r| r.stage == 1));
        let mut oracle = actual.clone();
        for step in 1..=144u32 {
            let saved = actual.settlement();
            let changed = step % 12 >= 6;
            let new_graph = network(changed);
            let mut new_roots = roots.clone();
            let mut new_nodes = nodes.clone();
            let mut new_rails = rails.clone();
            let mut new_used = used.clone();
            let mut new_links = links.clone();
            let mut next = demand;
            match step % 12 {
                0 => {
                    new_roots.remove(0);
                    new_nodes.remove(0);
                    new_rails.remove(0);
                    new_used.remove(0);
                    new_links.remove(0);
                }
                6 => {
                    new_roots.insert(0, Root { owner: 0, province: 3, capacity: 5 });
                    new_nodes.insert(0, node(0, 0, &[0]));
                    new_rails.insert(0, 1);
                    new_used.insert(0, 2);
                    new_links.insert(0, vec![1]);
                }
                1 | 7 => new_rails[usize::from(changed) + 1] = (step * 11) % 9,
                2 | 8 => new_used[usize::from(changed) + 2] = (step * 7) % 18,
                3 | 9 => new_links[usize::from(changed) + 1][1] = (step * 5) % 13,
                4 | 10 => next[3] = (step * 7) % 17,
                _ => {}
            }
            let mut merged = used.clone();
            let mut merged_links = links.clone();
            for (out, grant) in merged.iter_mut().zip(&previous.node_used) {
                *out += grant;
            }
            for (row, grants) in merged_links.iter_mut().zip(&previous.link_used) {
                for (out, grant) in row.iter_mut().zip(grants) {
                    *out += grant;
                }
            }
            let hour = u64::from(step / 3);
            let now = DomesticInputs { graph: &new_graph, roots: &new_roots, nodes: &new_nodes, demand: &next };
            let before = DomesticInputs { graph: &graph, roots: &roots, nodes: &nodes, demand: &demand };
            let reserved = ImportReservations {
                rails: &new_rails,
                nodes: &new_used,
                links: &new_links,
                prior_rails: &rails,
                prior_merged_nodes: &merged,
                prior_merged_links: &merged_links,
            };
            let index = DomesticIndex::default();
            if actual.hour != Some(hour) {
                let carry = actual.carry.clone();
                assert!(actual.try_update_imports::<NoopProfiler>(hour, now, before, &previous, &saved, &index, reserved).is_none());
                assert_eq!(actual.carry, carry);
            }
            actual.begin(hour, 0);
            oracle.begin(hour, 0);
            let updated = actual.try_update_imports::<NoopProfiler>(hour, now, before, &previous, &saved, &index, reserved).unwrap();
            let full = oracle
                .allocate_uncached::<NoopProfiler>(hour, 1, &new_graph, &new_roots, &new_nodes, &next, &new_rails, &new_used, &new_links);
            assert_eq!(updated, full, "import step {step}");
            assert_eq!(actual.baseline, oracle.baseline);
            assert_eq!(actual.carry, oracle.carry, "import credit at step {step}");
            assert_eq!(actual.carry[0].micro, 222_222);
            previous = updated;
            (graph, roots, nodes, demand, rails, used, links) = (new_graph, new_roots, new_nodes, next, new_rails, new_used, new_links);
        }
    }

    #[test]
    fn controlled_spread_releases_former_deliveries_after_a_border_change() {
        // An unchanged third region has real deliveries and a reserved rail.
        // Province 2 changes hands with untouched demand. Its old grant must
        // disappear even though today's groups no longer share a recipient.
        let mut graph =
            Graph::new(vec![0, 1, 0, 2, 2], vec![vec![0], vec![1], vec![2]], vec![Edge { a: 3, b: 4, capacity: 8, level: 2, owner: None }]);
        let roots = [
            Root { owner: 0, province: 0, capacity: 15 },
            Root { owner: 1, province: 1, capacity: 4 },
            Root { owner: 2, province: 3, capacity: 9 },
        ];
        let mut nodes = [node(0, 0, &[0, 2]), node(1, 1, &[1]), node(2, 4, &[4])];
        let mut demand = [3, 1, 11, 0, 5];
        let mut actual = SupplyFairnessRuntime::default();
        let mut previous = actual.allocate_uncached::<NoopProfiler>(0, 0, &graph, &roots, &nodes, &demand, &[], &[], &[]);
        assert_eq!(previous.delivered[2], 11);
        assert_eq!(previous.edge_used, [5]);
        let mut oracle = actual.clone();
        let mut index = DomesticIndex::controlled();
        for step in 1..=64 {
            let mut after = graph.clone();
            let mut hubs = nodes.clone();
            let mut new_demand = demand;
            match step % 4 {
                1 => {
                    if step % 8 == 5 {
                        after.controller[2] = u16::MAX;
                        hubs[0] = node(0, 0, &[0]);
                        hubs[1] = node(1, 1, &[1]);
                    } else {
                        after.controller[2] = 1;
                        hubs[0] = node(0, 0, &[0]);
                        hubs[1] = node(1, 1, &[1, 2]);
                    }
                }
                3 => {
                    after.controller[2] = 0;
                    hubs[0] = node(0, 0, &[0, 2]);
                    hubs[1] = node(1, 1, &[1]);
                }
                _ => new_demand[2] = (step * 7 % 17) as u32,
            }
            let hour = step / 2;
            let before = DomesticInputs { graph: &graph, roots: &roots, nodes: &nodes, demand: &demand };
            let same = step % 2 == 0;
            let now = if same {
                DomesticInputs { demand: &new_demand, ..before }
            } else {
                DomesticInputs { graph: &after, roots: &roots, nodes: &hubs, demand: &new_demand }
            };
            let saved = actual.settlement();
            let updated = actual.try_update_domestic::<NoopProfiler>(hour, now, before, &previous, &saved, &index).unwrap();
            let full = oracle.allocate_uncached::<NoopProfiler>(hour, 0, &after, &roots, &hubs, &new_demand, &[], &[], &[]);
            assert_eq!(updated, full, "step {step}");
            assert_eq!(actual.carry, oracle.carry, "step {step}");
            if step == 1 {
                assert!(updated.delivered[2] <= 4);
            }
            if !same {
                index = DomesticIndex::controlled();
            }
            (graph, nodes, demand, previous) = (after, hubs, new_demand, updated);
        }
    }

    #[test]
    fn local_updates_preserve_shared_rails_shared_recipients_and_cross_hour_debt() {
        // Countries 0 and 1 compete for rail 1--2. Countries 2 and 3 have
        // separate rails but both can serve province 8. Country 4 is isolated.
        let mut graph = Graph::new(
            vec![0, 1, 1, 0, 2, 2, 3, 3, 3, 4, 4],
            vec![vec![0, 1], vec![1], vec![2], vec![3], vec![4]],
            [(0, 1, 12), (1, 2, 7), (2, 3, 10), (4, 5, 8), (6, 7, 11), (9, 10, 10)]
                .into_iter()
                .map(|(a, b, capacity)| Edge { a, b, capacity, level: 2, owner: None })
                .collect(),
        );
        graph.train_scale[0] = 750_000;
        let roots: Vec<_> =
            [0, 1, 4, 6, 9].into_iter().enumerate().map(|(i, province)| Root { owner: i as u16, province, capacity: 14 }).collect();
        let nodes = vec![node(0, 3, &[0, 3]), node(1, 2, &[1, 2]), node(2, 5, &[5, 8]), node(3, 7, &[7, 8]), node(4, 10, &[10])];
        let mut demand = vec![5, 2, 8, 9, 0, 5, 0, 5, 9, 0, 3];
        let mut actual = SupplyFairnessRuntime::default();
        actual.carry.push(SupplyFairnessCarry { stage: 1, owner: 4, recipient: 10, source: 9, node: 10, micro: -222_222 });
        let mut previous = actual.allocate_uncached::<NoopProfiler>(0, 0, &graph, &roots, &nodes, &demand, &[], &[], &[]);
        assert!(actual.carry.iter().any(|r| r.stage == 0));
        let mut oracle = actual.clone();
        let index = DomesticIndex::default();
        for step in 1..=160 {
            let hour = step / 3;
            let mut next = demand.clone();
            // Every third allocation only changes the opening credits.
            if step % 3 != 0 {
                let p = [0, 3, 1, 2, 5, 7, 8, 9][step as usize % 8];
                next[p] = ((step * 7) % 17) as u32;
            }
            let saved = actual.settlement();
            let full = oracle.allocate_uncached::<NoopProfiler>(hour, 0, &graph, &roots, &nodes, &next, &[], &[], &[]);
            let updated = actual
                .try_update_domestic::<NoopProfiler>(
                    hour,
                    DomesticInputs { graph: &graph, roots: &roots, nodes: &nodes, demand: &next },
                    DomesticInputs { graph: &graph, roots: &roots, nodes: &nodes, demand: &demand },
                    &previous,
                    &saved,
                    &index,
                )
                .expect("isolated fourth network can be reused");
            assert_eq!(updated, full, "step {step}");
            assert_eq!(actual.carry, oracle.carry, "step {step}");
            assert_eq!(actual.baseline, oracle.baseline, "step {step}");
            assert!(actual.carry.iter().any(|r| r.stage == 1 && r.micro == -222_222));
            previous = updated;
            demand = next;
        }
        let saved = actual.settlement();
        let new_demand = vec![0; demand.len()];
        let another_hour = actual.hour.unwrap() + 1;
        assert!(
            actual
                .try_update_domestic::<NoopProfiler>(
                    another_hour,
                    DomesticInputs { graph: &graph, roots: &roots, nodes: &nodes, demand: &new_demand },
                    DomesticInputs { graph: &graph, roots: &roots, nodes: &nodes, demand: &demand },
                    &previous,
                    &saved,
                    &index
                )
                .is_none()
        );
        assert_eq!(actual.carry, oracle.carry);
        assert_eq!(actual.baseline, oracle.baseline);
        assert_eq!(actual.hour, oracle.hour);
    }

    #[test]
    fn local_growth_and_removal_keep_an_independent_network() {
        let graph = Graph::new(vec![0, 1, 1, 1], vec![vec![0], vec![1]], vec![]);
        let mut roots = vec![Root { owner: 0, province: 0, capacity: 8 }, Root { owner: 1, province: 1, capacity: 5 }];
        let mut nodes = vec![node(0, 0, &[0]), node(1, 1, &[1, 2])];
        let demand = [5, 10, 9, 7];
        let mut runtime = SupplyFairnessRuntime::default();
        let mut prior = runtime.allocate_uncached::<NoopProfiler>(0, 0, &graph, &roots, &nodes, &demand, &[], &[], &[]);
        let mut oracle = runtime.clone();
        for step in 0..8 {
            let mut new_roots = roots.clone();
            let mut new_nodes = nodes.clone();
            match step {
                0 => new_roots.push(Root { owner: 1, province: 3, capacity: 8 }),
                1 => new_nodes.push(node(1, 3, &[2, 3])),
                2 => new_nodes.insert(1, node(1, 1, &[2])),
                3 => {
                    new_nodes.remove(1);
                }
                4 => {
                    new_roots.pop();
                }
                5 => {
                    new_nodes.pop();
                }
                6 => {
                    new_roots.insert(0, Root { owner: 1, province: 3, capacity: 8 });
                    new_nodes.insert(0, node(1, 3, &[3]));
                }
                _ => {
                    new_roots.remove(0);
                    new_nodes.remove(0);
                }
            }
            let hour = 1 + step / 2;
            let before = DomesticInputs { graph: &graph, roots: &roots, nodes: &nodes, demand: &demand };
            let now = DomesticInputs { graph: &graph, roots: &new_roots, nodes: &new_nodes, demand: &demand };
            let saved = runtime.settlement();
            let updated = runtime
                .try_update_domestic::<NoopProfiler>(hour, now, before, &prior, &saved, &DomesticIndex::controlled())
                .expect("owner zero stays independent");
            let full = oracle.allocate_uncached::<NoopProfiler>(hour, 0, &graph, &new_roots, &new_nodes, &demand, &[], &[], &[]);
            assert_eq!(updated, full, "step {step}");
            assert_eq!(runtime.carry, oracle.carry);
            assert_eq!(runtime.baseline, oracle.baseline);
            (roots, nodes, prior) = (new_roots, new_nodes, updated);
        }
    }

    #[test]
    fn rail_edits_remap_clean_reservations_and_release_lost_routes() {
        let edge = |a, b| Edge { a, b, capacity: 8, level: 2, owner: None };
        let make = |edges| Graph::new(vec![0, 0, 0, 1, 1], vec![vec![0], vec![1]], edges);
        let mut graph = make(vec![edge(0, 1), edge(3, 4)]);
        let roots = [Root { owner: 0, province: 0, capacity: 10 }, Root { owner: 1, province: 3, capacity: 10 }];
        let nodes = [node(0, 2, &[2]), node(1, 4, &[4])];
        let demand = [0, 0, 9, 0, 6];
        let mut runtime = SupplyFairnessRuntime::default();
        let mut prior = runtime.allocate_uncached::<NoopProfiler>(0, 0, &graph, &roots, &nodes, &demand, &[], &[], &[]);
        let mut oracle = runtime.clone();
        for (step, edges) in [
            vec![edge(0, 1), edge(1, 2), edge(3, 4)],
            vec![edge(1, 2), edge(3, 4)],
            vec![edge(0, 1), edge(1, 2), edge(3, 4)],
            vec![edge(3, 4)],
            vec![edge(3, 4), edge(0, 2)],
            vec![edge(3, 4)],
        ]
        .into_iter()
        .enumerate()
        {
            let current = make(edges);
            let hour = 1 + step as u64 / 2;
            let before = DomesticInputs { graph: &graph, roots: &roots, nodes: &nodes, demand: &demand };
            let now = DomesticInputs { graph: &current, ..before };
            let saved = runtime.settlement();
            let updated = runtime
                .try_update_domestic::<NoopProfiler>(hour, now, before, &prior, &saved, &DomesticIndex::controlled())
                .expect("independent rail remains reusable");
            let full = oracle.allocate_uncached::<NoopProfiler>(hour, 0, &current, &roots, &nodes, &demand, &[], &[], &[]);
            assert_eq!(updated, full, "step {step}");
            assert_eq!(updated.delivered[4], 6);
            assert_eq!(updated.delivered[2] > 0, step % 2 == 0);
            assert_eq!(runtime.carry, oracle.carry);
            assert_eq!(runtime.baseline, oracle.baseline);
            (graph, prior) = (current, updated);
        }
    }

    #[test]
    fn local_topology_transitions_match_a_clean_solver_at_every_step() {
        let mut graph = Graph::new(
            vec![0, 1, 1, 0, 2, 2, 3, 3, 3, 4, 4],
            vec![vec![0, 1], vec![1], vec![2], vec![3], vec![4]],
            [(0, 1, 12), (1, 2, 7), (2, 3, 10), (4, 5, 8), (6, 7, 11), (9, 10, 10)]
                .into_iter()
                .map(|(a, b, capacity)| Edge { a, b, capacity, level: 2, owner: None })
                .collect(),
        );
        let mut roots: Vec<_> =
            [0, 1, 4, 6, 9].into_iter().enumerate().map(|(i, province)| Root { owner: i as u16, province, capacity: 14 }).collect();
        let mut nodes = vec![node(0, 3, &[0, 3]), node(1, 2, &[1, 2]), node(2, 5, &[5, 8]), node(3, 7, &[7, 8]), node(4, 10, &[10])];
        let mut demand = vec![5, 2, 8, 9, 0, 5, 0, 5, 9, 0, 3];
        let mut actual = SupplyFairnessRuntime::default();
        let mut previous = actual.allocate_uncached::<NoopProfiler>(0, 0, &graph, &roots, &nodes, &demand, &[], &[], &[]);
        let mut oracle = actual.clone();
        for step in 0..240 {
            let mut controllers = graph.controller.clone();
            let mut access = graph.allowed.clone();
            let mut edges = graph.edges.clone();
            let mut scale = graph.train_scale.clone();
            let mut new_roots = roots.clone();
            let mut new_nodes = nodes.clone();
            let mut next = demand.clone();
            let phase = step / 12 % 2 == 0;
            match step % 12 {
                0 => access[0] = if phase { vec![0] } else { vec![0, 1] },
                1 => controllers[1] = if phase { u16::MAX } else { 1 },
                2 => edges[1].capacity = (step * 17 % 23) as u32,
                3 => scale[1] = if phase { 500_000 } else { 1_000_000 },
                4 => new_nodes[3] = if phase { node(3, 7, &[7]) } else { node(3, 7, &[7, 8]) },
                5 => new_roots[2].capacity = (step * 19 % 27) as u32,
                6 => new_nodes.swap(1, 2),
                7 => new_roots.swap(0, 1),
                8 => edges[0].owner = phase.then_some(1),
                9 => new_nodes[0].capacity = (step * 7 % 13) as u32,
                10 => next[3] = (step * 17 % 29) as u32,
                _ => new_nodes[0].reach[0].1 = (step * 11 % 13) as u32,
            }
            let mut current = Graph::new(controllers, access, edges);
            current.train_scale = scale;
            let hour = step / 2 + 1;
            let before = DomesticInputs { graph: &graph, roots: &roots, nodes: &nodes, demand: &demand };
            let now = DomesticInputs { graph: &current, roots: &new_roots, nodes: &new_nodes, demand: &next };
            let saved = actual.settlement();
            let updated = actual.try_update_domestic::<NoopProfiler>(hour, now, before, &previous, &saved, &Default::default()).unwrap();
            let full = oracle.allocate_uncached::<NoopProfiler>(hour, 0, &current, &new_roots, &new_nodes, &next, &[], &[], &[]);
            assert_eq!(updated, full, "step {step}");
            assert_eq!(actual.carry, oracle.carry, "step {step}");
            assert_eq!(actual.baseline, oracle.baseline, "step {step}");
            (graph, roots, nodes, demand, previous) = (current, new_roots, new_nodes, next, updated);
        }
    }

    /// Countries 0..16 each hold a strip of provinces with a capital root and a few hubs.
    /// Country 1 may cross 2, country 5 sends trucks into 6, and 7 has a capital link of its
    /// own, so the split sees merged groups, shared recipients and owned rails.
    fn split_world(seed: u64) -> (Graph, Vec<Root>, Vec<Node>, Vec<u32>) {
        let mut state = seed.wrapping_add(1);
        let mut next = move |m: u32| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            u32::try_from(state >> 33).unwrap_or(0) % m.max(1)
        };
        let (countries, strip) = (16u16, 8u32);
        let controller: Vec<u16> = (0..u32::from(countries) * strip).map(|p| u16::try_from(p / strip).unwrap_or(0)).collect();
        let allowed: Vec<Vec<u16>> = (0..countries).map(|c| if c == 1 { vec![1, 2] } else { vec![c] }).collect();
        let mut edges = Vec::new();
        for p in 0..controller.len() as u32 - 1 {
            edges.push(Edge { a: p, b: p + 1, capacity: 4 + next(20), level: 1 + u8::try_from(next(4)).unwrap_or(0), owner: None });
        }
        edges.push(Edge { a: 7 * strip, b: 7 * strip + 5, capacity: 30, level: 3, owner: Some(7) });
        let roots: Vec<_> = (0..countries).map(|c| Root { owner: c, province: u32::from(c) * strip, capacity: 20 + next(40) }).collect();
        let mut nodes = Vec::new();
        for c in 0..countries {
            for hub in 0..6 {
                let p = u32::from(c) * strip + hub;
                let mut reach: Vec<_> = (p.saturating_sub(2).max(u32::from(c) * strip)..=(p + 2).min(u32::from(c) * strip + strip - 1))
                    .map(|r| (r, 3 + next(9)))
                    .collect();
                if c == 5 && hub == 5 {
                    reach.extend((6 * strip..6 * strip + 2).map(|r| (r, 4)));
                }
                if c == 1 && hub == 5 {
                    reach.push((2 * strip + 1, 5));
                }
                nodes.push(Node { owner: c, province: p, capacity: 6 + next(15), reach, truck_paths: None });
            }
        }
        let demand = (0..controller.len()).map(|_| next(12)).collect();
        (Graph::new(controller, allowed, edges), roots, nodes, demand)
    }

    #[test]
    fn split_allocation_equals_one_pass_over_several_hours() {
        use std::collections::BTreeMap;
        let (mut credited, mut delivered) = (0, 0);
        for seed in 0..24 {
            let (graph, roots, nodes, demand) = split_world(seed);
            let inputs = DomesticInputs { graph: &graph, roots: &roots, nodes: &nodes, demand: &demand };
            let (mut one, mut split) = (BTreeMap::new(), BTreeMap::new());
            for hour in 0..4u64 {
                let rails: Vec<u32> = (0..graph.edges.len()).map(|i| u32::from((i as u64 + seed + hour).is_multiple_of(5))).collect();
                // Odd hours run like the import pass, with node and last-mile reservations.
                let (used, links): (Vec<u32>, Vec<Vec<u32>>) = if !hour.is_multiple_of(2) {
                    nodes.iter().map(|n| (n.capacity / 3, n.reach.iter().map(|&(_, l)| l / 4).collect())).unzip()
                } else {
                    (Vec::new(), Vec::new())
                };
                let full = aoww_rules::supply::allocate_with_carry::<NoopProfiler>(
                    &graph, &roots, &nodes, &demand, &rails, &used, &links, &mut one,
                );
                let groups = super::Groups::build(inputs, inputs, false).unwrap();
                // Disable whole groups, as the partial update does for clean ones.
                let some: Vec<bool> = groups.owner.iter().map(|&g| g % 3 != 0).collect();
                let mut part = split.clone();
                let subset = aoww_rules::supply::allocate_active::<NoopProfiler>(
                    &graph, &roots, &nodes, &demand, &rails, &used, &links, &mut part, &some,
                );
                for bins in [2, 3, 8] {
                    for (active, want, want_credit) in [(&[][..], &full, &one), (&some[..], &subset, &part)] {
                        let (parts, credit) =
                            super::allocate_split::<NoopProfiler>(inputs, &groups, active, &rails, &used, &links, &split, bins).unwrap();
                        assert_eq!(&parts, want, "seed {seed} hour {hour} bins {bins}");
                        assert_eq!(&credit, want_credit, "seed {seed} hour {hour} bins {bins}");
                    }
                }
                credited += one.len();
                delivered += full.delivered.iter().filter(|&&d| d > 0).count();
                split.clone_from(&one);
            }
        }
        // The cases carry fractional credit between hours and deliver supply.
        assert!(credited > 0 && delivered > 0, "{credited} {delivered}");
    }

    #[test]
    fn split_allocation_declines_one_group() {
        let (graph, roots, nodes, demand) = split_world(3);
        let inputs = DomesticInputs { graph: &graph, roots: &roots, nodes: &nodes, demand: &demand };
        let credit = Default::default();
        let groups = super::Groups::build(inputs, inputs, false).unwrap();
        assert!(super::allocate_split::<NoopProfiler>(inputs, &groups, &[], &[], &[], &[], &credit, 1).is_none());
        // Enough nodes to pass the threshold, all of one country.
        let first: Vec<_> = nodes.iter().filter(|n| n.owner == 0).cycle().take(super::SPLIT_MIN_NODES + 1).cloned().collect();
        let only = DomesticInputs { nodes: &first, ..inputs };
        assert!(super::allocate_split::<NoopProfiler>(only, &groups, &[], &[], &[], &[], &credit, 8).is_none());
    }
}
