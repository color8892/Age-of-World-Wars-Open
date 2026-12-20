use super::*;

#[test]
fn distributes_proportional_shares_and_applies_minor_boost() {
    let allocations = [100.0, 10.0];
    let mut granted = [0.0, 0.0];
    // total = 110 * 0.2 = 22.0; minor floor = 22.0 * 0.1 = 2.2
    // participant 0: max(20.0, 2.2) = 20.0
    // participant 1: max(2.0, 2.2) = 2.2
    grant_peace_turn_shares(&allocations, &mut granted, 0.2, 0.1);
    assert!((granted[0] - 20.0).abs() < 1e-9);
    assert!((granted[1] - 2.2).abs() < 1e-9);
}

#[test]
fn clamps_granted_shares_to_allocations() {
    let allocations = [50.0, 5.0];
    let mut granted = [45.0, 4.0];
    grant_peace_turn_shares(&allocations, &mut granted, 0.5, 0.2);
    assert_eq!(granted, [50.0, 5.0]);
}

#[test]
fn handles_zero_and_empty_inputs() {
    let mut empty: [f64; 0] = [];
    grant_peace_turn_shares(&[], &mut empty, 0.5, 0.1);

    let allocations = [0.0, 40.0];
    let mut granted = [0.0, 10.0];
    grant_peace_turn_shares(&allocations, &mut granted, 0.0, 0.5);
    assert_eq!(granted, [0.0, 10.0]);

    grant_peace_turn_shares(&allocations, &mut granted, 0.25, 0.0);
    assert_eq!(granted, [0.0, 20.0]);
}

#[test]
fn mismatched_slice_lengths_stop_at_shorter_slice() {
    let allocations = [100.0, 50.0, 25.0];
    let mut granted = [0.0, 0.0];
    grant_peace_turn_shares(&allocations, &mut granted, 0.1, 0.0);
    assert!((granted[0] - 10.0).abs() < 1e-9);
    assert!((granted[1] - 5.0).abs() < 1e-9);
}
