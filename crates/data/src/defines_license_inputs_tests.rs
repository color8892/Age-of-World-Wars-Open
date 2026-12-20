use super::*;

#[test]
fn license_integer_reason_defines_truncate_source_doubles_without_f32_rounding() {
    let mut sections = Sections::new();
    parse_defines(
        "NDefines.NDiplomacy.LICENSE_ACCEPTANCE_PUPPET_BASE=15.9\nNDefines.NDiplomacy.LICENSE_ACCEPTANCE_SAME_FACTION=-20.9\nNDefines.NDiplomacy.LICENSE_ACCEPTANCE_TECH_DIFFERENCE=16777217.9\nNDefines.NDiplomacy.LICENSE_ACCEPTANCE_TECH_DIFFERENCE_BASE=-16777217.9",
        &mut sections,
    );
    let d = from_sections(&sections).unwrap();
    assert_eq!((d.license_accept_puppet, d.license_accept_same_faction), (15, -20));
    assert_eq!((d.license_accept_tech_year, d.license_accept_tech_base), (16_777_217, -16_777_217));
    parse_defines(
        "NDefines.NDiplomacy.LICENSE_ACCEPTANCE_PUPPET_BASE=-0.9\nNDefines.NDiplomacy.LICENSE_ACCEPTANCE_SAME_FACTION=0.9\nNDefines.NDiplomacy.LICENSE_ACCEPTANCE_TECH_DIFFERENCE=2147483647.9\nNDefines.NDiplomacy.LICENSE_ACCEPTANCE_TECH_DIFFERENCE_BASE=-2147483648.9",
        &mut sections,
    );
    let d = from_sections(&sections).unwrap();
    assert_eq!((d.license_accept_puppet, d.license_accept_same_faction), (0, 0));
    assert_eq!((d.license_accept_tech_year, d.license_accept_tech_base), (i32::MAX, i32::MIN));
}

#[test]
fn license_integer_reason_defines_keep_namespace_and_unsupported_input_boundaries() {
    let defaults = Defines::default();
    for bad in ["NaN", "inf", "-inf", "1e100", "2147483648", "-2147483649", "unknown", "{ 4 }"] {
        let mut sections = Sections::new();
        parse_defines(&format!("NDefines.NDiplomacy.LICENSE_ACCEPTANCE_PUPPET_BASE={bad}"), &mut sections);
        assert_eq!(from_sections(&sections).unwrap().license_accept_puppet, defaults.license_accept_puppet, "{bad}");
    }
    let mut sections = Sections::new();
    parse_defines(
        "NDefines.NAir.LICENSE_ACCEPTANCE_PUPPET_BASE=999\nNDefines.NDiplomacy.LICENSE_ACCEPTANCE_OPINION_FACTOR=0.125",
        &mut sections,
    );
    let d = from_sections(&sections).unwrap();
    assert_eq!(d.license_accept_puppet, defaults.license_accept_puppet);
    assert_eq!(
        d.license_accept_opinion, 0.125,
        "the opinion weight is a decimal define, read as a script number by license_opinion_factor_raw"
    );
}
