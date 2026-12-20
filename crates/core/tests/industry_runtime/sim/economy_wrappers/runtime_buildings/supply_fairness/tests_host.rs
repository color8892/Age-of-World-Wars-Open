use crate::sim::WarMode;
#[cfg(test)]
use aoww_core::sim::test_runtime::state_supply_fairness;
#[cfg(test)]
use aoww_logistics::fuel::SupplyFairnessCarry;
#[cfg(test)]
use aoww_rules::supply::Graph;
use aoww_rules::supply::Node;
use aoww_rules::supply::Root;
#[cfg(test)]
use aoww_save::Bin;
#[cfg(test)]
use aoww_world::state::supply_fairness::SupplyFairnessRuntime;

#[cfg(test)]
mod tests {
    use super::Bin;
    use super::Graph;
    use super::Node;
    use super::Root;
    use super::SupplyFairnessCarry;
    use super::SupplyFairnessRuntime;
    use super::WarMode;
    use super::state_supply_fairness;
    fn fixture() -> (Graph, Vec<Root>, Vec<Node>, Vec<u32>) {
        let graph = Graph::new(vec![0; 3], vec![vec![0]], vec![]);
        let roots = vec![Root { owner: 0, province: 0, capacity: 1 }];
        let nodes = vec![Node { owner: 0, province: 0, capacity: 1, reach: vec![(1, 100), (2, 100)], truck_paths: None }];
        (graph, roots, nodes, vec![0, 10, 10])
    }
    #[test]
    fn real_single_unit_bottleneck_rotates_fractional_shares_without_duplicate_hour_credit() {
        let (graph, roots, nodes, demand) = fixture();
        let mut runtime = SupplyFairnessRuntime::default();
        let mut total = [0u32; 3];
        for hour in 0..4 {
            let out =
                runtime.allocate::<aoww_core::sim::test_runtime::CoreProfiler>(hour, 0, &graph, &roots, &nodes, &demand, &[], &[], &[]);
            let carry = runtime.0.carry.clone();
            let repeated =
                runtime.allocate::<aoww_core::sim::test_runtime::CoreProfiler>(hour, 0, &graph, &roots, &nodes, &demand, &[], &[], &[]);
            assert_eq!(repeated.delivered, out.delivered);
            assert_eq!(runtime.0.carry, carry);
            assert_eq!(out.delivered.iter().sum::<u32>(), 1);
            assert_eq!(out.root_used, [1]);
            assert_eq!(out.node_used, [1]);
            for p in 0..3 {
                total[p] += out.delivered[p];
                assert!(out.delivered[p] <= demand[p]);
            }
        }
        assert_eq!(total, [0, 2, 2]);
        // A newly disconnected source cannot retain an unlimited claim.
        let mut broken = roots.clone();
        broken[0].capacity = 0;
        assert_eq!(
            runtime.allocate::<aoww_core::sim::test_runtime::CoreProfiler>(4, 0, &graph, &broken, &nodes, &demand, &[], &[], &[]).delivered,
            [0; 3]
        );
        assert!(runtime.0.carry.is_empty());
    }
    #[test]
    fn interrupted_source_loses_its_claim_and_recovery_restarts_fair_rotation() {
        let (graph, roots, nodes, demand) = fixture();
        let mut runtime = SupplyFairnessRuntime::default();
        runtime.allocate::<aoww_core::sim::test_runtime::CoreProfiler>(0, 0, &graph, &roots, &nodes, &demand, &[], &[], &[]);
        assert!(!runtime.0.carry.is_empty(), "an operating bottleneck holds a fractional claim mid-rotation");
        runtime.allocate::<aoww_core::sim::test_runtime::CoreProfiler>(1, 0, &graph, &roots, &nodes, &demand, &[], &[], &[]);
        let mut broken = roots.clone();
        broken[0].capacity = 0;
        assert_eq!(
            runtime.allocate::<aoww_core::sim::test_runtime::CoreProfiler>(2, 0, &graph, &broken, &nodes, &demand, &[], &[], &[]).delivered,
            [0; 3]
        );
        assert!(runtime.0.carry.is_empty(), "the interrupted source keeps no fractional claim");
        let mut total = [0u32; 3];
        for hour in 3..7 {
            let out =
                runtime.allocate::<aoww_core::sim::test_runtime::CoreProfiler>(hour, 0, &graph, &roots, &nodes, &demand, &[], &[], &[]);
            for p in 0..3 {
                total[p] += out.delivered[p];
            }
        }
        assert_eq!(total, [0, 2, 2]);
    }
    #[test]
    fn fairness_reload_recomputes_same_hour_from_saved_baseline_and_rejects_bad_carry() {
        let (graph, roots, nodes, demand) = fixture();
        let (mut w, _) = crate::testkit::world(WarMode::None);
        w.logistics.supply_fairness_runtime.allocate::<aoww_core::sim::test_runtime::CoreProfiler>(
            0,
            0,
            &graph,
            &roots,
            &nodes,
            &demand,
            &[],
            &[],
            &[],
        );
        // As with a full save, the header sets the reader's format version.
        let mut b = Bin::writer();
        b.header(&mut crate::save::Header::default());
        state_supply_fairness(&mut w, &mut b);
        let bytes = b.written().unwrap();
        let mut resumed = w.clone();
        resumed.logistics.supply_fairness_runtime = Default::default();
        let mut read = Bin::reader(bytes);
        read.header(&mut crate::save::Header::default());
        state_supply_fairness(&mut resumed, &mut read);
        read.done().unwrap();
        let a = w.logistics.supply_fairness_runtime.allocate::<aoww_core::sim::test_runtime::CoreProfiler>(
            0,
            0,
            &graph,
            &roots,
            &nodes,
            &demand,
            &[],
            &[],
            &[],
        );
        let b = resumed.logistics.supply_fairness_runtime.allocate::<aoww_core::sim::test_runtime::CoreProfiler>(
            0,
            0,
            &graph,
            &roots,
            &nodes,
            &demand,
            &[],
            &[],
            &[],
        );
        assert_eq!(a.delivered, b.delivered);
        assert_eq!(w.logistics.supply_fairness_runtime.0.carry, resumed.logistics.supply_fairness_runtime.0.carry);
        let a = w.logistics.supply_fairness_runtime.allocate::<aoww_core::sim::test_runtime::CoreProfiler>(
            1,
            0,
            &graph,
            &roots,
            &nodes,
            &demand,
            &[],
            &[],
            &[],
        );
        let b = resumed.logistics.supply_fairness_runtime.allocate::<aoww_core::sim::test_runtime::CoreProfiler>(
            1,
            0,
            &graph,
            &roots,
            &nodes,
            &demand,
            &[],
            &[],
            &[],
        );
        assert_eq!(a.delivered, b.delivered);
        w.logistics.supply_fairness_runtime.0.carry =
            vec![SupplyFairnessCarry { stage: 0, owner: 0, recipient: 1, source: 0, node: 0, micro: 1_000_000 }];
        let mut write = Bin::writer();
        write.header(&mut crate::save::Header::default());
        state_supply_fairness(&mut w, &mut write);
        assert!(write.written().is_err());
    }
}
