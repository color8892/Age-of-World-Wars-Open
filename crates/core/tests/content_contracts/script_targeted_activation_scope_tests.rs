//! Typed target selectors use their actual frames, never an owner's substitute.
use aoww_core::script::contract::isolated_root as isolated_scope_frame;
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::targeted_decision_candidates::TargetId;
use aoww_core::targeted_decision_data::TargetedDecisionData;
use aoww_core::testkit::scenarios::occupation_threshold_effect;
use aoww_core::testkit::steps::expire_wargoals;
use aoww_core::{
    script::contract::{Scope, enter_previous, enter_scopes},
    sim::{NONE, World},
};
use std::sync::Arc;

use aoww_core::testkit::script;

fn world() -> World {
    let data = aoww_core::testkit::grid_data(18, 6, &["AAA", "BBB", "CCC"], 2, 20);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 6, 0)), &data, WarMode::None, 1.0);
    let body = ["root", "prev", "state", "typed", "this", "from", "after"]
        .iter()
        .map(|name| format!("{name} = {{ targets = {{ CCC }} days_decision_timeout = 3 selectable_mission = yes }}"))
        .collect::<Vec<_>>()
        .join(" ");
    Arc::get_mut(&mut w.st).unwrap().targeted_decisions =
        Arc::new(TargetedDecisionData::from_str("activation-scopes.txt", &format!("cat = {{ {body} }}")));
    w
}

fn assert_pending(w: &World, actor: u16, decision: &str, target: TargetId) {
    let row = aoww_core::sim::targeted_runtime_state::targeted_runtime_instance(w, CountryId(actor), "cat", decision, target).unwrap();
    assert_eq!((row.state, row.timer), (0, Some(3)));
    assert!(row.unresolved.is_none());
}

fn foreign_state(w: &World) -> usize {
    w.state_owner.iter().position(|&owner| owner == 2).unwrap()
}

#[test]
fn targeted_activation_nested_country_root_and_prev_keep_the_callers_identity() {
    let mut w = world();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "BBB = { activate_targeted_decision = { decision = root target = ROOT } activate_targeted_decision = { decision = prev target = PREV } }",
        ),
        0,
    );
    assert_pending(&w, 1, "root", TargetId::Country(0));
    assert_pending(&w, 1, "prev", TargetId::Country(0));
    assert!(w.statecraft.targeted.runtime[0].is_empty());
    assert!(
        aoww_core::sim::targeted_runtime_state::targeted_runtime_instance(&w, CountryId(1), "cat", "root", TargetId::Country(1)).is_none()
    );
}

#[test]
fn targeted_activation_state_previous_scope_is_the_state_not_its_owner() {
    let mut w = world();
    let state = foreign_state(&w);
    let id = w.st.states[state].id;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!(
            "{id} = {{ BBB = {{ activate_targeted_decision = {{ decision = state target = PREV }} activate_targeted_decision = {{ decision = root target = ROOT }} }} }}"
        )),
        0,
    );
    assert_pending(&w, 1, "state", TargetId::State(id));
    assert_pending(&w, 1, "root", TargetId::Country(0));
    assert!(
        aoww_core::sim::targeted_runtime_state::targeted_runtime_instance(&w, CountryId(1), "cat", "state", TargetId::Country(2)).is_none()
    );
}

#[test]
fn targeted_activation_same_scope_nesting_does_not_replace_previous_scope() {
    let mut w = world();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("BBB = { BBB = { activate_targeted_decision = { decision = prev target = PREV } } }"),
        0,
    );
    assert_pending(&w, 1, "prev", TargetId::Country(0));
    assert!(
        aoww_core::sim::targeted_runtime_state::targeted_runtime_instance(&w, CountryId(1), "cat", "prev", TargetId::Country(1)).is_none()
    );
}

#[test]
fn targeted_activation_isolated_occupation_state_root_keeps_its_type() {
    let mut w = world();
    let state = foreign_state(&w);
    let id = w.st.states[state].id;
    w.event_queue.script_from = 2;
    w.event_queue.script_from_state = state;
    occupation_threshold_effect(
        &mut w,
        &script("FROM = { activate_targeted_decision = { decision = typed target = ROOT } }"),
        aoww_core::script::OccupationScope::State { state, occupier: 0, occupied: 2 },
    )
    .unwrap();
    assert_pending(&w, 0, "typed", TargetId::State(id));
    assert!(
        aoww_core::sim::targeted_runtime_state::targeted_runtime_instance(&w, CountryId(0), "cat", "typed", TargetId::Country(0)).is_none()
    );
    assert_eq!((w.event_queue.script_from, w.event_queue.script_from_state), (2, state));
    assert!(isolated_scope_frame(&w).is_none());
}

