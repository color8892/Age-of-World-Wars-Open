//! Country-only invocations must not borrow the surrounding event's scopes.
use crate::sim::CountryId;
use crate::sim::WarMode;
use aoww_core::script::OnActionStateContext;
use aoww_core::script::contract::Scope;
use aoww_core::script::contract::scope_trail;
use aoww_core::script::test_runtime::Context;
use aoww_core::script::test_runtime::CountryFrom;
use aoww_core::script::test_runtime::Invocation;
use aoww_core::script::test_runtime::IsolatedCountries;
use aoww_core::script::test_runtime::ScopeTrail;
use aoww_core::script::test_runtime::current_from_country;
use aoww_core::script::test_runtime::current_sp_context;
use aoww_core::script::test_runtime::isolated_country_frame;
use aoww_core::script::test_runtime::peace_context;
use aoww_core::script::test_runtime::previous_scope;
use aoww_core::script::test_runtime::trigger_with_isolated_countries;
use aoww_core::script::test_runtime::variables;
use aoww_core::sim::NONE;
use aoww_core::sim::World;

use crate::testkit::script;

#[test]
fn isolated_country_trigger_binds_root_from_and_new_nested_prev_read_only() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    w.script_vars.flags[ger as usize].insert("occupier".into());
    w.script_vars.flags[pol as usize].insert("occupied".into());
    let before = crate::sim::world_day::checksum(&w);
    let check = script(
        "ROOT = { tag = GER has_country_flag = occupier } FROM = { tag = POL has_country_flag = occupied PREV = { tag = GER } ROOT = { tag = GER PREV = { tag = POL } } }",
    );
    assert_eq!(trigger_with_isolated_countries(&w, &check, ger, Some(pol)), Some(true));
    assert_eq!(trigger_with_isolated_countries(&w, &script("tag = GER"), ger, None), Some(true));
    assert_eq!(crate::sim::world_day::checksum(&w), before);
    assert_eq!(isolated_country_frame(&w), None);
}

#[test]
fn isolated_country_trigger_absent_from_masks_state_country_and_on_action_history() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    w.event_queue.script_from = pol;
    let state = w.state_owner.iter().position(|&owner| owner == ger).unwrap();
    w.event_queue.script_from_state = state;
    let _country = CountryFrom::enter(&w, CountryId(pol));
    let _state = OnActionStateContext::enter(&w, Some(state));
    let _trail = ScopeTrail::enter(Scope::Country(pol));
    let _current = ScopeTrail::enter(Scope::Country(ger));
    assert_eq!(crate::script::conditions::trigger(&w, &script("FROM = { is_owned_by = GER } PREV = { tag = POL }"), ger), Some(true));
    let before = crate::sim::world_day::checksum(&w);
    for text in [
        "FROM = { always = yes }",
        "FROM.owner = { always = yes }",
        "FROMFROM = { always = yes }",
        "FROM.FROM = { always = yes }",
        "PREV = { always = yes }",
        "tag = PREV",
        "tag = FROM",
    ] {
        assert_eq!(trigger_with_isolated_countries(&w, &script(text), ger, None), None, "{text}");
    }
    assert_eq!(trigger_with_isolated_countries(&w, &script("FROM = { tag = POL }"), ger, Some(pol)), Some(true));
    assert_eq!((w.event_queue.script_from, w.event_queue.script_from_state), (pol, state));
    assert_eq!(crate::script::current_from_state(&w), Some(state));
    assert_eq!(crate::script::current_from_from_state(&w), Some(state));
    assert_eq!(previous_scope(&w, Scope::Country(ger)), Some(Scope::Country(pol)));
    assert_eq!(crate::sim::world_day::checksum(&w), before);
}

