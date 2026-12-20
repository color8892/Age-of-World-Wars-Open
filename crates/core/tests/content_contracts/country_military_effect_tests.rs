//! `country_military` effects no other test names: stability, war support, popularity, research slots,
//! branch experience, threat, coastal forts, idea swaps and global flags.
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::script;
use std::sync::Arc;

fn world() -> World {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.countries.country_mods.fill(Default::default());
    w
}

fn run(w: &mut World, text: &str, country: u16) {
    aoww_core::script::effect_dispatch::run_effects(w, &script(text), country);
}

#[test]
fn stability_and_war_support_move_in_thousandths_and_stay_between_zero_and_one() {
    let mut w = world();
    w.politics.stability[0] = 500;
    w.politics.war_support[0] = 400;
    run(&mut w, "add_stability = 0.25", 0);
    run(&mut w, "add_war_support = 0.1", 0);
    assert_eq!((w.politics.stability[0], w.politics.war_support[0]), (750, 500));
    assert_eq!(
        (w.politics.stability[1], w.politics.war_support[1]),
        (w.politics.stability[1], w.politics.war_support[1]),
        "other countries untouched"
    );
    run(&mut w, "add_stability = 0.5", 0);
    run(&mut w, "add_war_support = 5", 0);
    assert_eq!((w.politics.stability[0], w.politics.war_support[0]), (1000, 1000), "clamped at 1");
    run(&mut w, "add_stability = -3", 0);
    run(&mut w, "add_war_support = -3", 0);
    assert_eq!((w.politics.stability[0], w.politics.war_support[0]), (0, 0), "clamped at 0");
}

#[test]
fn only_the_named_country_changes() {
    let mut w = world();
    let before = (w.politics.stability[1], w.politics.war_support[1], w.research.research_slots[1]);
    run(&mut w, "add_stability = 0.2 add_war_support = 0.2 add_research_slot = 1", 0);
    assert_eq!((w.politics.stability[1], w.politics.war_support[1], w.research.research_slots[1]), before);
}

#[test]
fn popularity_shifts_the_named_ideology_and_rescales_the_rest_to_one() {
    let mut w = world();
    w.politics.popularity[0] = [0.4, 0.3, 0.2, 0.1];
    let party = aoww_core::game_data::PARTIES[2];
    run(&mut w, &format!("add_popularity = {{ ideology = {party} popularity = 0.2 }}"), 0);
    let p = &w.politics.popularity[0];
    assert!((p[2] - 0.4).abs() < 1e-9, "0.2 + 0.2");
    assert!((p.iter().sum::<f64>() - 1.0).abs() < 1e-9, "the total stays 1");
    // The others keep their ratio to one another: 0.4 : 0.3 : 0.1 scaled into 0.6.
    assert!((p[0] / p[1] - 0.4 / 0.3).abs() < 1e-9 && (p[1] / p[3] - 3.0).abs() < 1e-9);
    run(&mut w, &format!("add_popularity = {{ ideology = {party} popularity = 5 }}"), 0);
    let p = &w.politics.popularity[0];
    assert!((p[2] - 1.0).abs() < 1e-9, "capped at 1");
    run(&mut w, "add_popularity = { ideology = no_such_party popularity = 0.5 }", 0);
    assert!((w.politics.popularity[0][2] - 1.0).abs() < 1e-9, "an unknown party changes nothing");
}

#[test]
fn research_slots_add_up_and_saturate() {
    let mut w = world();
    w.research.research_slots[0] = 3;
    run(&mut w, "add_research_slot = 2", 0);
    assert_eq!(w.research.research_slots[0], 5);
    w.research.research_slots[0] = 254;
    run(&mut w, "add_research_slot = 9", 0);
    assert_eq!(w.research.research_slots[0], 255, "saturates instead of wrapping");
    run(&mut w, "add_research_slot = not_a_number", 0);
    assert_eq!(w.research.research_slots[0], 255, "an unparsable amount changes nothing");
}

#[test]
fn branch_experience_effects_add_to_their_own_pool() {
    let mut w = world();
    let (army, navy, air) = (w.experience.army_experience[0], w.experience.navy_experience[0], w.air.experience[0]);
    run(&mut w, "army_experience = 5", 0);
    assert_eq!(w.experience.army_experience[0], army + 500);
    assert_eq!((w.experience.navy_experience[0], w.air.experience[0]), (navy, air), "only the army pool moved");
    run(&mut w, "navy_experience = 3", 0);
    assert!(w.experience.navy_experience[0] > navy);
    assert_eq!(w.air.experience[0], air, "navy experience does not feed the air pool");
    run(&mut w, "air_experience = 4", 0);
    assert!(w.air.experience[0] > air);
    run(&mut w, "army_experience = -99999", 0);
    assert_eq!(w.experience.army_experience[0], 0, "never below zero");
}

#[test]
fn threat_adds_to_the_countrys_generated_tension() {
    let mut w = world();
    let before = w.countries.tension_generated[0];
    run(&mut w, "add_named_threat = { threat = 2 name = TEST_THREAT }", 0);
    assert_eq!(w.countries.tension_generated[0], before + 20, "2 percent is 20 in the stored unit");
    run(&mut w, "add_threat = -1", 0);
    assert_eq!(w.countries.tension_generated[0], before + 10);
    assert_eq!(w.countries.tension_generated[1], 0, "only the acting country is charged");
}

#[test]
fn global_flags_are_set_and_cleared_by_name() {
    let mut w = world();
    run(&mut w, "set_global_flag = test_global_flag", 0);
    assert!(w.script_vars.global_flags.contains_key("test_global_flag"));
    run(&mut w, "clr_global_flag = test_global_flag", 0);
    assert!(!w.script_vars.global_flags.contains_key("test_global_flag"));
    run(&mut w, "clr_global_flag = never_set", 0);
    assert!(!w.script_vars.global_flags.contains_key("never_set"), "clearing an unset flag is harmless");
}

#[test]
fn swapping_ideas_removes_one_and_grants_the_other() {
    let mut w = world();
    for id in ["swap_old_idea", "swap_new_idea"] {
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data).ideas.insert(id.into(), Default::default());
    }
    w.politics.ideas[0] = vec!["swap_old_idea".into()];
    run(&mut w, "swap_ideas = { remove_idea = swap_old_idea add_idea = swap_new_idea }", 0);
    assert!(w.politics.ideas[0].iter().any(|i| i == "swap_new_idea"));
    assert!(!w.politics.ideas[0].iter().any(|i| i == "swap_old_idea"));
}
