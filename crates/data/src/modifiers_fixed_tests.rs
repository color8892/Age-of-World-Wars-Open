use super::*;

fn source(text: &str) -> FixedModifiers {
    FixedModifiers::acceptance_from_block(&pdx::parse(text).0, &HashMap::new())
}

#[test]
fn ordinary_modifier_tokens_preserve_five_decimal_digits_and_signed_zero() {
    for (token, expected) in [
        ("75", 7_500_000),
        ("-40", -4_000_000),
        ("4.999999", 499_999),
        ("-4.999999", -499_999),
        ("+0.000019", 1),
        ("-0.000019", -1),
        ("-0.000009", 0),
        ("1.2", 120_000),
        ("16777217.000019", 1_677_721_700_001),
    ] {
        assert_eq!(decimal_raw(token), Some(expected), "{token}");
    }
    // Passing through the existing float source map would round to 5.
    assert_eq!("4.9999999".parse::<f32>().unwrap(), 5.0);
    assert_eq!(decimal_raw("4.9999999"), Some(499_999));
}

#[test]
fn ordinary_modifier_replacement_constants_and_unknown_remain_distinct() {
    let parsed = pdx::parse("fascism_acceptance = 10 fascism_acceptance = @amount communism_acceptance = variable democratic_acceptance = { value = 3 } stability_factor = 1").0;
    let values = FixedModifiers::acceptance_from_block(&parsed, &HashMap::from([("@amount", "-4.999999")]));
    assert_eq!(values.get("fascism_acceptance"), Some(Some(-499_999)));
    assert_eq!(values.get("communism_acceptance"), Some(None));
    assert_eq!(values.get("democratic_acceptance"), Some(None));
    assert_eq!(values.get("neutrality_acceptance"), None);
    assert_eq!(values.get("stability_factor"), None);
    assert_eq!(source("fascism_acceptance = 7 fascism_acceptance = invalid").get("fascism_acceptance"), Some(None));
}

#[test]
fn ordinary_modifier_scaled_sources_truncate_before_merge_and_reason_quantization() {
    let mut total = FixedModifiers::default();
    total.accumulate_scaled(&source("fascism_acceptance = 2.999999"), SCALE);
    total.accumulate_scaled(&source("fascism_acceptance = 2.000019"), SCALE);
    let raw = total.get("fascism_acceptance").unwrap().unwrap();
    assert_eq!(raw, 500_000);
    assert_eq!(raw / SCALE / 5, 1);
    total.accumulate_scaled(&source("fascism_acceptance = -5"), SCALE);
    assert_eq!(total.get("fascism_acceptance"), Some(Some(0)));
    let one = source("communism_acceptance = -0.000019");
    total.accumulate_scaled(&one, 50_000);
    total.accumulate_scaled(&one, 50_000);
    assert_eq!(total.get("communism_acceptance"), Some(Some(0)));
    total.accumulate_scaled(&source("communism_acceptance = -40"), SCALE);
    assert_eq!(total.get("communism_acceptance").unwrap().unwrap() / SCALE / 5, -8);
}

#[test]
fn ordinary_modifier_unsupported_lexical_values_and_overflow_stay_unknown() {
    for token in ["", ".5", "1e-3", "NaN", "inf", "1.2.3", "1x", "--1", " 1", "1 ", "010", "08.2", "001.2", "92233720368548"] {
        assert_eq!(decimal_raw(token), None, "{token}");
    }
    let mut total = FixedModifiers::default();
    total.accumulate_scaled(&source("fascism_acceptance = 92233720368547"), SCALE);
    assert_eq!(total.get("fascism_acceptance"), Some(None));
    total.accumulate_scaled(&source("fascism_acceptance = -1"), SCALE);
    assert_eq!(total.get("fascism_acceptance"), Some(None));
    total.accumulate_scaled(&source("democratic_acceptance = variable"), 0);
    assert_eq!(total.get("democratic_acceptance"), Some(None));
}

#[test]
fn native_modifier_starting_compliance_retains_raw_constants_and_replacement() {
    let block = pdx::parse("@amount = -4.9999999999999999 @amount = 7 starting_compliance = 1 starting_compliance = @amount fascism_acceptance = 2 stability_factor = 3").0;
    let constants = FixedModifiers::constants_from_block(&block);
    let raw = FixedModifiers::native_from_block(&block, &constants);
    assert_eq!(raw.get("starting_compliance"), Some(Some(-499_999)));
    assert_eq!(raw.get("fascism_acceptance"), Some(Some(200_000)));
    assert_eq!(raw.get("stability_factor"), None);
    assert_eq!(FixedModifiers::acceptance_from_block(&block, &constants).get("starting_compliance"), None);
    for text in [
        "starting_compliance = 1 starting_compliance = variable",
        "starting_compliance = { value = 1 }",
        "starting_compliance = 92233720368548",
        "@bad = {} @bad = 1 starting_compliance = @bad",
    ] {
        let block = pdx::parse(text).0;
        assert_eq!(
            FixedModifiers::native_from_block(&block, &FixedModifiers::constants_from_block(&block)).get("starting_compliance"),
            Some(None),
            "{text}"
        );
    }
    let mut merged = FixedModifiers::default();
    merged.accumulate_scaled(&raw, SCALE);
    assert_eq!(merged.get("starting_compliance"), Some(Some(-499_999)));
    merged.resolve_raw("starting_compliance", 1);
    assert_eq!(merged.get("starting_compliance"), Some(Some(1)));
    merged.mark_unresolved("starting_compliance");
    assert_eq!(merged.get("starting_compliance"), Some(None));
}

#[test]
fn native_modifier_script_starting_compliance_requires_original_token() {
    for (text, constants, expected) in [
        ("starting_compliance = -0.12345999999999999", HashMap::new(), Some(-12_345)),
        ("starting_compliance = \"0.1\"", HashMap::new(), None),
        ("starting_compliance = @amount", HashMap::from([("@amount", 0.1)]), None),
        ("starting_compliance = variable", HashMap::new(), None),
    ] {
        let block = pdx::parse(text).0;
        let script = pdx::Script::from_block(&block, &constants);
        assert_eq!(FixedModifiers::native_from_script(&script).get("starting_compliance"), Some(expected), "{text}");
        assert_eq!(FixedModifiers::acceptance_from_script(&script).get("starting_compliance"), None);
    }
    let mut script =
        pdx::Script::from_block(&pdx::parse("starting_compliance = 0.1 fascism_acceptance = 4.9999999999999999").0, &HashMap::new());
    script.items[0].value = pdx::ScriptValue::Scalar("0.1".to_owned());
    let values = FixedModifiers::native_from_script(&script);
    assert_eq!(values.get("starting_compliance"), Some(None), "computed textual number is not original provenance");
    assert_eq!(values.get("fascism_acceptance"), Some(Some(499_999)), "existing acceptance Script semantics remain unchanged");
}
