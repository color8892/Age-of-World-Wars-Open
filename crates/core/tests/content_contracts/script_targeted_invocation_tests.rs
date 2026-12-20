//! Fresh targeted helper frames replace ambient contexts and restore them on exit.
use aoww_core::script::contract::isolated_root as isolated_scope_frame;
use aoww_core::script::contract::targeted_invocation_trigger;
use aoww_core::script::contract::with_targeted_invocation;
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::targeted_decisions::launch_targeted;
use aoww_core::targeted_decision_candidates::TargetId;
use aoww_core::targeted_decision_data::TargetedDecisionData;
use aoww_core::targeted_decision_runtime::TargetScope;
use aoww_core::{
    script::contract::{Scope, enter_previous, enter_scopes},
    sim::{NONE, World},
};
use std::sync::Arc;

use aoww_core::testkit::script;

fn owner_self() -> &'static str {
    "ROOT = { tag = AAA } PREV = { tag = AAA } FROM = { tag = AAA } FROMFROM = { tag = AAA }"
}

fn world() -> (World, usize) {
    let data = aoww_core::testkit::grid_data(18, 6, &["AAA", "BBB", "CCC"], 2, 20);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 6, 0)), &data, WarMode::None, 1.0);
    let state = w.state_owner.iter().position(|&owner| owner == 2).unwrap();
    let id = w.st.states[state].id;
    w.script_vars.state_flags[state].insert("target_state".into());
    w.script_vars.country_vars[0].insert("expected".into(), 7.0);
    w.politics.political_power[0] = 50_000;
    let receiver = ["root_receipt", "prev_receipt", "from_receipt"]
        .iter()
        .map(|name| format!("{name} = {{ targets = {{ CCC }} days_decision_timeout = 3 selectable_mission = yes }}"))
        .collect::<Vec<_>>()
        .join(" ");
    let source = format!(
        r#"cat = {{
            main = {{
                targets = {{ BBB }}
                days_remove = 2
                target_root_trigger = {{ {self_gate} }}
                target_trigger = {{ ROOT = {{ tag = AAA }} PREV = {{ tag = AAA }} FROM = {{ tag = BBB }} FROMFROM = {{ tag = BBB }} }}
                available = {{ ROOT = {{ tag = AAA }} PREV = {{ tag = AAA }} FROM = {{ tag = BBB }} FROMFROM = {{ tag = BBB }} }}
                complete_effect = {{
                    activate_targeted_decision = {{ decision = root_receipt target = ROOT }}
                    activate_targeted_decision = {{ decision = prev_receipt target = PREV }}
                    activate_targeted_decision = {{ decision = from_receipt target = FROM }}
                    FROMFROM = {{ set_country_flag = callback_target_chain }}
                    FROM.FROM.FROM = {{ set_country_flag = callback_repeated_target_chain }}
                }}
            }}
            state_main = {{
                state_target = yes
                targets = {{ {id} }}
                days_remove = 2
                target_root_trigger = {{ {self_gate} }}
                target_trigger = {{ ROOT = {{ tag = AAA }} PREV = {{ tag = AAA }} FROM = {{ has_state_flag = target_state }} FROMFROM = {{ has_state_flag = target_state }} }}
                available = {{ ROOT = {{ tag = AAA }} PREV = {{ tag = AAA }} FROM = {{ has_state_flag = target_state }} FROMFROM = {{ has_state_flag = target_state }} }}
                complete_effect = {{
                    activate_targeted_decision = {{ decision = root_receipt target = ROOT }}
                    activate_targeted_decision = {{ decision = prev_receipt target = PREV }}
                    activate_targeted_decision = {{ decision = from_receipt target = FROM }}
                    FROMFROM = {{ set_state_flag = callback_target_chain }}
                    FROM.FROM.FROM = {{ set_state_flag = callback_repeated_target_chain }}
                }}
            }}
            {receiver}
        }}"#,
        self_gate = owner_self(),
    );
    let st = Arc::get_mut(&mut w.st).unwrap();
    st.targeted_decisions = Arc::new(TargetedDecisionData::from_str("fresh-targeted.txt", &source));
    let mut categories = aoww_core::decisions::DecisionData::default();
    categories.categories.push(aoww_core::decisions::Category {
        id: "cat".into(),
        available: Some(script(owner_self())),
        ..Default::default()
    });
    st.decision_data = Arc::new(categories);
    (w, state)
}

fn receipt(w: &World, decision: &str, target: TargetId) {
    let row = aoww_core::sim::targeted_runtime_state::targeted_runtime_instance(w, CountryId(0), "cat", decision, target).unwrap();
    assert_eq!((row.state, row.timer), (0, Some(3)));
    assert!(row.unresolved.is_none());
}

