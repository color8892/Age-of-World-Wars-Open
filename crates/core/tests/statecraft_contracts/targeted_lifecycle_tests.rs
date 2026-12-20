//! The daily targeted decision lifecycle (docs/country.md#targeted-lifecycle-rule): states
//! available → active → cooldown, timers in whole days, the fixed callback order and the
//! callback scopes, and save/continue equivalence.
use aoww_core::sim::targeted_decisions::launch_targeted;
use aoww_core::sim::targeted_decisions::with_from;
use aoww_core::sim::targeted_runtime_step::advance_targeted_runtime;
use aoww_core::sim::targeted_runtime_step::select_targeted;
use aoww_core::sim::targeted_runtime_step::targeted_available;
use aoww_core::sim::{Command, CountryId, NONE, WarMode};
use aoww_core::targeted_decision_data::TargetedDecisionData;
use aoww_core::targeted_decision_runtime::TargetScope;
use aoww_core::testkit::contracts::selected_targeted_instances;
use aoww_core::testkit::contracts::targeted_runtime_failure;
use aoww_core::testkit::decision_trace::events;
use aoww_core::testkit::script;
use aoww_core::testkit::steps::country_starting_compliance_raw;
use aoww_core::{sim::World, targeted_decision_candidates::TargetId};
use aoww_sim_politics::targeted_decision_runtime::TargetedFinishKind;
use std::sync::Arc;
fn world(src: &str) -> World {
    events();
    let data = aoww_core::testkit::grid_data(18, 6, &["AAA", "BBB", "CCC"], 2, 20);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 6, 0)), &data, WarMode::None, 1.0);
    let st = Arc::get_mut(&mut w.st).unwrap();
    st.targeted_decisions = Arc::new(TargetedDecisionData::from_str("lifecycle.txt", src));
    Arc::make_mut(&mut st.defines).decision_runtime.interface_days = Some(13);
    w
}
fn one(body: &str) -> World {
    world(&format!("cat = {{ d = {{ targets = {{ BBB }} {body} }} }}"))
}
fn seed(w: &mut World, name: &str, state: u8, timer: i32) {
    aoww_core::testkit::seed_targeted_runtime(w, 0, "cat", name, TargetId::Country(1), state, timer);
}
fn row(w: &World) -> &aoww_core::sim::TargetedRuntimeInstance {
    named(w, 0, "d")
}
fn named<'w>(w: &'w World, owner: u16, name: &str) -> &'w aoww_core::sim::TargetedRuntimeInstance {
    aoww_core::sim::targeted_runtime_state::targeted_runtime_instance(w, CountryId(owner), "cat", name, TargetId::Country(1)).unwrap()
}
fn select(w: &mut World) -> Result<i32, String> {
    let (id, record) = aoww_core::testkit::contracts::targeted_definition(w, "cat", "d")?;
    select_targeted(w, CountryId(0), id, TargetId::Country(1), &record)
}
fn encode(w: &mut World) -> Vec<u8> {
    let mut b = aoww_core::save::Bin::writer();
    b.header(&mut aoww_core::testkit::steps::save_header(w));
    aoww_core::testkit::steps::state_all(w, &mut b);
    b.written().expect("complete current-format save")
}
fn day(w: &mut World) {
    w.day += 1;
    advance_targeted_runtime(w);
}

#[test]
fn manual_callback_observes_available_state_old_timer_and_country_from() {
    let mut w = one("days_remove = 4 complete_effect = { FROM = { set_country_flag = completed } }");
    seed(&mut w, "d", 0, -17);
    assert_eq!(select(&mut w), Ok(4));
    let e = events();
    assert_eq!(e.len(), 1);
    assert_eq!((e[0].phase, e[0].timer, e[0].kind), (0, Some(-17), TargetedFinishKind::Complete));
    assert_eq!((e[0].from_country, e[0].from_state), (1, usize::MAX));
    assert!(w.script_vars.flags[1].contains("completed"));
    assert_eq!((row(&w).state, row(&w).timer), (1, Some(4)));
    assert_eq!((w.event_queue.script_from, w.event_queue.script_from_state), (NONE, usize::MAX));
}

