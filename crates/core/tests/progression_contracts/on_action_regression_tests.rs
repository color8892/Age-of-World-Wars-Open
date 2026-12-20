//! Focused hook, save-continuation and scope regressions without long simulations.
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::steps::fire_state_control_changed;
use aoww_core::testkit::steps::reset_state_control_watch;
use aoww_core::testkit::steps::state_arg;
use aoww_core::testkit::steps::state_scope_trigger;
use std::sync::Arc;

use aoww_core::testkit::diplomacy::check_capitulations;
use aoww_core::testkit::script;

fn hook(w: &mut World, name: &str, text: &str) {
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions)
        .actions
        .insert(name.into(), aoww_core::on_actions::OnActionDef { effects: vec![script(text)], ..Default::default() });
}

fn flip(w: &mut World) -> (u16, u16) {
    let p = w.st.states[0].capital as usize;
    let old = w.controller[p].raw();
    let new = 1 - old;
    w.controller[p] = aoww_types::CountryId(new);
    (old, new)
}

#[test]
fn state_control_first_pulse_keeps_from_country_and_from_from_state() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    hook(
        &mut w,
        "on_state_control_changed",
        "FROM = { add_to_variable = { old_controller_calls = 1 } }
        if = { limit = { FROM.FROM = { is_controlled_by = ROOT } }
            FROM.FROM = { set_state_flag = changed_state }
            set_variable = { changed_id = FROM.FROM } }",
    );
    let (old, new) = flip(&mut w);
    fire_state_control_changed(&mut w);
    assert_eq!(w.script_vars.country_vars[old as usize]["old_controller_calls"], 1.0);
    assert_eq!(w.script_vars.country_vars[new as usize]["changed_id"], w.st.states[0].id as f64);
    assert_eq!(state_scope_trigger(&w, &script("has_state_flag = changed_state"), new, 0), Some(true));
    assert_eq!(state_scope_trigger(&w, &script("has_state_flag = changed_state"), new, 1), Some(false));
    assert!(aoww_core::script::current_from_from_state(&w).is_none(), "scope cannot escape the callback");
    fire_state_control_changed(&mut w);
    assert_eq!(w.script_vars.country_vars[old as usize]["old_controller_calls"], 1.0, "no duplicate pulse");
}

#[test]
fn nested_hooks_and_other_worlds_cannot_inherit_from_from() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let (other, _) = aoww_core::testkit::world(WarMode::None);
    hook(&mut w, "on_nested", "FROM.FROM = { set_state_flag = leaked }");
    let _outer = aoww_core::script::OnActionStateContext::enter(&w, Some(0));
    assert_eq!(aoww_core::script::current_from_from_state(&w), Some(0));
    assert_eq!(state_arg(&w, &aoww_core::pdx::ScriptValue::Scalar("FROM.FROM".into())), Some(0));
    assert_eq!(aoww_core::script::current_from_from_state(&other), None);
    aoww_core::sim::world_decisions::fire_on_action(&mut w, "on_nested", 0, 1);
    assert_eq!(aoww_core::script::current_from_from_state(&w), Some(0), "outer scope is restored");
    assert_eq!(state_scope_trigger(&w, &script("has_state_flag = leaked"), 0, 0), Some(false));
}

#[test]
fn state_control_history_survives_cloning_and_alternating_worlds() {
    let (mut first, _) = aoww_core::testkit::world(WarMode::None);
    hook(&mut first, "on_state_control_changed", "add_to_variable = { flips = 1 }");
    let (_, new) = flip(&mut first);
    let mut copy = first.clone();
    let (mut unrelated, _) = aoww_core::testkit::world(WarMode::None);
    fire_state_control_changed(&mut unrelated);
    fire_state_control_changed(&mut copy);
    fire_state_control_changed(&mut first);
    assert_eq!(first.script_vars.country_vars[new as usize]["flips"], 1.0);
    assert_eq!(copy.script_vars.country_vars[new as usize]["flips"], 1.0);
    assert_eq!(aoww_core::testkit::world_bytes(&copy), aoww_core::testkit::world_bytes(&first));
}

