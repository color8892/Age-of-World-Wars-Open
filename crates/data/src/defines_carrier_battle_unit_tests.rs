use super::*;
#[test]
fn carrier_battle_rules_load_native_namespaces_and_reject_present_bad_values() {
    let sections = HashMap::from([
        (
            "NAIR".into(),
            HashMap::from([
                ("CARRIER_HOURS_DELAY_AFTER_EACH_COMBAT".into(), "4".into()),
                ("COMBAT_DAMAGE_SCALE_CARRIER".into(), "7".into()),
            ]),
        ),
        (
            "NNAVY".into(),
            HashMap::from([
                ("CARRIER_OFFENSIVE_STANCE_SORTIE_RATIO".into(), "0,.6,1".into()),
                ("CARRIER_OFFENSIVE_STANCE_DEFAULT_INDEX".into(), "1".into()),
            ]),
        ),
    ]);
    let mut rules = CarrierBattleRules::default();
    load_sections(&sections, &mut rules).unwrap();
    assert_eq!((rules.combat_delay, rules.air_damage_scale, rules.default_stance), (4, 7.0, 1));
    assert_eq!(rules.offensive_ratios, vec![0.0, 0.6, 1.0]);
    for (section, key, value) in [
        ("NAIR", "CARRIER_HOURS_DELAY_AFTER_EACH_COMBAT", "0"),
        ("NAIR", "COMBAT_DAMAGE_SCALE_CARRIER", "NaN"),
        ("NAIR", "CARRIER_PERCENTAGE_DEFEND", "1.1"),
        ("NNAVY", "CARRIER_OFFENSIVE_STANCE_SORTIE_RATIO", "0,bad,1"),
        ("NNAVY", "CARRIER_OFFENSIVE_STANCE_DEFAULT_INDEX", "5"),
    ] {
        let s = HashMap::from([(section.into(), HashMap::from([(key.into(), value.into())]))]);
        assert!(load_sections(&s, &mut CarrierBattleRules::default()).is_err());
    }
}
