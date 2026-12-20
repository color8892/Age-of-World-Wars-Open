//! Focused targeted GUI/AI integration: visible targets, live validation, retry/cooldown/save.
use super::{Arc, Script, TargetId, TargetedDecisionData, TargetedVerdict, has_flag, world_with, write_file};
use aoww_core::sim::NONE;
use aoww_core::sim::targeted_decision_ai::TargetedAiWeight;
use aoww_core::sim::targeted_decisions::launch_targeted;
use aoww_core::sim::{Command, CountryId, TargetedFeedback, WarMode};
use aoww_core::targeted_decision_runtime::TargetedIssue;
use aoww_core::testkit::diplomacy::tick_civil_wars;
use aoww_core::testkit::scenarios::targeted_preview;
use aoww_core::testkit::steps::make_dynamic_country;

#[test]
fn targeted_retained_offer_bypasses_creation_gates_without_revealing_hidden_targets() {
    let script = |text: &str| Script::from_block(&aoww_core::pdx::parse(text).0, &Default::default());
    let mut w = world_with(
        "cat = { d = {
        targets = { CCC }
        allowed = { always = no }
        target_root_trigger = { always = no }
        target_trigger = { always = no }
        visible = { FROM = { has_country_flag = visible_target } }
        available = { has_country_flag = qualified }
        days_mission_timeout = 10 selectable_mission = yes
        complete_effect = { FROM = { set_country_flag = completed } }
    } }",
    );
    let mut categories = aoww_core::decisions::DecisionData::default();
    categories.categories.push(aoww_core::decisions::Category {
        id: "cat".into(),
        allowed: Some(script("always = no")),
        ..Default::default()
    });
    Arc::make_mut(&mut w.st).decision_data = Arc::new(categories);
    w.script_vars.flags[1].insert("visible_target".into());
    assert!(
        aoww_core::sim::targeted_decision_frontend::targeted_offers(&mut w, 0).is_empty(),
        "creation gates still hide unmaterialized targets"
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("activate_targeted_decision = { decision = d target = BBB }"), 0);
    let offers = aoww_core::sim::targeted_decision_frontend::targeted_offers(&mut w, 0);
    assert_eq!(offers.len(), 1, "the excluded generator target CCC must stay hidden");
    assert_eq!(offers[0].target, Some(TargetId::Country(1)));
    assert_eq!(offers[0].verdict, TargetedVerdict::Rejected, "live availability still applies");
    w.script_vars.flags[0].insert("qualified".into());
    assert_eq!(aoww_core::sim::targeted_decision_frontend::targeted_offers(&mut w, 0)[0].verdict, TargetedVerdict::Allowed);
    w.script_vars.flags[1].remove("visible_target");
    assert!(
        aoww_core::sim::targeted_decision_frontend::targeted_offers(&mut w, 0).is_empty(),
        "retained targets do not bypass target visibility"
    );
    w.script_vars.flags[1].insert("visible_target".into());
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).decision_data).categories[0].visible = Some(script("unsupported_condition = yes"));
    assert!(
        aoww_core::sim::targeted_decision_frontend::targeted_offers(&mut w, 0).is_empty(),
        "unknown category visibility must not reveal a placeholder"
    );
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).decision_data).categories[0].visible = None;
    assert_eq!(
        aoww_core::sim::targeted_decision_frontend::apply_targeted_command(
            &mut w,
            &Command::Country(aoww_core::sim::CountryCommand::CompleteTargetedMission {
                owner: CountryId(0),
                category: "cat".into(),
                decision: "d".into(),
                target: TargetId::Country(1),
            })
        ),
        Some((0, TargetedFeedback::Completed))
    );
    assert!(has_flag(&w, 1, "completed"));
}

