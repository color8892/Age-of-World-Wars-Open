//! Exact pre-change plan oracle, test-only; NOT_RUN staging witnesses.
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_rules::supply as distribution;
use aoww_sim_economy::supply::GroundSupplyPlan;

use aoww_sim_economy::supply::domestic_plan::domestic_supply_plan_for_demand_with_capacities;
use aoww_sim_economy::supply::network::network_nodes;
use aoww_sim_economy::supply::network::supply_network;
use std::sync::Arc;
fn fixture() -> World {
    let data = aoww_core::testkit::grid_data(24, 6, &["GER", "POL", "ENG", "FRA"], 2, 2);
    aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0)
}
fn legacy(w: &World, demand: &[i32], allocate: bool, caps: &[u32]) -> GroundSupplyPlan {
    let network = supply_network(w, aoww_core::sim::economy_rules(), caps);
    let graph = network.graph.clone();
    let roots: Vec<_> = (0..w.st.n_countries as u16)
        .filter_map(|owner| {
            let capacity = caps[owner as usize];
            (capacity > 0).then_some(distribution::Root { owner, province: w.capital[owner as usize].raw(), capacity })
        })
        .collect();
    let nodes = network_nodes::<aoww_rules::supply::NoopProfiler>(w, aoww_core::sim::economy_rules(), &network, &roots, caps);
    // Original order, including the computations discarded by allocate=false.
    let local_supply = aoww_core::sim::economy_rules().effective_local_supply(w);
    let residual: Vec<_> = demand.iter().enumerate().map(|(p, &n)| n.max(0).saturating_sub(local_supply[p].max(0)).max(0) as u32).collect();
    let allocation = if allocate {
        let mut preview = w.logistics.supply_fairness_runtime.clone();
        preview.allocate::<aoww_rules::supply::NoopProfiler>(
            aoww_world::helpers::military_hour(w),
            0,
            &graph,
            &roots,
            &nodes,
            &residual,
            &[],
            &[],
            &[],
        )
    } else {
        Default::default()
    };
    GroundSupplyPlan { graph, roots, nodes, allocation: allocation.into() }
}
fn assert_plan(a: &GroundSupplyPlan, b: &GroundSupplyPlan) {
    assert_eq!(a.graph, b.graph);
    assert_eq!(a.roots, b.roots);
    assert_eq!(a.nodes, b.nodes);
    let (a, b) = (&a.allocation, &b.allocation);
    assert_eq!(
        (&a.delivered, &a.root_used, &a.edge_used, &a.node_used, &a.link_used),
        (&b.delivered, &b.root_used, &b.edge_used, &b.node_used, &b.link_used)
    );
}
#[test]
fn supply_allocate_false_skips_only_discarded_pure_work_and_true_is_exact() {
    let mut w = fixture();
    let mut demand = vec![0i32; w.controller.len()];
    for round in 0..8 {
        for (p, n) in demand.iter_mut().enumerate() {
            *n = match (p + round) % 5 {
                0 => -5,
                1 => 0,
                2 => 1,
                3 => 12345,
                _ => i32::MAX,
            };
        }
        for (s, civ) in w.buildings.state_civ.iter_mut().enumerate() {
            *civ = (s + round) as i32;
        }
        let caps = aoww_sim_economy::supply::domestic_plan::capital_supply_capacities100(&w);
        let before = aoww_core::testkit::world_bytes(&w);
        let sum = aoww_core::sim::world_day::checksum(&w);
        for allocate in [false, true] {
            let a = legacy(&w, &demand, allocate, &caps);
            let b = domestic_supply_plan_for_demand_with_capacities::<aoww_rules::supply::NoopProfiler>(
                &w,
                aoww_core::sim::economy_rules(),
                &demand,
                allocate,
                &caps,
            );
            assert_plan(&a, &b);
            let warm = domestic_supply_plan_for_demand_with_capacities::<aoww_rules::supply::NoopProfiler>(
                &w,
                aoww_core::sim::economy_rules(),
                &demand,
                allocate,
                &caps,
            );
            assert_plan(&a, &warm);
        }
        assert_eq!(aoww_core::testkit::world_bytes(&w), before);
        assert_eq!(aoww_core::sim::world_day::checksum(&w), sum);
    }
}
