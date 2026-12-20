use super::*;

#[test]
fn surviving_named_lots_apportions_by_largest_remainder() {
    let lots = BTreeMap::from([(1, 3), (2, 1)]);
    let kinds = BTreeMap::from([(1, 0), (2, 0)]);
    let out = surviving_named_lots(&[4], &[2], &lots, &kinds, 1, 2);
    assert_eq!(out.values().sum::<i64>(), 2);
}
