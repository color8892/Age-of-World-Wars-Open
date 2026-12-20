use super::*;

#[test]
fn naval_experience_loaders_keep_native_namespaces_and_static_endpoints() {
    let mut sections = HashMap::new();
    sections.insert("NMILITARY".into(), HashMap::from([("UNIT_EXPERIENCE_PER_COMBAT_HOUR".into(), "0.001".into())]));
    sections.insert(
        "NNAVY".into(),
        HashMap::from([
            ("UNIT_EXPERIENCE_PER_COMBAT_HOUR".into(), "12".into()),
            ("TRAINING_EXPERIENCE_FACTOR".into(), "0.6".into()),
            ("EXPERIENCE_FACTOR_CARRIER_GAIN".into(), "0.12".into()),
            ("MISSION_EXP_RATIOS".into(), "0,.3,.1,.2,.2,.2,.2,1,0,.01".into()),
        ]),
    );
    let mut rules = NavyShipExperienceRules::default();
    load_sections(&sections, &mut rules).unwrap();
    assert_eq!((rules.combat_hour, rules.training_daily, rules.combat_carrier), (12.0, 0.6, 0.12));
    assert_eq!(rules.mission_ratios[1], 0.3);
    let (root, warnings) = pdx::parse(
        "ship_experience_bonus_max = { naval_damage_factor = 0.4 naval_defense_factor = 0.3 } carrier_experience_malus_min = { fighter_sortie_efficiency = -0.2 } pride_of_the_fleet = { experience_gain_navy_unit_factor = 0.5 }",
    );
    assert!(warnings.is_empty());
    load_modifiers(&root, &mut rules).unwrap();
    assert_eq!((rules.damage, rules.defense, rules.fighter_sortie, rules.pride_gain), ([-0.1, 0.4], [-0.1, 0.3], [-0.2, 0.2], 0.5));
}

#[test]
fn malformed_present_naval_experience_values_are_rejected() {
    for (key, value) in [
        ("TRAINING_EXPERIENCE_FACTOR", "-1"),
        ("UNIT_EXPERIENCE_SCALE", "NaN"),
        ("TRAINING_MIN_STRENGTH", "1.01"),
        ("MISSION_EXP_RATIOS", "0,1"),
        ("MISSION_EXP_RATIOS", "0,.2,.05,.2,.2,.2,.2,1,0,NaN"),
    ] {
        let sections = HashMap::from([("NNAVY".into(), HashMap::from([(key.into(), value.into())]))]);
        assert!(load_sections(&sections, &mut NavyShipExperienceRules::default()).is_err(), "{key}={value}");
    }
    for source in [
        "ship_experience_bonus_max = 1",
        "carrier_experience_bonus_max = { fighter_sortie_efficiency = NaN }",
        "ship_experience_malus_min = { naval_defense_factor = no }",
    ] {
        let (root, warnings) = pdx::parse(source);
        assert!(warnings.is_empty());
        assert!(load_modifiers(&root, &mut NavyShipExperienceRules::default()).is_err());
    }
}
