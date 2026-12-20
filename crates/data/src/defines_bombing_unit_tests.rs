use super::*;
#[test]
fn native_cas_separate_dice_and_damage_channels() {
    let mut rules = BombingRules::default();
    let (hp, org) = rules.cas_damage(100.0);
    assert!((hp - 5.25).abs() < 1e-5);
    assert!((org - 10.5).abs() < 1e-5);
    rules.cas_org_damage = 0.0;
    assert_eq!(rules.cas_damage(100.0).1, 0.0);
    assert_eq!(rules.cas_damage(100.0).0, hp);
    assert_eq!(rules.cas_damage(0.0), (0.0, 0.0));
}
#[test]
fn strict_native_sections_load_cas_and_real_truck_rules() {
    let sections = HashMap::from([
        (
            "NMILITARY".into(),
            HashMap::from([
                ("LAND_AIR_COMBAT_STR_DICE_SIZE".into(), "6".into()),
                ("LAND_AIR_COMBAT_ORG_DAMAGE_MODIFIER".into(), "0.07".into()),
            ]),
        ),
        ("NAIR".into(), HashMap::from([("AIR_WING_ATTACK_LOGISTICS_TRUCK_MAX_FACTOR".into(), "0.25".into())])),
    ]);
    let mut r = BombingRules::default();
    load_sections(&sections, &mut r).unwrap();
    assert_eq!(r.cas_str_dice, 6.0);
    assert_eq!(r.cas_org_damage, 0.07);
    assert_eq!(r.truck_max, 0.25);
    assert!(
        load_sections(
            &HashMap::from([("NAIR".into(), HashMap::from([("AIR_WING_ATTACK_LOGISTICS_TRUCK_MAX_FACTOR".into(), "2".into())]))]),
            &mut BombingRules::default()
        )
        .is_err()
    );
}
#[test]
fn strict_native_state_building_scale_is_loaded_and_rejects_bad_data() {
    for (raw, expected) in [("0", 0.0), ("0.25", 0.25), ("3", 3.0)] {
        let mut r = BombingRules::default();
        load_sections(
            &HashMap::from([("NAIR".into(), HashMap::from([("STRATEGIC_BOMBING_STATE_BUILDING_SCALE".into(), raw.into())]))]),
            &mut r,
        )
        .unwrap();
        assert_eq!(r.state_building_scale, expected);
    }
    for raw in ["-1", "NaN", "inf", "invalid"] {
        assert!(
            load_sections(
                &HashMap::from([("NAIR".into(), HashMap::from([("STRATEGIC_BOMBING_STATE_BUILDING_SCALE".into(), raw.into())]))]),
                &mut BombingRules::default()
            )
            .is_err()
        );
    }
}