#[test]
fn state_target_callback_observes_state_frame_and_restores_prior_frame() {
    let mut w = world("cat = { d = { state_target = yes complete_effect = { set_country_flag = done } } }");
    let target = TargetId::State(w.st.states[0].id);
    aoww_core::testkit::seed_targeted_runtime(&mut w, 0, "cat", "d", target, 0, 12);
    w.event_queue.script_from = 2;
    let (id, record) = aoww_core::testkit::contracts::targeted_definition(&w, "cat", "d").unwrap();
    select_targeted(&mut w, CountryId(0), id, target, &record).unwrap();
    let e = events();
    assert_eq!((e[0].phase, e[0].timer, e[0].from_country, e[0].from_state), (0, Some(12), NONE, 0));
    assert_eq!((w.event_queue.script_from, w.event_queue.script_from_state), (2, usize::MAX));
}

#[test]
fn a_full_decision_lifecycle_counts_whole_days() {
    // days_remove = 3: active for three daily updates; days_re_enable = 2: available again on the
    // second update of the cooldown, which is the day the cooldown projection names.
    let mut w = one("days_remove = 3 days_re_enable = 2 remove_effect = { set_country_flag = removed }");
    let start = w.day;
    assert_eq!(launch_targeted(&mut w, 0, "cat", "d", TargetId::Country(1)).map(|plan| plan.end_day), Ok(start + 3));
    assert_eq!(w.statecraft.targeted.active[0][0].end_day, start + 3);
    for left in [2, 1] {
        day(&mut w);
        assert_eq!((row(&w).state, row(&w).timer), (1, Some(left)));
    }
    day(&mut w);
    assert_eq!(w.day, start + 3);
    assert!(w.script_vars.flags[0].contains("removed"));
    assert_eq!((row(&w).state, row(&w).timer), (2, Some(2)));
    let ready = w.statecraft.targeted.cooldowns[0][0].2;
    assert_eq!(ready, start + 5);
    day(&mut w);
    assert_eq!((row(&w).state, row(&w).timer), (2, Some(1)));
    assert!(launch_targeted(&mut w, 0, "cat", "d", TargetId::Country(1)).is_err(), "one cooldown day left");
    day(&mut w);
    assert_eq!(w.day, ready);
    assert_eq!((row(&w).state, row(&w).timer), (0, Some(0)));
    assert!(launch_targeted(&mut w, 0, "cat", "d", TargetId::Country(1)).is_ok());
}

#[test]
fn a_mission_timeout_fires_on_the_update_where_it_reaches_zero() {
    let mut w = one("days_mission_timeout = 3 selectable_mission = yes timeout_effect = { set_country_flag = lapsed }");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("activate_targeted_decision = { decision = d target = BBB }"), 0);
    assert_eq!((row(&w).state, row(&w).timer), (0, Some(3)));
    assert_eq!(w.statecraft.targeted.active[0][0].end_day, w.day + 3);
    for left in [2, 1] {
        day(&mut w);
        assert_eq!((row(&w).state, row(&w).timer), (0, Some(left)));
        assert!(events().is_empty());
    }
    day(&mut w);
    let e = events();
    assert_eq!((e[0].phase, e[0].timer, e[0].kind), (1, Some(0), TargetedFinishKind::Timeout));
    assert!(w.script_vars.flags[0].contains("lapsed"));
}

#[test]
fn auto_completion_writes_the_outcome_state_before_callback_and_keeps_old_timer() {
    // A good mission that completes goes to cooldown; a bad one becomes active for days_remove.
    for (good, expected, timer) in [("yes", 2, 4), ("no", 1, 5)] {
        let mut w = one(&format!(
            "days_decision_timeout = 8 is_good = {good} days_remove = 5 days_re_enable = 4 complete_effect = {{ set_country_flag = complete }}"
        ));
        seed(&mut w, "d", 0, 8);
        advance_targeted_runtime(&mut w);
        let e = events();
        assert_eq!((e[0].phase, e[0].timer, e[0].kind), (expected, Some(8), TargetedFinishKind::Complete));
        assert_eq!((row(&w).state, row(&w).timer), (expected, Some(timer)));
    }
}

