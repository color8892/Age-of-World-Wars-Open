use super::FocusTree;
use super::HistoricalFocusPlan;
use crate::sim::CountryId;
use aoww_core::pdx;
use aoww_core::script::test_runtime::bypass_focus;
use aoww_core::script::test_runtime::historical_focus_plan;
use std::sync::Arc;
#[test]
fn native_capitulated_focus_flag_reaches_the_player_gate() {
    let (mut w, _) = crate::testkit::world(crate::sim::WarMode::None);
    let block = pdx::parse("id = gated cost = 1 available_if_capitulated = no").0;
    let mut focus = FocusTree::parse_single_focus(&block).unwrap();
    assert!(!focus.available_if_capitulated);
    assert!(crate::script::focus_allowed(&w, 0, &focus));
    w.war.peace_capitulated[0] = true;
    assert!(!crate::script::focus_allowed(&w, 0, &focus));
    focus.available_if_capitulated = true;
    assert!(crate::script::focus_allowed(&w, 0, &focus));
}
use crate::testkit::script;
#[test]
fn manual_bypass_uses_live_gate_once_and_only_bypass_effect() {
    let (mut w, _) = crate::testkit::world(crate::sim::WarMode::None);
    let t = 0;
    let tag = w.st.tags[0].clone();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).focus).trees.push(FocusTree::synthetic(
            "manual-test",
            &tag,
            &["id = manual cost = 1 automatic_bypass = no bypass = { has_country_flag = permit } bypass_effect = { set_country_flag = bypass_ran } completion_reward = { set_country_flag = reward_ran }"],
        ));
    w.focus.tree[0] = Some(t);
    w.focus.done[0] = vec![false];
    w.focus.current[0] = Some((0, 1));
    assert!(bypass_focus(&mut w, aoww_types::CountryId(0), 0).is_err());
    assert!(!w.focus.done[0][0]);
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_country_flag = permit"), 0);
    assert!(crate::script::can_bypass_focus(&w, CountryId(0), 0).is_ok());
    bypass_focus(&mut w, aoww_types::CountryId(0), 0).unwrap();
    assert!(w.focus.done[0][0]);
    assert!(w.focus.current[0].is_none());
    assert_eq!(crate::script::conditions::trigger(&w, &script("has_country_flag = bypass_ran"), 0), Some(true));
    assert_eq!(crate::script::conditions::trigger(&w, &script("has_country_flag = reward_ran"), 0), Some(false));
    assert!(bypass_focus(&mut w, aoww_types::CountryId(0), 0).is_err());
}
#[test]
fn historical_plan_live_enable_abort_and_unknown_do_not_fall_back() {
    let (mut w, _) = crate::testkit::world(crate::sim::WarMode::None);
    let tag = w.st.tags[0].clone();
    let data = Arc::make_mut(&mut Arc::make_mut(&mut w.st).focus);
    data.historical_plans.insert(tag.clone(), vec!["legacy".into()]);
    data.historical_plan_definitions.insert(
        tag.clone(),
        vec![HistoricalFocusPlan {
            id: "test".into(),
            allowed: Some(script("always = yes")),
            enable: Some(script("has_country_flag = enable")),
            abort: Some(script("has_country_flag = abort")),
            focuses: vec!["actual".into()],
        }],
    );
    assert!(historical_focus_plan(&w, 0).is_none());
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_country_flag = enable"), 0);
    assert_eq!(historical_focus_plan(&w, 0), Some(["actual".to_owned()].as_slice()));
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_country_flag = abort"), 0);
    assert!(historical_focus_plan(&w, 0).is_none());
    let data = Arc::make_mut(&mut Arc::make_mut(&mut w.st).focus);
    data.historical_plan_definitions.get_mut(&tag).unwrap()[0].abort = Some(script("unsupported_historical_gate = yes"));
    assert!(historical_focus_plan(&w, 0).is_none());
}
