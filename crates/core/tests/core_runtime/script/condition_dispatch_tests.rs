//! Helper dispatch keeps a handled unknown distinct from an unrecognized condition.
use aoww_core::pdx::{Op, ScriptValue};
use aoww_core::script::contract::Scope;
use aoww_core::script::test_runtime::*;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use std::sync::Arc;

use aoww_core::testkit::script;

fn world() -> World {
    let data = aoww_core::testkit::grid_data(6, 6, &["AAA", "BBB"], 2, 20);
    aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(6, 6, 0)), &data, WarMode::None, 1.0)
}

type Helper = fn(&World, &str, &str, Op, &ScriptValue, u16, Scope) -> ConditionResult;

#[test]
fn every_condition_helper_distinguishes_unknown_from_unhandled_and_stops_fallback() {
    let mut w = world();
    let cases: [(Helper, &str); 10] = [
        (condition_doctrine_cipher_and_logic, "has_operation_token = yes"),
        (condition_iteration_scopes, "any_country = yes"),
        (condition_country_basics, "date = yes"),
        (condition_scope_changes_and_characters, "root = yes"),
        (condition_country_relations, "has_war_with = yes"),
        (condition_variables_and_flags, "check_variable = yes"),
        (condition_country_stats, "has_equipment = {}"),
        (condition_state_scope, "impassable = yes"),
        (condition_military_and_buildings, "is_on_continent = yes"),
        (condition_extra, "has_faction_rule = {}"),
    ];
    // A name collision would turn each handled unknown into true if dispatch continued.
    let definitions = Arc::make_mut(&mut Arc::make_mut(&mut w.st).decision_data);
    for (_, source) in &cases {
        let parsed = script(source);
        definitions.scripted_triggers.insert(parsed.items[0].key.clone().unwrap(), script("always = yes"));
    }
    definitions.scripted_triggers.insert("dispatch_fallback".into(), script("always = yes"));
    definitions.scripted_triggers.insert("always".into(), script("always = no"));
    for (helper, source) in cases {
        let parsed = script(source);
        let item = &parsed.items[0];
        let key = item.key.as_deref().unwrap();
        assert_eq!(helper(&w, key, key, item.op, &item.value, 0, Scope::Country(0)), ConditionResult::Handled(None), "{source}");
        assert_eq!(
            helper(&w, "dispatch_fallback", "dispatch_fallback", item.op, &item.value, 0, Scope::Country(0)),
            ConditionResult::Unhandled,
            "{source}"
        );
        assert_eq!(aoww_core::script::conditions::trigger(&w, &parsed, 0), None, "handled unknown must stop fallback: {source}");
    }
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("dispatch_fallback = yes"), 0), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("dispatch_fallback = no"), 0), Some(false));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("missing_dispatch_keyword = yes"), 0), None);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("event_target:missing_dispatch_target = yes"), 0), Some(false));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("always = yes"), 0), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("always = no"), 0), Some(false));
    // This country-only keyword is unhandled in state scope, so its scripted definition applies.
    assert_eq!(aoww_core::script::test_runtime::all(&w, &script("has_faction_rule = yes"), 0, Scope::State(0)), Some(true));
}

#[test]
fn condition_dispatch_preserves_three_valued_logic_and_short_circuit_order() {
    let w = world();
    for (source, expected) in [
        ("date = invalid always = yes", None),
        ("date = invalid always = no", Some(false)),
        ("OR = { date = invalid always = no }", None),
        ("OR = { date = invalid always = yes }", Some(true)),
        ("NOT = { date = invalid }", None),
        ("NOT = { date = invalid always = yes }", Some(false)),
    ] {
        assert_eq!(aoww_core::script::conditions::trigger(&w, &script(source), 0), expected, "{source}");
    }
    // Accessing ownership in this deliberately invalid state would panic if evaluated.
    let scope = Scope::State(usize::MAX);
    assert_eq!(aoww_core::script::test_runtime::all(&w, &script("always = no is_owned_by = AAA"), 0, scope), Some(false));
    assert_eq!(aoww_core::script::test_runtime::any(&w, &script("always = yes is_owned_by = AAA"), 0, scope), Some(true));
}