#[test]
fn targeted_offers_hide_unknown_and_invisible_gates_and_explain_no_targets() {
    let mut w = world_with(
        "cat = {
        none = { targets = { BBB } target_trigger = { FROM = { has_country_flag = open } } }
        hidden = { targets = { BBB } visible = { always = no } }
        secret = { targets = { BBB } visible = { FROM = { has_country_flag = secret } } }
        unknown = { targets = { BBB } allowed = { unsupported_condition = yes } }
        root = { targets = { BBB } target_root_trigger = { always = no } }
        invalid = { targets = { ZZZ } }
        ready = { targets = { BBB CCC } available = { has_country_flag = qualified } cost = 10 }
    }",
    );
    let offers = aoww_core::sim::targeted_decision_frontend::targeted_offers(&mut w, 0);
    assert!(offers.iter().all(|o| !["hidden", "secret", "unknown", "root"].contains(&o.decision.as_str())));
    assert_eq!(offers.iter().filter(|o| o.decision == "none").count(), 1);
    assert!(offers.iter().find(|o| o.decision == "none").unwrap().target.is_none());
    assert!(offers.iter().find(|o| o.decision == "invalid").unwrap().target.is_none());
    let ready: Vec<_> = offers.iter().filter(|o| o.decision == "ready").collect();
    assert_eq!(ready.len(), 2);
    assert!(ready.iter().all(|o| o.verdict == TargetedVerdict::Rejected));
    w.script_vars.flags[0].insert("qualified".into());
    assert_eq!(
        aoww_core::sim::targeted_decision_frontend::targeted_offers(&mut w, 0)
            .iter()
            .filter(|o| o.decision == "ready" && o.verdict == TargetedVerdict::Allowed)
            .count(),
        2
    );
}

#[test]
fn targeted_offers_use_the_backend_canonical_definition_and_never_duplicate_target_ids() {
    let mut w = world_with("cat = { d = { targets = { BBB CCC } visible = { always = no } } }");
    let data = Arc::make_mut(&mut Arc::make_mut(&mut w.st).targeted_decisions);
    let mut variant = data.records[0].clone();
    variant.visible = None;
    data.records.push(variant);
    assert!(
        aoww_core::sim::targeted_decision_frontend::targeted_offers(&mut w, 0).is_empty(),
        "a later duplicate cannot reveal the hidden canonical record"
    );
    let data = Arc::make_mut(&mut Arc::make_mut(&mut w.st).targeted_decisions);
    data.records[0].visible = None;
    let offers = aoww_core::sim::targeted_decision_frontend::targeted_offers(&mut w, 0);
    assert_eq!(offers.len(), 2, "each target has one stable control ID");
    assert!(
        offers.iter().all(|offer| offer.verdict == TargetedVerdict::Unknown),
        "duplicate publication must not silently choose a definition for execution"
    );
    assert!(launch_targeted(&mut w, 0, "cat", "d", TargetId::Country(1)).is_err());
}

#[test]
fn targeted_gui_action_revalidates_changed_qualification_and_resources() {
    let mut w = world_with("cat = { d = { targets = { BBB } available = { has_country_flag = qualified } cost = 10 } }");
    w.script_vars.flags[0].insert("qualified".into());
    let offer = aoww_core::sim::targeted_decision_frontend::targeted_offers(&mut w, 0).remove(0);
    assert_eq!(offer.verdict, TargetedVerdict::Allowed);
    let command = Command::Country(aoww_core::sim::CountryCommand::TakeTargetedDecision {
        owner: CountryId(0),
        category: offer.category,
        decision: offer.decision,
        target: offer.target.unwrap(),
    });
    w.script_vars.flags[0].remove("qualified");
    let before = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(aoww_core::sim::targeted_decision_frontend::apply_targeted_command(&mut w, &command), Some((0, TargetedFeedback::Rejected)));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    w.script_vars.flags[0].insert("qualified".into());
    w.politics.political_power[0] = 9_99;
    let before = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(aoww_core::sim::targeted_decision_frontend::apply_targeted_command(&mut w, &command), Some((0, TargetedFeedback::Rejected)));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(aoww_core::sim::targeted_decision_frontend::targeted_offers(&mut w, 0)[0].issues.contains(&TargetedIssue::InsufficientPower));
}

