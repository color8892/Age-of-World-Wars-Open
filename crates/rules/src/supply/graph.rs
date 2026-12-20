#[cfg(test)]
use super::NoopProfiler;
use super::{Routes, SupplyEvent, SupplyProfiler};

/// `s[i]`, or `T::default()` (zero/false) when `i` is out of range.
#[inline]
pub(super) fn at<T: Copy + Default>(s: &[T], i: usize) -> T {
    s.get(i).copied().unwrap_or_default()
}

/// `s[i]` for linked-list heads and next pointers, or the `u32::MAX` end
/// marker when `i` is out of range, so a bad index ends the walk.
#[inline]
pub(super) fn link_at(s: &[u32], i: usize) -> u32 {
    s.get(i).copied().unwrap_or(u32::MAX)
}

/// `s[i] = v`, skipped when `i` is out of range.
#[inline]
pub(super) fn put<T>(s: &mut [T], i: usize, v: T) {
    if let Some(slot) = s.get_mut(i) {
        *slot = v;
    }
}

/// `s[i] += v`, skipped when `i` is out of range.
#[inline]
pub(super) fn add_at(s: &mut [u32], i: usize, v: u32) {
    if let Some(slot) = s.get_mut(i) {
        *slot += v;
    }
}

/// `s[i] -= v`, skipped when `i` is out of range.
#[inline]
pub(super) fn sub_at(s: &mut [u32], i: usize, v: u32) {
    if let Some(slot) = s.get_mut(i) {
        *slot -= v;
    }
}

/// `&s[start..end]`, or an empty slice when the range is invalid.
#[inline]
pub(super) fn span<T>(s: &[T], start: usize, end: usize) -> &[T] {
    s.get(start..end).unwrap_or(&[])
}

/// An array index or count stored as `u32`. Every allocator array is far
/// below `u32::MAX` entries, where this equals `as u32`; beyond, it saturates
/// to the `u32::MAX` end marker instead of wrapping to a valid-looking index.
#[inline]
pub(super) fn idx_u32(i: usize) -> u32 {
    u32::try_from(i).unwrap_or(u32::MAX)
}

/// A `u64` quantity that fits `u32` for valid inputs (train scales are at
/// most 1_000_000 millionths); saturates instead of wrapping otherwise.
#[inline]
pub(super) fn sat_u32(v: u64) -> u32 {
    u32::try_from(v).unwrap_or(u32::MAX)
}