#[test]
fn timeout_writes_the_opposite_outcome_state_first() {
    // A good mission that times out becomes active; a bad one goes to cooldown.
    for (good, expected, timer) in [("yes", 1, 5), ("no", 2, 4)] {
        let mut w = one(&format!(
            "days_mission_timeout = 8 selectable_mission = yes is_good = {good} days_remove = 5 days_re_enable = 4 timeout_effect = {{ set_country_flag = timeout }}"
        ));
        seed(&mut w, "d", 0, 2);
        advance_targeted_runtime(&mut w);
        assert_eq!((row(&w).state, row(&w).timer), (0, Some(1)));
        assert!(events().is_empty());
        advance_targeted_runtime(&mut w);
        let e = events();
        assert_eq!((e[0].phase, e[0].timer, e[0].kind), (expected, Some(0), TargetedFinishKind::Timeout));
        assert_eq!((row(&w).state, row(&w).timer), (expected, Some(timer)));
    }
}

#[test]
fn an_unfavourable_outcome_without_days_remove_lasts_the_interface_default() {
    let mut w = one("days_mission_timeout = 4 selectable_mission = yes");
    seed(&mut w, "d", 0, -3);
    advance_targeted_runtime(&mut w);
    assert_eq!((row(&w).state, row(&w).timer), (1, Some(13)), "a non-positive timeout runs out at the next update");
}

#[test]
fn an_explicit_days_remove_does_not_need_the_interface_default() {
    // Without the define, a mission with its own days_remove still resolves; one without it is unknown.
    for (body, expected) in [("days_remove = 5", Some(5)), ("", None)] {
        let mut w = one(&format!("days_mission_timeout = 4 selectable_mission = yes {body}"));
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).decision_runtime.interface_days = None;
        seed(&mut w, "d", 0, 1);
        advance_targeted_runtime(&mut w);
        assert_eq!(row(&w).state, 1, "{body}");
        assert_eq!(row(&w).unresolved.is_some(), expected.is_none(), "{body}");
        if expected.is_some() {
            assert_eq!(row(&w).timer, expected, "{body}");
        }
    }
}

#[test]
fn natural_expiry_calls_remove_only_for_untimed_decisions() {
    for timed in [false, true] {
        let mut w = one(&format!(
            "{} days_re_enable = 3 remove_effect = {{ set_country_flag = removed }}",
            if timed { "days_decision_timeout = 9" } else { "" }
        ));
        seed(&mut w, "d", 1, 1);
        advance_targeted_runtime(&mut w);
        assert_eq!((row(&w).state, row(&w).timer), (2, Some(3)));
        let e = events();
        assert_eq!(e.len(), usize::from(!timed));
        assert_eq!(w.script_vars.flags[0].contains("removed"), !timed);
        if !timed {
            assert_eq!((e[0].phase, e[0].timer), (1, Some(0)));
        }
    }
}

#[test]
fn cooldown_lasts_its_days_and_rearms_with_a_fresh_timer() {
    for timed in [false, true] {
        let mut w = one(if timed { "days_decision_timeout = 7" } else { "" });
        seed(&mut w, "d", 2, 2);
        advance_targeted_runtime(&mut w);
        assert_eq!((row(&w).state, row(&w).timer), (2, Some(1)));
        advance_targeted_runtime(&mut w);
        assert_eq!((row(&w).state, row(&w).timer), (0, Some(if timed { 7 } else { 0 })));
        for start in [0, -5] {
            let mut w = one(if timed { "days_decision_timeout = 7" } else { "" });
            seed(&mut w, "d", 2, start);
            advance_targeted_runtime(&mut w);
            assert_eq!(row(&w).state, 0, "a cooldown of {start} days ends at the next update");
        }
    }
}

