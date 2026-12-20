use super::*;
use crate::supply::Edge;

fn rail(a: u32, b: u32) -> Edge {
    Edge { a, b, owner: None, level: 1, capacity: 100 }
}

fn graph() -> Graph {
    Graph::new(vec![0, 0, 0, 1, 1], vec![vec![0], vec![1]], vec![rail(0, 1), rail(1, 2)])
}

const FIRST: ExportRequest = ExportRequest { source: 2, budget: 30, wanted: 7 };
const SECOND: ExportRequest = ExportRequest { source: 1, budget: 23, wanted: 3 };

fn history() -> ExportHistory {
    let mut r = ExportReplay::start(&graph(), &[100, 90], 0, 0, None).unwrap();
    assert!(r.pay(FIRST, |_, _| unreachable!()).is_none());
    assert!(r.record_charge(0, 7));
    assert!(r.record_charge(1, 7));
    r.record_payment(FIRST, 7);
    assert!(r.record_charge(0, 3));
    r.record_payment(SECOND, 3);
    r.finish()
}

#[test]
fn invalid_replay_never_applies_a_partial_payment() {
    let mut bad_span = history();
    bad_span.steps[0].charges_end = usize::MAX;
    let mut bad_edge = history();
    bad_edge.charges[1].0 = usize::MAX;
    for bad in [bad_span, bad_edge] {
        let mut replay = ExportReplay::start(&graph(), &[100, 90], 0, 0, Some(bad)).unwrap();
        assert_eq!(replay.pay(FIRST, |_, _| panic!("partial payment")), None);
        assert!(replay.record_charge(0, 7));
        replay.record_payment(FIRST, 7);
        let mut fresh = ExportReplay::start(&graph(), &[100, 90], 0, 0, Some(replay.finish())).unwrap();
        assert_eq!(fresh.pay(FIRST, |e, s| assert_eq!((e, s), (0, 7))), Some(7));
        assert_eq!(fresh.pay(SECOND, |_, _| unreachable!()), None);
    }
}

#[test]
fn unrelated_edges_renumber_charges_and_divergence_discards_the_suffix() {
    let g = Graph::new(vec![0, 0, 0, 1, 1], vec![vec![0], vec![1]], vec![rail(3, 4), rail(0, 1), rail(0, 2), rail(1, 2)]);
    let mut r = ExportReplay::start(&g, &[60, 100, 0, 90], 0, 0, Some(history())).unwrap();
    let mut charges = Vec::new();
    assert_eq!(r.pay(FIRST, |e, s| charges.push((e, s))), Some(7));
    assert_eq!(charges, [(1, 7), (3, 7)]);
    let replacement = ExportRequest { wanted: 2, ..SECOND };
    assert_eq!(r.pay(replacement, |_, _| unreachable!()), None);
    assert_eq!(r.pay(SECOND, |_, _| unreachable!()), None);
    assert!(r.record_charge(1, 2));
    r.record_payment(replacement, 2);
    let mut fresh = ExportReplay::start(&graph(), &[100, 90], 0, 0, Some(r.finish())).unwrap();
    assert_eq!(fresh.pay(FIRST, |_, _| {}), Some(7));
    assert_eq!(fresh.pay(replacement, |e, s| assert_eq!((e, s), (0, 2))), Some(2));
}

#[test]
fn export_history_requires_identical_permissions_residuals_root_scale_and_request() {
    let mut slower = graph();
    slower.train_scale[0] -= 1;
    let denied = Graph::new(vec![0, 0, 1], vec![vec![0]], vec![rail(0, 1), rail(1, 2)]);
    let mut restricted = rail(1, 2);
    restricted.owner = Some(1);
    let restricted = Graph::new(vec![0, 0, 0], vec![vec![0]], vec![rail(0, 1), restricted]);
    for (g, slots, root, key) in [
        (graph(), [99, 90], 0, FIRST),
        (graph(), [100, 90], 1, FIRST),
        (slower, [100, 90], 0, FIRST),
        (denied, [100, 90], 0, FIRST),
        (restricted, [100, 90], 0, FIRST),
        (graph(), [100, 90], 0, ExportRequest { source: 1, ..FIRST }),
        (graph(), [100, 90], 0, ExportRequest { budget: 29, ..FIRST }),
    ] {
        let mut r = ExportReplay::start(&g, &slots, 0, root, Some(history())).unwrap();
        assert_eq!(r.pay(key, |_, _| unreachable!()), None);
    }
    assert!(ExportReplay::start(&graph(), &[100], 0, 0, Some(history())).is_none());
    assert!(ExportReplay::start(&graph(), &[100, 90], 0, 3, Some(history())).is_none());
}