#[test]
fn isolated_country_trigger_masks_peace_root_chain_numeric_operands_and_project_context() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    w.script_vars.country_vars[ger as usize].insert("expected_root".into(), ger as f64);
    let project = crate::sim::special_projects::SpCtx { country: pol, ..Default::default() };
    w.strategic.special_projects.sp_ctx = Some(project);
    let _peace =
        Invocation::enter(Context { world: &w as *const World as usize, conference: 0, bidder: pol, recipient: ger, giver: pol, state: 0 });
    assert_eq!(
        crate::script::conditions::trigger(&w, &script("ROOT = { tag = POL } FROM = { tag = GER } FROMFROM = { tag = POL }"), ger),
        Some(true)
    );
    assert_eq!(current_sp_context(&w), Some(project));
    let before = crate::sim::world_day::checksum(&w);
    assert_eq!(
        trigger_with_isolated_countries(
            &w,
            &script("ROOT = { tag = GER } FROM = { tag = POL } check_variable = { expected_root = ROOT }"),
            ger,
            Some(pol)
        ),
        Some(true)
    );
    assert_eq!(trigger_with_isolated_countries(&w, &script("FROM = { always = yes }"), ger, None), None);
    assert_eq!(trigger_with_isolated_countries(&w, &script("check_variable = { expected_root = FROMFROM }"), ger, None), None);
    {
        let _isolated = IsolatedCountries::enter(&w, None);
        assert!(peace_context(&w).is_none());
        assert_eq!(current_sp_context(&w), None);
        assert_eq!(current_from_country(&w), NONE);
    }
    assert_eq!(peace_context(&w).unwrap().recipient, ger);
    assert_eq!(current_sp_context(&w), Some(project));
    assert_eq!(crate::sim::world_day::checksum(&w), before);
}

#[test]
fn isolated_country_trigger_nested_frames_and_unwind_restore_caller_temporaries() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    w.script_vars.country_vars[ger as usize].insert("expected".into(), 7.0);
    let _outer = IsolatedCountries::enter(&w, Some(pol));
    let _trail = ScopeTrail::enter(Scope::Country(pol));
    let _variables = variables::Evaluation::enter(&w).unwrap();
    variables::store_temp("caller", Some(7.0));
    assert_eq!(crate::script::conditions::trigger(&w, &script("check_variable = { expected = caller }"), ger), Some(true));
    assert_eq!(trigger_with_isolated_countries(&w, &script("tag = GER FROM = { tag = GER }"), ger, Some(ger)), Some(true));
    assert_eq!(trigger_with_isolated_countries(&w, &script("check_variable = { expected = caller }"), ger, None), None);
    assert_eq!(variables::temp("caller"), Some(7.0));
    assert_eq!(current_from_country(&w), pol);
    assert_eq!(scope_trail(), vec![Scope::Country(pol)]);
    let before = crate::sim::world_day::checksum(&w);
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _inner = IsolatedCountries::enter(&w, None);
        let _isolated_variables = variables::IsolatedEvaluation::enter();
        let _evaluation = variables::Evaluation::enter(&w).unwrap();
        let _scope = ScopeTrail::enter(Scope::Country(ger));
        variables::store_temp("caller", Some(99.0));
        panic!("synthetic country invocation unwind");
    }));
    assert!(panic.is_err());
    assert_eq!(current_from_country(&w), pol);
    assert_eq!(variables::temp("caller"), Some(7.0));
    assert_eq!(scope_trail(), vec![Scope::Country(pol)]);
    assert_eq!(crate::sim::world_day::checksum(&w), before);
}

#[test]
fn isolated_country_trigger_unknown_and_invalid_bindings_stay_unknown() {
    let (w, _) = crate::testkit::world(WarMode::None);
    let before = crate::sim::world_day::checksum(&w);
    assert_eq!(trigger_with_isolated_countries(&w, &script("unknown_country_scope_condition = yes"), 0, None), None);
    assert_eq!(trigger_with_isolated_countries(&w, &script("always = yes"), NONE, None), None);
    assert_eq!(trigger_with_isolated_countries(&w, &script("always = yes"), 0, Some(NONE)), None);
    assert_eq!(isolated_country_frame(&w), None);
    assert_eq!(crate::sim::world_day::checksum(&w), before);
}
