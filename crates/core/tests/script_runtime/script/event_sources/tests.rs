//! Short queue, player-choice and independently encoded save regressions.
use crate::pdx::ScriptValue;
use crate::sim::CountryId;
use aoww_core::script::OnActionStateContext;
use aoww_core::script::contract::Scope;
use aoww_core::script::test_runtime::PLAYER;
use aoww_core::script::test_runtime::fire_hourly_events;
use aoww_core::script::test_runtime::queue_daily_script_event;
use aoww_core::script::test_runtime::record_event_source;
use aoww_core::script::test_runtime::reset_script_event_sources;
use aoww_core::script::test_runtime::schedule_country_event;
use aoww_core::sim::World;
use aoww_core::sim::test_runtime::fire_on_action_with_state;
use aoww_core::testkit::scenarios::fire_events;
use aoww_core::testkit::steps::state_scope_trigger;
use std::sync::Arc;

use crate::testkit::script;
fn install(w: &mut World) {
    let events = Arc::make_mut(&mut Arc::make_mut(&mut w.st).events);
    let index = events.events.len() as u32;
    events.insert("test.source".into(), index);
    events.events.push(crate::events::EventDef {
        id: "test.source".into(),
        news: false,
        state: false,
        leader: false,
        once_marker: "test.source.once".into(),
        random_tag: None,
        mtth: None,
        triggered_only: true,
        fire_only_once: false,
        title: String::new(),
        desc: String::new(),
        picture: None,
        hidden: false,
        trigger: Some(script("FROM = { has_country_flag = permission } FROM.FROM = { has_state_flag = permitted }")),
        immediate: Some(script("set_variable = { immediate_state = FROM.FROM }")),
        after: Some(script("FROM.FROM = { set_state_flag = after } FROM = { add_to_variable = { answered = 1 } }")),
        options: vec![crate::events::EventOption {
            name: "answer".into(),
            ai_chance: None,
            trigger: Some(script("FROM.FROM = { has_state_flag = permitted }")),
            effects: script("FROM.FROM = { set_state_flag = selected } set_variable = { selected_state = FROM.FROM }"),
        }],
    });
}
fn fixture() -> World {
    let (mut w, _) = crate::testkit::world(crate::sim::WarMode::None);
    install(&mut w);
    w.script_vars.flags[1].insert("permission".into());
    for s in 0..w.st.states.len() {
        aoww_core::script::contract::effects(&mut w, &script("set_state_flag = permitted"), 0, Scope::State(s));
    }
    w
}
fn schedule(w: &mut World, state: Option<usize>, hours: u32) {
    let _scope = OnActionStateContext::enter(w, state);
    let v = ScriptValue::Block(script(&format!("id = test.source hours = {hours}")));
    assert!(schedule_country_event(w, &v, 1, CountryId(0)));
}
use crate::testkit::encode_world_with_header as encode;
fn load_bytes(w: &mut World, bytes: &[u8]) -> Result<(), String> {
    let path = crate::testkit::TempSave::new("event-source");
    crate::save::write(&path, bytes.to_vec()).unwrap();
    let result = crate::sim::save_state::load_from(w, &path);
    result.map_err(String::from)
}
fn round_trip(w: &World) -> World {
    let mut loaded = w.clone();
    loaded.event_queue.event_sources.clear();
    load_bytes(&mut loaded, &encode(w).unwrap()).unwrap();
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(w));
    loaded
}