/// The low 32 bits of `v`, exactly `v as u32`.
#[inline]
pub(super) fn low_u32(v: u64) -> u32 {
    u32::try_from(v & 0xFFFF_FFFF).unwrap_or(u32::MAX)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub a: u32,
    pub b: u32,
    pub capacity: u32,
    pub level: u8,
    /// Only capital bootstrap links have a specific owner.
    pub owner: Option<u16>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Root {
    pub owner: u16,
    pub province: u32,
    pub capacity: u32,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub owner: u16,
    pub province: u32,
    pub capacity: u32,
    /// (recipient province, attenuated last-mile capacity), sorted by province.
    pub reach: Vec<(u32, u32)>,
    /// Winning motorized last-mile geography, aligned with reach. Derived only.
    pub truck_paths: Option<Vec<Vec<u32>>>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct CompactAdj {
    to: u32,
    edge: u32,
    /// Bits 0..16: edge owner, bit 16: has_owner, bits 24..32: edge level.
    meta: u32,
}
impl CompactAdj {
    #[inline]
    fn from_edge(to: u32, edge: usize, e: &Edge) -> Self {
        let owner_bits = match e.owner {
            Some(o) => 0x1_0000 | (o as u32),
            None => 0,
        };
        let meta = ((e.level as u32) << 24) | owner_bits;
        Self { to, edge: idx_u32(edge), meta }
    }
    #[inline]
    fn is_blocked_owner(self, root_owner: u16) -> bool {
        (self.meta & 0x1_0000) != 0 && (self.meta & 0xFFFF) != root_owner as u32
    }
    #[inline]
    fn level(self) -> u8 {
        (self.meta >> 24) as u8
    }
}

const WIDEST_FULL: u8 = 0;
const WIDEST_SINGLE: u8 = 1;
const WIDEST_MULTI: u8 = 2;

#[derive(Default)]
pub(super) struct MaxHeap4 {
    data: Vec<u64>,
}
impl MaxHeap4 {
    #[cfg(test)]
    #[inline]
    pub(super) fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    #[inline]
    pub(super) fn clear(&mut self) {
        self.data.clear();
    }

    #[inline]
    pub(super) fn push(&mut self, val: u64) {
        let mut idx = self.data.len();
        self.data.push(val);
        while idx > 0 {
            let parent = (idx - 1) >> 2;
            let Some(&pv) = self.data.get(parent) else {
                break;
            };
            if val <= pv {
                break;
            }
            put(&mut self.data, idx, pv);
            idx = parent;
        }
        put(&mut self.data, idx, val);
    }

    #[inline]
    pub(super) fn pop(&mut self) -> Option<u64> {
        let len = self.data.len();
        let top = *self.data.first()?;
        let last = self.data.pop()?;
        let new_len = len - 1;
        if new_len > 0 {
            let mut idx = 0;
            loop {
                let c0 = (idx << 2) + 1;
                if c0 >= new_len {
                    break;
                }
                let end = (c0 + 4).min(new_len);
                let Some((&first, rest)) = span(&self.data, c0, end).split_first() else {
                    break;
                };
                let mut best_idx = c0;
                let mut best_val = first;
                for (k, &v) in rest.iter().enumerate() {
                    if v > best_val {
                        best_val = v;
                        best_idx = c0 + 1 + k;
                    }
                }
                if last >= best_val {
                    break;
                }
                put(&mut self.data, idx, best_val);
                idx = best_idx;
            }
            put(&mut self.data, idx, last);
        }
        Some(top)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Graph {
    pub controller: Vec<u16>,
    pub allowed: Vec<Vec<u16>>,
    pub edges: Vec<Edge>,
    /// Owner train availability, millionths. Missing trains waste transport
    /// slots, not source goods; the sharing rule is an engine interpretation.
    pub train_scale: Vec<u32>,
    allowed_bits: std::sync::Arc<Vec<u64>>,
    allowed_words: usize,
    adj_offsets: std::sync::Arc<Vec<u32>>,
    adj_flat: std::sync::Arc<Vec<CompactAdj>>,
}
impl Graph {
    pub fn new(controller: Vec<u16>, allowed: Vec<Vec<u16>>, edges: Vec<Edge>) -> Self {
        // Count each valid endpoint separately, including both ends of loops.
        // Cumulative ends become starts as we fill the rows backwards.
        let mut adj_offsets = vec![0u32; controller.len()];
        for e in edges.iter().filter(|e| e.capacity > 0) {
            add_at(&mut adj_offsets, e.a as usize, 1);
            add_at(&mut adj_offsets, e.b as usize, 1);
        }
        let mut end = 0u32;
        for count in &mut adj_offsets {
            end += *count;
            *count = end;
        }
        let mut adj_flat = vec![CompactAdj { to: 0, edge: 0, meta: 0 }; end as usize];
        for (i, e) in edges.iter().enumerate().filter(|(_, e)| e.capacity > 0) {
            for (from, to) in [(e.a, e.b), (e.b, e.a)] {
                if let Some(start) = adj_offsets.get_mut(from as usize) {
                    *start -= 1;
                    put(&mut adj_flat, *start as usize, CompactAdj::from_edge(to, i, e));
                }
            }
        }
        adj_offsets.push(end);
        for pair in adj_offsets.windows(2) {
            if let &[start, end] = pair
                && end > start + 1
                && let Some(row) = adj_flat.get_mut(start as usize..end as usize)
            {
                row.sort_unstable_by_key(|a| (a.to, a.edge));
            }
        }
        let (allowed_words, allowed_bits) = Self::permission_rows(&allowed);
        let train_scale = vec![1_000_000; allowed.len()];
        Self {
            controller,
            allowed,
            edges,
            train_scale,
            allowed_bits: allowed_bits.into(),
            allowed_words,
            adj_offsets: adj_offsets.into(),
            adj_flat: adj_flat.into(),
        }
    }

    fn permission_rows(allowed: &[Vec<u16>]) -> (usize, Vec<u64>) {
        // Only explicitly granted identifiers need bits. In particular, a
        // map cell with no controller must not expand every row to 65536 bits.
        // is_allowed_row rejects out-of-range words.
        let max_ctrl = allowed.iter().flatten().copied().max().map_or(0, |c| usize::from(c) + 1);
        let allowed_words = max_ctrl.div_ceil(64);
        let mut allowed_bits = vec![0u64; allowed.len() * allowed_words];
        for (owner, list) in allowed.iter().enumerate() {
            let base = owner * allowed_words;
            for &c in list {
                let c = c as usize;
                if let Some(word) = allowed_bits.get_mut(base + (c >> 6)) {
                    *word |= 1u64 << (c & 63);
                }
            }
        }
        (allowed_words, allowed_bits)
    }

    /// Replace transit rights while keeping the compact, immutable rail adjacency.
    pub fn replace_permissions(&mut self, allowed: Vec<Vec<u16>>) {
        let (words, bits) = Self::permission_rows(&allowed);
        self.train_scale.resize(allowed.len(), 1_000_000);
        self.allowed_words = words;
        self.allowed_bits = bits.into();
        self.allowed = allowed;
    }

    /// Positive-capacity links in canonical (neighbor, edge index) order.
    /// Only the compact routing table is stored, including for sea exports.
    #[inline]
    pub fn neighbors(&self, province: u32) -> impl Iterator<Item = (u32, usize)> + '_ {
        let p = province as usize;
        let start = at(&self.adj_offsets, p) as usize;
        let end = at(&self.adj_offsets, p.saturating_add(1)) as usize;
        span(&self.adj_flat, start, end).iter().map(|a| (a.to, a.edge as usize))
    }

    #[inline]
    fn is_allowed_row(allowed_row: &[u64], ctrl: u16) -> bool {
        let word = (ctrl as usize) >> 6;
        allowed_row.get(word).is_some_and(|&bits| (bits >> (ctrl & 63)) & 1 != 0)
    }

    /// An owner without a `train_scale` entry has no trains.
    pub fn rail_cargo_capacity(&self, owner: u16, slots: u32) -> u32 {
        sat_u32(slots as u64 * at(&self.train_scale, owner as usize) as u64 / 1_000_000)
    }
    pub fn rail_slot_charge(&self, owner: u16, cargo: u32) -> u64 {
        let scale = at(&self.train_scale, owner as usize) as u64;
        if scale == 0 {
            return u64::MAX;
        }
        (cargo as u64 * 1_000_000).div_ceil(scale)
    }

    #[cfg(test)]
    pub fn widest(&self, root: &Root, remaining: &[u32]) -> Routes {
        let mut routes = Routes::default();
        self.widest_into::<NoopProfiler>(root, remaining, &mut routes);
        routes
    }

    /// `widest` into a reused buffer: only the provinces the previous search
    /// reached are reset, instead of allocating three whole-map arrays.
    pub fn widest_into<P: SupplyProfiler>(&self, root: &Root, remaining: &[u32], routes: &mut Routes) {
        self.widest_core::<P, WIDEST_FULL>(root, remaining, routes, 0, &[], 0, 0);
    }

    /// Find only one target's widest capacity and physical edge path, reusing
    /// `routes` as scratch. Only the returned target result is guaranteed: other
    /// rows, levels and `reached()` may be tentative/incomplete after early stop.
    /// Use `widest_into` when a complete route map is needed. Every call resets
    /// the previous search, including invalid targets and partially filled maps.
    /// Invalid target/root province/owner and zero-capacity roots return `None`.
    /// Remaining-edge budgets and other graph arrays must remain aligned.
    pub fn widest_path_into<P: SupplyProfiler>(
        &self,
        root: &Root,
        remaining: &[u32],
        target: u32,
        routes: &mut Routes,
    ) -> Option<(u32, Vec<usize>)> {
        self.widest_core::<P, WIDEST_SINGLE>(root, remaining, routes, target, &[], 0, 0);
        if target as usize >= self.controller.len() {
            return None;
        }
        routes.path(root.province, target).map(|path| (at(&routes.capacity, target as usize), path))
    }

    pub(super) fn widest_targets_into<P: SupplyProfiler>(
        &self,
        root: &Root,
        remaining: &[u32],
        routes: &mut Routes,
        target_stamp: &[u32],
        cur_target_stamp: u32,
        target_count: usize,
    ) {
        self.widest_core::<P, WIDEST_MULTI>(root, remaining, routes, 0, target_stamp, cur_target_stamp, target_count);
    }

    #[allow(clippy::too_many_arguments)]
    fn widest_core<P: SupplyProfiler, const MODE: u8>(
        &self,
        root: &Root,
        remaining: &[u32],
        routes: &mut Routes,
        target: u32,
        target_stamp: &[u32],
        cur_target_stamp: u32,
        mut targets_remaining: usize,
    ) {
        let _hot = P::start(SupplyEvent::Widest);
        let n = self.controller.len();
        if MODE == WIDEST_MULTI {
            routes.reset_compact(n);
        } else {
            routes.reset(n);
        }
        if MODE == WIDEST_SINGLE && (target as usize >= n || root.owner as usize >= self.allowed.len()) {
            return;
        }
        if MODE == WIDEST_MULTI && (targets_remaining == 0 || root.owner as usize >= self.allowed.len()) {
            return;
        }
        if root.capacity == 0 || root.province as usize >= n {
            return;
        }
        if MODE == WIDEST_FULL && root.owner as usize >= self.allowed.len() {
            return;
        }
        let owner = root.owner as usize;
        let Some(allowed_row) = self.allowed_bits.get(owner * self.allowed_words..(owner + 1) * self.allowed_words) else {
            return;
        };
        let Some(&root_ctrl) = self.controller.get(root.province as usize) else {
            return;
        };
        if !Self::is_allowed_row(allowed_row, root_ctrl) {
            return;
        }
        put(&mut routes.capacity, root.province as usize, root.capacity);
        if MODE != WIDEST_MULTI {
            put(&mut routes.level, root.province as usize, u8::MAX);
        }
        routes.touched.push(root.province);
        let scale = at(&self.train_scale, owner) as u64;
        if scale == 0 || (MODE == WIDEST_SINGLE && root.province == target) {
            return;
        }
        if MODE == WIDEST_MULTI && target_stamp.get(root.province as usize) == Some(&cur_target_stamp) {
            targets_remaining -= 1;
            if targets_remaining == 0 {
                return;
            }
        }
        if scale == 1_000_000 {
            self.widest_loop::<MODE, true>(
                root,
                remaining,
                routes,
                target,
                target_stamp,
                cur_target_stamp,
                targets_remaining,
                allowed_row,
                scale,
            );
        } else {
            self.widest_loop::<MODE, false>(
                root,
                remaining,
                routes,
                target,
                target_stamp,
                cur_target_stamp,
                targets_remaining,
                allowed_row,
                scale,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn widest_loop<const MODE: u8, const FULL_SCALE: bool>(
        &self,
        root: &Root,
        remaining: &[u32],
        routes: &mut Routes,
        target: u32,
        target_stamp: &[u32],
        cur_target_stamp: u32,
        mut targets_remaining: usize,
        allowed_row: &[u64],
        scale: u64,
    ) {
        let mut target_flow = 0;
        let target_limit = if MODE == WIDEST_SINGLE {
            // Every route must enter the target via one of its edges. Even
            // counting unusable edges yields a safe upper bound.
            let slots = self.neighbors(target).map(|(_, e)| at(remaining, e)).max().unwrap_or(0);
            let cap = if FULL_SCALE { slots } else { sat_u32(slots as u64 * scale / 1_000_000) };
            if cap == 0 {
                return;
            }
            cap
        } else {
            0
        };
        let heap = &mut routes.heap;
        heap.push(((root.capacity as u64) << 32) | ((!root.province) as u64));
        while let Some(key) = heap.pop() {
            let flow = (key >> 32) as u32;
            let p = !low_u32(key);
            let pu = p as usize;
            if at(&routes.capacity, pu) != flow {
                continue;
            }
            if MODE == WIDEST_SINGLE && flow <= target_flow {
                break;
            }
            if MODE == WIDEST_MULTI && p != root.province && target_stamp.get(pu) == Some(&cur_target_stamp) {
                targets_remaining -= 1;
                if targets_remaining == 0 {
                    break;
                }
            }
            let p_level = if MODE != WIDEST_MULTI { at(&routes.level, pu) } else { 0 };
            let start = at(&self.adj_offsets, pu) as usize;
            let end = at(&self.adj_offsets, pu + 1) as usize;
            for &adj in span(&self.adj_flat, start, end) {
                let q = adj.to;
                let qu = q as usize;
                let Some(&q_cap) = routes.capacity.get(qu) else {
                    continue;
                };
                if flow <= q_cap {
                    continue;
                }
                let rem = at(remaining, adj.edge as usize);
                let rail_cap = if FULL_SCALE { rem } else { sat_u32(rem as u64 * scale / 1_000_000) };
                let next = flow.min(rail_cap);
                if next <= q_cap {
                    continue;
                }
                let Some(&q_ctrl) = self.controller.get(qu) else {
                    continue;
                };
                if adj.is_blocked_owner(root.owner) || !Self::is_allowed_row(allowed_row, q_ctrl) {
                    continue;
                }
                // Strictly better paths preserve a stable, acyclic predecessor tree.
                if q_cap == 0 {
                    routes.touched.push(q);
                }
                put(&mut routes.capacity, qu, next);
                routes.max_child_cap = routes.max_child_cap.max(next);
                if MODE == WIDEST_MULTI {
                    put(&mut routes.prev_compact, qu, (p, adj.edge));
                } else {
                    put(&mut routes.level, qu, p_level.min(adj.level()));
                    put(&mut routes.previous, qu, Some((p, adj.edge as usize)));
                }
                if MODE == WIDEST_SINGLE && q == target {
                    // A tie never replaces an existing predecessor. No later
                    // path can exceed the popped flow or the last-edge cap.
                    if next == flow || next == target_limit {
                        return;
                    }
                    target_flow = next;
                    continue;
                }
                heap.push(((next as u64) << 32) | ((!q) as u64));
            }
        }
    }
}

#[path = "export.rs"]
pub(super) mod export;

#[cfg(test)]
include!("graph_direct_tests.rs");
