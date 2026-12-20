//! Tests for manual selectable mission completion, eligibility, and CLI/command execution.
use aoww_core::decisions::*;
use aoww_core::sim::{Command, CountryId, MissionCompletionError, WarMode, World};
use aoww_core::testkit::complete_selectable_mission;
use aoww_core::testkit::tick_missions;
use std::sync::Arc;

use aoww_core::testkit::script;

fn fixture() -> (World, u16, u16) {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("synthetic or installed mission world");
    let ger = data.tag("GER").unwrap();
    let defs = Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().decision_data);
    let category = defs.categories.len() as u16;
    defs.categories.push(Category { id: "test_selectable_cat".into(), ..Default::default() });
    let m = defs.missions.len() as u16;
    defs.missions.push(Mission {
        id: "test_selectable_mission".into(),
        category,
        days_mission_timeout: 5,
        selectable: true,
        available: Some(script("has_country_flag = test_success")),
        cancel_trigger: Some(script("has_country_flag = test_cancel")),
        complete_effect: Some(script("set_country_flag = test_completed")),
        cancel_effect: Some(script("set_country_flag = test_cancelled")),
        timeout_effect: Some(script("set_country_flag = test_failed")),
        ..Default::default()
    });
    for list in &mut w.statecraft.missions.mission_activation_seen {
        list.push(false);
    }
    for list in &mut w.statecraft.missions.mission_ever_activated {
        list.push(false);
    }
    (w, ger, m)
}

fn mutate(w: &mut World) -> &mut DecisionData {
    Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().decision_data)
}

#[test]
fn selectable_mission_normal_completion_once() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let (mut w, c, m) = fixture();
    w.script_vars.flags[c as usize].insert("test_success".into());
    aoww_core::sim::world_decisions::activate_mission(&mut w, CountryId(c), "test_selectable_mission");
    assert!(w.statecraft.missions.active_missions[c as usize].iter().any(|am| am.mission_idx == m));

    assert_eq!(aoww_core::sim::decision_lifecycle::mission_completion_eligibility(&w, CountryId(c), m), Ok(()));
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(aoww_core::sim::CountryCommand::CompleteMission { owner: CountryId(c), mission: m }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::CompleteMission { owner: CountryId(c), mission: m })],
    );

    assert!(!w.statecraft.missions.active_missions[c as usize].iter().any(|am| am.mission_idx == m));
    assert!(w.script_vars.flags[c as usize].contains("test_completed"));
    assert!(!w.script_vars.flags[c as usize].contains("test_cancelled"));
    assert!(!w.script_vars.flags[c as usize].contains("test_failed"));
}

#[test]
fn selectable_mission_second_completion_rejected_checksum_unchanged() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let (mut w, c, m) = fixture();
    w.script_vars.flags[c as usize].insert("test_success".into());
    aoww_core::sim::world_decisions::activate_mission(&mut w, CountryId(c), "test_selectable_mission");
    complete_selectable_mission(&mut w, CountryId(c), m).expect("first completion succeeds");
    assert!(w.script_vars.flags[c as usize].contains("test_completed"));

    let before_checksum = aoww_core::sim::world_day::checksum(&w);
    let before_pp = w.politics.political_power[c as usize];
    let before_events_len = w.event_queue.pending_events.len();
    let before_save = aoww_core::testkit::world_bytes(&w);

    assert_eq!(
        aoww_core::sim::decision_lifecycle::mission_completion_eligibility(&w, CountryId(c), m),
        Err(MissionCompletionError::NotActive)
    );
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(aoww_core::sim::CountryCommand::CompleteMission { owner: CountryId(c), mission: m }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::CompleteMission { owner: CountryId(c), mission: m })],
    );

    assert_eq!(aoww_core::sim::world_day::checksum(&w), before_checksum, "rejected completion must not change checksum");
    assert_eq!(w.politics.political_power[c as usize], before_pp, "rejected completion must not alter political power");
    assert_eq!(w.event_queue.pending_events.len(), before_events_len, "rejected completion must not alter events queue");
    assert_eq!(aoww_core::testkit::world_bytes(&w), before_save, "rejected completion changed persisted state");
}

