use aoww_rules::supply::{Allocation, Graph, Node, Root, SupplyProfiler};

#[derive(Clone, Debug, Default)]
pub struct SupplyFairnessRuntime(pub aoww_logistics::fairness::SupplyFairnessRuntime);

impl SupplyFairnessRuntime {
    pub fn needs_hourly_settlement(&self) -> bool {
        self.0.needs_hourly_settlement()
    }

    pub fn is_at_hour(&self, hour: u64) -> bool {
        self.0.is_at_hour(hour)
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
        self.0.allocate_uncached::<P>(hour, stage, graph, roots, nodes, demand, edges, node_used, links)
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
        self.0.allocate::<P>(hour, stage, graph, roots, nodes, demand, edges, node_used, links)
    }
}
