use super::*;
#[test]
fn native_reference_and_exponent_determine_delays_and_repeated_comms_tail() {
    let r = ArmyHqRules::default();
    assert_eq!(r.cooldown_hours(2000, false), 72);
    assert_eq!(r.cooldown_hours(200, true), 24);
    assert_eq!(r.cooldown_hours(4000, false), (72.0 * 2.0f64.powf(1.4)).ceil() as u64);
    assert_eq!(r.communications(&r.planning_cap, Some(20), r.no_hq_planning_cap), 0.8);
    assert_eq!(r.communications(&r.leader_mod, Some(0), r.no_hq_leader_mod), 1.06);
    assert_eq!(r.communications(&r.planning_speed, None, r.no_hq_planning_speed), 0.8);
}
#[test]
fn zero_native_base_disables_cooldown_and_malformed_present_data_refuses() {
    let r = ArmyHqRules { deploy_days: 0.0, ..Default::default() };
    assert_eq!(r.cooldown_hours(10000, false), 0);
    let sections =
        HashMap::from([("NMILITARY".into(), HashMap::from([("UNIT_LEADER_MODIFIER_COOLDOWN_REFERENCE_MANPOWER".into(), "0".into())]))]);
    assert!(load_sections(&sections, &mut ArmyHqRules::default()).is_err());
}