#[test]
fn state_control_load_replaces_history_and_pending_changes_continue_once() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    hook(&mut w, "on_state_control_changed", "add_to_variable = { flips = 1 }");
    let path = aoww_core::testkit::TempSave::new("hook-history");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    flip(&mut w);
    fire_state_control_changed(&mut w);
    aoww_core::sim::save_state::load_from(&mut w, &path).unwrap();
    fire_state_control_changed(&mut w);
    assert!(w.script_vars.country_vars.iter().all(|v| !v.contains_key("flips")), "no phantom change on load");
    let (_, new) = flip(&mut w);
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut resumed = w.clone();
    reset_state_control_watch(&mut resumed);
    aoww_core::sim::save_state::load_from(&mut resumed, &path).unwrap();
    fire_state_control_changed(&mut w);
    fire_state_control_changed(&mut resumed);
    assert_eq!(resumed.script_vars.country_vars[new as usize]["flips"], 1.0);
    assert_eq!(aoww_core::testkit::world_bytes(&resumed), aoww_core::testkit::world_bytes(&w));
    fire_state_control_changed(&mut resumed);
    assert_eq!(resumed.script_vars.country_vars[new as usize]["flips"], 1.0);
}

#[test]
fn state_control_checksum_distinguishes_pending_history_only() {
    let (mut pending, _) = aoww_core::testkit::world(WarMode::None);
    flip(&mut pending);
    let mut already_pulsed = pending.clone();
    reset_state_control_watch(&mut already_pulsed);
    assert_ne!(aoww_core::sim::world_day::checksum(&pending), aoww_core::sim::world_day::checksum(&already_pulsed));
    fire_state_control_changed(&mut pending);
    assert_eq!(aoww_core::sim::world_day::checksum(&pending), aoww_core::sim::world_day::checksum(&already_pulsed));
}

#[test]
fn generic_on_action_dispatches_weighted_events_once_with_country_from() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let events = Arc::make_mut(&mut Arc::make_mut(&mut w.st).events);
    events.events.push(aoww_core::events::EventDef {
        id: "weighted.regression".into(),
        news: false,
        state: false,
        leader: false,
        once_marker: String::new(),
        random_tag: None,
        trigger: None,
        mtth: None,
        triggered_only: true,
        fire_only_once: false,
        title: String::new(),
        desc: String::new(),
        picture: None,
        hidden: true,
        immediate: None,
        after: None,
        options: Vec::new(),
    });
    events.insert("weighted.regression".into(), 0);
    hook(&mut w, "on_ace_promoted", "add_to_variable = { hook_calls = 1 }");
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions).actions.get_mut("on_ace_promoted").unwrap().random_events =
        vec![(100, "weighted.regression".into())];
    aoww_core::sim::world_decisions::fire_on_action(&mut w, "on_ace_promoted", 0, 1);
    assert_eq!(w.event_queue.pending_hourly_events, vec![(0, 0, 0, 1)]);
    assert_eq!(w.script_vars.country_vars[0]["hook_calls"], 1.0);
}

#[test]
fn capitulation_immediate_precedes_a_conference_and_does_not_repeat_while_waiting() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    hook(
        &mut w,
        "on_capitulation_immediate",
        "add_to_variable = { capitulations = 1 }
        FROM = { add_to_variable = { victories = 1 } }",
    );
    w.war.peace_conference = true;
    w.wars.declare(0, 1);
    for c in &mut w.controller {
        if *c == 1 {
            *c = aoww_types::CountryId(0);
        }
    }
    check_capitulations(&mut w);
    assert!(w.war.peace_capitulated[1]);
    assert_eq!(w.script_vars.country_vars[1]["capitulations"], 1.0);
    assert_eq!(w.script_vars.country_vars[0]["victories"], 1.0);
    check_capitulations(&mut w);
    assert_eq!(w.script_vars.country_vars[1]["capitulations"], 1.0);
}
