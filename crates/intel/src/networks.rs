//! Anchored per-state intelligence networks and bilateral operation tokens:
//! the records, their save encoding and checks, the bookkeeping on them, and
//! the anchor-gain spread over a state graph. Core supplies liveness, state
//! control, operatives, the state graph and the defines.

use aoww_save::{Bin, Saveable};
use aoww_types::slice::Pairs;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Node strength is stored in millionths of a point.
pub const MICRO: f64 = 1_000_000.0;
/// 100 points, the strongest a node can be.
pub const MAX_STRENGTH: u32 = 100_000_000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IntelNetworkState {
    /// Sorted by (owner, target).
    pub networks: Vec<GeographicNetwork>,
    /// Sorted and unique.
    pub tokens: Vec<TargetedOperationToken>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GeographicNetwork {
    pub owner: u16,
    pub target: u16,
    /// Sorted by slot.
    pub agents: Vec<NetworkAgent>,
    /// Sorted by state.
    pub nodes: Vec<NetworkNode>,
    pub last_day: Option<u32>,
    pub quiet: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NetworkAgent {
    pub slot: u8,
    pub identity: Option<u64>,
    pub anchor: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NetworkNode {
    pub state: u16,
    pub strength_micro: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct TargetedOperationToken {
    pub owner: u16,
    pub target: u16,
    pub id: String,
}

impl Saveable for NetworkAgent {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

impl Saveable for NetworkNode {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

impl Saveable for TargetedOperationToken {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

impl Saveable for GeographicNetwork {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.owner);
        b.num(&mut self.target);
        b.vec(&mut self.agents);
        b.vec(&mut self.nodes);
        b.item(&mut self.last_day);
        #[cfg(feature = "layout-proofs")]
        let start = b.schema_position();
        b.boolean(&mut self.quiet);
        #[cfg(feature = "layout-proofs")]
        b.record_schema_extension(start, "quiet intelligence network");
    }
}

impl Saveable for IntelNetworkState {
    fn state(&mut self, b: &mut Bin) {
        b.vec(&mut self.networks);
        b.vec(&mut self.tokens);
    }
}

/// Points as stored millionths, clamped to 0..=100.
pub fn strength(n: f64) -> u32 {
    aoww_types::cast::f64_to_u32((n.clamp(0.0, 100.0) * MICRO).round())
}

impl IntelNetworkState {
    pub fn network(&self, owner: u16, target: u16) -> Option<&GeographicNetwork> {
        self.networks.iter().find(|n| n.owner == owner && n.target == target)
    }

    pub fn is_quiet(&self, owner: u16, target: u16) -> bool {
        self.networks.iter().any(|r| r.owner == owner && r.target == target && r.quiet)
    }

    /// The network has both assigned operatives and strength somewhere.
    pub fn is_established(&self, owner: u16, target: u16) -> bool {
        self.networks.iter().any(|r| r.owner == owner && r.target == target && !r.agents.is_empty() && !r.nodes.is_empty())
    }

    /// Set the quiet flag of an existing network; false if there is none.
    pub fn set_quiet(&mut self, owner: u16, target: u16, quiet: bool) -> bool {
        match self.networks.iter_mut().find(|r| r.owner == owner && r.target == target) {
            Some(row) => {
                row.quiet = quiet;
                true
            }
            None => false,
        }
    }

    /// Stored strength of `state` in the (owner, target) network, in points.
    pub fn node_strength(&self, owner: u16, target: u16, state: u16) -> f64 {
        self.network(owner, target).and_then(|n| n.nodes.iter().find(|n| n.state == state)).map_or(0.0, |n| n.strength_micro as f64 / MICRO)
    }

    /// Post `agents` to the (owner, target) network, creating it in sorted
    /// position; their slots replace any earlier postings and the network
    /// stops being quiet.
    pub fn post_agents(&mut self, owner: u16, target: u16, agents: Vec<NetworkAgent>) {
        let i = match self.networks.binary_search_by_key(&(owner, target), |n| (n.owner, n.target)) {
            Ok(i) => i,
            Err(i) => {
                self.networks.insert(i, GeographicNetwork { owner, target, ..Default::default() });
                i
            }
        };
        let Some(row) = self.networks.get_mut(i) else { return };
        row.quiet = false;
        row.agents.retain(|a| !agents.iter().any(|n| n.slot == a.slot));
        row.agents.extend(agents);
        row.agents.sort_by_key(|a| a.slot);
    }

    /// Drop `owner`'s operative in `slot` from all its networks, and empty networks.
    pub fn forget_operative(&mut self, owner: u16, slot: u8) {
        for n in &mut self.networks {
            if n.owner == owner {
                n.agents.retain(|a| a.slot != slot);
            }
        }
        self.drop_empty();
    }

    /// Withdraw every operative from the (owner, target) network; its nodes remain.
    pub fn recall(&mut self, owner: u16, target: u16) {
        for n in &mut self.networks {
            if n.owner == owner && n.target == target {
                n.agents.clear();
            }
        }
        self.drop_empty();
    }

    fn drop_empty(&mut self) {
        self.networks.retain(|n| !n.agents.is_empty() || !n.nodes.is_empty());
    }

    /// Drop every network and token where `country` is owner or target.
    pub fn clear_country(&mut self, country: u16) {
        self.networks.retain(|n| n.owner != country && n.target != country);
        self.tokens.retain(|n| n.owner != country && n.target != country);
    }

    pub fn has_token(&self, owner: u16, target: u16, id: &str) -> bool {
        self.tokens.binary_search(&TargetedOperationToken { owner, target, id: id.into() }).is_ok()
    }

    /// Insert a token in sorted position; false if it was already there.
    pub fn insert_token(&mut self, owner: u16, target: u16, id: &str) -> bool {
        let value = TargetedOperationToken { owner, target, id: id.into() };
        match self.tokens.binary_search(&value) {
            Ok(_) => false,
            Err(i) => {
                self.tokens.insert(i, value);
                true
            }
        }
    }

    pub fn remove_token(&mut self, owner: u16, target: u16, id: &str) -> bool {
        match self.tokens.binary_search(&TargetedOperationToken { owner, target, id: id.into() }) {
            Ok(i) => {
                self.tokens.remove(i);
                true
            }
            Err(_) => false,
        }
    }

    /// Tokens between `owner` and `target`, in order.
    pub fn tokens_between(&self, owner: u16, target: u16) -> impl Iterator<Item = &TargetedOperationToken> {
        self.tokens.iter().filter(move |t| t.owner == owner && t.target == target)
    }

    /// Whether loaded records are sorted, in range for `countries` and
    /// `states` on `day`, and each operative posted once. `agent_known` checks
    /// an agent against its owner's agency; `token_known` checks a token id.
    pub fn is_valid(
        &self,
        countries: usize,
        states: usize,
        day: u32,
        mut agent_known: impl FnMut(&GeographicNetwork, &NetworkAgent) -> bool,
        token_known: impl Fn(&str) -> bool,
    ) -> bool {
        let mut assigned = BTreeSet::new();
        !self.networks.pairs().any(|r| (r[0].owner, r[0].target) >= (r[1].owner, r[1].target))
            && !self.tokens.pairs().any(|r| r[0] >= r[1])
            && self.networks.iter().all(|r| {
                r.owner != r.target
                    && (r.owner as usize) < countries
                    && (r.target as usize) < countries
                    && (!r.agents.is_empty() || !r.nodes.is_empty())
                    && r.last_day.is_none_or(|d| d <= day)
                    && (r.nodes.is_empty() || r.last_day.is_some())
                    && !r.agents.pairs().any(|a| a[0].slot >= a[1].slot)
                    && !r.nodes.pairs().any(|n| n[0].state >= n[1].state)
                    && r.nodes.iter().all(|n| (n.state as usize) < states && n.strength_micro > 0 && n.strength_micro <= MAX_STRENGTH)
                    && r.agents.iter().all(|a| (a.anchor as usize) < states && assigned.insert((r.owner, a.slot)) && agent_known(r, a))
            })
            && self
                .tokens
                .iter()
                .all(|t| t.owner != t.target && (t.owner as usize) < countries && (t.target as usize) < countries && token_known(&t.id))
    }
}

/// Spread each anchor's stacked operative gain over the state graph by
/// breadth-first steps: the k-th strongest operative at an anchor counts
/// `stacking^k`, and each step multiplies by `decay_per_step`. A state is
/// reached only while the decayed gain is still a storable strength.
pub fn spread_anchor_gains(graph: &[Vec<u16>], anchors: BTreeMap<u16, Vec<f64>>, stacking: f64, decay_per_step: f64) -> Vec<f64> {
    let mut gains = vec![0.0; graph.len()];
    for (anchor, mut values) in anchors {
        values.sort_by(|a, b| b.total_cmp(a));
        let gain = values.into_iter().enumerate().map(|(i, g)| g * stacking.powi(aoww_types::cast::to_i32(i))).sum::<f64>();
        let mut depth = vec![u16::MAX; graph.len()];
        let Some(start) = depth.get_mut(anchor as usize) else { continue };
        *start = 0;
        let mut queue = VecDeque::from([anchor]);
        while let Some(s) = queue.pop_front() {
            let Some(&d) = depth.get(s as usize) else { continue };
            let value = gain * decay_per_step.powi(i32::from(d));
            // No invented radius: only reachable land states with a representable native-decayed gain.
            if strength(value) == 0 {
                continue;
            }
            if let Some(total) = gains.get_mut(s as usize) {
                *total += value;
            }
            for &next in graph.get(s as usize).map_or(&[][..], Vec::as_slice) {
                if let Some(next_depth) = depth.get_mut(next as usize)
                    && *next_depth == u16::MAX
                {
                    *next_depth = d + 1;
                    queue.push_back(next);
                }
            }
        }
    }
    gains
}

#[cfg(test)]
#[path = "networks_unit_tests.rs"]
mod tests;