#[test]
fn fire_once_cooldown_stays_and_activation_effect_rearms_it() {
    let mut w = one("days_decision_timeout = 7 fire_only_once = yes");
    seed(&mut w, "d", 2, -3);
    advance_targeted_runtime(&mut w);
    assert_eq!((row(&w).state, row(&w).timer), (2, Some(-3)));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("activate_targeted_decision = { decision = d target = BBB }"), 0);
    assert_eq!(w.statecraft.targeted.runtime[0].len(), 1);
    assert_eq!((row(&w).state, row(&w).timer), (0, Some(7)));
    assert!(events().is_empty(), "rearm is not selection/completion");
}

#[test]
fn timed_nonselectable_manual_route_is_rejected_before_callback() {
    let mut w = one("days_decision_timeout = 7 complete_effect = { set_country_flag = completed }");
    seed(&mut w, "d", 0, 7);
    assert!(select(&mut w).is_err());
    assert_eq!((row(&w).state, row(&w).timer), (0, Some(7)));
    assert!(events().is_empty());
    assert!(!w.script_vars.flags[0].contains("completed"));
}

#[test]
fn an_active_timed_decision_can_be_cancelled_but_an_active_mission_outcome_cannot() {
    for (key, cancelled) in [("days_decision_timeout", true), ("days_mission_timeout", false)] {
        let mut w = one(&format!("{key} = 7 cancel_trigger = {{ always = yes }} cancel_effect = {{ set_country_flag = cancelled }}"));
        seed(&mut w, "d", 1, 4);
        advance_targeted_runtime(&mut w);
        assert_eq!(w.script_vars.flags[0].contains("cancelled"), cancelled);
        assert_eq!(row(&w).state, if cancelled { 2 } else { 1 });
        assert_eq!(events().len(), usize::from(cancelled));
    }
}

#[test]
fn one_callback_per_day_in_the_documented_order() {
    // Active: cancel before remove_trigger before the countdown. Available mission: cancel
    // before automatic completion before the timeout.
    let mut w = world(
        "cat = { both = { targets = { BBB } days_remove = 1 cancel_trigger = { always = yes } remove_trigger = { always = yes } \
         cancel_effect = { set_country_flag = c1 } remove_effect = { set_country_flag = r1 } } \
         early = { targets = { BBB } days_remove = 9 remove_trigger = { always = yes } remove_effect = { set_country_flag = r2 } } \
         mission = { targets = { BBB } days_decision_timeout = 1 cancel_trigger = { always = yes } cancel_effect = { set_country_flag = c3 } \
         complete_effect = { set_country_flag = k3 } timeout_effect = { set_country_flag = t3 } } }",
    );
    seed(&mut w, "both", 1, 1);
    seed(&mut w, "early", 1, 9);
    seed(&mut w, "mission", 0, 1);
    advance_targeted_runtime(&mut w);
    let kinds: Vec<_> = events().into_iter().map(|e| (e.decision, e.kind)).collect();
    assert_eq!(
        kinds,
        [
            ("both".to_string(), TargetedFinishKind::Cancel),
            ("early".to_string(), TargetedFinishKind::Remove),
            ("mission".to_string(), TargetedFinishKind::Cancel)
        ]
    );
    for flag in ["r1", "k3", "t3"] {
        assert!(!w.script_vars.flags[0].contains(flag), "{flag}");
    }
    for name in ["both", "early", "mission"] {
        assert_eq!(named(&w, 0, name).state, 2, "{name}");
    }
}

#[test]
fn countries_update_in_index_order_and_instances_in_creation_order() {
    let mut w = world(
        "cat = { a = { targets = { BBB } remove_effect = { set_country_flag = a } } b = { targets = { BBB } remove_effect = { set_country_flag = b } } }",
    );
    aoww_core::testkit::seed_targeted_runtime(&mut w, 2, "cat", "a", TargetId::Country(1), 1, 1);
    seed(&mut w, "b", 1, 1);
    seed(&mut w, "a", 1, 1);
    advance_targeted_runtime(&mut w);
    let order: Vec<_> = events().into_iter().map(|e| (e.owner, e.decision)).collect();
    assert_eq!(order, [(0, "b".to_string()), (0, "a".to_string()), (2, "a".to_string())]);
}