#[test]
fn selectable_mission_non_selectable_rejected() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let (mut w, c, m) = fixture();
    mutate(&mut w).missions[m as usize].selectable = false;
    w.script_vars.flags[c as usize].insert("test_success".into());
    aoww_core::sim::world_decisions::activate_mission(&mut w, CountryId(c), "test_selectable_mission");

    assert_eq!(
        aoww_core::sim::decision_lifecycle::mission_completion_eligibility(&w, CountryId(c), m),
        Err(MissionCompletionError::NotSelectable)
    );
    assert_eq!(complete_selectable_mission(&mut w, CountryId(c), m), Err(MissionCompletionError::NotSelectable));
    assert!(w.statecraft.missions.active_missions[c as usize].iter().any(|am| am.mission_idx == m));
    assert!(!w.script_vars.flags[c as usize].contains("test_completed"));
}

#[test]
fn selectable_mission_invalid_country_or_mission_or_inactive() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let (mut w, c, m) = fixture();

    // Invalid mission index
    assert_eq!(
        aoww_core::sim::decision_lifecycle::mission_completion_eligibility(&w, CountryId(c), 65535),
        Err(MissionCompletionError::InvalidMission)
    );

    // Invalid / dead country
    assert_eq!(
        aoww_core::sim::decision_lifecycle::mission_completion_eligibility(&w, CountryId(u16::MAX), m),
        Err(MissionCompletionError::InvalidCountry)
    );
    w.alive[c as usize] = false;
    assert_eq!(
        aoww_core::sim::decision_lifecycle::mission_completion_eligibility(&w, CountryId(c), m),
        Err(MissionCompletionError::InvalidCountry)
    );
    w.alive[c as usize] = true;

    // Mission not active
    assert_eq!(
        aoww_core::sim::decision_lifecycle::mission_completion_eligibility(&w, CountryId(c), m),
        Err(MissionCompletionError::NotActive)
    );

    // Mission active for another country, not c
    let other_country = if c == 0 { 1 } else { 0 };
    aoww_core::sim::world_decisions::activate_mission(&mut w, CountryId(other_country), "test_selectable_mission");
    assert_eq!(
        aoww_core::sim::decision_lifecycle::mission_completion_eligibility(&w, CountryId(c), m),
        Err(MissionCompletionError::NotActive)
    );
}

#[test]
fn selectable_mission_unavailable_and_unknown_conditions_rejected() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let (mut w, c, m) = fixture();
    aoww_core::sim::world_decisions::activate_mission(&mut w, CountryId(c), "test_selectable_mission");

    // Condition is false (missing test_success flag)
    let before_checksum = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(
        aoww_core::sim::decision_lifecycle::mission_completion_eligibility(&w, CountryId(c), m),
        Err(MissionCompletionError::Unavailable)
    );
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(aoww_core::sim::CountryCommand::CompleteMission { owner: CountryId(c), mission: m }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::CompleteMission { owner: CountryId(c), mission: m })],
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before_checksum);

    // Condition is unknown (unsupported condition)
    mutate(&mut w).missions[m as usize].available = Some(script("nonexistent_script_condition = yes"));
    assert_eq!(
        aoww_core::sim::decision_lifecycle::mission_completion_eligibility(&w, CountryId(c), m),
        Err(MissionCompletionError::Unknown)
    );
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(aoww_core::sim::CountryCommand::CompleteMission { owner: CountryId(c), mission: m }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::CompleteMission { owner: CountryId(c), mission: m })],
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before_checksum);
}

#[test]
fn selectable_mission_cancellation_takes_precedence() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let (mut w, c, m) = fixture();
    // Both available and cancel conditions true
    w.script_vars.flags[c as usize].insert("test_success".into());
    w.script_vars.flags[c as usize].insert("test_cancel".into());
    aoww_core::sim::world_decisions::activate_mission(&mut w, CountryId(c), "test_selectable_mission");

    assert_eq!(
        aoww_core::sim::decision_lifecycle::mission_completion_eligibility(&w, CountryId(c), m),
        Err(MissionCompletionError::Cancelled)
    );

    // cancel_if_not_visible with visible = false
    let def = &mut mutate(&mut w).missions[m as usize];
    def.cancel_trigger = None;
    def.cancel_if_not_visible = true;
    def.visible = Some(script("always = no"));

    assert_eq!(
        aoww_core::sim::decision_lifecycle::mission_completion_eligibility(&w, CountryId(c), m),
        Err(MissionCompletionError::Cancelled)
    );
}