#[test]
fn targeted_activation_unbound_isolated_root_does_not_fall_back_to_lexical_country() {
    let mut w = world();
    let before = aoww_core::sim::world_day::checksum(&w);
    {
        let _isolated = enter_scopes(&w, None, Some(2), None);
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script("BBB = { activate_targeted_decision = { decision = root target = ROOT } }"),
            0,
        );
    }
    assert!(w.statecraft.targeted.runtime.iter().all(Vec::is_empty));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "diagnostics do not publish a fabricated runtime");
    assert!(w.event_queue.script_reward_failures.iter().any(|(_, key)| key == "activate_targeted_decision_unresolved"));
}

#[test]
fn targeted_activation_invalid_root_country_and_state_frames_are_not_published() {
    for root in [Scope::Country(NONE), Scope::State(usize::MAX)] {
        let mut w = world();
        let before = aoww_core::sim::world_day::checksum(&w);
        {
            let _isolated = enter_scopes(&w, Some(root), None, None);
            aoww_core::script::contract::effects(
                &mut w,
                &script("activate_targeted_decision = { decision = root target = ROOT }"),
                0,
                Scope::Country(1),
            );
        }
        assert!(w.statecraft.targeted.runtime.iter().all(Vec::is_empty), "{root:?}");
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
        assert!(w.event_queue.script_reward_failures.iter().any(|(_, key)| key == "activate_targeted_decision_unresolved"));
    }
}

#[test]
fn targeted_activation_missing_from_is_unknown_without_actor_fallback() {
    let mut w = world();
    assert_eq!((w.event_queue.script_from, w.event_queue.script_from_state), (NONE, usize::MAX));
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("BBB = { activate_targeted_decision = { decision = from target = FROM } }"),
        0,
    );
    assert!(w.statecraft.targeted.runtime.iter().all(Vec::is_empty));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(w.event_queue.script_reward_failures.iter().any(|(_, key)| key == "activate_targeted_decision_unresolved"));
}

#[test]
fn targeted_activation_top_level_missing_prev_is_unknown_instead_of_this() {
    let mut w = world();
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("activate_targeted_decision = { decision = prev target = PREV }"), 0);
    assert!(w.statecraft.targeted.runtime.iter().all(Vec::is_empty));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(w.event_queue.script_reward_failures.iter().any(|(_, key)| key == "activate_targeted_decision_unresolved"));
}

#[test]
fn targeted_activation_unsupported_previous_scope_never_becomes_its_country_owner() {
    for previous in [Scope::Character(0), Scope::Mio(0), Scope::Unit(0)] {
        let mut w = world();
        let before = aoww_core::sim::world_day::checksum(&w);
        {
            // A represented non-country/state frame is not a target identity,
            // regardless of whether an ownership lookup could find a country.
            let _previous = enter_previous(previous);
            aoww_core::script::contract::effects(
                &mut w,
                &script("activate_targeted_decision = { decision = prev target = PREV }"),
                0,
                Scope::Country(1),
            );
        }
        assert!(w.statecraft.targeted.runtime.iter().all(Vec::is_empty), "{previous:?}");
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
        assert!(w.event_queue.script_reward_failures.iter().any(|(_, key)| key == "activate_targeted_decision_unresolved"));
    }
}

#[test]
fn targeted_activation_this_and_from_keep_existing_country_and_state_bindings() {
    let mut w = world();
    w.event_queue.script_from = 2;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "BBB = { activate_targeted_decision = { decision = this target = THIS } activate_targeted_decision = { decision = from target = FROM } }",
        ),
        0,
    );
    assert_pending(&w, 1, "this", TargetId::Country(1));
    assert_pending(&w, 1, "from", TargetId::Country(2));
    let state = foreign_state(&w);
    w.event_queue.script_from_state = state;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("BBB = { activate_targeted_decision = { decision = state target = FROM } }"),
        0,
    );
    assert_pending(&w, 1, "state", TargetId::State(w.st.states[state].id));
    assert_eq!((w.event_queue.script_from, w.event_queue.script_from_state), (2, state));
}

