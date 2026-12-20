//! Decision cancellation, costs and mission outcomes on a synthetic world.
//! Only the Bulgarian speech case reads the installed game data.
use aoww_core::decisions::*;
use aoww_core::sim::CountryId;
use aoww_core::sim::World;
use aoww_core::sim::{WarMode, decision_state};
use aoww_core::testkit::steps::expire_decisions;
use aoww_core::testkit::steps::take_decision;
use aoww_core::testkit::tick_missions;
use std::sync::Arc;

use aoww_core::testkit::script;

fn fixture() -> Option<(World, u16, u16, u16)> {
    let (mut w, data) = aoww_core::testkit::world(WarMode::None);
    let ger = data.tag("GER").unwrap();
    let defs = Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().decision_data);
    let category = defs.categories.len() as u16;
    defs.categories.push(Category { id: "test_lifecycle".into(), ..Default::default() });
    let d = defs.decisions.len() as u16;
    defs.decisions.push(Decision {
        id: "test_lifecycle_decision".into(),
        category,
        cost: 10,
        days_remove: 5,
        cancel_trigger: Some(script("has_country_flag = test_cancel")),
        remove_trigger: Some(script("has_country_flag = test_remove")),
        complete_effect: Some(script("set_country_flag = test_started")),
        cancel_effect: Some(script("set_country_flag = test_cancelled")),
        remove_effect: Some(script("set_country_flag = test_removed")),
        ..Default::default()
    });
    let m = defs.missions.len() as u16;
    defs.missions.push(Mission {
        id: "test_lifecycle_mission".into(),
        category,
        days_mission_timeout: 2,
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
    w.politics.political_power[ger as usize] = 10_000;
    Some((w, ger, d, m))
}

fn mutate(w: &mut World) -> &mut DecisionData {
    Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().decision_data)
}

#[test]
fn decision_cancel_wins_over_removal_and_timeout_once() {
    let Some((mut w, c, d, _)) = fixture() else { return };
    take_decision(&mut w, CountryId(c), d);
    assert!(w.script_vars.flags[c as usize].contains("test_started"));
    w.day = 5;
    w.script_vars.flags[c as usize].extend(["test_cancel".into(), "test_remove".into()]);
    expire_decisions(&mut w);
    assert!(!w.statecraft.decisions.decisions_active[c as usize].iter().any(|x| x.0 == d));
    assert!(w.script_vars.flags[c as usize].contains("test_cancelled"));
    assert!(!w.script_vars.flags[c as usize].contains("test_removed"));
    w.script_vars.flags[c as usize].remove("test_cancelled");
    expire_decisions(&mut w);
    assert!(!w.script_vars.flags[c as usize].contains("test_cancelled"));
}

#[test]
fn early_remove_executes_its_effect_without_cancel() {
    let Some((mut w, c, d, _)) = fixture() else { return };
    take_decision(&mut w, CountryId(c), d);
    w.day = 1;
    w.script_vars.flags[c as usize].insert("test_remove".into());
    expire_decisions(&mut w);
    assert!(w.script_vars.flags[c as usize].contains("test_removed"));
    assert!(!w.script_vars.flags[c as usize].contains("test_cancelled"));
}

#[test]
fn custom_cost_gate_blocks_without_payment_or_effect() {
    let Some((mut w, c, d, _)) = fixture() else { return };
    mutate(&mut w).decisions[d as usize].custom_cost_trigger = Some(script("has_country_flag = test_affordable"));
    let pp = w.politics.political_power[c as usize];
    assert_eq!(aoww_core::sim::world_decisions::decision_state(&w, CountryId(c), d), Some((decision_state::UNAVAILABLE, 0)));
    take_decision(&mut w, CountryId(c), d);
    assert_eq!(w.politics.political_power[c as usize], pp);
    assert!(!w.script_vars.flags[c as usize].contains("test_started"));
    w.script_vars.flags[c as usize].insert("test_affordable".into());
    take_decision(&mut w, CountryId(c), d);
    assert_eq!(w.politics.political_power[c as usize], pp - 1_000);
}

#[test]
fn unknown_visibility_cannot_cancel_but_false_visibility_can() {
    let Some((mut w, c, d, _)) = fixture() else { return };
    take_decision(&mut w, CountryId(c), d);
    let def = &mut mutate(&mut w).decisions[d as usize];
    def.cancel_if_not_visible = true;
    def.visible = Some(script("not_an_engine_condition = yes"));
    expire_decisions(&mut w);
    assert!(w.statecraft.decisions.decisions_active[c as usize].iter().any(|x| x.0 == d));
    mutate(&mut w).decisions[d as usize].visible = Some(script("always = no"));
    expire_decisions(&mut w);
    assert!(w.script_vars.flags[c as usize].contains("test_cancelled"));
}

#[test]
fn removal_scripts_clear_active_and_cooldown_without_callbacks() {
    let Some((mut w, c, d, _)) = fixture() else { return };
    mutate(&mut w).decisions[d as usize].fire_only_once = true;
    take_decision(&mut w, CountryId(c), d);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_decision = test_lifecycle_decision"), c);
    assert!(!w.script_vars.flags[c as usize].contains("test_removed"));
    assert!(!w.script_vars.flags[c as usize].contains("test_cancelled"));
    assert_eq!(aoww_core::sim::world_decisions::decision_state(&w, CountryId(c), d), Some((decision_state::READY, 0)));
    take_decision(&mut w, CountryId(c), d);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_decision_on_cooldown = test_lifecycle_decision"), c);
    assert!(w.statecraft.decisions.decisions_active[c as usize].iter().any(|x| x.0 == d));
    w.day = 5;
    expire_decisions(&mut w);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_decision_on_cooldown = test_lifecycle_decision"), c);
    assert_eq!(aoww_core::sim::world_decisions::decision_state(&w, CountryId(c), d), Some((decision_state::READY, 0)));
}

