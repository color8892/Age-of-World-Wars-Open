use super::*;
#[test]
fn floor_precedes_the_compliance_term_which_rounds_once_to_a_hundredth() {
    assert_eq!(finish(-2_000, 0, 1_000_000, -50_000), Some(1_000));
    assert_eq!(finish(0, 1_900, 1_000_000, -50_000), Some(50), "19 % compliance x -0.5 = -9.5 points");
    assert_eq!(finish(0, 1_999, 1_000_000, -50_000), Some(1), "-9.995 points truncate toward zero to -9.99");
    assert_eq!(finish(0, 2_000, 1_000_000, -50_000), Some(0));
    assert_eq!(finish(2_525, 1_900, 1_000_000, -50_000), Some(1_575));
    assert_eq!(finish(-2_000, 0, 0, -50_000), Some(0));
    assert_eq!(finish(-2_000, 0, -1, -50_000), Some(0));
    assert_eq!(finish(11_000, 0, 1_000_000, -50_000), Some(10_000));
    assert_eq!(finish(0, i64::MAX, 1_000_000, 2), None);
}
#[test]
fn defines_are_read_as_script_numbers_rounded_to_the_nearest_unit() {
    let section = HashMap::from([
        ("cap".to_owned(), "10".to_owned()),
        ("factor".to_owned(), "-0.5".to_owned()),
        ("tiny".to_owned(), "0.000006".to_owned()),
    ]);
    assert_eq!(read_raw(&section, "cap", 0).unwrap(), 1_000_000);
    assert_eq!(read_raw(&section, "factor", 0).unwrap(), -50_000);
    assert_eq!(read_raw(&section, "tiny", 0).unwrap(), 1);
    assert_eq!(read_raw(&section, "missing", 123).unwrap(), 123);
}
#[test]
fn original_define_keys_reach_the_actual_target_inputs() {
    let mut sections = super::super::Sections::new();
    sections.insert(
        "NRESISTANCE".into(),
        HashMap::from([
            ("RESISTANCE_TARGET_MIN_CAP_FOR_NON_COMPLIANCE".into(), "25".into()),
            ("RESISTANCE_TARGET_MODIFIER_PER_COMPLIANCE".into(), "-0.25".into()),
        ]),
    );
    let d = super::super::from_sections(&sections).unwrap();
    assert_eq!((d.resistance_target_min_non_compliance_raw, d.resistance_target_per_compliance_raw), (2_500_000, -25_000));
}