#[test]
fn targeted_invocation_owner_only_defaults_all_links_to_owner_without_mutation() {
    let (mut w, state) = world();
    w.event_queue.script_from = 2;
    w.event_queue.script_from_state = state;
    let _outer = enter_scopes(&w, Some(Scope::State(state)), Some(2), Some(2));
    let _trail = enter_previous(Scope::State(state));
    let before = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(targeted_invocation_trigger(&w, &script(owner_self()), CountryId(0), None), Some(true));
    assert_eq!(targeted_invocation_trigger(&w, &script("FROM.FROM.FROM = { tag = AAA }"), CountryId(0), None), Some(true));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert_eq!((w.event_queue.script_from, w.event_queue.script_from_state), (2, state));
    assert_eq!(isolated_scope_frame(&w).unwrap(), Some(Scope::State(state)));
    assert_eq!(aoww_core::script::contract::scope_trail(), vec![Scope::State(state)]);
}

#[test]
fn targeted_invocation_typed_country_and_state_from_chains_ignore_ambient_root() {
    let (w, state) = world();
    let _outer = enter_scopes(&w, Some(Scope::State(state)), Some(2), Some(2));
    let _trail = enter_previous(Scope::State(state));
    let before = aoww_core::sim::world_day::checksum(&w);
    for (target, chain) in [(TargetScope::Country(1), "tag = BBB"), (TargetScope::State(state), "has_state_flag = target_state")] {
        let check = script(&format!(
            "ROOT = {{ tag = AAA }} PREV = {{ tag = AAA }} FROM = {{ {chain} }} FROMFROM = {{ {chain} }} FROM.FROM.FROM = {{ {chain} }}"
        ));
        assert_eq!(targeted_invocation_trigger(&w, &check, CountryId(0), Some(target)), Some(true));
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

#[test]
fn targeted_invocation_frame_binding_does_not_invent_temporary_store_lifetime() {
    let (mut w, state) = world();
    let _outer = enter_scopes(&w, Some(Scope::State(state)), Some(2), Some(2));
    let _variables = aoww_core::script::contract::evaluation(&w).unwrap();
    aoww_core::script::contract::store_temp("ambient", Some(7.0));
    assert_eq!(aoww_core::script::contract::temp("ambient"), Some(7.0));
    let check = script("check_variable = { expected = ambient }");
    assert_eq!(targeted_invocation_trigger(&w, &check, CountryId(0), None), Some(true));
    with_targeted_invocation(&mut w, CountryId(0), Some(TargetScope::Country(1)), |_| {
        assert_eq!(aoww_core::script::contract::temp("ambient"), Some(7.0));
        aoww_core::script::contract::store_temp("inner", Some(99.0));
    })
    .unwrap();
    assert_eq!(aoww_core::script::contract::temp("ambient"), Some(7.0));
    assert_eq!(aoww_core::script::contract::temp("inner"), Some(99.0));
    assert_eq!(isolated_scope_frame(&w).unwrap(), Some(Scope::State(state)));
}

#[test]
fn targeted_invocation_actual_country_launch_uses_fresh_root_prev_and_target_chain() {
    let (mut w, state) = world();
    w.event_queue.script_from = 2;
    w.event_queue.script_from_state = state;
    let _outer = enter_scopes(&w, Some(Scope::State(state)), Some(2), Some(2));
    let _trail = enter_previous(Scope::State(state));
    let _variables = aoww_core::script::contract::evaluation(&w).unwrap();
    aoww_core::script::contract::store_temp("ambient", Some(7.0));
    let offer = aoww_core::sim::targeted_decision_frontend::targeted_offers(&mut w, 0)
        .into_iter()
        .find(|offer| offer.decision == "main" && offer.target == Some(TargetId::Country(1)))
        .unwrap();
    assert_eq!(
        offer.verdict,
        aoww_core::targeted_decision_runtime::TargetedVerdict::Allowed,
        "the UI must use the same fresh owner/target gates under a parent state invocation"
    );
    launch_targeted(&mut w, 0, "cat", "main", TargetId::Country(1)).unwrap();
    receipt(&w, "root_receipt", TargetId::Country(0));
    receipt(&w, "prev_receipt", TargetId::Country(0));
    receipt(&w, "from_receipt", TargetId::Country(1));
    assert!(w.script_vars.flags[1].contains("callback_target_chain"));
    assert!(w.script_vars.flags[1].contains("callback_repeated_target_chain"));
    assert!(!w.script_vars.flags[0].contains("callback_target_chain") && !w.script_vars.flags[2].contains("callback_target_chain"));
    assert_eq!((w.event_queue.script_from, w.event_queue.script_from_state), (2, state));
    assert_eq!(aoww_core::script::contract::temp("ambient"), Some(7.0));
    assert_eq!(isolated_scope_frame(&w).unwrap(), Some(Scope::State(state)));
    assert_eq!(aoww_core::script::contract::scope_trail(), vec![Scope::State(state)]);
}

#[test]
fn targeted_invocation_actual_state_launch_keeps_fromfrom_as_the_state() {
    let (mut w, state) = world();
    let id = w.st.states[state].id;
    let _outer = enter_scopes(&w, Some(Scope::Country(2)), Some(2), Some(2));
    let _trail = enter_previous(Scope::Country(2));
    let offer = aoww_core::sim::targeted_decision_frontend::targeted_offers(&mut w, 0)
        .into_iter()
        .find(|offer| offer.decision == "state_main" && offer.target == Some(TargetId::State(id)))
        .unwrap();
    assert_eq!(offer.verdict, aoww_core::targeted_decision_runtime::TargetedVerdict::Allowed);
    launch_targeted(&mut w, 0, "cat", "state_main", TargetId::State(id)).unwrap();
    receipt(&w, "root_receipt", TargetId::Country(0));
    receipt(&w, "prev_receipt", TargetId::Country(0));
    receipt(&w, "from_receipt", TargetId::State(id));
    assert!(w.script_vars.state_flags[state].contains("callback_target_chain"));
    assert!(w.script_vars.state_flags[state].contains("callback_repeated_target_chain"));
    assert!(!w.script_vars.flags[2].contains("callback_target_chain"), "state owner is not the target frame");
    assert_eq!(isolated_scope_frame(&w).unwrap(), Some(Scope::Country(2)));
}

#[test]
fn targeted_invocation_panic_restores_frames_without_reverting_temporary_writes() {
    let (mut w, state) = world();
    w.event_queue.script_from = 2;
    w.event_queue.script_from_state = state;
    let _outer = enter_scopes(&w, Some(Scope::State(state)), Some(2), Some(2));
    let _trail = enter_previous(Scope::State(state));
    let _variables = aoww_core::script::contract::evaluation(&w).unwrap();
    aoww_core::script::contract::store_temp("ambient", Some(7.0));
    let before = aoww_core::sim::world_day::checksum(&w);
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = with_targeted_invocation(&mut w, CountryId(0), Some(TargetScope::State(state)), |inner| {
            assert_eq!(aoww_core::script::contract::temp("ambient"), Some(7.0));
            assert_eq!(
                aoww_core::script::conditions::trigger(
                    inner,
                    &script(
                        "ROOT = { tag = AAA } PREV = { tag = AAA } FROM = { has_state_flag = target_state } FROMFROM = { has_state_flag = target_state }"
                    ),
                    0
                ),
                Some(true)
            );
            aoww_core::script::contract::store_temp("ambient", Some(99.0));
            panic!("fresh targeted invocation unwind");
        });
    }));
    assert!(outcome.is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert_eq!(aoww_core::script::contract::temp("ambient"), Some(99.0));
    assert_eq!((w.event_queue.script_from, w.event_queue.script_from_state), (2, state));
    assert_eq!(isolated_scope_frame(&w).unwrap(), Some(Scope::State(state)));
    assert_eq!(aoww_core::script::contract::scope_trail(), vec![Scope::State(state)]);
}

