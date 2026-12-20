use super::*;
#[test]
fn five_shared_symbol_cells_are_distinct_and_do_not_multiply_by_country() {
    let mut recipes = Vec::new();
    for kind in 0..5 {
        let mut image = Image::new(66, 27);
        draw_nato_symbol(&mut image, 0, 0, kind);
        recipes.push(image.rgba);
    }
    for a in 0..5 {
        for b in a + 1..5 {
            assert_ne!(recipes[a], recipes[b]);
        }
    }
    assert_eq!(nato_symbol_base(32, true), Some(32));
    assert_eq!(nato_symbol_base(33, true), Some(48));
    assert_eq!(nato_symbol_base(33, false), None);
    assert_eq!(nato_symbol_base(10000, true), None);
    let counter = |kind| CounterView {
        kind,
        province: 1,
        country: 0,
        count: crate::intel_visibility::IntelCount::Exact(3),
        strength: Some(0.5),
        org: Some(0.6),
    };
    let positions = vec![[0.0; 3], [5.0, 1.0, 5.0]];
    let counters = [
        counter(None),
        counter(Some(crate::sim::DivisionKind::Infantry)),
        counter(Some(crate::sim::DivisionKind::Armor)),
        counter(Some(crate::sim::DivisionKind::Cavalry)),
        counter(Some(crate::sim::DivisionKind::Motorized)),
    ];
    let rows = instances_with_nato(&counters, &positions, 100.0, 0.0, &|_| false, 32, true);
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(row.symbol_cell, 32 + i as u32);
        assert_eq!(row.count, 3);
        assert_eq!(row.strength, 0.5);
        assert_eq!(row.org, 0.6);
    }
    assert!(instances_with_nato(&counters, &positions, 100.0, 0.0, &|_| false, 32, false).iter().all(|row| row.symbol_cell == u32::MAX));
}