#[test]
fn timer_literals_follow_the_script_number_rule_and_reject_out_of_range_days() {
    // Five decimal places, then truncation toward zero to whole days (docs/scripting.md#script-numbers);
    // a manual selection with zero days still lasts the minimum one day.
    for (literal, expected) in [("0.123456", 1), ("-0.123456", 1), ("1.99999", 1), ("2.5", 2), ("-1.99999", -1), ("2147483647", i32::MAX)] {
        let mut w = one(&format!("days_remove = {literal}"));
        seed(&mut w, "d", 0, 0);
        assert_eq!(select(&mut w), Ok(expected), "{literal}");
        assert_eq!(row(&w).timer, Some(expected));
    }
    for literal in ["4294967297", "2147483648", "-2147483649"] {
        let mut w = one(&format!("days_remove = {literal}"));
        seed(&mut w, "d", 0, 0);
        assert!(select(&mut w).is_err(), "{literal} days does not wrap into range");
    }
}

#[test]
fn manual_days_remove_reads_raw_owner_variable_after_complete_callback() {
    let mut w =
        one("days_remove = duration complete_effect = { set_variable = { duration = 6 } FROM = { set_variable = { duration = 99 } } }");
    w.script_vars.country_vars[0].set_proven("duration".into(), 2 * 100_000);
    seed(&mut w, "d", 0, 19);
    assert_eq!(select(&mut w), Ok(6));
    assert_eq!(events()[0].timer, Some(19));
    assert_eq!(w.script_vars.country_vars[1].known_raw("duration"), Some(99 * 100_000));
}

#[test]
fn a_float_only_timer_variable_is_read_when_it_is_an_exact_raw_multiple() {
    // Start-date history and add_to_variable write only the float view (China's removal time).
    let mut w = one("days_remove = Removal_Time");
    w.script_vars.country_vars[0].insert("removal_time".into(), 25.0);
    seed(&mut w, "d", 0, 0);
    assert_eq!(select(&mut w), Ok(25));
    assert!(selected_targeted_instances(&w, CountryId(0)).is_ok());
    let mut w = one("days_remove = removal_time");
    w.script_vars.country_vars[0].insert("removal_time".into(), 1.0 / 3.0);
    seed(&mut w, "d", 0, 0);
    assert!(select(&mut w).is_err(), "a value finer than the raw unit stays unresolved");
}

#[test]
fn unknown_gate_preserves_committed_prefix_and_checked_source_reports_error() {
    let mut w = one("days_decision_timeout = 7 available = { unrepresented_native_gate = yes }");
    seed(&mut w, "d", 0, 7);
    advance_targeted_runtime(&mut w);
    assert_eq!(row(&w).state, 0);
    assert_eq!(row(&w).timer, None);
    assert!(row(&w).unresolved.is_some());
    assert!(selected_targeted_instances(&w, CountryId(0)).is_err());
    assert!(country_starting_compliance_raw(&w, CountryId(0)).is_err());
    advance_targeted_runtime(&mut w);
    assert_eq!((row(&w).state, row(&w).timer), (0, None), "an unresolved instance stays where it stopped");
}

#[test]
fn activation_restarts_a_cooldown_whose_timer_was_unknown() {
    // Activation gives the instance a fresh timer, so an unknown cooldown timer no longer matters.
    let src = "cat = { d = { targets = { BBB } } }";
    let mut w = world(src);
    seed(&mut w, "d", 2, 4);
    let (definition, _) = aoww_core::testkit::contracts::targeted_definition(&w, "cat", "d").unwrap();
    targeted_runtime_failure(&mut w, CountryId(0), definition, TargetId::Country(1), "unresolved cooldown operand".into());
    assert!(selected_targeted_instances(&w, CountryId(0)).is_err());
    aoww_core::testkit::contracts::reenable_targeted_instance(&mut w, CountryId(0), "cat", "d", TargetId::Country(1)).unwrap();
    assert_eq!((row(&w).state, row(&w).timer), (0, Some(0)));
    assert!(row(&w).unresolved.is_none());
    assert!(selected_targeted_instances(&w, CountryId(0)).is_ok());
    let bytes = encode(&mut w);
    let mut loaded = world(src);
    aoww_core::testkit::load_complete(&mut loaded, bytes).unwrap();
    assert_eq!(loaded.statecraft.targeted.runtime, w.statecraft.targeted.runtime);
}

