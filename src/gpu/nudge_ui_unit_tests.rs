use super::*;

#[test]
fn nudge_navigates_adjusts_and_resets_anchor() {
    let mut state = NudgeUi::default();
    let mut pos = vec![[0.0, 0.0, 0.0]; 16];
    pos[1] = [100.0, 200.0, 0.0];
    assert!(click(&mut state, "nudge_dx_p5", 15, &mut pos));
    assert!(click(&mut state, "nudge_dy_m1", 15, &mut pos));
    assert_eq!(pos[1], [105.0, 199.0, 0.0]);
    assert_eq!(state.offsets.get(&1).copied(), Some((5.0, -1.0)));
    assert!(click(&mut state, "nudge_reset", 15, &mut pos));
    assert_eq!(pos[1], [100.0, 200.0, 0.0]);
    assert!(!state.offsets.contains_key(&1));
    assert!(click(&mut state, "nudge_next_10", 15, &mut pos));
    assert_eq!(state.province, 11);
    assert!(!click(&mut state, "unknown", 15, &mut pos));
}