#[test]
fn targeted_invocation_invalid_bindings_do_not_enter_or_mutate_the_world() {
    let (mut w, _) = world();
    let before = aoww_core::sim::world_day::checksum(&w);
    for (owner, target) in [(NONE, None), (0, Some(TargetScope::Country(NONE))), (0, Some(TargetScope::State(usize::MAX)))] {
        assert_eq!(targeted_invocation_trigger(&w, &script("always = yes"), CountryId(owner), target), None);
        assert!(
            with_targeted_invocation(&mut w, CountryId(owner), target, |inner| inner.script_vars.flags[0].insert("must_not_run".into()))
                .is_err()
        );
    }
    assert!(!w.script_vars.flags[0].contains("must_not_run"));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(isolated_scope_frame(&w).is_none());
}

#[test]
fn targeted_invocation_callback_created_instances_keep_full_save_continuation() {
    let (mut w, state) = world();
    let id = w.st.states[state].id;
    launch_targeted(&mut w, 0, "cat", "state_main", TargetId::State(id)).unwrap();
    let bytes = aoww_core::testkit::encode_world_with_header(&w).unwrap();
    let (mut loaded, _) = world();
    aoww_core::testkit::load_complete(&mut loaded, bytes).unwrap();
    assert_eq!(loaded.statecraft.targeted.runtime, w.statecraft.targeted.runtime);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    receipt(&loaded, "from_receipt", TargetId::State(id));
    for _ in 0..6 {
        aoww_core::testkit::steps::tick_targeted_decisions(&mut w);
        aoww_core::testkit::steps::tick_targeted_decisions(&mut loaded);
        assert_eq!(loaded.statecraft.targeted.runtime, w.statecraft.targeted.runtime);
        assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    }
}