#[test]
fn command_reports_applied_prefix_and_does_not_charge_again_after_unknown_timer() {
    let mut w = one("cost = 10 days_remove = missing_duration complete_effect = { set_country_flag = committed }");
    w.politics.political_power[0] = 20_000;
    let command = Command::Country(aoww_core::sim::CountryCommand::TakeTargetedDecision {
        owner: CountryId(0),
        category: "cat".into(),
        decision: "d".into(),
        target: TargetId::Country(1),
    });
    assert_eq!(
        aoww_core::sim::targeted_decision_frontend::apply_targeted_command(&mut w, &command),
        Some((0, aoww_core::sim::TargetedFeedback::PartiallyApplied))
    );
    assert_eq!(w.politics.political_power[0], 19_000);
    assert!(w.script_vars.flags[0].contains("committed"));
    assert_eq!((row(&w).state, row(&w).timer), (1, None));
    assert!(row(&w).unresolved.is_some());
    let feedback = aoww_core::sim::targeted_decision_frontend::apply_targeted_command(&mut w, &command).unwrap().1;
    assert!(matches!(feedback, aoww_core::sim::TargetedFeedback::Unknown | aoww_core::sim::TargetedFeedback::Rejected));
    assert_eq!(w.politics.political_power[0], 19_000);
    assert_eq!(events().len(), 1, "retry must not run the committed effect twice");
}

#[test]
fn unknown_post_callback_timer_keeps_new_state_effects_and_survives_complete_load() {
    let src = "cat = { d = { targets = { BBB } days_decision_timeout = 7 is_good = no days_remove = unknown_duration complete_effect = { set_country_flag = committed } } }";
    let mut w = world(src);
    seed(&mut w, "d", 0, 7);
    advance_targeted_runtime(&mut w);
    assert_eq!(row(&w).state, 1);
    assert!(row(&w).timer.is_none() && row(&w).unresolved.is_some());
    assert!(w.script_vars.flags[0].contains("committed"));
    assert!(country_starting_compliance_raw(&w, CountryId(0)).is_err());
    let bytes = encode(&mut w);
    let mut loaded = world(src);
    aoww_core::testkit::load_complete(&mut loaded, bytes).unwrap();
    assert_eq!(loaded.statecraft.targeted.runtime, w.statecraft.targeted.runtime);
    assert!(country_starting_compliance_raw(&loaded, CountryId(0)).is_err());

    let mut manual = one("days_remove = unknown_duration complete_effect = { set_country_flag = manual_committed }");
    let result = launch_targeted(&mut manual, 0, "cat", "d", TargetId::Country(1));
    assert!(matches!(result, Err(aoww_core::targeted_decision_runtime::TargetedLaunchError::CommittedUnknown(_))));
    assert_eq!(row(&manual).state, 1);
    assert!(row(&manual).timer.is_none() && row(&manual).unresolved.is_some());
    assert!(manual.script_vars.flags[0].contains("manual_committed"));
    assert_eq!(events()[0].phase, 0, "the take command commits the callback before the timer error");
    assert!(country_starting_compliance_raw(&manual, CountryId(0)).is_err());
}

