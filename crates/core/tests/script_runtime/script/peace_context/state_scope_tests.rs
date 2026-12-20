//! Explicit state ROOT must stay typed across country scopes and nested invocations.
use crate::sim::WarMode;
use aoww_core::pdx::ScriptValue;
use aoww_core::script::OnActionStateContext;
use aoww_core::script::contract::Scope;
use aoww_core::script::contract::scope_trail;
use aoww_core::script::contract::tag_index;
use aoww_core::script::test_runtime::Context;
use aoww_core::script::test_runtime::Invocation;
use aoww_core::script::test_runtime::IsolatedCountries;
use aoww_core::script::test_runtime::ScopeTrail;
use aoww_core::script::test_runtime::current_from_country;
use aoww_core::script::test_runtime::current_raid_context;
use aoww_core::script::test_runtime::current_sp_context;
use aoww_core::script::test_runtime::isolated_scope_frame;
use aoww_core::script::test_runtime::peace_context;
use aoww_core::script::test_runtime::script_number;
use aoww_core::script::test_runtime::trigger_with_isolated_countries;
use aoww_core::script::test_runtime::trigger_with_isolated_state_countries;
use aoww_core::script::test_runtime::variables;
use aoww_core::sim::NONE;
use aoww_core::sim::World;
use aoww_core::testkit::steps::state_arg;
use aoww_core::testkit::steps::state_scope_trigger;
use rayon::prelude::*;

use crate::testkit::script;

#[test]
fn isolated_state_trigger_keeps_root_fromfrom_and_nested_prev_typed() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let state = w.state_owner.iter().position(|&c| c == ger).unwrap();
    w.script_vars.state_flags[state].insert("explicit_state".into());
    let state_id = w.st.states[state].id as f64;
    w.script_vars.country_vars[pol as usize].insert("expected_state".into(), state_id);
    w.script_vars.country_vars[pol as usize].insert("expected_prev".into(), state_id);
    w.script_vars.country_vars[pol as usize].insert("expected_country".into(), ger as f64);
    w.script_vars.country_vars[ger as usize].insert("owner_only".into(), 7.0);
    let before = crate::testkit::world_bytes(&w);
    let query = script(
        "ROOT={has_state_flag=explicit_state} FROM={tag=POL check_variable={expected_state=ROOT expected_prev=PREV expected_country=FROMFROM} PREV={has_state_flag=explicit_state} FROMFROM={tag=GER PREV={tag=POL} ROOT={has_state_flag=explicit_state PREV={tag=GER}}}} FROM.FROM={tag=GER}",
    );
    assert_eq!(trigger_with_isolated_state_countries(&w, &query, state, pol, ger), Some(true));
    for text in [
        "FROM={tag=ROOT}",
        "ROOT={is_owned_by=ROOT}",
        "PREV={always=yes}",
        "FROMFROM={has_state_flag=explicit_state}",
        "check_variable={owner_only=7}",
    ] {
        assert_eq!(trigger_with_isolated_state_countries(&w, &script(text), state, pol, ger), None, "{text}");
    }
    assert_eq!(crate::testkit::world_bytes(&w), before);
    assert!(isolated_scope_frame(&w).is_none());
}

#[test]
fn isolated_state_trigger_masks_outer_context_and_restores_frames_on_unwind() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let state = w.state_owner.iter().position(|&c| c == ger).unwrap();
    w.script_vars.country_vars[pol as usize].insert("expected".into(), 7.0);
    w.event_queue.script_from = ger;
    w.event_queue.script_from_state = state;
    let project = crate::sim::special_projects::SpCtx { country: ger, ..Default::default() };
    w.strategic.special_projects.sp_ctx = Some(project);
    let _peace =
        Invocation::enter(Context { world: &w as *const World as usize, conference: 0, bidder: ger, recipient: ger, giver: pol, state });
    let _on_action = OnActionStateContext::enter(&w, Some(state));
    assert!(peace_context(&w).is_some());
    assert_eq!(current_sp_context(&w), Some(project));
    assert_eq!(
        trigger_with_isolated_state_countries(&w, &script("ROOT={is_owned_by=GER} FROM={tag=POL} FROMFROM={tag=GER}"), state, pol, ger),
        Some(true)
    );
    let _outer = IsolatedCountries::enter(&w, Some(ger));
    let _trail = ScopeTrail::enter(Scope::Country(ger));
    let _variables = variables::Evaluation::enter(&w).unwrap();
    variables::store_temp("ambient", Some(7.0));
    let before = crate::testkit::world_bytes(&w);
    assert_eq!(trigger_with_isolated_state_countries(&w, &script("FROM={tag=POL} FROMFROM={tag=GER}"), state, pol, ger), Some(true));
    assert_eq!(trigger_with_isolated_state_countries(&w, &script("FROM={check_variable={expected=ambient}}"), state, pol, ger), None);
    assert_eq!(trigger_with_isolated_state_countries(&w, &script("FROM.owner={always=yes}"), state, pol, ger), None);
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _inner = IsolatedCountries::enter_scopes(&w, Some(Scope::State(state)), Some(pol), Some(ger));
        let _scratch = variables::IsolatedEvaluation::enter();
        assert!(peace_context(&w).is_none());
        assert!(current_sp_context(&w).is_none());
        assert!(current_raid_context(&w).is_none());
        assert!(crate::script::current_from_state(&w).is_none());
        assert!(crate::script::current_from_from_state(&w).is_none());
        assert_eq!(tag_index(&w, "ROOT", ger, Scope::State(state)), None);
        assert_eq!(state_arg(&w, &ScriptValue::Scalar("ROOT".into())), Some(state));
        assert_eq!(state_arg(&w, &ScriptValue::Scalar("FROMFROM".into())), None);
        assert_eq!(trigger_with_isolated_countries(&w, &script("ROOT={tag=GER} FROMFROM={always=yes}"), ger, None), None);
        panic!("synthetic state invocation unwind");
    }));
    assert!(panic.is_err());
    assert_eq!(variables::temp("ambient"), Some(7.0));
    assert_eq!(current_from_country(&w), ger);
    assert_eq!(scope_trail(), vec![Scope::Country(ger)]);
    assert_eq!(crate::testkit::world_bytes(&w), before);
}

