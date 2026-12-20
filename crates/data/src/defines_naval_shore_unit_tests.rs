use super::*;
#[test]
fn shore_gun_coefficients_are_percentage_points_and_do_not_cap_each_ship() {
    let r = ShoreBombardmentRules::default();
    assert_eq!(r.power(100.0, 200.0), Some(0.1));
    assert_eq!(r.power(1000.0, 0.0), Some(0.5));
    assert_eq!(r.power(0.0, 0.0), Some(0.0));
    assert_eq!(r.power(f32::NAN, 1.0), None);
}
#[test]
fn shore_defines_strictly_load_native_namespace_and_reject_bad_data() {
    for (key, raw) in [
        ("SHORE_BOMBARDMENT_CAP", "1.1"),
        ("SHORE_BOMBARDMENT_CAP", "NaN"),
        ("HEAVY_GUN_ATTACK_TO_SHORE_BOMBARDMENT", "-1"),
        ("LIGHT_GUN_ATTACK_TO_SHORE_BOMBARDMENT", "inf"),
    ] {
        assert!(
            load_sections(
                &HashMap::from([("NNAVY".into(), HashMap::from([(key.into(), raw.into())]))]),
                &mut ShoreBombardmentRules::default()
            )
            .is_err()
        );
    }
    let mut r = ShoreBombardmentRules::default();
    load_sections(
        &HashMap::from([(
            "NNAVY".into(),
            HashMap::from([
                ("SHORE_BOMBARDMENT_CAP".into(), "0.2".into()),
                ("HEAVY_GUN_ATTACK_TO_SHORE_BOMBARDMENT".into(), "0.1".into()),
                ("LIGHT_GUN_ATTACK_TO_SHORE_BOMBARDMENT".into(), "0.05".into()),
            ]),
        )]),
        &mut r,
    )
    .unwrap();
    assert_eq!((r.cap, r.power(100.0, 200.0)), (0.2, Some(0.2)));
}
