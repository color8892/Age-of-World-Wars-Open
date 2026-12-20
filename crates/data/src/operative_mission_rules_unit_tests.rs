use super::{HashMap, OperativeMissionRules};
#[test]
fn operative_missions_rules_parse_modded_values_and_refuse_malformed_present_data() {
    let mut sections = HashMap::from([(
        "NOPERATIVES".into(),
        HashMap::from([
            ("OPERATIVE_BASE_CONTROL_TRADE_DRIFT".into(), "0.75".into()),
            ("OPERATIVE_MISSION_DETECTION_CHANCE_FACTOR".into(), "0,2,1,1,0,3,.1,.1,3".into()),
        ]),
    )]);
    let rules = OperativeMissionRules::from_sections(&sections).unwrap();
    assert_eq!(rules.number("OPERATIVE_BASE_CONTROL_TRADE_DRIFT"), 0.75);
    assert_eq!(rules.detection_factors[1], 2.0);
    sections.get_mut("NOPERATIVES").unwrap().insert("OPERATIVE_BASE_CONTROL_TRADE_DRIFT".into(), "NaN".into());
    assert!(OperativeMissionRules::from_sections(&sections).is_err());
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed native defines")]
fn operative_missions_native_rules_read_installed_defines() {
    let Some(dir) = crate::pdx::test_game_dir() else {
        return;
    };
    if !dir.join("common/defines").exists() {
        assert!(std::env::var_os("AOWW_REQUIRE_DATA").is_none(), "required native defines unavailable");
        return;
    }
    let sections = crate::defines::read_sections(&dir.join("common/defines"));
    assert!(
        sections["NOPERATIVES"].contains_key("OPERATIVE_MISSION_DETECTION_CHANCE_FACTOR"),
        "native detection vector must be parsed, not supplied by defaults"
    );
    let rules = OperativeMissionRules::from_sections(&sections).unwrap();
    assert_eq!(rules.number("COUNTER_INTELLIGENCE_STACKING_FACTOR"), 0.5);
    assert_eq!(rules.number("OPERATIVE_BASE_CONTROL_TRADE_DRIFT"), 0.5);
    assert_eq!(rules.number("OPERATIVE_BASE_BOOST_IDEOLOGY"), 0.1);
    assert_eq!(rules.number("DIPLOMATIC_PRESSURE_MAX_TENSION_REQUIREMENTS_DECREASE"), 0.20);
    assert_eq!(rules.detection_factors, [0.0, 1.0, 1.0, 1.0, 0.0, 3.0, 0.1, 0.1, 3.0]);
    let loaded = OperativeMissionRules::load(&dir).unwrap();
    assert_eq!(loaded.base_join_tension, [0.8, -0.1, -0.1, 0.4]);
}
