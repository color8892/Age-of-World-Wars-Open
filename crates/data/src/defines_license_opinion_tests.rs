use super::*;

fn loaded_opinion_factor(source: &str) -> Defines {
    let mut sections = Sections::new();
    parse_defines(&format!("NDefines.NDiplomacy.LICENSE_ACCEPTANCE_OPINION_FACTOR={source}"), &mut sections);
    from_sections(&sections).unwrap()
}

#[test]
fn license_opinion_factor_raw_reads_the_define_literal_as_a_script_number() {
    // Engine rule (docs/equipment.md#licence-acceptance-rule): the f32 define's shortest decimal
    // is read like any script number, five places with further digits truncated toward zero.
    for (source, expected) in [
        ("0.4", Some(40_000)),
        ("-0.4", Some(-40_000)),
        ("0", Some(0)),
        ("-0", Some(0)),
        ("1.25", Some(125_000)),
        ("0.00001", Some(1)),
        ("-0.00001", Some(-1)),
        ("0.000019", Some(1)),
        ("-0.000019", Some(-1)),
        ("4.9999994e-6", Some(0)),
        ("5e-6", Some(0)),
        ("1.5e-5", Some(1)),
        ("-1.5e-5", Some(-1)),
    ] {
        let defines = loaded_opinion_factor(source);
        assert_eq!(defines.license_opinion_factor_raw(), expected, "source factor {source}");
    }
}

#[test]
fn license_opinion_factor_raw_rejects_nonfinite_and_i64_overflow() {
    for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX, -f32::MAX, 1e30, -1e30] {
        let defines = Defines { license_accept_opinion: invalid, ..Default::default() };
        assert_eq!(defines.license_opinion_factor_raw(), None, "factor {invalid}");
    }

    // The parsed scalar is finite as f64 but narrows to binary32 infinity in
    // the existing loader; the weight is then unknown.
    let defines = loaded_opinion_factor("1e100");
    assert!(defines.license_accept_opinion.is_infinite());
    assert_eq!(defines.license_opinion_factor_raw(), None);
}
