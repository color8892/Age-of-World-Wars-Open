use super::*;

#[test]
fn mixed_ids_preserve_tree_order_and_duplicate_detection() {
    let mut rows = Registry::default();
    let mut oracle = BTreeMap::new();
    for id in [2, 0, 4, u64::MAX, 1, 3, 3, u64::MAX, 8, 5, 7, 6, 42] {
        assert_eq!(rows.insert(id, id), oracle.insert(id, id));
        assert!(rows.rows.len() <= oracle.len());
        assert_eq!(rows.values().collect::<Vec<_>>(), oracle.values().collect::<Vec<_>>());
    }
    assert_eq!(rows.rows.len(), 9);
    rows.retain(|n| n % 2 == 1);
    oracle.retain(|_, n| *n % 2 == 1);
    for id in [0, 1, 4, 6, 8, 9, 42, u64::MAX] {
        assert_eq!(rows.get(&id), oracle.get(&id));
        assert_eq!(rows.get_mut(&id), oracle.get_mut(&id));
    }
    assert_eq!(rows.len(), oracle.len());
    for row in rows.values_mut() {
        *row /= 2;
    }
    for row in oracle.values_mut() {
        *row /= 2;
    }
    assert_eq!(rows.values().rev().collect::<Vec<_>>(), oracle.values().rev().collect::<Vec<_>>());
}
