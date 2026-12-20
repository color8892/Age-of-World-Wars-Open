use super::*;

#[test]
fn bop_native_sources_preserve_range_side_constants_and_static_replacement() {
    let d = from_texts(&["@raw = 4.9999999 b = { range = { id = center min = -0.1 max = 0.1 modifier = { starting_compliance = @raw fascism_acceptance = -0.000019 } } side = { id = left range = { id = side min = -1 max = -0.1 modifier = { starting_compliance = unknown } } } }".into()], &[
            "@raw = 7 m = { starting_compliance = @raw }".into(),
            "@raw = 2.000019 m = { starting_compliance = @raw } missing = { starting_compliance = @undefined }".into(),
        ]);
    assert_eq!(d.defs[0].ranges[0].native_modifiers.get("starting_compliance"), Some(Some(499_999)));
    assert_eq!(d.defs[0].ranges[0].native_modifiers.get("fascism_acceptance"), Some(Some(-1)));
    assert_eq!(d.defs[0].ranges[1].native_modifiers.get("starting_compliance"), Some(None));
    assert_eq!(d.static_native_modifiers["m"].get("starting_compliance"), Some(Some(200_001)));
    assert_eq!(d.static_native_modifiers["missing"].get("starting_compliance"), Some(None));
}

#[test]
fn bop_native_sources_do_not_leak_file_constants_or_keep_replaced_raw_keys() {
    let d = from_texts(
        &[],
        &[
            "@raw = 1 m = { starting_compliance = @raw }".into(),
            "m = { stability_factor = 0.1 } other = { starting_compliance = @raw }".into(),
        ],
    );
    assert_eq!(d.static_native_modifiers["m"].get("starting_compliance"), None);
    assert_eq!(d.static_native_modifiers["other"].get("starting_compliance"), Some(None));
}

#[test]
fn modifier_values_resolve_file_constants_and_repeated_keys_keep_the_last_value() {
    let d = from_texts(
            &["@bonus = 0.25 b = { modifier = { stability_factor = @bonus stability_factor = 0.5 war_support_factor = @missing }
                side = { id = s modifier = { political_power_factor = @bonus } range = { id = r min = 0 max = 1 modifier = { stability_factor = @bonus } } } }"
                .into()],
            &["@m = 0.1 m = { political_power_factor = @m political_power_factor = 0.3 }".into()],
        );
    let b = &d.defs[0];
    assert_eq!(b.direct_modifiers[0].values, [("stability_factor".to_string(), 0.5)]);
    assert_eq!(b.sides[0].direct_modifiers[0].values, [("political_power_factor".to_string(), 0.25)]);
    assert_eq!(b.ranges[0].modifiers, [("stability_factor".to_string(), 0.25)]);
    assert_eq!(d.static_modifiers["m"], [("political_power_factor".to_string(), 0.3)]);
}

#[test]
fn sides_ranges_and_static_modifiers_are_read() {
    let d = from_texts(
        &["b = { initial_value = 0.3 left_side = l right_side = r decision_category = cat
                range = { id = mid min = -0.1 max = 0.1 modifier = { stability_factor = 0.05 } on_activate = { add_political_power = 1 } }
                side = { id = l icon = GFX_l range = { id = l1 min = -0.4 max = -0.1 } range = { id = l2 min = -1 max = -0.4 } }
                side = { id = r range = { id = r1 min = 0.1 max = 1 modifier = { war_support_factor = 0.1 } } } }"
            .into()],
        &["m = { power_balance_weekly = 0.01 political_power_factor = -0.1 }".into()],
    );
    let (_, b) = d.def("b").unwrap();
    assert_eq!(
        (b.initial_value, b.left_side.as_str(), b.right_side.as_str(), b.decision_category.as_deref()),
        (0.3, "l", "r", Some("cat"))
    );
    assert_eq!(b.sides.len(), 2);
    assert_eq!(
        b.ranges.iter().map(|r| (r.id.as_str(), r.side)).collect::<Vec<_>>(),
        [("mid", None), ("l1", Some(0)), ("l2", Some(0)), ("r1", Some(1))]
    );
    assert!(b.ranges[0].on_activate.is_some() && b.ranges[1].on_activate.is_none());
    assert_eq!(b.range_at(0.0), Some(0));
    assert_eq!(b.range_at(-0.5), Some(2));
    assert_eq!(b.range_at(0.5), Some(3));
    assert_eq!(d.static_modifiers["m"], [("power_balance_weekly".to_string(), 0.01), ("political_power_factor".to_string(), -0.1)]);
}
