use super::{Industry, ProductionLine, limit_assignment};

fn distribute(counts: Vec<u32>, handovers: Vec<(u16, u16, f64, f64)>) -> Vec<u32> {
    let mut countries: Vec<_> = counts.into_iter().map(|count| Industry { count, ..Default::default() }).collect();
    super::distribute(&mut countries, handovers);
    countries.into_iter().map(|p| p.count).collect()
}

#[test]
fn transfer_scales_work_and_energy_together_without_transferring_received_factories() {
    let mut pools = [
        Industry { count: 10, effective: 5.0, weighted_ic: 240.0, lost_ic: 80.0 },
        Industry { count: 4, effective: 4.0, weighted_ic: 96.0, lost_ic: 16.0 },
        Industry::default(),
    ];
    super::distribute(&mut pools, vec![(0, 1, 0.0, 0.4), (1, 2, 0.0, 0.5)]);
    assert_eq!(pools.map(|p| p.count), [6, 6, 2]);
    assert_eq!(pools.map(|p| p.effective), [3.0, 4.0, 2.0]);
    assert_eq!(pools.map(|p| p.weighted_ic), [144.0, 144.0, 48.0]);
    assert_eq!(pools.map(|p| p.lost_ic), [48.0, 40.0, 8.0]);
    assert_eq!(pools[0].assignment_scale(&[line(1, 4), line(2, 2)]), 0.5);
    assert_eq!(pools[1].assignment_scale(&[line(1, 3)]), 1.0);
}

fn line(id: u32, factories: u32) -> ProductionLine {
    ProductionLine { id, factories, ..Default::default() }
}

#[test]
fn no_transfers_preserve_capacity() {
    assert_eq!(distribute(vec![5, 0, 9], vec![]), [5, 0, 9]);
}

#[test]
fn chained_transfers_use_original_pools_and_truncate_fractions() {
    let a = (0, 1, 1.0, 0.5);
    let b = (1, 2, 0.0, 0.5);
    for transfers in [vec![a, b], vec![b, a]] {
        assert_eq!(distribute(vec![9, 6, 0], transfers), [5, 7, 3]);
    }
}

#[test]
fn transfer_cannot_wrap_a_full_pool() {
    assert_eq!(distribute(vec![4, u32::MAX], vec![(0, 1, 0.0, 1.0)]), [0, u32::MAX]);
}

#[test]
fn edits_reuse_only_their_own_allocation() {
    let lines = [line(10, 3), line(20, 4)];
    assert_eq!(limit_assignment(&lines, 10, None, 12), 3);
    assert_eq!(limit_assignment(&lines, 10, Some(99), 12), 3);
    assert_eq!(limit_assignment(&lines, 10, Some(10), 12), 6);
}

#[test]
fn lost_capacity_allows_reductions_but_no_increases() {
    let lines = [line(10, 3), line(20, 4)];
    assert_eq!(limit_assignment(&lines, 2, Some(10), 2), 2);
    assert_eq!(limit_assignment(&lines, 2, Some(10), 4), 3);
    assert_eq!(limit_assignment(&lines, 2, None, 1), 0);
}

#[test]
fn oversized_saved_allocations_do_not_create_capacity() {
    assert_eq!(limit_assignment(&[line(1, u32::MAX), line(2, 1)], 10, None, 5), 0);
}

#[test]
fn full_transfer_leaves_no_rounding_residue() {
    let source = Industry { count: 3, effective: 0.1, weighted_ic: 0.2, lost_ic: 0.1 };
    let mut pools = [source, Industry::default()];
    super::distribute(&mut pools, vec![(0, 1, 0.0, 1.0)]);
    assert_eq!((pools[0].effective, pools[0].weighted_ic, pools[0].lost_ic), (0.0, 0.0, 0.0));
    assert_eq!((pools[1].effective, pools[1].weighted_ic, pools[1].lost_ic), (0.1, 0.2, 0.1));
}
