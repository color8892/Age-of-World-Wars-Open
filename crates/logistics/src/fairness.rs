//! Persistent fractional logistics fairness runtime, independent of `World`.
#![allow(clippy::too_many_arguments)]
use crate::fuel::SupplyFairnessCarry;
use aoww_rules::supply::{Allocation, FairnessKey, Graph, Node, Root, SupplyProfiler, allocate_with_carry};
use std::collections::BTreeMap;

mod domestic;
pub use domestic::{DomesticIndex, DomesticInputs, ImportReservations, transit_components};

const NONE: u16 = u16::MAX;

#[derive(Clone, Debug)]
struct CachedAllocation {
    stage: u8,
    identity: u64,
    allocation: Allocation,
    carry: Vec<SupplyFairnessCarry>,
}

/// Input and output credits for both passes of one physical projection.
/// Transient. This holds no timing information: an allocation depends on
/// the opening credits, rails, demand and reservations, never the date.
#[derive(Clone, Debug)]
pub struct Settlement {
    baseline: Vec<SupplyFairnessCarry>,
    carry: Vec<SupplyFairnessCarry>,
}

fn domestic(rows: &[SupplyFairnessCarry]) -> &[SupplyFairnessCarry] {
    rows.split_at(rows.partition_point(|r| r.stage == 0)).0
}

#[derive(Clone, Debug, Default)]
pub struct SupplyFairnessRuntime {
    pub hour: Option<u64>,
    pub baseline: Vec<SupplyFairnessCarry>,
    pub carry: Vec<SupplyFairnessCarry>,
    /// Derived from the current physical graph; deliberately rebuilt on load.
    cache: Vec<CachedAllocation>,
    /// Derived: stages whose first allocation of this hour was already computed
    /// without hashing. Only decides when the cache starts filling.
    first_done: u8,
}

impl SupplyFairnessRuntime {
    pub fn needs_hourly_settlement(&self) -> bool {
        !self.carry.is_empty()
    }

    pub fn is_at_hour(&self, hour: u64) -> bool {
        self.hour == Some(hour)
    }

    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }

    fn begin(&mut self, hour: u64, stage: u8) {
        if self.hour != Some(hour) {
            self.hour = Some(hour);
            self.baseline.clone_from(&self.carry);
            self.cache.clear();
            self.first_done = 0;
        }
        if stage == 0 {
            self.carry.clone_from(&self.baseline);
        }
    }

    pub fn settlement(&self) -> Settlement {
        Settlement { baseline: self.baseline.clone(), carry: self.carry.clone() }
    }

    /// A repeat in one hour always starts from its original baseline.
    /// Crossing the hour boundary first promotes the last result.
    fn opening(&self, hour: u64) -> &[SupplyFairnessCarry] {
        if self.is_at_hour(hour) { &self.baseline } else { &self.carry }
    }

    pub fn matches_domestic(&self, hour: u64, cached: &Settlement) -> bool {
        domestic(self.opening(hour)) == domestic(&cached.baseline)
    }

    pub fn matches_settlement(&self, hour: u64, cached: &Settlement) -> bool {
        self.opening(hour) == cached.baseline
    }

    /// Only the domestic pass has been validated. Preserve all incoming
    /// import credits for the new residual demand and edge reservations.
    pub fn replay_domestic(&mut self, hour: u64, cached: &Settlement) {
        debug_assert!(self.matches_domestic(hour, cached));
        self.begin(hour, 0);
        self.carry.splice(self.stage_range(0), domestic(&cached.carry).iter().cloned());
    }

    /// Both passes have identical opening credits and physical inputs.
    pub fn replay_settlement(&mut self, hour: u64, cached: &Settlement) {
        debug_assert!(self.matches_settlement(hour, cached));
        if !self.is_at_hour(hour) {
            self.begin(hour, 0);
        }
        if self.carry != cached.carry {
            self.carry.clone_from(&cached.carry);
        }
    }

    fn stage_range(&self, stage: u8) -> std::ops::Range<usize> {
        let start = self.carry.partition_point(|r| r.stage < stage);
        let end = self.carry.partition_point(|r| r.stage <= stage);
        start..end
    }

    fn allocate_and_update_carry<P: SupplyProfiler>(
        &mut self,
        stage: u8,
        graph: &Graph,
        roots: &[Root],
        nodes: &[Node],
        demand: &[u32],
        edges: &[u32],
        node_used: &[u32],
        links: &[Vec<u32>],
    ) -> (Allocation, BTreeMap<FairnessKey, i64>) {
        let range = self.stage_range(stage);
        let mut credit: BTreeMap<_, _> = self.carry.get(range).unwrap_or(&[]).iter().map(|r| (r.key(), r.micro)).collect();
        let allocation = allocate_with_carry::<P>(graph, roots, nodes, demand, edges, node_used, links, &mut credit);
        (allocation, credit)
    }

    fn apply_credit(&mut self, stage: u8, credit: BTreeMap<FairnessKey, i64>) {
        let range = self.stage_range(stage);
        self.carry.splice(
            range,
            credit.into_iter().filter(|(_, micro)| *micro != 0).map(|((owner, recipient, source, node), micro)| SupplyFairnessCarry {
                stage,
                owner,
                recipient,
                source,
                node,
                micro,
            }),
        );
    }

    pub fn allocate_uncached<P: SupplyProfiler>(
        &mut self,
        hour: u64,
        stage: u8,
        graph: &Graph,
        roots: &[Root],
        nodes: &[Node],
        demand: &[u32],
        edges: &[u32],
        node_used: &[u32],
        links: &[Vec<u32>],
    ) -> Allocation {
        self.begin(hour, stage);
        let (allocation, credit) = self.allocate_and_update_carry::<P>(stage, graph, roots, nodes, demand, edges, node_used, links);
        self.apply_credit(stage, credit);
        allocation
    }

    pub fn allocate<P: SupplyProfiler>(
        &mut self,
        hour: u64,
        stage: u8,
        graph: &Graph,
        roots: &[Root],
        nodes: &[Node],
        demand: &[u32],
        edges: &[u32],
        node_used: &[u32],
        links: &[Vec<u32>],
    ) -> Allocation {
        self.begin(hour, stage);
        let bit = 1u8.checked_shl(stage as u32).unwrap_or(0);
        if self.cache.is_empty() && self.first_done & bit == 0 {
            // First allocation of this hour: nothing can be cached yet, so skip the
            // full-graph identity. Later calls start filling the cache as before.
            self.first_done |= bit;
            let (allocation, credit) = self.allocate_and_update_carry::<P>(stage, graph, roots, nodes, demand, edges, node_used, links);
            self.apply_credit(stage, credit);
            return allocation;
        }
        let (stage_pos, checked_identity) = if let Some(pos) = self.cache.iter().position(|c| c.stage == stage) {
            let identity = allocation_identity(stage, graph, roots, nodes, demand, edges, node_used, links, &self.carry);
            if let Some(cached) = self.cache.get(pos)
                && cached.identity == identity
            {
                self.carry.clone_from(&cached.carry);
                return cached.allocation.clone();
            }
            (Some(pos), Some(identity))
        } else {
            (None, None)
        };
        let (allocation, credit) = self.allocate_and_update_carry::<P>(stage, graph, roots, nodes, demand, edges, node_used, links);
        let identity = checked_identity
            .unwrap_or_else(|| allocation_identity(stage, graph, roots, nodes, demand, edges, node_used, links, &self.carry));
        self.apply_credit(stage, credit);
        let entry = CachedAllocation { stage, identity, allocation: allocation.clone(), carry: self.carry.clone() };
        if let Some(pos) = stage_pos
            && let Some(slot) = self.cache.get_mut(pos)
        {
            *slot = entry;
        } else {
            self.cache.push(entry);
        }
        allocation
    }
}