fn hourly_player_flow(mut w: World, country: u16, from: u16, state: usize) {
    w.script_vars.flags[from as usize].insert("permission".into());
    aoww_core::script::contract::effects(&mut w, &script("set_state_flag = permitted"), country, Scope::State(state));
    w.focus.manual[country as usize] = true;
    let id = w.st.events.index_of("test.source").unwrap();
    let _scope = OnActionStateContext::enter(&w, Some(state));
    assert!(schedule_country_event(&mut w, &ScriptValue::Block(script("id = test.source hours = 3")), from, CountryId(country)));
    drop(_scope);
    let mut loaded = round_trip(&w);
    fire_hourly_events(&mut loaded, 2);
    assert!(loaded.event_queue.player_events[country as usize].is_empty());
    fire_hourly_events(&mut loaded, 3);
    assert_eq!(loaded.script_vars.country_vars[country as usize]["immediate_state"], loaded.st.states[state].id as f64);
    assert_eq!(loaded.event_queue.player_events[country as usize].front(), Some(&(id, from)));
    let mut loaded = round_trip(&loaded);
    assert_eq!(aoww_core::script::event_sources::player_event_choices(&mut loaded, id, CountryId(country), from), vec![0]);
    aoww_core::script::contract::effects(&mut loaded, &script("clr_state_flag = permitted"), country, Scope::State(state));
    let _ = crate::sim::world_commands::apply_commands(
        &mut loaded,
        &[crate::sim::Command::Country(crate::sim::CountryCommand::EventChoice { owner: CountryId(country), option: 0 })],
    );
    assert_eq!(loaded.event_queue.player_events[country as usize].len(), 1, "disabled choice retains its context");
    aoww_core::script::contract::effects(&mut loaded, &script("set_state_flag = permitted"), country, Scope::State(state));
    let _ = crate::sim::world_commands::apply_commands(
        &mut loaded,
        &[crate::sim::Command::Country(crate::sim::CountryCommand::EventChoice { owner: CountryId(country), option: 0 })],
    );
    assert_eq!(loaded.script_vars.country_vars[country as usize]["selected_state"], loaded.st.states[state].id as f64);
    assert_eq!(loaded.script_vars.country_vars[from as usize]["answered"], 1.0);
    assert_eq!(state_scope_trigger(&loaded, &script("has_state_flag = after has_state_flag = selected"), country, state), Some(true));
    assert!(loaded.event_queue.event_sources.is_empty());
    assert_eq!(crate::script::current_from_from_state(&loaded), None);
}
#[test]
fn hourly_context_survives_both_saves_and_player_validation() {
    hourly_player_flow(fixture(), 0, 1, 0);
}

