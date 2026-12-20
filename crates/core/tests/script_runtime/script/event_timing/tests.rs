use crate::sim::CountryId;
use aoww_core::script::contract::Scope;
use aoww_core::script::test_runtime::fire_hourly_events;
use aoww_core::script::test_runtime::next_script_event_deadline;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::fire_events;

use crate::testkit::script;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn hourly_event_waits_until_exact_deadline_and_keeps_scheduling_context() {
    let (mut w, ger, pol) = fixture();
    w.focus.manual[ger as usize] = true;
    w.event_queue.script_military_hour = Some(7);
    crate::script::effect_dispatch::run_effects(&mut w, &script("GER = { country_event = { id = test.political_delay hours = 3 } }"), pol);
    assert_eq!(w.event_queue.pending_hourly_events[0].0, 10);
    assert_eq!(next_script_event_deadline(&w, 7), Some(10));
    fire_hourly_events(&mut w, 9);
    assert!(!w.script_vars.flags[ger as usize].contains("arrived"));
    fire_hourly_events(&mut w, 10);
    assert!(w.script_vars.flags[ger as usize].contains("arrived"));
    assert_eq!(w.event_queue.script_military_hour, Some(7));
    assert_eq!(w.event_queue.player_events[ger as usize].len(), 1);
    assert!(w.event_queue.pending_hourly_events.is_empty());
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn event_ids_resolve_without_regard_to_case_like_the_original_game() {
    // 原版自己就把 id 寫成不同大小寫（13 處，見
    // docs/data.md#data-audit-tools-事件引用歸因），原版照樣觸發。
    let (mut w, ger, _) = fixture();
    crate::script::effect_dispatch::run_effects(&mut w, &script("country_event = { id = TEST.Political_Delay hours = 2 }"), ger);
    assert_eq!(w.event_queue.pending_hourly_events.len(), 1);
    assert_eq!(w.event_queue.pending_hourly_events[0].0, 2);
    assert_eq!(w.event_queue.pending_hourly_events[0].1, w.st.events.index["test.political_delay"]);
    // 原拼法與全小寫仍然照舊，未知 id 不受影響。
    crate::script::effect_dispatch::run_effects(&mut w, &script("country_event = { id = test.political_delay hours = 2 }"), ger);
    crate::script::effect_dispatch::run_effects(&mut w, &script("country_event = { id = test.political_delay_typo }"), ger);
    assert_eq!(w.event_queue.pending_hourly_events.len(), 2);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn unit_leader_event_effect_reaches_the_leaders_country() {
    // `unit_leader_event` is written in a character scope; the event goes to that
    // leader's owner country (the leader itself is not carried into FROM).
    let (mut w, ger, _) = fixture();
    let leader = (0..w.st.character_data.characters.len() as u32)
        .find(|&ch| {
            aoww_core::testkit::scenarios::character_country(&w, ch) == ger && w.st.character_data.characters[ch as usize].leader.is_some()
        })
        .expect("Germany has a unit leader in the installed data");
    aoww_core::script::contract::effects(
        &mut w,
        &script("unit_leader_event = { id = BBA_ethiopia_imperial_events.20 }"),
        ger,
        Scope::Character(leader),
    );
    let (_, event, recipient, from) = w.event_queue.pending_hourly_events[0];
    assert_eq!(event, w.st.events.index_of("BBA_ethiopia_imperial_events.20").unwrap());
    assert_eq!((recipient, from), (ger, ger));
}

fn fixture() -> (World, u16, u16) {
    let (mut w, data) = crate::testkit::real_world(crate::sim::WarMode::None).expect("real data required");
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let defs = std::sync::Arc::make_mut(&mut std::sync::Arc::get_mut(&mut w.st).unwrap().events);
    let mut def = defs.events[0].clone();
    def.id = "test.political_delay".into();
    def.news = false;
    def.fire_only_once = false;
    def.triggered_only = true;
    def.hidden = false;
    def.trigger = Some(script("FROM = { has_country_flag = permission }"));
    def.immediate = Some(script("set_country_flag = arrived"));
    def.after = Some(script("FROM = { set_country_flag = option_finished }"));
    def.options = vec![crate::events::EventOption {
        name: "test_choice".into(),
        ai_chance: None,
        trigger: None,
        effects: script("FROM = { set_country_flag = chosen }"),
    }];
    defs.insert(def.id.clone(), defs.events.len() as u32);
    defs.events.push(def);
    w.script_vars.flags[pol as usize].insert("permission".into());
    (w, ger, pol)
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn months_days_and_hours_are_additive_at_exact_hour_boundaries() {
    let (mut w, ger, _) = fixture();
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("country_event = { id = test.political_delay months = 1 days = 5 hours = 48 }"),
        ger,
    );
    assert_eq!(w.event_queue.pending_hourly_events[0].0, 37 * 24);
    assert_eq!(w.event_queue.event_schedule_sequence, 0, "fixed delays don't consume random sampling state");
    crate::script::effect_dispatch::run_effects(&mut w, &script("country_event = test.political_delay"), ger);
    assert_eq!(w.event_queue.pending_hourly_events[0].0, 0);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn random_delay_samples_vary_with_sequence_and_remain_inside_declared_bounds() {
    let (mut w, ger, _) = fixture();
    for _ in 0..128 {
        crate::script::effect_dispatch::run_effects(
            &mut w,
            &script("country_event = { id = test.political_delay days = 1 random_days = 2 random_hours = 15 }"),
            ger,
        );
    }
    let due: std::collections::BTreeSet<_> = w.event_queue.pending_hourly_events.iter().map(|p| p.0).collect();
    assert!(due.len() >= 2, "random_days is sampled, not its former fixed midpoint");
    assert!(due.iter().all(|d| (24..87).contains(d)));
    let mut legacy = w.clone();
    let mut modern = w.clone();
    crate::script::effect_dispatch::run_effects(&mut legacy, &script("country_event = { id = test.political_delay random = 72 }"), ger);
    crate::script::effect_dispatch::run_effects(
        &mut modern,
        &script("country_event = { id = test.political_delay random_hours = 72 }"),
        ger,
    );
    assert_eq!(legacy.event_queue.pending_hourly_events, modern.event_queue.pending_hourly_events);
    assert_eq!(legacy.event_queue.event_schedule_sequence, modern.event_queue.event_schedule_sequence);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn saved_sampling_state_preserves_the_next_delay_and_pending_delivery() {
    let (mut w, ger, _) = fixture();
    let effect = script("country_event = { id = test.political_delay random_days = 8 random_hours = 24 }");
    crate::script::effect_dispatch::run_effects(&mut w, &effect, ger);
    let path = crate::testkit::TempSave::new("event-delay");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.event_queue.event_schedule_sequence = 99;
    loaded.event_queue.pending_events.clear();
    loaded.event_queue.pending_hourly_events.clear();
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    crate::script::effect_dispatch::run_effects(&mut w, &effect, ger);
    crate::script::effect_dispatch::run_effects(&mut loaded, &effect, ger);
    assert_eq!(loaded.event_queue.pending_hourly_events, w.event_queue.pending_hourly_events);
    assert_eq!(loaded.event_queue.event_schedule_sequence, w.event_queue.event_schedule_sequence);
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn malformed_delay_never_schedules_or_consumes_sequence() {
    let (mut w, ger, _) = fixture();
    for fields in [
        "id = missing",
        "id = test.political_delay hours = -1",
        "id = test.political_delay days = NaN",
        "id = test.political_delay months = 1e30",
        "id = test.political_delay random_hours = 5 random = 6",
        "id = test.political_delay bogus = 1",
        "id = test.political_delay random_days = unknown_variable",
    ] {
        crate::script::effect_dispatch::run_effects(&mut w, &script(&format!("country_event = {{ {fields} }}")), ger);
        assert!(w.event_queue.pending_events.is_empty(), "{fields}");
        assert!(w.event_queue.pending_hourly_events.is_empty(), "{fields}");
        assert_eq!(w.event_queue.event_schedule_sequence, 0);
    }
    w.event_queue.event_schedule_sequence = u64::MAX;
    crate::script::effect_dispatch::run_effects(&mut w, &script("country_event = { id = test.political_delay random_days = 2 }"), ger);
    assert!(w.event_queue.pending_events.is_empty());
    assert!(w.event_queue.pending_hourly_events.is_empty());
    assert_eq!(w.event_queue.event_schedule_sequence, u64::MAX);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn delivery_and_player_choices_mask_state_from_and_restore_the_entire_caller_context() {
    let (mut w, ger, pol) = fixture();
    crate::script::effect_dispatch::run_effects(&mut w, &script("GER = { country_event = { id = test.political_delay days = 2 } }"), pol);
    w.focus.manual[ger as usize] = true;
    w.day = 3;
    w.event_queue.script_from = ger;
    w.event_queue.script_from_state = 0;
    fire_events(&mut w);
    assert!(w.script_vars.flags[ger as usize].contains("arrived"));
    assert_eq!((w.event_queue.script_from, w.event_queue.script_from_state), (ger, 0));
    let __ev = w.event_queue.player_events[ger as usize][0].0;
    assert_eq!(aoww_core::testkit::scenarios::event_choices(&mut w, __ev, ger, pol), vec![0]);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[crate::sim::Command::Country(crate::sim::CountryCommand::EventChoice { owner: CountryId(ger), option: 0 })],
    );
    assert!(w.script_vars.flags[pol as usize].contains("chosen"));
    assert!(w.script_vars.flags[pol as usize].contains("option_finished"));
    assert_eq!((w.event_queue.script_from, w.event_queue.script_from_state), (ger, 0));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn real_spanish_event_delay_is_parsed_and_queued_with_its_exact_id() {
    let (mut w, data) = crate::testkit::real_world(crate::sim::WarMode::None).expect("real data required");
    let spr = data.tag("SPR").unwrap();
    let e = w.st.events.index["lar_spain.20"];
    crate::script::effect_dispatch::run_effects(&mut w, &script("country_event = { id = lar_spain.20 hours = 18 random_hours = 6 }"), spr);
    assert_eq!(w.event_queue.pending_hourly_events.len(), 1);
    let &(due, event, recipient, from) = &w.event_queue.pending_hourly_events[0];
    assert!((18..24).contains(&due));
    assert_eq!((event, recipient, from), (e, spr, spr));
    assert_eq!(w.event_queue.event_schedule_sequence, 1);
}
