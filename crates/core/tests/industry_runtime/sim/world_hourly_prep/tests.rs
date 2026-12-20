use crate::sim::WarMode;
use aoww_sim_economy::issued_ledger::{DailyIssues, land_issued_equipment};
use std::sync::Arc;

#[test]
fn issued_rows_reuse_reorder_and_invalidate_by_id() {
    let (mut w, _) = crate::testkit::synthetic_world(WarMode::None);
    assert!(w.divisions.len() >= 2);
    let mut issues = DailyIssues::default();
    let first = land_issued_equipment(&w, &mut issues);
    let id = w.divisions[0].id;
    w.divisions[0].strength -= 1;
    assert!(Arc::ptr_eq(&first, &land_issued_equipment(&w, &mut issues)));
    w.divisions.swap(0, 1);
    let reordered = land_issued_equipment(&w, &mut issues);
    assert!(!Arc::ptr_eq(&first, &reordered));
    assert_eq!(reordered[1], first[0]);
    issues.invalidate(id);
    let next = land_issued_equipment(&w, &mut issues);
    assert_eq!(next[1].0, first[0].0 - 1);
    assert_eq!(next[0], first[1]);
    w.divisions.clear();
    assert!(land_issued_equipment(&w, &mut issues).is_empty());
}
