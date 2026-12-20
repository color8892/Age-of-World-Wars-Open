use super::*;

const BOUNDS: PreparationBounds = PreparationBounds { countries: 3, operations: 2, states: 4, day: 10 };

fn bill() -> OperationPreparation {
    OperationPreparation {
        owner: 0,
        def: 1,
        target: 2,
        factor: 1.0,
        last_day: Some(3),
        equipment: vec![PreparationEquipment { id: "a".into(), required: 2, collected: 1, ..Default::default() }],
        ..Default::default()
    }
}

#[test]
fn scaled_ignores_representation_noise_but_rounds_real_fractions_up() {
    assert_eq!(scaled(10, 1.000_000_000_1), Ok(10));
    assert_eq!(scaled(10, 1.05), Ok(11));
    assert_eq!(scaled(0, 3.0), Ok(0));
    assert!(scaled(u64::MAX, 2.0).is_err());
}

#[test]
fn started_flag_must_match_collected_cargo() {
    let mut state = IntelPreparationState { bills: vec![bill()], ..Default::default() };
    assert!(state.is_valid(BOUNDS, |_| true));
    assert!(!state.is_valid(BOUNDS, |_| false));
    state.bills[0].started = true;
    assert!(!state.is_valid(BOUNDS, |_| true));
    state.bills[0].equipment[0].collected = 2;
    assert!(state.is_valid(BOUNDS, |_| true));
}

#[test]
fn completions_need_distinct_countries_and_a_count() {
    let row = OperationCompletionCount { owner: 0, def: 1, target: 2, count: 1 };
    let mut state = IntelPreparationState { completions: vec![row.clone()], ..Default::default() };
    assert!(state.is_valid(BOUNDS, |_| true));
    state.completions[0].count = 0;
    assert!(!state.is_valid(BOUNDS, |_| true));
    state.completions = vec![OperationCompletionCount { target: 0, ..row }];
    assert!(!state.is_valid(BOUNDS, |_| true));
}
