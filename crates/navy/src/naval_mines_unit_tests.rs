use super::*;

#[test]
fn planting_caps_and_one_sweeping_budget_conserves_multiple_enemy_fields() {
    let mut r = NavalMineRuntime::default();
    assert_eq!(r.plant(1, 0, 800, 1000), 800);
    assert_eq!(r.plant(1, 0, 500, 1000), 200);
    r.plant(2, 0, 500, 1000);
    r.plant(0, 0, 200, 1000);
    assert_eq!(r.sweep(0, 0, 300, |a, b| a != b), 300);
    assert_eq!(r.fields.iter().filter(|f| f.owner != 0).map(|f| f.mines).sum::<u64>(), 1200);
    assert_eq!(r.fields.iter().find(|f| f.owner == 0).unwrap().mines, 200);
    assert!(r.validate(3, 1, 1000, 0));
}

#[test]
fn lowering_capacity_does_not_delete_existing_mines_or_underflow_receipt() {
    let mut r = NavalMineRuntime::default();
    r.plant(1, 0, 800, 1000);
    assert_eq!(r.plant(1, 0, 100, 500), 0);
    assert_eq!(r.fields[0].mines, 800);
}

#[test]
fn naval_mines_twenty_four_hour_fraction_survives_zero_output_and_rate_changes() {
    let mut r = NavalMineRuntime::default();
    let mut n = 0;
    for _ in 0..12 {
        n += r.hourly_budget(0, 10, 0, 0, 5);
    }
    assert_eq!(n, 2);
    assert_eq!(r.carries[0].remainder, 12);
    let mut resumed = r.clone();
    for _ in 0..12 {
        n += resumed.hourly_budget(0, 10, 0, 0, 5);
    }
    assert_eq!(n, 5);
    assert!(resumed.carries.is_empty());
    let mut rates = NavalMineRuntime::default();
    let a = rates.hourly_budget(0, 10, 0, 0, 10);
    let b = rates.hourly_budget(0, 10, 0, 0, 14);
    assert_eq!(a + b, 1);
    assert!(rates.carries.is_empty());
}

#[test]
fn naval_mines_physical_voyages_merge_and_cross_zone_budget_conserves() {
    let mut r = NavalMineRuntime::default();
    r.record_voyage(3, 0, 9, &[2, 1, 2]);
    r.record_voyage(3, 0, 9, &[0, 1]);
    assert_eq!(r.voyages, vec![MineVoyage { ship: 3, owner: 0, hour: 9, zones: vec![0, 1, 2] }]);
    let weights = BTreeMap::from([(0, 1.0), (1, 1.0), (2, 1.0)]);
    let shares = mine_allocate(5, &weights);
    assert_eq!(shares, vec![(0, 2), (1, 2), (2, 1)]);
    assert_eq!(shares.iter().map(|s| s.1).sum::<u64>(), 5);
    r.last_hour = Some(9);
    r.voyages.clear();
    r.record_voyage(3, 0, 9, &[0]);
    assert!(r.voyages.is_empty());
}
