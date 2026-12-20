use aoww_core::intelligence::{
    IntelData, IntelNetworkRules, load, operative_modifier_prefix, operative_modifier_supported, read_extra_outcome,
    read_operation_visible, read_operative_traits,
};
use aoww_core::pdx;
use std::collections::HashMap;

#[test]
fn extra_outcome_preserves_repeated_weights_and_rejects_malformed_fields() {
    let (block, errors) = pdx::parse(
        "outcome_extra_execute = { random_list = { 33 = { ROOT = { random_list = { 25 = { add_intel = { target = FROM army_intel = 10 } } 25 = {} } } } 67 = {} } }",
    );
    assert!(errors.is_empty());
    let tree = read_extra_outcome(&block, "test").unwrap().unwrap();
    let list = tree.items[0].value.as_block().unwrap();
    assert_eq!(list.items.iter().map(|i| i.key.as_deref()).collect::<Vec<_>>(), vec![Some("33"), Some("67")]);
    let root = list.items[0].value.as_block().unwrap().items[0].value.as_block().unwrap();
    assert_eq!(root.items[0].value.as_block().unwrap().items.len(), 2);
    for source in ["outcome_extra_execute = yes", "outcome_extra_execute = {} outcome_extra_execute = {}"] {
        let (b, _) = pdx::parse(source);
        assert!(read_extra_outcome(&b, "bad").is_err());
    }
}

#[test]
fn operation_visible_loader_only_absent_definition_uses_default() {
    let (absent, errors) = pdx::parse("network_strength = 40");
    assert!(errors.is_empty());
    assert!(read_operation_visible(&absent, "operation_test").unwrap().is_none());
    for (text, expected_len) in [("visible = {}", 0), ("visible = { unsupported_display = yes }", 1)] {
        let (block, errors) = pdx::parse(text);
        assert!(errors.is_empty());
        assert_eq!(read_operation_visible(&block, "operation_test").unwrap().unwrap().items.len(), expected_len);
    }
    for text in ["visible = yes", "visible = 25", "visible = { always = yes } visible = { always = no }", "visible = no visible = {}"] {
        let (block, errors) = pdx::parse(text);
        assert!(errors.is_empty());
        assert!(read_operation_visible(&block, "operation_test").is_err(), "present malformed visibility must not fall back: {text}");
    }
}