#[test]
fn targeted_instant_double_click_save_reload_and_two_targets_have_independent_cooldowns() {
    let mut w = world_with("cat = { d = { targets = { BBB CCC } cost = 10 days_re_enable = 3 } }");
    let command = |target| {
        Command::Country(aoww_core::sim::CountryCommand::TakeTargetedDecision {
            owner: CountryId(0),
            category: "cat".into(),
            decision: "d".into(),
            target,
        })
    };
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command(TargetId::Country(1)), command(TargetId::Country(1))]);
    assert_eq!(w.politics.political_power[0], 49_000);
    w.day = 1;
    aoww_core::testkit::steps::tick_targeted_decisions(&mut w);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command(TargetId::Country(2)), command(TargetId::Country(2))]);
    assert_eq!(w.politics.political_power[0], 48_000);
    let path = write_file(&mut w, "gui-ai-retry");
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(loaded.statecraft.targeted.uses, w.statecraft.targeted.uses);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    let _ = aoww_core::sim::world_commands::apply_commands(&mut loaded, &[command(TargetId::Country(2))]);
    assert_eq!(loaded.politics.political_power[0], 48_000);
    // Timers advance by daily updates, not by assigning an absolute day: BBB's three-day
    // cooldown ends on its third update, while CCC still has one day left.
    for _ in 0..3 {
        aoww_core::testkit::steps::tick_targeted_decisions(&mut loaded);
    }
    loaded.day = 3;
    let p = targeted_preview(&mut loaded, 0, "cat", "d").unwrap();
    assert_eq!(p.allowed_targets(), [TargetId::Country(1)]);
    loaded.day = 4;
    aoww_core::testkit::steps::tick_targeted_decisions(&mut loaded);
    assert_eq!(targeted_preview(&mut loaded, 0, "cat", "d").unwrap().allowed_targets().len(), 2);
}

#[test]
fn targeted_no_configured_cooldown_requires_retained_updates_and_negative_cost_is_free() {
    let mut w = world_with("cat = { d = { targets = { BBB CCC } cost = -10 } }");
    launch_targeted(&mut w, 0, "cat", "d", TargetId::Country(1)).unwrap();
    assert_eq!(w.politics.political_power[0], 50_000);
    assert!(launch_targeted(&mut w, 0, "cat", "d", TargetId::Country(1)).is_err());
    assert!(launch_targeted(&mut w, 0, "cat", "d", TargetId::Country(2)).is_ok());
    w.day += 1;
    assert!(launch_targeted(&mut w, 0, "cat", "d", TargetId::Country(1)).is_err(), "changing the date does not advance retained state");
    aoww_core::testkit::steps::tick_targeted_decisions(&mut w);
    assert_eq!(w.statecraft.targeted.runtime[0][0].state, 2);
    assert!(launch_targeted(&mut w, 0, "cat", "d", TargetId::Country(1)).is_err());
    aoww_core::testkit::steps::tick_targeted_decisions(&mut w);
    assert!(launch_targeted(&mut w, 0, "cat", "d", TargetId::Country(1)).is_ok());
}

#[test]
fn targeted_cancel_and_finish_cooldowns_apply_only_to_the_finished_target() {
    let mut w = world_with(
        "cat = { d = { targets = { BBB CCC } days_remove = 5 days_re_enable = 3
        cancel_trigger = { FROM = { has_country_flag = gone } } cancel_effect = { FROM = { set_country_flag = cancelled } }
        remove_effect = { FROM = { set_country_flag = finished } } } }",
    );
    for c in [1, 2] {
        launch_targeted(&mut w, 0, "cat", "d", TargetId::Country(c)).unwrap();
    }
    w.day = 2;
    w.script_vars.flags[1].insert("gone".into());
    aoww_core::testkit::steps::tick_targeted_decisions(&mut w);
    assert!(has_flag(&w, 1, "cancelled"));
    assert_eq!(w.statecraft.targeted.active[0].len(), 1);
    w.day = 5;
    for _ in 0..3 {
        aoww_core::testkit::steps::tick_targeted_decisions(&mut w);
    }
    assert!(!has_flag(&w, 2, "finished"), "the other target still has one update left");
    assert_eq!(
        targeted_preview(&mut w, 0, "cat", "d").unwrap().allowed_targets(),
        [TargetId::Country(1)],
        "the cancelled target's three-day cooldown ended on its third update"
    );
    aoww_core::testkit::steps::tick_targeted_decisions(&mut w);
    assert!(has_flag(&w, 2, "finished"));
    assert_eq!(targeted_preview(&mut w, 0, "cat", "d").unwrap().allowed_targets(), [TargetId::Country(1)]);
}

