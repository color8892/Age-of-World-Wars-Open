use super::*;

const CAPS: InfluenceCaps = InfluenceCaps { trade: 10, pressure: 10, tension: 10 };

#[test]
fn kind_codes_round_trip() {
    for kind in OperativeMissionKind::ALL {
        assert_eq!(OperativeMissionKind::from_code(kind.code()), Some(kind));
    }
    assert_eq!(OperativeMissionKind::from_code(4), None);
}

#[test]
fn stacking_and_micro() {
    assert_eq!(stacked(vec![1.0, 4.0, 2.0], 0.5), 4.0 + 1.0 + 0.25);
    assert_eq!(micro(-1.0), 0);
    assert_eq!(micro(1.5), 1_500_000);
    assert_eq!(micro(1e12), u32::MAX);
}

#[test]
fn counter_intelligence_has_no_state_and_influence_respects_caps() {
    let post = OperativeMissionPost { owner: 0, slot: 0, kind: 0, target: 0, ..Default::default() };
    let mut state = OperativeMissionState { missions: vec![post], ..Default::default() };
    assert!(state.is_valid(2, 3, 5, CAPS, |_| true));
    assert!(!state.is_valid(2, 3, 5, CAPS, |_| false));
    state.missions[0].state = Some(1);
    assert!(!state.is_valid(2, 3, 5, CAPS, |_| true));
    state.missions.clear();
    state.influence.push(BilateralMissionInfluence { owner: 0, target: 1, trade_micro: 11, ..Default::default() });
    assert!(!state.is_valid(2, 3, 5, CAPS, |_| true));
    state.influence[0].trade_micro = 10;
    assert!(state.is_valid(2, 3, 5, CAPS, |_| true));
    state.last_day = Some(6);
    assert!(!state.is_valid(2, 3, 5, CAPS, |_| true));
}
