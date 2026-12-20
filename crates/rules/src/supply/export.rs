//! Exact replay of an owner's rail charges for a matching prefix of export requests.
//!
//! A widest-path search only reaches permitted provinces over positive residual
//! edges. Keep those edges in graph order, including parallel edges. This preserves
//! both heap priority (capacity, province) and sorted adjacency tie breaks.
//! Changes elsewhere can renumber edges, so charges use positions in this list.
//! Replaying a step leaves exactly the same remaining slots for the next step.

use super::Graph;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ExportRequest {
    pub source: u32,
    pub budget: u32,
    pub wanted: u32,
}

struct Payment {
    request: ExportRequest,
    amount: u32,
    charges_end: usize,
}

pub struct ExportHistory {
    owner: u16,
    root: u32,
    scale: u32,
    links: Vec<(u32, u32, u32)>,
    steps: Vec<Payment>,
    charges: Vec<(usize, u32)>,
}

pub struct ExportReplay {
    history: ExportHistory,
    edges: Vec<usize>,
    next: usize,
}

impl ExportReplay {
    /// Called after all earlier owners have spent their shares, before the
    /// first export from this owner. No references to the world survive.
    pub fn start(graph: &Graph, remaining: &[u32], owner: u16, root: u32, previous: Option<ExportHistory>) -> Option<Self> {
        let row = usize::from(owner);
        let scale = *graph.train_scale.get(row)?;
        let allowed = graph.allowed_bits.get(row * graph.allowed_words..(row + 1) * graph.allowed_words)?;
        let permits = |p: u32| graph.controller.get(p as usize).is_some_and(|&c| Graph::is_allowed_row(allowed, c));
        if !permits(root) || remaining.len() != graph.edges.len() {
            return None;
        }
        let capacity = previous.as_ref().map_or(0, |p| p.links.len());
        let mut links = Vec::with_capacity(capacity);
        let mut edges = Vec::with_capacity(capacity);
        for (i, (edge, &slots)) in graph.edges.iter().zip(remaining).enumerate() {
            if slots > 0 && edge.capacity > 0 && edge.owner.is_none_or(|o| o == owner) && permits(edge.a) && permits(edge.b) {
                links.push((edge.a, edge.b, slots));
                edges.push(i);
            }
        }
        let history = previous
            .filter(|p| p.owner == owner && p.root == root && p.scale == scale && p.links == links)
            .unwrap_or_else(|| ExportHistory { owner, root, scale, links, steps: Vec::new(), charges: Vec::new() });
        Some(Self { history, edges, next: 0 })
    }

    /// On divergence, no later request can reuse the previous residual state.
    pub fn pay(&mut self, request: ExportRequest, mut charge: impl FnMut(usize, u32)) -> Option<u32> {
        let step = self.history.steps.get(self.next)?;
        let start = self.next.checked_sub(1).and_then(|i| self.history.steps.get(i)).map_or(0, |s| s.charges_end);
        // Validate the entire payment before applying any of its charges.
        let Some(charges) = self
            .history
            .charges
            .get(start..step.charges_end)
            .filter(|rows| step.request == request && rows.iter().all(|&(local, _)| local < self.edges.len()))
        else {
            self.history.steps.truncate(self.next);
            self.history.charges.truncate(start);
            return None;
        };
        for &(local, slots) in charges {
            charge(*self.edges.get(local)?, slots);
        }
        self.next += 1;
        Some(step.amount)
    }

    /// Stop recording oversized traces or a charge outside the projection.
    /// The current payment still uses the full solver in either case.
    pub fn record_charge(&mut self, edge: usize, slots: u32) -> bool {
        if self.history.charges.len() >= 8192 {
            return false;
        }
        let Ok(local) = self.edges.binary_search(&edge) else { return false };
        self.history.charges.push((local, slots));
        true
    }

    pub fn record_payment(&mut self, request: ExportRequest, amount: u32) {
        debug_assert_eq!(self.next, self.history.steps.len());
        self.history.steps.push(Payment { request, amount, charges_end: self.history.charges.len() });
        self.next += 1;
    }

    pub fn finish(self) -> ExportHistory {
        self.history
    }
}

#[cfg(test)]
#[path = "export_unit_tests.rs"]
mod tests;
