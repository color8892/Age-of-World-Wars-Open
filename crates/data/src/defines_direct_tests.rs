#[cfg(test)]
#[test]
fn naval_combat_source_timers_and_array_overrides() {
    let mut sections = Sections::new();
    parse_defines(
        "NDefines = { NNavy = { BASE_GUN_COOLDOWNS = { 2.0, 7.0, 3.0 }, SUBMARINE_HIDE_TIMEOUT=9, SUBMARINE_REVEALED_TIMEOUT=15, SUBMARINE_REVEAL_TORPEDO_FIRING_DETECTION_MULTIPLIER=1.3, CARRIER_ONLY_COMBAT_ACTIVATE_TIME=1, CAPITAL_ONLY_COMBAT_ACTIVATE_TIME=5, ALL_SHIPS_ACTIVATE_TIME=10, } }",
        &mut sections,
    );
    let d = from_sections(&sections).unwrap();
    assert_eq!(d.naval_gun_cooldowns, [2.0, 7.0, 3.0]);
    assert_eq!((d.submarine_hide_timeout, d.submarine_revealed_timeout), (9, 15));
    assert_eq!(d.submarine_torpedo_reveal_mult, 1.3);
    assert_eq!((d.naval_carrier_activate_hours, d.naval_capital_activate_hours, d.naval_all_activate_hours), (1, 5, 10));
    sections.get_mut("NNAVY").unwrap().insert("BASE_GUN_COOLDOWNS".into(), "-1,4,1".into());
    assert_eq!(from_sections(&sections).unwrap().naval_gun_cooldowns, [1.0, 4.0, 1.0]);
}