#[test]
fn isolated_state_trigger_rejects_invalid_bindings_and_preserves_parallel_queries() {
    let (w, _) = crate::testkit::world(WarMode::None);
    let before = crate::testkit::world_bytes(&w);
    for (state, from, from_from) in [(usize::MAX, 0, 0), (0, NONE, 0), (0, 0, NONE)] {
        assert_eq!(trigger_with_isolated_state_countries(&w, &script("always=yes"), state, from, from_from), None);
    }
    let query = script("ROOT={always=yes} FROM={always=yes} FROMFROM={always=yes}");
    let run = |threads| {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            (0..16usize).into_par_iter().map(|_| trigger_with_isolated_state_countries(&w, &query, 0, 0, 0)).collect::<Vec<_>>()
        })
    };
    assert_eq!(run(1), vec![Some(true); 16]);
    assert_eq!(run(1), run(8));
    assert_eq!(crate::testkit::world_bytes(&w), before);
}

#[test]
fn state_impassable_trigger_reads_history_flag_and_rejects_invalid_scope_or_boolean() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    for blocked in [false, true] {
        std::sync::Arc::make_mut(&mut w.st).states[0].impassable = blocked;
        assert_eq!(trigger_with_isolated_state_countries(&w, &script("impassable=yes"), 0, 0, 0), Some(blocked));
        assert_eq!(trigger_with_isolated_state_countries(&w, &script("impassable=no"), 0, 0, 0), Some(!blocked));
    }
    for text in ["impassable=invalid", "impassable>yes", "impassable={always=yes}", "FROM={impassable=no}"] {
        assert_eq!(trigger_with_isolated_state_countries(&w, &script(text), 0, 0, 0), None, "{text}");
    }
    assert_eq!(crate::script::conditions::trigger(&w, &script("impassable=no"), 0), None);
    assert_eq!(state_scope_trigger(&w, &script("impassable=no"), 0, usize::MAX), None);
}

#[test]
fn state_core_country_count_reads_live_effects_and_includes_dead_core_countries() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let state = w.state_grid.state_cores.iter().position(|cores| !cores.contains(&pol)).unwrap();
    let state_id = w.st.states[state].id;
    let initial = w.state_grid.state_cores[state].len();
    let query = |count| script(&format!("check_variable={{var=core_countries^num value={count}}}"));
    assert_eq!(trigger_with_isolated_state_countries(&w, &query(initial), state, ger, pol), Some(true));
    crate::script::effect_dispatch::run_effects(&mut w, &script(&format!("add_state_core={state_id}")), pol);
    assert_eq!(w.state_grid.state_cores[state].len(), initial + 1);
    assert_eq!(trigger_with_isolated_state_countries(&w, &query(initial + 1), state, ger, pol), Some(true));
    let before = crate::testkit::world_bytes(&w);
    // This clone is only a read-only query witness; it is never serialized as a
    // world with country entities that have not undergone the death cleanup.
    let mut dead = w.clone();
    dead.alive[pol as usize] = false;
    assert_eq!(trigger_with_isolated_state_countries(&dead, &query(initial + 1), state, ger, pol), Some(true));
    w.script_vars.country_vars[ger as usize].insert("core_countries^num".into(), initial as f64);
    assert_eq!(trigger_with_isolated_countries(&w, &query(initial), ger, Some(pol)), None);
    w.script_vars.country_vars[ger as usize].remove("core_countries^num");
    assert_eq!(crate::testkit::world_bytes(&w), before);
    crate::script::effect_dispatch::run_effects(&mut w, &script(&format!("remove_state_core={state_id}")), pol);
    assert_eq!(w.state_grid.state_cores[state].len(), initial);
    assert_eq!(trigger_with_isolated_state_countries(&w, &query(initial), state, ger, pol), Some(true));
    let operand = ScriptValue::Scalar("core_countries^num".into());
    assert_eq!(script_number(&w, &operand, ger, Scope::State(usize::MAX)), None);
}