#[inline]
fn put_u64(h: &mut u64, n: u64) {
    *h = (*h ^ n).wrapping_mul(0x100000001b3);
}

#[inline]
#[allow(clippy::chunks_exact_to_as_chunks)] // the packing order is part of the cache identity; keep the plain loop
fn put_u16_slice(h: &mut u64, slice: &[u16]) {
    put_u64(h, slice.len() as u64);
    let mut chunks = slice.chunks_exact(4);
    for c in &mut chunks {
        let [c0, c1, c2, c3] = *c else { continue };
        let w = (c0 as u64) | ((c1 as u64) << 16) | ((c2 as u64) << 32) | ((c3 as u64) << 48);
        put_u64(h, w);
    }
    let rem = chunks.remainder();
    if !rem.is_empty() {
        let mut w = 0u64;
        for (i, &v) in rem.iter().enumerate() {
            w |= (v as u64) << (i * 16);
        }
        put_u64(h, w);
    }
}

#[inline]
#[allow(clippy::chunks_exact_to_as_chunks)]
fn put_u32_slice(h: &mut u64, slice: &[u32]) {
    put_u64(h, slice.len() as u64);
    let mut chunks = slice.chunks_exact(2);
    for c in &mut chunks {
        let [c0, c1] = *c else { continue };
        put_u64(h, (c0 as u64) | ((c1 as u64) << 32));
    }
    if let Some(&last) = chunks.remainder().first() {
        put_u64(h, last as u64);
    }
}

fn allocation_identity(
    stage: u8,
    g: &Graph,
    roots: &[Root],
    nodes: &[Node],
    demand: &[u32],
    edges: &[u32],
    used: &[u32],
    links: &[Vec<u32>],
    carry: &[SupplyFairnessCarry],
) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    put_u64(&mut h, stage as u64);
    put_u16_slice(&mut h, &g.controller);
    put_u64(&mut h, g.allowed.len() as u64);
    for row in &g.allowed {
        put_u16_slice(&mut h, row);
    }
    put_u64(&mut h, g.edges.len() as u64);
    for e in &g.edges {
        put_u64(&mut h, (e.a as u64) | ((e.b as u64) << 32));
        put_u64(&mut h, (e.capacity as u64) | ((e.level as u64) << 32) | ((e.owner.unwrap_or(NONE) as u64) << 40));
    }
    put_u64(&mut h, roots.len() as u64);
    for r in roots {
        put_u64(&mut h, (r.owner as u64) | ((r.province as u64) << 16));
        put_u64(&mut h, r.capacity as u64);
    }
    put_u64(&mut h, nodes.len() as u64);
    for n in nodes {
        put_u64(&mut h, (n.owner as u64) | ((n.province as u64) << 16));
        put_u64(&mut h, n.capacity as u64);
        put_u64(&mut h, n.reach.len() as u64);
        for &(p, f) in &n.reach {
            put_u64(&mut h, (p as u64) | ((f as u64) << 32));
        }
    }
    for row in [&g.train_scale[..], demand, edges, used] {
        put_u32_slice(&mut h, row);
    }
    put_u64(&mut h, links.len() as u64);
    for row in links {
        put_u32_slice(&mut h, row);
    }
    put_u64(&mut h, carry.len() as u64);
    for r in carry {
        put_u64(&mut h, (r.stage as u64) | ((r.owner as u64) << 8) | ((r.recipient as u64) << 24));
        put_u64(&mut h, (r.source as u64) | ((r.node as u64) << 32));
        put_u64(&mut h, r.micro.cast_unsigned());
    }
    h
}
