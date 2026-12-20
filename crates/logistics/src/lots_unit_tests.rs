use super::*;

#[test]
fn take_lots_draws_anonymous_stock_before_named_designs() {
    let kinds = BTreeMap::from([(7, 0), (9, 0), (11, 1)]);
    let mut lots = EquipmentLots::default();
    lots.0.insert(7, 3);
    lots.0.insert(9, 2);
    lots.0.insert(11, 4);
    // Kind 0 holds 10 pieces: 5 anonymous, then designs 7 and 9.
    let taken = take_lots(&mut lots, &kinds, 0, 10, 7);
    assert_eq!(taken.count(7), 2);
    assert_eq!(taken.count(9), 0);
    assert_eq!(lots.count(7), 1);
    assert_eq!(lots.count(9), 2);
    assert_eq!(lots.count(11), 4, "other kit slots are untouched");
}

#[test]
fn merge_adds_counts_and_empty_lots_report_empty() {
    let mut a = EquipmentLots::default();
    assert!(a.is_empty());
    let mut b = EquipmentLots::default();
    b.0.insert(5, 2);
    b.1.insert((5, 3), 1);
    a.merge(b.clone());
    a.merge(b);
    assert_eq!(a.count(5), 4);
    assert_eq!(a.1[&(5, 3)], 2);
    assert!(!a.is_empty());
}

#[test]
fn origins_must_stay_within_their_design_count() {
    let mut lots = EquipmentLots::default();
    lots.0.insert(5, 2);
    lots.1.insert((5, 1), 2);
    assert!(lots.origins_valid(Some(2)));
    lots.1.insert((5, 0), 1);
    assert!(!lots.origins_valid(Some(2)));
}
