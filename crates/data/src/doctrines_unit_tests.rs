use super::*;

#[test]
fn doctrine_base_effects_exclude_unearned_milestones() {
    let (block, _) = pdx::parse(
        "test = { folder = land planning_speed = 0.2 modifiers = { max_planning = 0.1 } milestones = { { planning_speed = 0.1 army_attack_factor = 0.5 } { planning_speed = 0.2 } } }",
    );
    let mut data = DoctrineData::default();
    parse_nodes(&block, &mut data);
    let mods = &data.nodes["test"].modifiers;
    assert_eq!(mods["planning_speed"], 0.2);
    assert_eq!(mods["max_planning"], 0.1);
    assert!(!mods.contains_key("army_attack_factor"));
}

#[test]
fn subdoctrine_rewards_do_not_leak_into_base_unit_stats() {
    let (block, _) = pdx::parse(
        "sub = { track = infantry xp_cost = 100 xp_type = army category_all_infantry = { breakthrough = 0.1 } rewards = { first = { mastery = 60 category_all_infantry = { breakthrough = 0.2 } } } }",
    );
    let mut data = DoctrineData::default();
    parse_nodes(&block, &mut data);
    let node = &data.nodes["sub"];
    assert_eq!(node.track, "infantry");
    assert_eq!(node.rewards[0].mastery, 60_000);
    assert_eq!(node.sub_unit_modifiers["category_all_infantry"].breakthrough, 0.1);
    assert_eq!(node.rewards[0].sub_unit_modifiers["category_all_infantry"].breakthrough, 0.2);
}

#[test]
fn mastery_loader_preserves_tracks_active_and_subdoctrine_overrides() {
    let (block, _) = pdx::parse(
        "infantry = { active = { has_political_power = 100 } mastery = { multiplier = 2 categories = { category_all_infantry } sub_units = { cavalry } equipment = { infantry } } } mountaineers = { track = { special_forces_first special_forces_second } xp_type = army xp_cost = 60 mastery = { multiplier = 6 categories = { category_mountaineers } } }",
    );
    let mut data = DoctrineData::default();
    parse_nodes(&block, &mut data);
    let track = &data.tracks["infantry"];
    assert!(track.active.is_some());
    let rule = track.mastery.as_ref().unwrap();
    assert_eq!(rule.multiplier, 2.0);
    assert_eq!(rule.categories, vec!["category_all_infantry"]);
    assert_eq!(rule.sub_units, vec!["cavalry"]);
    assert_eq!(rule.equipment, vec!["infantry"]);
    let sub = &data.nodes["mountaineers"];
    assert!(sub.supports_track("special_forces_first") && sub.supports_track("special_forces_second"));
    assert!(!sub.supports_track("infantry"));
    assert_eq!(sub.mastery.as_ref().unwrap().categories, vec!["category_mountaineers"]);
    assert!(!data.nodes.contains_key("infantry"));
}

#[test]
fn doctrine_nodes_retain_ai_will_do_blocks() {
    let (block, _) = pdx::parse(
        "grand = { folder = land xp_cost = 100 xp_type = army ai_will_do = { base = 2 modifier = { factor = 0 is_major = no } } } sub = { track = infantry xp_cost = 100 xp_type = army ai_will_do = { base = 1 modifier = { factor = 95 original_tag = GER } } }",
    );
    let mut data = DoctrineData::default();
    parse_nodes(&block, &mut data);
    assert!(data.nodes["grand"].ai_will_do.as_ref().is_some_and(|s| s.get("base").and_then(|v| v.as_f64()) == Some(2.0)));
    assert!(data.nodes["sub"].ai_will_do.as_ref().is_some_and(|s| s.get("base").and_then(|v| v.as_f64()) == Some(1.0)));
}
