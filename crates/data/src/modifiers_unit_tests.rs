use super::*;

#[test]
fn detection_modifier_keys_have_fields() {
    let mut m = CountryMods::default();
    for (i, key) in [
        "spotting_chance",
        "navy_visibility",
        "spotting_chance_against",
        "strategic_bomb_visibility",
        "air_interception_detect_factor",
        "air_superiority_detect_factor",
        "encryption_factor",
    ]
    .into_iter()
    .enumerate()
    {
        m.add(key, i as f32 + 1.0);
    }
    assert_eq!(
        [
            m.spotting_chance,
            m.navy_visibility,
            m.spotting_chance_against,
            m.strategic_bomb_visibility,
            m.air_interception_detect_factor,
            m.air_superiority_detect_factor,
            m.encryption_factor
        ],
        [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]
    );
}
#[test]
fn powered_industry_modifiers_scale_only_positive_sums() {
    for (total, coverage, expected) in [(0.30, 0.0, 0.0), (0.30, 0.5, 0.15), (0.30, 1.0, 0.30), (-0.30, 0.0, -0.30), (-0.30, 0.5, -0.30)] {
        assert!((energy_scaled_positive_modifier(total, coverage) - expected).abs() < 1e-10);
    }
    let mut m = CountryMods::default();
    for (key, value) in [
        ("industrial_capacity_factory_powered", 0.10),
        ("industrial_capacity_dockyard_powered", 0.20),
        ("production_speed_buildings_powered_factor", 0.30),
    ] {
        assert!(CountryMods::supports(key));
        m.add(key, value);
    }
    assert_eq!((m.factory_powered_output, m.dockyard_powered_output, m.construction_powered_speed), (0.10, 0.20, 0.30));
}
#[test]
fn explicit_zero_export_is_distinct_from_an_unset_rule() {
    let mut m = CountryMods::default();
    assert_eq!(m.min_export_share(0.25), 0.25);
    m.add("min_export", 0.0);
    assert_eq!(m.min_export_share(0.25), 0.0);
    m.add("min_export", 0.5);
    assert_eq!(m.min_export_share(0.25), 0.5);
}