#[test]
fn category_available_uses_owner_and_cancel_visibility_short_circuits_unknown_trigger() {
    let mut w = one(
        "days_decision_timeout = 7 available = { FROM = { has_country_flag = target_ready } } cancel_if_not_visible = yes cancel_trigger = { unrepresented_native_gate = yes } cancel_effect = { set_country_flag = cancelled }",
    );
    let mut categories = aoww_core::decisions::DecisionData::default();
    categories.categories.push(aoww_core::decisions::Category {
        id: "cat".into(),
        available: Some(script("has_country_flag = owner_ready")),
        visible: Some(script("always = no")),
        ..Default::default()
    });
    Arc::get_mut(&mut w.st).unwrap().decision_data = Arc::new(categories);
    w.script_vars.flags[0].insert("owner_ready".into());
    w.script_vars.flags[1].insert("target_ready".into());
    let (_, record) = aoww_core::testkit::contracts::targeted_definition(&w, "cat", "d").unwrap();
    assert_eq!(targeted_available(&mut w, CountryId(0), TargetId::Country(1), &record), Ok(true));
    w.script_vars.flags[0].remove("owner_ready");
    w.script_vars.flags[1].insert("owner_ready".into());
    assert_eq!(targeted_available(&mut w, CountryId(0), TargetId::Country(1), &record), Ok(false));
    Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().decision_data).categories[0].available =
        Some(script("FROM = { has_country_flag = target_ready }"));
    let available =
        with_from(&mut w, Some(TargetScope::Country(1)), |w| targeted_available(w, CountryId(0), TargetId::Country(1), &record));
    assert_eq!(available, Ok(false), "fresh category FROM points to owner-self, not the outer target");
    w.script_vars.flags[0].insert("target_ready".into());
    assert_eq!(targeted_available(&mut w, CountryId(0), TargetId::Country(1), &record), Ok(true));
    seed(&mut w, "d", 0, 7);
    advance_targeted_runtime(&mut w);
    assert_eq!((row(&w).state, row(&w).timer), (2, Some(0)));
    assert!(row(&w).unresolved.is_none());
    assert!(w.script_vars.flags[0].contains("cancelled"));
    assert_eq!(events()[0].kind, TargetedFinishKind::Cancel);
}

#[test]
fn instances_created_during_the_update_wait_for_the_next_day() {
    // `first`'s removal creates `later` for AAA and for CCC, a country updated after AAA on
    // the same day; neither is updated that day. `later` completes the next day and creates
    // `appended`, which in turn waits one more day.
    let mut w = world(
        "cat = { first = { targets = { BBB } remove_effect = { activate_targeted_decision = { decision = later target = BBB } CCC = { activate_targeted_decision = { decision = later target = BBB } } } } \
         later = { targets = { BBB } days_decision_timeout = 9 complete_effect = { activate_targeted_decision = { decision = appended target = BBB } } } \
         appended = { targets = { BBB } days_decision_timeout = 6 complete_effect = { set_country_flag = appended_ran } } }",
    );
    seed(&mut w, "first", 1, 1);
    advance_targeted_runtime(&mut w);
    for owner in [0, 2] {
        let later = named(&w, owner, "later");
        assert_eq!((later.state, later.timer), (0, Some(9)), "owner {owner}");
    }
    assert!(
        aoww_core::sim::targeted_runtime_state::targeted_runtime_instance(&w, CountryId(0), "cat", "appended", TargetId::Country(1))
            .is_none()
    );
    advance_targeted_runtime(&mut w);
    let later = named(&w, 0, "later");
    assert_eq!((later.state, later.timer), (2, Some(0)), "a good mission that completes goes to cooldown");
    let appended = named(&w, 0, "appended");
    assert_eq!((appended.state, appended.timer), (0, Some(6)));
    assert!(!w.script_vars.flags[0].contains("appended_ran"));
    advance_targeted_runtime(&mut w);
    assert!(w.script_vars.flags[0].contains("appended_ran"));
}

#[test]
fn current_save_preserves_all_three_states_and_negative_timers() {
    let src = "cat = { a = { targets = { BBB } } b = { targets = { BBB } } c = { targets = { BBB } days_decision_timeout = 4 } d = { targets = { BBB } days_decision_timeout = 4 } }";
    let mut w = world(src);
    for (name, phase, timer) in [("a", 0, -10), ("b", 1, -11), ("c", 2, -12), ("d", 0, -13)] {
        seed(&mut w, name, phase, timer);
    }
    let bytes = encode(&mut w);
    let mut loaded = world(src);
    assert!(loaded.statecraft.targeted.runtime.iter().all(Vec::is_empty));
    aoww_core::testkit::load_complete(&mut loaded, bytes).unwrap();
    assert_eq!(loaded.statecraft.targeted.runtime, w.statecraft.targeted.runtime);
    assert_eq!(loaded.statecraft.targeted.active, w.statecraft.targeted.active);
}