#[test]
fn indefinite_decision_survives_ticks_and_save_reload() {
    let Some((mut w, c, d, _)) = fixture() else { return };
    mutate(&mut w).decisions[d as usize].days_remove = u32::MAX;
    w.day = 10;
    take_decision(&mut w, CountryId(c), d);
    assert!(w.statecraft.decisions.decisions_active[c as usize].contains(&(d, u32::MAX)));
    assert_eq!(aoww_core::sim::world_decisions::decision_state(&w, CountryId(c), d), Some((decision_state::ACTIVE, u32::MAX)));
    w.day = 100;
    expire_decisions(&mut w);
    assert!(!w.script_vars.flags[c as usize].contains("test_removed"));
    let path = aoww_core::testkit::TempSave::new("decision-infinite");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    w.statecraft.decisions.decisions_active[c as usize].clear();
    aoww_core::sim::save_state::load_from(&mut w, &path).unwrap();
    assert!(w.statecraft.decisions.decisions_active[c as usize].contains(&(d, u32::MAX)));
    // The existing timer field represents infinity; no save layout change.
    w.script_vars.flags[c as usize].insert("test_remove".into());
    expire_decisions(&mut w);
    assert!(w.script_vars.flags[c as usize].contains("test_removed"));
}

#[test]
fn mission_success_cancel_and_timeout_are_mutually_exclusive() {
    let Some((original, c, _, m)) = fixture() else { return };
    for outcome in ["success", "cancel", "timeout"] {
        let mut w = original.clone();
        aoww_core::sim::world_decisions::activate_mission(&mut w, CountryId(c), "test_lifecycle_mission");
        if outcome != "timeout" {
            w.script_vars.flags[c as usize].insert(format!("test_{outcome}"));
        }
        if outcome == "cancel" {
            w.script_vars.flags[c as usize].insert("test_success".into());
        }
        tick_missions(&mut w);
        if outcome == "timeout" {
            assert!(w.statecraft.missions.active_missions[c as usize].iter().any(|am| am.mission_idx == m && am.days_left == 1));
            tick_missions(&mut w);
        }
        assert!(!w.statecraft.missions.active_missions[c as usize].iter().any(|am| am.mission_idx == m));
        assert_eq!(w.script_vars.flags[c as usize].contains("test_completed"), outcome == "success");
        assert_eq!(w.script_vars.flags[c as usize].contains("test_cancelled"), outcome == "cancel");
        assert_eq!(w.script_vars.flags[c as usize].contains("test_failed"), outcome == "timeout");
    }
}

#[test]
fn selectable_and_unknown_missions_do_not_auto_complete() {
    let Some((mut w, c, _, m)) = fixture() else { return };
    mutate(&mut w).missions[m as usize].selectable = true;
    w.script_vars.flags[c as usize].insert("test_success".into());
    aoww_core::sim::world_decisions::activate_mission(&mut w, CountryId(c), "test_lifecycle_mission");
    tick_missions(&mut w);
    assert!(!w.script_vars.flags[c as usize].contains("test_completed"));
    let def = &mut mutate(&mut w).missions[m as usize];
    def.selectable = false;
    def.available = Some(script("not_an_engine_condition = yes"));
    tick_missions(&mut w);
    assert!(!w.script_vars.flags[c as usize].contains("test_completed"));
    assert!(w.script_vars.flags[c as usize].contains("test_failed"));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn vanilla_bulgarian_speech_cancels_and_clears_busy_flag() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let bul = data.tag("BUL").unwrap();
    let d = w.st.decision_data.decisions.iter().position(|d| d.id == "BUL_cooperation_zveno_speech").unwrap() as u16;
    let (cost, days, _) = aoww_core::sim::decision_lifecycle::decision_numbers(&w, CountryId(bul), d).unwrap();
    assert_eq!(days, 7, "duration comes from Bulgaria's history variable");
    assert!(cost > 0, "variable costs must not turn into free decisions");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("activate_decision = BUL_cooperation_zveno_speech"), bul);
    assert!(w.script_vars.flags[bul as usize].contains("BUL_internal_affairs_ongoing_flag"));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_country_flag = BUL_zveno_destroyed_flag"), bul);
    expire_decisions(&mut w);
    assert!(!w.script_vars.flags[bul as usize].contains("BUL_internal_affairs_ongoing_flag"));
    assert!(!w.statecraft.decisions.decisions_active[bul as usize].iter().any(|x| x.0 == d));
}

#[test]
fn early_completion_starts_cooldown_from_actual_end_and_survives_reload() {
    let Some((mut w, c, d, _)) = fixture() else { return };
    mutate(&mut w).decisions[d as usize].days_re_enable = 3;
    take_decision(&mut w, CountryId(c), d);
    w.day = 1;
    w.script_vars.flags[c as usize].insert("test_remove".into());
    expire_decisions(&mut w);
    assert_eq!(aoww_core::sim::world_decisions::decision_state(&w, CountryId(c), d), Some((decision_state::COOLDOWN, 3)));
    let before = aoww_core::sim::world_day::checksum(&w);
    let path = aoww_core::testkit::TempSave::new("decision-cooldown");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    w.statecraft.decisions.decision_cooldowns[c as usize].clear();
    assert_ne!(aoww_core::sim::world_day::checksum(&w), before);
    aoww_core::sim::save_state::load_from(&mut w, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert_eq!(aoww_core::sim::world_decisions::decision_state(&w, CountryId(c), d), Some((decision_state::COOLDOWN, 3)));
    w.day = 4;
    assert_eq!(aoww_core::sim::world_decisions::decision_state(&w, CountryId(c), d), Some((decision_state::READY, 0)));
}