#[test]
fn targeted_state_target_gui_launch_and_save_keeps_vanilla_state_id() {
    let mut w = world_with("");
    let id = w.st.states[0].id;
    Arc::make_mut(&mut w.st).targeted_decisions = Arc::new(TargetedDecisionData::from_str(
        "fixture",
        &format!("cat = {{ s = {{ state_target = yes targets = {{ {id} }} cost = 7 days_remove = 5 }} }}"),
    ));
    let offer = aoww_core::sim::targeted_decision_frontend::targeted_offers(&mut w, 0).remove(0);
    assert_eq!(offer.target, Some(TargetId::State(id)));
    let command = Command::Country(aoww_core::sim::CountryCommand::TakeTargetedDecision {
        owner: CountryId(0),
        category: offer.category,
        decision: offer.decision,
        target: offer.target.unwrap(),
    });
    assert_eq!(
        aoww_core::sim::targeted_decision_frontend::apply_targeted_command(&mut w, &command),
        Some((0, TargetedFeedback::Started(7)))
    );
    let path = write_file(&mut w, "gui-ai-state");
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(loaded.statecraft.targeted.active[0][0].target, TargetId::State(id));
    assert_eq!(loaded.statecraft.targeted.uses, w.statecraft.targeted.uses);
}

#[test]
fn targeted_ai_weights_are_from_scoped_ordered_and_unknowns_are_explicit() {
    let mut w = world_with(
        "cat = {
        d = { targets = { BBB CCC } ai_will_do = { factor = 2 modifier = { FROM = { has_country_flag = prefer } factor = 3 add = 1 } } }
        unknown = { targets = { BBB } ai_will_do = { factor = 99 modifier = { unsupported_condition = yes factor = 0 } } }
        shape = { targets = { BBB } ai_will_do = { factor = 99 weight = 1 } }
        nonfinite = { targets = { BBB } ai_will_do = { factor = nan } }
        absent = { targets = { BBB } }
    }",
    );
    w.script_vars.flags[2].insert("prefer".into());
    assert_eq!(
        aoww_core::sim::targeted_decision_ai::targeted_ai_weight(&mut w, 0, "cat", "d", TargetId::Country(1)),
        TargetedAiWeight::Weight(2.0)
    );
    assert_eq!(
        aoww_core::sim::targeted_decision_ai::targeted_ai_weight(&mut w, 0, "cat", "d", TargetId::Country(2)),
        TargetedAiWeight::Weight(7.0)
    );
    for d in ["unknown", "shape", "nonfinite"] {
        assert!(
            matches!(
                aoww_core::sim::targeted_decision_ai::targeted_ai_weight(&mut w, 0, "cat", d, TargetId::Country(1)),
                TargetedAiWeight::Unsupported(_)
            ),
            "{d}"
        );
    }
    assert_eq!(
        aoww_core::sim::targeted_decision_ai::targeted_ai_weight(&mut w, 0, "cat", "absent", TargetId::Country(1)),
        TargetedAiWeight::Absent
    );
    assert_eq!((w.event_queue.script_from, w.event_queue.script_from_state), (NONE, usize::MAX));
}

#[test]
fn targeted_ai_only_controls_ai_countries_and_does_not_charge_twice_on_same_day() {
    let mut w = world_with("cat = { d = { targets = { BBB CCC } cost = 10 ai_will_do = { factor = 1 } } }");
    w.session.human_country = Some(0);
    w.politics.political_power = vec![50_000; 3];
    aoww_core::testkit::contracts::ai_targeted_decisions(&mut w);
    assert_eq!(w.politics.political_power, [50_000, 49_000, 49_000]);
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::testkit::contracts::ai_targeted_decisions(&mut w);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(w.statecraft.targeted.uses[0].is_empty());
    let path = write_file(&mut w, "gui-ai-day");
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    let before = aoww_core::sim::world_day::checksum(&loaded);
    aoww_core::testkit::contracts::ai_targeted_decisions(&mut loaded);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), before);
}

#[test]
fn targeted_ai_live_resources_unknown_visibility_and_zero_weights_block_launch() {
    let mut w = world_with(
        "cat = {
        no_power = { targets = { BBB } cost = 600 ai_will_do = { factor = 99 } }
        hidden = { targets = { BBB } visible = { always = no } ai_will_do = { factor = 99 } }
        zero = { targets = { BBB } ai_will_do = { factor = 0 } }
        unknown = { targets = { BBB } ai_will_do = { unsupported = yes } }
    }",
    );
    w.politics.political_power = vec![50_000; 3];
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::testkit::contracts::ai_targeted_decisions(&mut w);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

