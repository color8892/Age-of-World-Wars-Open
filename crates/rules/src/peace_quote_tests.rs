use super::*;

fn ordinary<'a, E>(id: &'a str, actions: &'a [String], multiplier: f64, enable: E) -> ModifierView<'a, E> {
    ModifierView { id, actions, faction: false, selected: false, multiplier, enable }
}

#[test]
fn no_applicable_modifier_returns_the_base_without_validation() {
    let actions = [String::from("take_states")];
    let other = [String::from("puppet")];
    for base in [-1.0, 0.0, -0.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN, f64::from_bits(0x7ff8_0000_0000_0042)] {
        let empty = modified_cost(base, "take_states", std::iter::empty::<ModifierView<'_, ()>>(), |_| panic!("empty input"));
        assert_eq!(empty.unwrap().to_bits(), base.to_bits());
        let rows =
            [ordinary("other_action", &other, f64::NAN, ()), ModifierView { faction: true, ..ordinary("unselected", &actions, 0.0, ()) }];
        let unchanged = modified_cost(base, "take_states", rows, |_| panic!("filtered rows cannot evaluate triggers"));
        assert_eq!(unchanged.unwrap().to_bits(), base.to_bits());
    }
}

#[test]
fn exact_action_and_faction_filters_keep_trigger_evaluation_lazy() {
    // No Clone/Copy implementation: the callback receives opaque payloads by value.
    struct Probe {
        id: &'static str,
        answer: Option<bool>,
    }
    let actions = [String::from("take_states")];
    let wrong_case = [String::from("Take_states")];
    let rows = [
        ordinary("case", &wrong_case, 0.1, Probe { id: "case", answer: None }),
        ModifierView { faction: true, ..ordinary("unselected", &actions, 0.1, Probe { id: "unselected", answer: None }) },
        ModifierView { faction: true, selected: true, ..ordinary("selected", &actions, 2.0, Probe { id: "selected", answer: None }) },
        ModifierView { selected: true, ..ordinary("ordinary", &actions, 0.5, Probe { id: "ordinary", answer: Some(true) }) },
    ];
    let mut visited = Vec::new();
    let cost = modified_cost(10.0, "take_states", rows, |probe| {
        visited.push(probe.id);
        probe.answer
    });
    assert_eq!(cost, Ok(10.0));
    assert_eq!(visited, ["ordinary"]);
}

#[test]
fn disabled_invalid_factor_is_skipped_and_later_rows_can_apply() {
    let actions = [String::from("take_states")];
    let rows = [ordinary("disabled", &actions, f64::NAN, Some(false)), ordinary("enabled", &actions, 0.5, Some(true))];
    assert_eq!(modified_cost(100.0, "take_states", rows, |answer| answer), Ok(50.0));
    let disabled = [ordinary("disabled", &actions, 0.0, Some(false))];
    assert_eq!(modified_cost(-1.0, "take_states", disabled, |answer| answer), Ok(-1.0));
}

#[test]
fn supplied_order_multiplies_the_base_sequentially_without_rounding() {
    let actions = [String::from("take_states")];
    let forward = [ordinary("z_first", &actions, 0.4, Some(true)), ordinary("a_second", &actions, 1.1, Some(true))];
    let reverse = [ordinary("a_second", &actions, 1.1, Some(true)), ordinary("z_first", &actions, 0.4, Some(true))];
    let forward = modified_cost(100.0, "take_states", forward, |answer| answer).unwrap();
    let reverse = modified_cost(100.0, "take_states", reverse, |answer| answer).unwrap();
    assert_eq!(forward.to_bits(), ((100.0_f64 * 0.4) * 1.1).to_bits());
    assert_eq!(reverse.to_bits(), ((100.0_f64 * 1.1) * 0.4).to_bits());
    assert_ne!(forward.to_bits(), reverse.to_bits());
    assert_ne!(forward.to_bits(), (100.0_f64 * (0.4 * 1.1)).to_bits());
    let fractional = [ordinary("fractional", &actions, 0.405, Some(true))];
    assert_eq!(modified_cost(100.0, "take_states", fractional, |answer| answer), Ok(40.5));
}

#[test]
fn unknown_enable_precedes_invalid_multiplier_and_stops_later_callbacks() {
    let actions = [String::from("take_states")];
    let rows = [ordinary("unknown", &actions, 0.0, None), ordinary("later", &actions, 0.5, Some(true))];
    let mut calls = 0;
    let error = modified_cost(f64::NAN, "take_states", rows, |answer| {
        calls += 1;
        answer
    })
    .unwrap_err();
    assert_eq!(error, QuoteError { id: "unknown", reason: QuoteFailure::UnknownEnable });
    assert_eq!(error.reason.message(), "enable trigger is Unknown");
    assert_eq!(calls, 1);
}

#[test]
fn enabled_invalid_multiplier_is_reported_after_its_trigger() {
    let actions = [String::from("take_states")];
    for factor in [0.0, -0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut calls = 0;
        let error = modified_cost(f64::NAN, "take_states", [ordinary("bad_factor", &actions, factor, ())], |()| {
            calls += 1;
            Some(true)
        })
        .unwrap_err();
        assert_eq!(error, QuoteError { id: "bad_factor", reason: QuoteFailure::InvalidMultiplier });
        assert_eq!(error.reason.message(), "invalid multiplier");
        assert_eq!(calls, 1);
    }
}

#[test]
fn product_validation_rejects_overflow_underflow_and_invalid_active_bases() {
    let actions = [String::from("take_states")];
    for (base, first, compensation) in [(f64::MAX, 2.0, 0.5), (f64::from_bits(1), 0.5, 2.0)] {
        let rows = [ordinary("first_product", &actions, first, ()), ordinary("compensation", &actions, compensation, ())];
        let mut calls = 0;
        let error = modified_cost(base, "take_states", rows, |()| {
            calls += 1;
            Some(true)
        })
        .unwrap_err();
        assert_eq!(error, QuoteError { id: "first_product", reason: QuoteFailure::InvalidProduct });
        assert_eq!(calls, 1, "an invalid intermediate product must stop before a compensating factor");
    }
    for (base, factor) in [
        (f64::MAX, 2.0),
        (f64::from_bits(1), 0.5),
        (0.0, 1.0),
        (-1.0, 1.0),
        (f64::NAN, 1.0),
        (f64::INFINITY, 1.0),
        (f64::NEG_INFINITY, 1.0),
    ] {
        let error = modified_cost(base, "take_states", [ordinary("product", &actions, factor, Some(true))], |answer| answer).unwrap_err();
        assert_eq!(error, QuoteError { id: "product", reason: QuoteFailure::InvalidProduct });
        assert_eq!(error.reason.message(), "multiplier product overflow or underflow");
    }
    let smallest = f64::from_bits(1);
    assert_eq!(modified_cost(smallest, "take_states", [ordinary("subnormal", &actions, 1.0, Some(true))], |answer| answer), Ok(smallest));
}