#[test]
fn a_state_outside_the_three_lifecycle_states_is_refused_by_the_save() {
    let mut w = one("days_decision_timeout = 4");
    seed(&mut w, "d", 3, 1);
    let path = aoww_core::testkit::TempSave::new("targeted-fourth-state");
    assert!(aoww_core::sim::save_state::save_to(&w, &path).is_err());
}

#[test]
fn saved_and_unsaved_continuations_use_the_same_daily_updates() {
    let src = "cat = { d = { targets = { BBB } days_decision_timeout = 2 available = { always = no } days_remove = 2 days_re_enable = 1 timeout_effect = { set_country_flag = timeout } } }";
    let mut direct = world(src);
    seed(&mut direct, "d", 0, 1);
    day(&mut direct);
    let bytes = encode(&mut direct);
    let mut resumed = world(src);
    aoww_core::testkit::load_complete(&mut resumed, bytes).unwrap();
    assert_eq!(resumed.day, direct.day);
    for _ in 0..7 {
        day(&mut direct);
        day(&mut resumed);
        assert_eq!(direct.statecraft.targeted.runtime, resumed.statecraft.targeted.runtime);
        assert_eq!(direct.script_vars.flags, resumed.script_vars.flags);
        assert_eq!(direct.statecraft.targeted.active, resumed.statecraft.targeted.active);
        assert_eq!(direct.statecraft.targeted.cooldowns, resumed.statecraft.targeted.cooldowns);
    }
}

#[test]
fn a_negative_active_timer_never_runs_out() {
    let mut w = world("cat = { plain = { targets = { BBB } } timed = { targets = { BBB } days_decision_timeout = 4 } }");
    seed(&mut w, "plain", 1, -3);
    seed(&mut w, "timed", 1, -3);
    for _ in 0..5 {
        advance_targeted_runtime(&mut w);
    }
    for name in ["plain", "timed"] {
        let r = named(&w, 0, name);
        assert_eq!((r.state, r.timer), (1, Some(-3)));
    }
    assert!(w.statecraft.targeted.active[0].iter().all(|row| row.end_day == u32::MAX));
}

#[test]
fn unresolved_timer_refreshes_country_modifiers_immediately() {
    let src = "cat = { d = { targets = { BBB } days_remove = 1 days_re_enable = unknown_cooldown modifier = { political_power_factor = 0.25 } } }";
    let mut w = world(src);
    launch_targeted(&mut w, 0, "cat", "d", TargetId::Country(1)).unwrap();
    assert_eq!(w.countries.country_mods[0].political_power_factor, 0.25);
    advance_targeted_runtime(&mut w);
    assert_eq!(row(&w).state, 2);
    assert!(row(&w).unresolved.is_some());
    assert!(row(&w).timer.is_none());
    assert_eq!(w.countries.country_mods[0].political_power_factor, 0.0);
    let bytes = encode(&mut w);
    let mut loaded = world(src);
    aoww_core::testkit::load_complete(&mut loaded, bytes).unwrap();
    assert_eq!(loaded.countries.country_mods[0].political_power_factor, 0.0);

    let mut w2 = one("days_remove = unknown_duration modifier = { political_power_factor = 0.25 }");
    let res = launch_targeted(&mut w2, 0, "cat", "d", TargetId::Country(1));
    assert!(matches!(res, Err(aoww_core::targeted_decision_runtime::TargetedLaunchError::CommittedUnknown(_))));
    assert_eq!(row(&w2).state, 1);
    assert!(row(&w2).unresolved.is_some());
    assert_eq!(w2.countries.country_mods[0].political_power_factor, 0.0);
}

#[test]
fn zero_active_timer_expires_at_zero_without_going_negative() {
    let mut w = one("remove_effect = { set_country_flag = removed }");
    seed(&mut w, "d", 1, 0);
    advance_targeted_runtime(&mut w);
    assert_eq!(events()[0].timer, Some(0));
    assert_eq!(row(&w).state, 2);
    assert!(w.script_vars.flags[0].contains("removed"));
}