#[test]
fn geographic_network_rules_keep_native_overrides_and_reject_bad_present_values() {
    let mut sections = HashMap::new();
    let mut values = HashMap::new();
    values.insert("OPERATIVE_BASE_INTEL_NETWORK_GAIN".into(), "0.75".into());
    values.insert("INTEL_NETWORK_GAIN_RATE_ON_WRONG_CONTROLLER".into(), "-12".into());
    values.insert("OPERATIVE_MAX_INTEL_NETWORK_GAIN".into(), "-2".into());
    sections.insert("NOPERATIVES".into(), values);
    let rules = IntelNetworkRules::from_sections(&sections).unwrap();
    assert_eq!(rules.number("OPERATIVE_BASE_INTEL_NETWORK_GAIN"), 0.75);
    assert_eq!(rules.number("INTEL_NETWORK_GAIN_RATE_ON_WRONG_CONTROLLER"), -12.0);
    assert_eq!(rules.number("OPERATIVE_MAX_INTEL_NETWORK_GAIN"), -2.0);
    for raw in ["NaN", "variable", "-1"] {
        sections.get_mut("NOPERATIVES").unwrap().insert("OPERATIVE_BASE_INTEL_NETWORK_GAIN".into(), raw.into());
        assert!(IntelNetworkRules::from_sections(&sections).is_err());
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn native_network_rules_and_operation_token_categories_and_negative_gates_load() {
    let dir = aoww_core::testkit::game_dir().expect("native intelligence sources");
    let data = load(&dir).unwrap();
    assert_eq!(data.network_rules.number("OPERATIVE_BASE_INTEL_NETWORK_GAIN"), 0.4);
    assert_eq!(data.network_rules.number("INTEL_NETWORK_GAIN_DECAY_PER_STEP_FACTOR"), 0.5);
    assert_eq!(data.network_rules.number("INTEL_NETWORK_MIN_VP_TO_TARGET"), 15.0);
    for (id, category, gain) in [
        ("token_army", aoww_core::intel_visibility::IntelCategory::Army, 10.0),
        ("token_civilian", aoww_core::intel_visibility::IntelCategory::Civilian, 10.0),
        ("token_navy", aoww_core::intel_visibility::IntelCategory::Navy, 10.0),
        ("token_airforce", aoww_core::intel_visibility::IntelCategory::Air, 10.0),
        ("token_resistance_contacts", aoww_core::intel_visibility::IntelCategory::Army, 5.0),
    ] {
        assert_eq!((data.token_defs[id].category, data.token_defs[id].intel_gain), (Some(category), gain));
    }
    assert_eq!(
        data.visibility.sources.token_maximums, data.visibility.country_maximums,
        "native empty token maximums inherit country caps"
    );
    let army = &data.operations[data.operation_index["operation_infiltrate_armed_forces_army"]];
    assert_eq!(army.forbidden_tokens, ["token_army"]);
}

#[test]
fn operative_traits_preserve_supported_and_unsupported_modifiers() {
    let (root, _) = pdx::parse(
        "leader_traits = { operative_test = { type = operative modifier = { operation_infiltrate_risk = -0.25 operation_infiltrate_outcome = 0.25 unknown_effect = { value = 1 } operation_rescue_operative_risk = NaN } } land_only = { type = corps_commander modifier = { attack = 1 } } }",
    );
    let mut data = IntelData::default();
    read_operative_traits(&root, &mut data).unwrap();
    assert_eq!(data.operative_traits.len(), 1);
    let def = &data.operative_traits["operative_test"];
    assert_eq!(def.modifiers["operation_infiltrate_risk"], -0.25);
    assert_eq!(def.unsupported, ["operation_rescue_operative_risk", "unknown_effect"]);
    let diagnostics = data.operative_trait_diagnostics(&["operative_test".into(), "unknown_trait".into()]);
    assert!(diagnostics.iter().any(|s| s == "unknown operative trait: unknown_trait"));
    assert!(diagnostics.iter().any(|s| s.contains("unknown_effect")));
    assert_eq!(operative_modifier_prefix("operation_unknown"), None);
    assert!(operative_modifier_supported("operation_rescue_operative_cost"));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn reads_the_installed_intel_data() {
    let Some(dir) = aoww_core::testkit::game_dir() else { return };
    let data = load(&dir).unwrap();
    assert_eq!(data.operative_traits["operative_seducer"].modifiers["operation_infiltrate_risk"], -0.25);
    assert_eq!(data.operative_traits["operative_escape_artist"].modifiers["operation_rescue_operative_risk"], -0.1);
    assert!(
        !data
            .operative_trait_diagnostics(&["operative_escape_artist".into()])
            .iter()
            .any(|s| s.contains("operation_rescue_operative_cost"))
    );
    assert_eq!(data.agencies.len(), 70, "the game ships 70 agency identities");
    // Germany's default agency resolves by tag.
    let abwehr = data.agency_for("GER").expect("a default agency for GER");
    assert_eq!(abwehr.names.first().map(String::as_str), Some("Abwehr"), "1936 Germany has the Abwehr, not the Stasi");
    // The operative-slot upgrade exists and grants one slot per level.
    let slot = data.upgrade("upgrade_training_centers").expect("the training upgrade");
    assert_eq!(slot.slots_after(1), 1, "one level, one extra slot");
    assert_eq!(slot.slots_after(0), 0);
    let department = data.upgrade("upgrade_form_department").unwrap();
    assert_eq!(department.level_modifiers[0]["decryption_power"], 25.0);
    assert_eq!(department.level_modifiers[0]["crypto_strength"], 1.0);
    let boost_power = data.upgrade("upgrade_decryption_boost").unwrap();
    assert_eq!(boost_power.level_modifiers.iter().map(|m| m["decryption_power"]).collect::<Vec<_>>(), vec![25.0, 10.0]);
    assert_eq!(data.active_cipher_modifiers["defense_bonus_against"], 0.15);
    // The resistance operation chain, with its gate and its grant.
    let contacts = data.operation("operation_make_resistance_contacts").expect("the contacts operation");
    assert_eq!((contacts.operatives, contacts.network_strength, contacts.days), (2, 40, 60));
    assert!(contacts.required_tokens.is_empty(), "the first link needs no token");
    let boost = data.operation("operation_boost_resistance").expect("the boost operation");
    assert_eq!((boost.operatives, boost.days), (2, 50));
    assert!((boost.risk_chance - 0.2).abs() < 1e-6, "the data's risk_chance is read");
    assert!(boost.required_tokens.iter().any(|t| t == "token_resistance_contacts"), "it is gated on the contacts token");
    assert!(boost.awarded_tokens.is_empty(), "it grants no further token");
}