#[test]
fn targeted_activation_unwinding_scope_frame_restores_outer_root_and_prev() {
    let mut w = world();
    let state = foreign_state(&w);
    let _outer = enter_scopes(&w, Some(Scope::Country(2)), None, None);
    let _outer_trail = enter_previous(Scope::Country(2));
    let interrupted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _inner = enter_scopes(&w, Some(Scope::State(state)), None, None);
        let _inner_trail = enter_previous(Scope::State(state));
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script("BBB = { activate_targeted_decision = { decision = typed target = ROOT } }"),
            0,
        );
        panic!("test scope restoration");
    }));
    assert!(interrupted.is_err());
    assert_pending(&w, 1, "typed", TargetId::State(w.st.states[state].id));
    aoww_core::script::contract::effects(
        &mut w,
        &script(
            "activate_targeted_decision = { decision = after target = ROOT } activate_targeted_decision = { decision = prev target = PREV }",
        ),
        0,
        Scope::Country(1),
    );
    assert_pending(&w, 1, "after", TargetId::Country(2));
    assert_pending(&w, 1, "prev", TargetId::Country(2));
}

#[test]
fn targeted_activation_wargoal_expiry_hook_uses_recipient_prev_and_actor_root_once() {
    let mut w = world();
    let mut hooks = aoww_core::on_actions::OnActionsData::default();
    hooks.actions.insert("on_wargoal_expire".into(), aoww_core::on_actions::OnActionDef {
        effects: vec![script("activate_targeted_decision = { decision = prev target = PREV } PREV = { activate_targeted_decision = { decision = root target = ROOT } }")],
        ..Default::default()
    });
    Arc::get_mut(&mut w.st).unwrap().on_actions = Arc::new(hooks);
    aoww_core::sim::wargoals::grant_wargoal_with_duration(&mut w, CountryId(0), 1, Some("take_state"), 1).unwrap();
    let state = foreign_state(&w);
    w.event_queue.script_from = 2;
    w.event_queue.script_from_state = state;
    let _parent = enter_previous(Scope::Country(2));
    w.day = 1;
    assert_eq!(expire_wargoals(&mut w), vec![(0, 1, "take_state".into())]);
    assert_pending(&w, 0, "prev", TargetId::Country(1));
    assert_pending(&w, 1, "root", TargetId::Country(0));
    assert_eq!((w.event_queue.script_from, w.event_queue.script_from_state), (2, state));
    let retained = w.statecraft.targeted.runtime.clone();
    let checksum = aoww_core::sim::world_day::checksum(&w);
    assert!(expire_wargoals(&mut w).is_empty());
    assert_eq!(w.statecraft.targeted.runtime, retained);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum, "repeated expiry cannot reactivate or duplicate the receipt");
    aoww_core::script::contract::effects(
        &mut w,
        &script("activate_targeted_decision = { decision = after target = PREV }"),
        0,
        Scope::Country(1),
    );
    assert_pending(&w, 1, "after", TargetId::Country(2));
}

#[test]
fn targeted_activation_typed_targets_survive_full_current_save_and_timer_continuation() {
    let mut w = world();
    let state = foreign_state(&w);
    let id = w.st.states[state].id;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!(
            "{id} = {{ BBB = {{ activate_targeted_decision = {{ decision = state target = PREV }} activate_targeted_decision = {{ decision = root target = ROOT }} }} }}"
        )),
        0,
    );
    let bytes = aoww_core::testkit::encode_world_with_header(&w).unwrap();
    let mut loaded = world();
    aoww_core::testkit::load_complete(&mut loaded, bytes).unwrap();
    assert_eq!(loaded.statecraft.targeted.runtime, w.statecraft.targeted.runtime);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    assert_pending(&loaded, 1, "state", TargetId::State(id));
    assert_pending(&loaded, 1, "root", TargetId::Country(0));
    for _ in 0..6 {
        aoww_core::testkit::steps::tick_targeted_decisions(&mut w);
        aoww_core::testkit::steps::tick_targeted_decisions(&mut loaded);
        assert_eq!(loaded.statecraft.targeted.runtime, w.statecraft.targeted.runtime);
        assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    }
}
