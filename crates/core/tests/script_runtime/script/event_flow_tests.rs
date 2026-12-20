//! Event delivery and post-option effects in a world loaded from the original data.
use crate::sim::CountryId;
use aoww_core::script::test_runtime::ai_option;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::fire_events;
use std::sync::Arc;

use crate::testkit::script;

fn fixture() -> Option<(World, u16, u16, u32)> {
    let (mut w, data) = crate::testkit::real_world(crate::sim::WarMode::None)?;
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let defs = Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().events);
    let e = defs.events.len() as u32;
    let mut def = defs.events[0].clone();
    def.id = "test.event_flow".into();
    def.once_marker = "__test_event_flow_once".into();
    def.news = false;
    def.triggered_only = true;
    def.fire_only_once = true;
    def.hidden = false;
    def.trigger = Some(script("FROM = { has_country_flag = test_permission }"));
    def.immediate = Some(script("set_country_flag = test_immediate"));
    def.after = Some(script(
        "if = { limit = { has_country_flag = test_option } set_country_flag = test_after FROM = { set_country_flag = test_from_after } }",
    ));
    def.options = vec![crate::events::EventOption {
        name: "test_option".into(),
        ai_chance: None,
        trigger: None,
        effects: script("set_country_flag = test_option"),
    }];
    defs.events.push(def);
    defs.insert("test.event_flow".into(), e);
    w.script_vars.flags[pol as usize].insert("test_permission".into());
    Some((w, ger, pol, e))
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn delayed_event_rechecks_from_and_does_not_consume_once_on_rejection() {
    let Some((mut w, ger, pol, e)) = fixture() else { return };
    crate::script::effect_dispatch::run_effects(&mut w, &script("GER = { country_event = { id = test.event_flow days = 2 } }"), pol);
    w.day = 1;
    fire_events(&mut w);
    assert!(!w.script_vars.flags[ger as usize].contains("test_immediate"));
    w.script_vars.flags[pol as usize].remove("test_permission");
    w.day = 2;
    w.event_queue.script_from = ger;
    fire_events(&mut w);
    assert_eq!(w.event_queue.script_from, ger, "delivery restores its caller's FROM");
    assert!(w.event_queue.pending_events.is_empty());
    assert!(w.event_queue.pending_hourly_events.is_empty());
    assert!(!w.script_vars.flags[ger as usize].contains("test_immediate"));
    assert!(!w.script_vars.flags[ger as usize].contains("__test_event_flow_once"));
    w.script_vars.flags[pol as usize].insert("test_permission".into());
    w.event_queue.pending_events.push((w.day, e, ger, pol));
    fire_events(&mut w);
    assert!(w.script_vars.flags[ger as usize].contains("test_after"));
    assert!(w.script_vars.flags[pol as usize].contains("test_from_after"));
    assert_eq!(w.event_queue.script_from, ger);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn player_after_waits_for_selection_and_runs_once_after_the_option() {
    let Some((mut w, ger, pol, e)) = fixture() else { return };
    w.focus.manual[ger as usize] = true;
    w.event_queue.pending_events.push((w.day, e, ger, pol));
    fire_events(&mut w);
    assert!(w.script_vars.flags[ger as usize].contains("test_immediate"));
    assert!(!w.script_vars.flags[ger as usize].contains("test_after"));
    assert_eq!(w.event_queue.player_events[ger as usize].front(), Some(&(e, pol)));
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[crate::sim::Command::Country(crate::sim::CountryCommand::EventChoice { owner: CountryId(ger), option: 0 })],
    );
    assert!(w.script_vars.flags[ger as usize].contains("test_after"));
    assert!(w.script_vars.flags[pol as usize].contains("test_from_after"));
    w.script_vars.flags[ger as usize].remove("test_after");
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[crate::sim::Command::Country(crate::sim::CountryCommand::EventChoice { owner: CountryId(ger), option: 0 })],
    );
    assert!(!w.script_vars.flags[ger as usize].contains("test_after"));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn unknown_event_and_option_conditions_never_grant_rewards() {
    let Some((mut w, ger, pol, e)) = fixture() else { return };
    Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().events).events[e as usize].trigger = Some(script("not_an_event_trigger = yes"));
    w.event_queue.pending_events.push((w.day, e, ger, pol));
    fire_events(&mut w);
    assert!(!w.script_vars.flags[ger as usize].contains("test_immediate"));
    let defs = Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().events);
    let def = &mut defs.events[e as usize];
    def.trigger = None;
    def.options[0].trigger = Some(script("not_an_option_trigger = yes"));
    def.options[0].effects = script("set_country_flag = test_illegal_reward");
    def.options.push(crate::events::EventOption {
        name: "valid".into(),
        ai_chance: None,
        trigger: None,
        effects: script("set_country_flag = test_legal_reward"),
    });
    assert_eq!(aoww_core::testkit::scenarios::event_choices(&mut w, e, ger, pol), vec![1]);
    assert_eq!(ai_option(&mut w, e, ger, pol), Some(1));
    w.event_queue.pending_events.push((w.day, e, ger, pol));
    fire_events(&mut w);
    assert!(!w.script_vars.flags[ger as usize].contains("test_illegal_reward"));
    assert!(w.script_vars.flags[ger as usize].contains("test_legal_reward"));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn vanilla_after_blocks_are_retained_by_the_loader() {
    let Some((w, _)) = crate::testkit::real_world(crate::sim::WarMode::None) else { return };
    assert!(w.st.events.events.iter().filter(|e| e.after.is_some()).count() >= 8);
    assert!(w.st.events.events.iter().any(|e| e.after.as_ref().is_some_and(|s| !s.items.is_empty())));
}
