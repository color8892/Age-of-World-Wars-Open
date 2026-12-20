//! Native named peace lifecycle scope contracts through actual transition callers.
use aoww_core::sim::World;
use aoww_core::sim::test_runtime::fire_peace_conference_action;
use aoww_core::testkit::diplomacy::finish_peace_conference;
use aoww_sim_politics::peace::lifecycle::Transition;

use crate::sim::WarMode;
use crate::testkit::strict_script as script;
use std::sync::Arc;
fn world() -> World {
    let data = crate::testkit::grid_data(18, 3, &["AAA", "BBB", "CCC"], 0, 0);
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(18, 3, 0)), &data, WarMode::None, 1.0);
    w.diplomacy.factions.leader.fill(None);
    w.war.peace_conference = true;
    w
}
fn install(w: &mut World, name: &str, effect: &str) {
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions)
        .actions
        .insert(name.into(), crate::on_actions::OnActionDef { effects: vec![script(effect)], ..Default::default() });
}
fn value(w: &World, c: u16, key: &str) -> f64 {
    w.script_vars.country_vars[c as usize].get(key).copied().unwrap_or(0.0)
}
fn hooks(w: &mut World, recursive: bool) {
    let nested = if recursive { "white_peace = FROM FROM = { white_peace = ROOT }" } else { "" };
    install(
        w,
        "on_before_peace_conference_start",
        &format!(
            r#"
        add_to_variable = {{ before = 1 }}
        FROM = {{ add_to_variable = {{ before_from = 1 }} }}
        if = {{ limit = {{ tag = AAA FROM = {{ tag = BBB }} }} add_to_variable = {{ valid_scope = 1 }} }}
        {nested}
    "#
        ),
    );
    install(
        w,
        "on_peaceconference_started",
        r#"
        add_to_variable = { started = 1 }
        FROM = { add_to_variable = { started_from = 1 } }
        if = { limit = { check_variable = { before > 0 } has_war_with = FROM }
            add_to_variable = { started_after_before = 1 } }
    "#,
    );
    let occupied = w.state_owner.iter().position(|&c| c == 1).unwrap();
    let state_id = w.st.states[occupied].id;
    install(
        w,
        "on_peaceconference_ended",
        &format!(
            r#"
        add_to_variable = {{ ended = 1 }}
        FROM = {{ add_to_variable = {{ ended_from = 1 }} }}
        if = {{ limit = {{ NOT = {{ has_war_with = FROM }} {state_id} = {{ is_controlled_by = BBB }} }}
            add_to_variable = {{ ended_after_return = 1 }} }}
    "#
        ),
    );
}
fn prepare_formal(w: &mut World) {
    w.wars.declare(0, 1);
    w.wars.declare(2, 1);
    let p = w.st.states.iter().enumerate().find(|(s, _)| w.state_owner[*s] == 1).unwrap().1.capital;
    w.controller[p as usize] = aoww_types::CountryId(0);
}
fn assert_pairs(w: &World, key: &str, from_key: &str) {
    assert_eq!(value(w, 0, key), 1.0);
    assert_eq!(value(w, 2, key), 1.0);
    assert_eq!(value(w, 1, key), 0.0);
    assert_eq!(value(w, 1, from_key), 2.0);
}
fn save_pending(w: &World) -> World {
    let bytes = crate::testkit::encode_world_with_header(w).unwrap();
    let mut loaded = w.clone();
    loaded.war.peace_pending.clear();
    loaded.script_vars.country_vars.iter_mut().for_each(|v| v.clear());
    crate::testkit::decode_world(&mut loaded, bytes).unwrap();
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(w));
    loaded
}

#[test]
fn peace_lifecycle_formal_pairs_bracket_pending_construction_and_return_control_once() {
    let mut w = world();
    hooks(&mut w, false);
    prepare_formal(&mut w);
    // Two real winner-owned states are moved by effects on opposite sides of
    // construction. The pending state snapshot proves where each hook ran.
    let own = w.state_owner.iter().enumerate().filter_map(|(s, &c)| (c == 0).then_some(s)).collect::<Vec<_>>();
    assert_eq!(own.len(), 2);
    let before_state = own[1];
    let started_state = w.state_owner.iter().enumerate().filter_map(|(s, &c)| (c == 2).then_some(s)).next_back().unwrap();
    let before_id = w.st.states[before_state].id;
    let started_id = w.st.states[started_state].id;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions)
        .actions
        .get_mut("on_before_peace_conference_start")
        .unwrap()
        .effects
        .push(script(&format!("if = {{ limit = {{ tag = AAA }} {before_id} = {{ set_state_owner_to = BBB }} }}")));
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions)
        .actions
        .get_mut("on_peaceconference_started")
        .unwrap()
        .effects
        .push(script(&format!("if = {{ limit = {{ tag = AAA }} {started_id} = {{ set_state_owner_to = BBB }} }}")));
    assert!(aoww_core::testkit::steps::hold_peace_conference(&mut w, 1));
    assert_eq!(w.war.peace_pending.len(), 1);
    assert!(w.war.peace_pending[0].states.contains(&(before_state as u32)), "before effect must precede the pending snapshot");
    assert!(!w.war.peace_pending[0].states.contains(&(started_state as u32)), "started effect must follow the pending snapshot");
    assert_eq!(w.state_owner[started_state], 1);
    assert_pairs(&w, "before", "before_from");
    assert_pairs(&w, "started", "started_from");
    assert_eq!(value(&w, 0, "started_after_before"), 1.0);
    assert_eq!(value(&w, 2, "started_after_before"), 1.0);
    assert!(aoww_core::testkit::steps::hold_peace_conference(&mut w, 1));
    assert_pairs(&w, "started", "started_from");
    finish_peace_conference(&mut w, 1);
    assert!(w.war.peace_pending.is_empty());
    assert!(!w.wars.any(1));
    assert_pairs(&w, "ended", "ended_from");
    assert_eq!(value(&w, 0, "ended_after_return"), 1.0);
    assert_eq!(value(&w, 2, "ended_after_return"), 1.0);
    finish_peace_conference(&mut w, 1);
    assert_pairs(&w, "ended", "ended_from");
}

