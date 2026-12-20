use aoww_core::characters::{load, register_ideas, select_active_instance};
use aoww_core::pdx;
use std::collections::HashSet;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn real_targeted_modifier_sources_retain_idea_and_trait_rows() {
    let Some(game_dir) = aoww_core::testkit::game_dir() else { return };
    let ideas = aoww_core::ideas_data::load(&game_dir.join("common/ideas"));
    let hun = &ideas.ideas["CZE_trade_agreement_HUN"].targeted_modifiers;
    let aus = &ideas.ideas["CZE_trade_agreement_AUS"].targeted_modifiers;
    assert_eq!(hun.len(), 1);
    assert_eq!(hun[0].block.get("tag").and_then(pdx::ScriptValue::as_str), Some("HUN"));
    assert_eq!(aus.len(), 1);
    assert_eq!(aus[0].block.get("tag").and_then(pdx::ScriptValue::as_str), Some("AUS"));

    let (_, traits) = load(&game_dir, &HashSet::new());
    let exile = &traits.targeted_modifiers["austrian_exile"];
    assert_eq!(exile.len(), 1);
    assert_eq!(exile[0].block.get("tag").and_then(pdx::ScriptValue::as_str), Some("AUS"));
    assert!(matches!(exile[0].block.get("attack_bonus_against"), Some(pdx::ScriptValue::OriginalScalar(value)) if value == "0.1"));
}

#[test]
fn instance_selection_follows_dlc_gates_and_falls_back_to_the_outer_block() {
    let dlcs: HashSet<String> = ["Man the Guns".to_owned()].into();
    let src = r#"c = {
	instance = { allowed = { has_dlc = "Other" } name = a }
	instance = { allowed = { has_dlc = "Man the Guns" } name = b }
}
d = { instance = { allowed = { original_tag = GER } name = x } name = outer }
e = { name = plain }"#;
    let (root, _) = pdx::parse(src);
    let get = |k: &str| root.items.iter().find(|i| i.key == Some(k)).and_then(|i| i.value.as_block()).unwrap();
    assert_eq!(select_active_instance(get("c"), &dlcs).unwrap().get_str("name"), Some("b"));
    // No gate decidable: keep the character (outer block) instead of dropping it.
    assert_eq!(select_active_instance(get("d"), &dlcs).unwrap().get_str("name"), Some("outer"));
    assert_eq!(select_active_instance(get("e"), &dlcs).unwrap().get_str("name"), Some("plain"));
}

/// The advisor's trait modifiers come from the trait tables — which sit
/// inside a top-level `leader_traits` block, not at the file root.
#[test]
fn trait_tables_inside_leader_traits_feed_the_idea() {
    // A throwaway data dir under the (git-ignored) target directory; the
    // system temp dir rejected fresh writes on this machine. Unit tests
    // run with the package root as the working directory.
    let dir = std::path::Path::new("target").join(format!("char_test_{}", std::process::id()));
    let chars = dir.join("common/characters");
    let leaders = dir.join("common/country_leader");
    std::fs::create_dir_all(&chars).unwrap();
    std::fs::create_dir_all(&leaders).unwrap();
    std::fs::write(
        chars.join("GER.txt"),
        r#"characters = {
	GER_test_chief = {
		name = GER_test_chief
		advisor = {
			slot = army_chief
			idea_token = test_chief
			allowed = { original_tag = GER }
			traits = { test_offensive_2 }
			cost = 100
		}
	}
}"#,
    )
    .unwrap();
    std::fs::write(
        leaders.join("00_traits.txt"),
        r#"@chief_xp = 0.30

leader_traits = {
	test_offensive_2 = {
		sprite = 7
		army_attack_factor = 0.1
		experience_gain_army = @chief_xp
		targeted_modifier = { tag = HUN attack_bonus_against = 0.350000000123 }
		targeted_modifier = { tag = AUS attack_bonus_against = @chief_xp }
	}
}"#,
    )
    .unwrap();
    std::fs::write(
        leaders.join("01_replaced_targeted.txt"),
        "leader_traits = { test_empty = { targeted_modifier = { tag = HUN attack_bonus_against = 0.2 } } }",
    )
    .unwrap();
    std::fs::write(leaders.join("02_replacement_without_targeted.txt"), "leader_traits = { test_empty = { army_attack_factor = 0.2 } }")
        .unwrap();

    let (data, traits) = load(&dir, &HashSet::new());
    let (_c, a) = data.advisor("test_chief").expect("the advisor is registered by token");
    assert_eq!(a.traits, vec!["test_offensive_2".to_owned()]);
    assert_eq!(a.cost, 100);
    // The trait's modifier reaches the idea and the @constant resolves.
    // Structural keys like `sprite` ride along harmlessly: the effect
    // computation ignores unknown keys (`modifiers::compute`) and the UI
    // looks up known ones.
    let mut ideas = aoww_core::ideas_data::IdeaData::default();
    register_ideas(&data, &traits, &mut ideas);
    let mods = &ideas.ideas["test_chief"].modifiers;
    assert_eq!(mods.get("army_attack_factor"), Some(&0.1));
    assert_eq!(mods.get("experience_gain_army"), Some(&0.3));
    let targeted = &traits.targeted_modifiers["test_offensive_2"];
    assert_eq!(targeted.len(), 2);
    assert_eq!(targeted.iter().map(|row| row.ordinal).collect::<Vec<_>>(), vec![0, 1]);
    assert_eq!(targeted[0].source_file, "common/country_leader/00_traits.txt");
    assert!(matches!(targeted[0].block.get("attack_bonus_against"), Some(pdx::ScriptValue::OriginalScalar(v)) if v == "0.350000000123"));
    assert!(matches!(targeted[1].block.get("attack_bonus_against"), Some(pdx::ScriptValue::OriginalScalar(v)) if v == "@chief_xp"));
    assert_eq!(targeted[1].constants.get("@chief_xp").map(String::as_str), Some("0.30"));
    assert!(traits.targeted_modifiers["test_empty"].is_empty(), "a later definition with no rows replaces prior targeted rows");
    assert!(!traits.traits.is_empty(), "leader_traits wrapper is parsed");
    std::fs::remove_dir_all(&dir).ok();
}