#[test]
fn selectable_mission_zero_days_left_expired_rejected() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let (mut w, c, m) = fixture();
    w.script_vars.flags[c as usize].insert("test_success".into());
    aoww_core::sim::world_decisions::activate_mission(&mut w, CountryId(c), "test_selectable_mission");

    let pos = w.statecraft.missions.active_missions[c as usize].iter().position(|am| am.mission_idx == m).unwrap();
    w.statecraft.missions.active_missions[c as usize][pos].days_left = 0;

    assert_eq!(
        aoww_core::sim::decision_lifecycle::mission_completion_eligibility(&w, CountryId(c), m),
        Err(MissionCompletionError::Expired)
    );
}

#[test]
fn selectable_mission_tick_does_not_auto_complete() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let (mut w, c, m) = fixture();
    w.script_vars.flags[c as usize].insert("test_success".into());
    aoww_core::sim::world_decisions::activate_mission(&mut w, CountryId(c), "test_selectable_mission");
    let initial_days = w.statecraft.missions.active_missions[c as usize].iter().find(|am| am.mission_idx == m).unwrap().days_left;

    tick_missions(&mut w);

    assert!(
        w.statecraft.missions.active_missions[c as usize].iter().any(|am| am.mission_idx == m && am.days_left == initial_days - 1),
        "selectable mission must remain active and decrement days_left"
    );
    assert!(!w.script_vars.flags[c as usize].contains("test_completed"), "selectable mission must never auto-complete on daily ticks");
}

#[test]
fn selectable_mission_effect_root_and_from_context_restored() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let (mut w, c, m) = fixture();
    mutate(&mut w).missions[m as usize].complete_effect =
        Some(script("set_country_flag = test_completed if = { limit = { tag = GER } set_country_flag = root_is_ger }"));
    w.script_vars.flags[c as usize].insert("test_success".into());
    aoww_core::sim::world_decisions::activate_mission(&mut w, CountryId(c), "test_selectable_mission");

    let caller_from = 42;
    w.event_queue.script_from = caller_from;
    complete_selectable_mission(&mut w, CountryId(c), m).expect("completion succeeds");

    assert_eq!(w.event_queue.script_from, caller_from, "caller's script_from context must be preserved and restored");
    assert!(w.script_vars.flags[c as usize].contains("root_is_ger"), "ROOT must correctly evaluate to mission owner");
}

#[test]
fn selectable_mission_save_reload_roundtrip() {
    let _backdrop = aoww_core::testkit::synthetic_backdrop();
    let (mut w, c, m) = fixture();
    w.script_vars.flags[c as usize].insert("test_success".into());
    aoww_core::sim::world_decisions::activate_mission(&mut w, CountryId(c), "test_selectable_mission");

    let path = aoww_core::testkit::TempSave::new("selectable-mission");
    aoww_core::sim::save_state::save_to(&w, &path).expect("save must succeed");

    w.statecraft.missions.active_missions[c as usize].clear();
    assert!(w.statecraft.missions.active_missions[c as usize].is_empty());

    aoww_core::sim::save_state::load_from(&mut w, &path).expect("load must succeed");

    assert!(
        w.statecraft.missions.active_missions[c as usize].iter().any(|am| am.mission_idx == m && am.days_left == 5),
        "active mission state preserved without save schema modifications"
    );

    assert_eq!(aoww_core::sim::decision_lifecycle::mission_completion_eligibility(&w, CountryId(c), m), Ok(()));
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(aoww_core::sim::CountryCommand::CompleteMission { owner: CountryId(c), mission: m }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::CompleteMission { owner: CountryId(c), mission: m })],
    );

    assert!(!w.statecraft.missions.active_missions[c as usize].iter().any(|am| am.mission_idx == m));
    assert!(w.script_vars.flags[c as usize].contains("test_completed"));
}