#[test]
fn peace_lifecycle_full_world_pending_save_does_not_reissue_started_and_finishes_once() {
    let mut w = world();
    hooks(&mut w, false);
    prepare_formal(&mut w);
    assert!(aoww_core::testkit::steps::hold_peace_conference(&mut w, 1));
    let mut loaded = save_pending(&w);
    for world in [&mut w, &mut loaded] {
        assert!(aoww_core::testkit::steps::hold_peace_conference(world, 1));
        assert_pairs(world, "before", "before_from");
        assert_pairs(world, "started", "started_from");
        finish_peace_conference(world, 1);
        assert_pairs(world, "ended", "ended_from");
        finish_peace_conference(world, 1);
        assert_pairs(world, "ended", "ended_from");
    }
    assert_eq!(crate::testkit::world_bytes(&w), crate::testkit::world_bytes(&loaded));
}

#[test]
fn peace_lifecycle_white_peace_same_pair_reverse_recursion_and_scope_restore() {
    let mut w = world();
    hooks(&mut w, true);
    w.wars.declare(0, 1);
    let p = w.st.states.iter().enumerate().find(|(s, _)| w.state_owner[*s] == 1).unwrap().1.capital;
    w.controller[p as usize] = aoww_types::CountryId(0);
    w.event_queue.script_from = 2;
    w.event_queue.script_from_state = usize::MAX;
    assert_eq!(aoww_core::testkit::diplomacy::make_white_peace(&mut w, 0, 1), Ok(true));
    assert_eq!(w.event_queue.script_from, 2);
    assert_eq!(w.event_queue.script_from_state, usize::MAX);
    for key in ["before", "started", "ended", "valid_scope", "ended_after_return"] {
        assert_eq!(value(&w, 0, key), 1.0, "{key}");
    }
    for key in ["before_from", "started_from", "ended_from"] {
        assert_eq!(value(&w, 1, key), 1.0);
    }
    assert_eq!(w.controller[p as usize], 1);
    assert_eq!(w.diplomacy.truces.len(), 1);
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("ROOT = { add_to_variable = { restored_root = 1 } } FROM = { add_to_variable = { restored_from = 1 } }"),
        0,
    );
    assert_eq!(value(&w, 0, "restored_root"), 1.0);
    assert_eq!(value(&w, 2, "restored_from"), 1.0);
    crate::assert_world_unchanged!(w, {
        assert_eq!(aoww_core::testkit::diplomacy::make_white_peace(&mut w, 1, 0), Ok(false));
    });
}

#[test]
fn peace_lifecycle_transition_guard_is_world_local_and_deduplicates_pair_identity() {
    let mut first = world();
    let mut second = world();
    hooks(&mut first, false);
    hooks(&mut second, false);
    first.wars.declare(0, 1);
    second.wars.declare(0, 1);
    let guard = Transition::enter(&first, 0, 0, 1).unwrap();
    assert!(Transition::enter(&first, 0, 1, 0).is_none());
    assert_eq!(aoww_core::testkit::diplomacy::make_white_peace(&mut second, 0, 1), Ok(true));
    assert_eq!(value(&second, 0, "before"), 1.0);
    assert_eq!(aoww_core::testkit::diplomacy::make_white_peace(&mut first, 0, 1), Ok(false));
    assert_eq!(value(&first, 0, "before"), 0.0);
    drop(guard);
    assert_eq!(aoww_core::testkit::diplomacy::make_white_peace(&mut first, 0, 1), Ok(true));
    assert_eq!(value(&first, 0, "before"), 1.0);
    fire_peace_conference_action(&mut first, "on_before_peace_conference_start", &[2, 0, 2, 0], &[1, 1]);
    assert_eq!(value(&first, 0, "before"), 2.0);
    assert_eq!(value(&first, 2, "before"), 1.0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed native peace on-action contracts")]
fn native_peace_lifecycle_documented_scopes_and_named_hooks_reach_actual_formal_flow() {
    let root = crate::testkit::game_dir().expect("native data REQUIRED");
    let documentation = crate::pdx::read_text(&root.join("common/on_actions/_documentation.md")).unwrap();
    for name in ["on_before_peace_conference_start", "on_peaceconference_started", "on_peaceconference_ended"] {
        let row = documentation.lines().find(|l| l.contains(&format!("`{name}`"))).unwrap();
        assert!(row.contains("ROOT is winner, FROM is loser") && row.contains("all winners against all losers"));
    }
    let native = crate::on_actions::load(&root);
    for name in ["on_peaceconference_started", "on_peaceconference_ended"] {
        assert!(!native.get(name).expect("native hook REQUIRED").effects.is_empty());
    }
    // Instrument the documented names on a complete small World. This checks
    // actual callback delivery and scope, not the entire native effect body.
    let mut w = world();
    hooks(&mut w, false);
    prepare_formal(&mut w);
    assert!(aoww_core::testkit::steps::hold_peace_conference(&mut w, 1));
    assert_pairs(&w, "before", "before_from");
    assert_pairs(&w, "started", "started_from");
    finish_peace_conference(&mut w, 1);
    assert_pairs(&w, "ended", "ended_from");
}
