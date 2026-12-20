use super::*;
fn fixture(label: &str) -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!(
        "aoww-peace-{label}-{}-{nonce}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&root).unwrap();
    root
}

#[test]
fn peace_cost_loader_preserves_schema_and_sorted_file_overrides() {
    let root = fixture("schema");
    // Create the later file first: filesystem iteration order cannot choose the winner.
    std::fs::write(
        root.join("20_override.txt"),
        r#"peace_action_modifiers = {
            custom = { peace_action_type = { puppet strange_action } category = changed
                faction_modifier = yes enable = { ROOT.FROM.FROM.FROM = { mystery_trigger = yes } } cost_multiplier = 1.7 }
        }"#,
    )
    .unwrap();
    std::fs::write(
        root.join("00_base.txt"),
        r#"peace_action_modifiers = {
            custom = { peace_action_type = take_states enable = { always = yes } cost_multiplier = .25 }
            untouched = { peace_action_type = take_state category = original faction_modifier = no cost_multiplier = .9 }
        }"#,
    )
    .unwrap();
    let mut rules = PeaceRules::default();
    assert!(rules.cost_modifiers.is_empty());
    rules.load_cost_modifiers(&root).unwrap();
    let custom = &rules.cost_modifiers["custom"];
    assert_eq!(custom.actions, vec!["puppet", "strange_action"]);
    assert_eq!(custom.category.as_deref(), Some("changed"));
    assert!(custom.faction);
    assert!(
        custom
            .enable
            .as_ref()
            .unwrap()
            .get("ROOT.FROM.FROM.FROM")
            .and_then(pdx::ScriptValue::as_block)
            .unwrap()
            .get("mystery_trigger")
            .is_some()
    );
    assert_eq!(custom.multiplier, 1.7);
    assert_eq!(rules.modifiers["custom"], 1.7);
    assert_eq!(rules.cost_modifiers["untouched"].actions, vec!["take_state"]);
    assert!(rules.cost_modifiers["untouched"].enable.is_none());
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn peace_and_faction_loaders_reject_malformed_schema_and_preserve_reference_ids() {
    let root = fixture("invalid");
    for body in [
        "peace_action_type = take_states cost_multiplier = 0",
        "peace_action_type = take_states cost_multiplier = -1",
        "peace_action_type = take_states cost_multiplier = NaN",
        "peace_action_type = take_states cost_multiplier = inf",
        "peace_action_type = take_states cost_multiplier = nope",
        "peace_action_type = take_states cost_multiplier = 1 cost_multiplier = 2",
        "peace_action_type = take_states peace_action_type = puppet cost_multiplier = 1",
        "peace_action_type = { take_states take_states } cost_multiplier = 1",
        "peace_action_type = { nested = take_states } cost_multiplier = 1",
        "peace_action_type = {} cost_multiplier = 1",
        "cost_multiplier = 1",
        "peace_action_type = take_states cost_multiplier = 1 enable = yes",
        "peace_action_type = take_states cost_multiplier = 1 category = {}",
        "peace_action_type = take_states cost_multiplier = 1 faction_modifier = maybe",
        "peace_action_type = take_states cost_multiplier = 1 unexpected = yes",
    ] {
        std::fs::write(root.join("cost.txt"), format!("peace_action_modifiers = {{ bad = {{ {body} }} }}")).unwrap();
        assert!(PeaceRules::default().load_cost_modifiers(&root).is_err(), "accepted {body}");
    }
    for source in
        ["wrong_root = {}", "peace_action_modifiers = yes", "peace_action_modifiers = { bad = yes }", "peace_action_modifiers = {"]
    {
        std::fs::write(root.join("cost.txt"), source).unwrap();
        assert!(PeaceRules::default().load_cost_modifiers(&root).is_err(), "accepted {source}");
    }
    let faction_dir = root.join("common/factions/rules");
    std::fs::create_dir_all(&faction_dir).unwrap();
    std::fs::write(faction_dir.join("rules.txt"), "scalar = { type = peace_conference_rules peace_action_modifiers = unknown_id } list = { type = peace_conference_rules peace_action_modifiers = { a b } }").unwrap();
    let factions = crate::faction_rules::load(&root).unwrap();
    assert_eq!(factions.rules["scalar"].peace_action_modifiers, vec!["unknown_id"]);
    assert_eq!(factions.rules["list"].peace_action_modifiers, vec!["a", "b"]);
    for body in [
        "peace_action_modifiers = { a a }",
        "peace_action_modifiers = { a nested = b }",
        "peace_action_modifiers = {}",
        "peace_action_modifiers = a peace_action_modifiers = b",
    ] {
        std::fs::write(faction_dir.join("rules.txt"), format!("bad = {{ type = peace_conference_rules {body} }}")).unwrap();
        assert!(crate::faction_rules::load(&root).is_err(), "accepted {body}");
    }
    std::fs::write(faction_dir.join("rules.txt"), "bad = { type = joining_rules peace_action_modifiers = a }").unwrap();
    assert!(crate::faction_rules::load(&root).is_err());
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn native_peace_rules_and_faction_references_are_loaded_and_validated() {
    let root = crate::pdx::test_game_dir().expect("installed game data required");
    let r = PeaceRules::load(&root).expect("vanilla peace rules");
    assert_eq!(r.distribution, vec![0.2; 5]);
    assert_eq!(r.refunds, vec![1., 0.92, 0.84, 0.76]);
    assert_eq!(r.value("STATE_VALUE_BASE"), 10.);
    assert_eq!(r.modifiers["generic_is_core"], 0.25);
    assert_eq!(r.cost_modifiers["defensive_war_take_state"].actions, vec!["take_state"]);
    assert_eq!(r.cost_modifiers["FRA_retake_french_territory_modifier"].multiplier, 0.25);
    assert!(r.cost_modifiers["generic_is_core"].enable.as_ref().unwrap().get("OR").and_then(pdx::ScriptValue::as_block).is_some());
    assert_eq!(r.cost_modifiers["generic_is_core"].category.as_deref(), Some("is_core"));
    let factions = crate::faction_rules::load(&root).unwrap();
    let rule = &factions.rules["faction_peace_rule_puppeting_focus"];
    assert_eq!(rule.kind, "peace_conference_rules");
    assert_eq!(rule.peace_action_modifiers, vec!["faction_rule_modifier_encourage_puppet"]);
    assert!(r.cost_modifiers[&rule.peace_action_modifiers[0]].faction);
    for (id, modifier) in &r.cost_modifiers {
        assert_eq!(r.modifiers[id], modifier.multiplier);
    }
}
