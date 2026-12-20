use super::*;

const RULE: IntelPoolRule = IntelPoolRule {
    flat_decay: 0.0,
    mult_decay: 1.0,
    log_factor: 0.0,
    divisor: 1.0,
    maximums: [100.0; 4],
    absolute_maximums: Some([50.0; 4]),
};
const RULES: [IntelPoolRule; 4] = [RULE; 4];

#[test]
fn gains_wait_for_day_end_and_rows_stay_sorted() {
    let mut pools = Vec::new();
    add(&mut pools, 2, 1, LAND_COMBAT, [0.0, 3.0, 0.0, 0.0], 5, &RULES);
    add(&mut pools, 1, 2, LAND_COMBAT, [0.0, 1.0, 0.0, 0.0], 5, &RULES);
    assert_eq!(pools.iter().map(|r| r.observer).collect::<Vec<_>>(), vec![1, 2]);
    assert_eq!(levels(&pools, 2, 1, LAND_COMBAT, RULE, 5), [0.0; 4]);
    tick(&mut pools, 5, &RULES, |_| true);
    assert_eq!(levels(&pools, 2, 1, LAND_COMBAT, RULE, 5)[1], 3.0);
    // Settled today: a second gain the same day is ignored.
    add(&mut pools, 2, 1, LAND_COMBAT, [0.0, 3.0, 0.0, 0.0], 5, &RULES);
    assert_eq!(pools[1].pending_micro, [0; 4]);
    assert!(is_valid(&pools, 3, 5, &RULES));
    assert!(!is_valid(&pools, 2, 5, &RULES));
}

#[test]
fn caps_bad_input_dead_countries_and_round_trip() {
    let mut pools = Vec::new();
    add(&mut pools, 0, 1, AIR_COMBAT, [0.0, 0.0, 0.0, 80.0], 1, &RULES);
    add(&mut pools, 0, 1, 4, [1.0; 4], 1, &RULES);
    add(&mut pools, 0, 1, AIR_COMBAT, [f64::NAN, 0.0, 0.0, 0.0], 1, &RULES);
    tick(&mut pools, 1, &RULES, |_| true);
    assert_eq!(pools.len(), 1);
    assert_eq!(pools[0].pool_micro[3], units(50.0));
    let mut w = Bin::writer();
    w.vec(&mut pools);
    let mut back: Vec<IntelSourcePool> = Vec::new();
    let mut r = Bin::reader(w.written().unwrap());
    r.vec(&mut back);
    r.done().unwrap();
    assert_eq!(back, pools);
    tick(&mut pools, 2, &RULES, |c| c != 1);
    assert!(pools.is_empty());
}

#[test]
fn combat_formulas_scale_with_their_counts() {
    let one = |_: &str| 1.0;
    assert_eq!(land_combat_gain(one, 0, 0, 0, 0, 0.0), (0.0, 0.0));
    assert_eq!(land_combat_gain(one, 2, 1, 0, 3, 1.0), (8.0, 4.0));
    assert_eq!(naval_combat_gain(one, 1, 0, 0, 0, 0, 2, 0), [3.0, 0.0, 2.0, 0.0]);
    assert_eq!(air_combat_gain(one, 4), 5.0);
    assert_eq!(naval_air_gain(one, 1, 1), (1.0, 3.0));
}