#[test]
fn duplicate_daily_events_keep_distinct_states_through_player_choices() {
    let mut w = fixture();
    w.focus.manual[0] = true;
    let e = w.st.events.index_of("test.source").unwrap();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions).actions.insert(
        "test.source_hook".into(),
        crate::on_actions::OnActionDef { events: vec![ScriptValue::Scalar("test.source".into())], ..Default::default() },
    );
    for state in [0, 1] {
        fire_on_action_with_state(&mut w, "test.source_hook", 0, 1, Some(state));
    }
    assert!(w.event_queue.pending_events.iter().all(|&(_, event, _, _)| event == e));
    let mut w = round_trip(&w);
    fire_events(&mut w);
    assert_eq!(w.event_queue.player_events[0].len(), 2);
    for state in [0, 1] {
        let mut loaded = round_trip(&w);
        let _ = crate::sim::world_commands::apply_commands(
            &mut loaded,
            &[crate::sim::Command::Country(crate::sim::CountryCommand::EventChoice { owner: CountryId(0), option: 0 })],
        );
        assert_eq!(loaded.script_vars.country_vars[0]["selected_state"], loaded.st.states[state].id as f64);
        w = loaded;
    }
    assert_eq!(w.script_vars.country_vars[1]["answered"], 2.0);
    assert!(w.event_queue.event_sources.is_empty());
}
#[test]
fn hourly_sorting_rejection_and_context_free_delivery_do_not_leak_states() {
    let mut w = fixture();
    schedule(&mut w, Some(1), 8);
    schedule(&mut w, None, 1);
    schedule(&mut w, Some(0), 4);
    let _scope = OnActionStateContext::enter(&w, Some(1));
    fire_hourly_events(&mut w, 1);
    assert!(!w.script_vars.country_vars[0].contains_key("immediate_state"), "no-source event masks the caller's state");
    assert_eq!(crate::script::current_from_from_state(&w), Some(1));
    fire_hourly_events(&mut w, 4);
    assert_eq!(w.script_vars.country_vars[0]["selected_state"], w.st.states[0].id as f64);
    fire_hourly_events(&mut w, 8);
    assert_eq!(w.script_vars.country_vars[0]["selected_state"], w.st.states[1].id as f64);
    assert!(w.event_queue.event_sources.is_empty());
}
#[test]
fn daily_future_partition_preserves_its_second_from() {
    let mut w = fixture();
    let e = w.st.events.index_of("test.source").unwrap();
    for (state, day) in [(1, 2), (0, 0)] {
        let _scope = OnActionStateContext::enter(&w, Some(state));
        queue_daily_script_event(&mut w, e, CountryId(0), 1);
        w.event_queue.pending_events.last_mut().unwrap().0 = day;
    }
    fire_events(&mut w);
    assert_eq!(w.script_vars.country_vars[0]["selected_state"], w.st.states[0].id as f64);
    let mut w = round_trip(&w);
    w.day = 2;
    fire_events(&mut w);
    assert_eq!(w.script_vars.country_vars[0]["selected_state"], w.st.states[1].id as f64);
    assert!(w.event_queue.event_sources.is_empty());
}
#[test]
fn events_scheduled_by_delivered_effects_inherit_the_saved_source() {
    let mut w = fixture();
    // A new country_event uses the executing ROOT as its first FROM; only the
    // state's second FROM is inherited from the parent invocation.
    w.script_vars.flags[0].insert("permission".into());
    let events = Arc::make_mut(&mut Arc::make_mut(&mut w.st).events);
    let mut parent = events.events[0].clone();
    parent.id = "test.parent".into();
    parent.options.clear();
    parent.immediate = Some(script("country_event = { id = test.source hours = 2 }"));
    events.insert(parent.id.clone(), events.events.len() as u32);
    events.events.push(parent);
    let _scope = OnActionStateContext::enter(&w, Some(1));
    assert!(schedule_country_event(&mut w, &ScriptValue::Scalar("test.parent".into()), 1, CountryId(0)));
    drop(_scope);
    let mut w = round_trip(&w);
    fire_hourly_events(&mut w, 0);
    assert_eq!(w.event_queue.pending_hourly_events.len(), 1);
    assert_eq!(w.event_queue.event_sources[0].state, 1);
    let mut w = round_trip(&w);
    fire_hourly_events(&mut w, 2);
    assert_eq!(w.script_vars.country_vars[0]["selected_state"], w.st.states[1].id as f64);
    assert!(w.event_queue.event_sources.is_empty());
}
#[test]
fn country_reset_removes_contexts_and_reindexes_surviving_events() {
    let mut w = fixture();
    let e = w.st.events.index_of("test.source").unwrap();
    for from in [1, 0] {
        let _scope = OnActionStateContext::enter(&w, Some(0));
        queue_daily_script_event(&mut w, e, CountryId(0), from);
        assert!(schedule_country_event(&mut w, &ScriptValue::Scalar("test.source".into()), from, CountryId(0)));
        let queued = w.event_queue.player_events[0].len();
        record_event_source(&mut w, PLAYER, CountryId(0), queued, Some(0));
        w.event_queue.player_events[0].push_back((e, from));
    }
    reset_script_event_sources(&mut w, CountryId(1));
    w.event_queue.pending_events.retain(|&(_, _, c, from)| c != 1 && from != 1);
    w.event_queue.pending_hourly_events.retain(|&(_, _, c, from)| c != 1 && from != 1);
    w.event_queue.player_events[0].retain(|&(_, from)| from != 1);
    assert_eq!(w.event_queue.event_sources.len(), 3);
    assert!(w.event_queue.event_sources.iter().all(|e| e.index == 0));
    assert_eq!(w.event_queue.pending_events.len(), 1);
    assert_eq!(w.event_queue.pending_hourly_events.len(), 1);
    assert_eq!(w.event_queue.player_events[0].len(), 1);
    round_trip(&w);
}
#[test]
fn source_identity_changes_checksum_without_changing_legacy_event_tuples() {
    let mut first = fixture();
    schedule(&mut first, Some(0), 3);
    let mut second = fixture();
    schedule(&mut second, Some(1), 3);
    assert_eq!(first.event_queue.pending_hourly_events, second.event_queue.pending_hourly_events);
    assert_ne!(crate::sim::world_day::checksum(&first), crate::sim::world_day::checksum(&second));
    first.event_queue.event_sources.clear();
    second.event_queue.event_sources.clear();
    assert_eq!(crate::sim::world_day::checksum(&first), crate::sim::world_day::checksum(&second));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn real_world_event_source_contract_survives_hourly_and_player_saves() {
    let (mut w, data) = crate::testkit::real_world(crate::sim::WarMode::None).expect("real data required");
    let native = w.st.on_actions.get("on_state_control_changed").expect("native state-control hook");
    assert!(native.effects.iter().any(|s| format!("{s:?}").to_lowercase().contains("from.from")));
    install(&mut w);
    hourly_player_flow(w, data.tag("GER").unwrap(), data.tag("POL").unwrap(), 0);
}