#[test]
fn targeted_ai_full_daily_simulation_is_identical_with_one_and_eight_threads() {
    let initial =
        world_with("cat = { d = { targets = { BBB CCC } cost = 2 days_remove = 2 days_re_enable = 3 ai_will_do = { factor = 1 } } }");
    let run = |threads| {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            let mut w = initial.clone();
            w.session.human_country = Some(0);
            w.politics.political_power = vec![50_000; 3];
            for _ in 0..12 {
                aoww_core::sim::world_day::step_day(&mut w);
            }
            (aoww_core::sim::world_day::checksum(&w), w.statecraft.targeted.uses, w.statecraft.targeted.active, w.politics.political_power)
        })
    };
    assert_eq!(run(1), run(8));
}

#[test]
fn targeted_ai_base_and_factor_compose_before_modifiers() {
    let mut w = world_with("cat = { d = { targets = { BBB } ai_will_do = { modifier = { add = 3 } factor = 2 base = 4 } } }");
    assert_eq!(
        aoww_core::sim::targeted_decision_ai::targeted_ai_weight(&mut w, 0, "cat", "d", TargetId::Country(1)),
        TargetedAiWeight::Weight(11.0)
    );
}

#[test]
fn targeted_ai_refuses_overflow_and_non_assignment_weight_operators() {
    let mut w = world_with(
        "cat = {
        overflow = { targets = { BBB } ai_will_do = { base = 1e308 factor = 1e308 } }
        comparison = { targets = { BBB } ai_will_do = { factor > 2 } }
        modifier = { targets = { BBB } ai_will_do = { modifier = { add > 2 } } }
    }",
    );
    for d in ["overflow", "comparison", "modifier"] {
        assert!(
            matches!(
                aoww_core::sim::targeted_decision_ai::targeted_ai_weight(&mut w, 0, "cat", d, TargetId::Country(1)),
                TargetedAiWeight::Unsupported(_)
            ),
            "{d}"
        );
    }
}

#[test]
fn targeted_dynamic_tag_retire_reuse_and_reload_clear_owned_and_external_cooldowns() {
    let data = aoww_core::testkit::grid_data(18, 6, &["AAA", "BBB", "D01"], 2, 20);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 6, 0)), &data, WarMode::None, 1.0);
    Arc::make_mut(&mut w.st).targeted_decisions = Arc::new(TargetedDecisionData::from_str(
        "fixture",
        "cat = { d = { targets = { BBB D01 } cost = 10 days_re_enable = 10 ai_will_do = { factor = 1 } } }",
    ));
    for controller in &mut w.controller {
        if *controller == 2 {
            *controller = aoww_types::CountryId(0);
        }
    }
    for owner in &mut w.state_owner {
        if *owner == 2 {
            *owner = aoww_types::CountryId(0);
        }
    }
    w.divisions.retain(|d| d.owner != 2);
    w.alive[2] = false;
    make_dynamic_country(&mut w, 2, 0, Some(0));
    w.politics.political_power = vec![50_000; 3];
    launch_targeted(&mut w, 2, "cat", "d", TargetId::Country(1)).unwrap();
    launch_targeted(&mut w, 0, "cat", "d", TargetId::Country(2)).unwrap();
    launch_targeted(&mut w, 0, "cat", "d", TargetId::Country(1)).unwrap();
    let unaffected = w.statecraft.targeted.uses[0][1].clone();
    assert_eq!(w.statecraft.targeted.runtime[2][0].state, 1);
    assert_eq!(w.statecraft.targeted.runtime[2][0].timer, Some(1));
    w.alive[2] = false;
    tick_civil_wars(&mut w);
    assert_eq!(w.countries.dynamic_original[2], NONE);
    assert!(w.statecraft.targeted.uses[2].is_empty());
    assert_eq!(w.statecraft.targeted.uses[0].as_slice(), std::slice::from_ref(&unaffected));
    make_dynamic_country(&mut w, 2, 1, Some(1));
    w.politics.political_power[2] = 50_000;
    assert!(w.statecraft.targeted.uses[2].is_empty());
    let path = write_file(&mut w, "dynamic-reuse-ledger");
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(loaded.statecraft.targeted.uses[0], [unaffected]);
    assert!(loaded.statecraft.targeted.uses[2].is_empty());
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    launch_targeted(&mut loaded, 2, "cat", "d", TargetId::Country(1)).unwrap();
    launch_targeted(&mut loaded, 0, "cat", "d", TargetId::Country(2)).unwrap();
    assert!(launch_targeted(&mut loaded, 0, "cat", "d", TargetId::Country(1)).is_err(), "unrelated cooldown survives");
}
