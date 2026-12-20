//! Native array insertion contract, tested through the real effect/condition interpreters.
use crate::sim::CountryId;
use crate::sim::WarMode;
use aoww_core::pdx::ScriptValue;
use aoww_core::script::contract::Scope;
use aoww_core::script::test_runtime::CountryFrom;
use aoww_core::script::test_runtime::IsolatedCountries;
use aoww_core::script::test_runtime::script_array_value;
use aoww_core::script::test_runtime::state_arg_in;
use aoww_core::script::test_runtime::variables;
use aoww_core::sim::NONE;

use crate::testkit::strict_script as script;

#[test]
fn script_array_runtime_scope_values_and_strict_country_owners() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    let state = w.state_owner.iter().position(|&c| c == ger).unwrap();
    let id = w.st.states[state].id;
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!(
            r#"
        {id}={{add_to_array={{array=ROOT.locations index=0}}}}
        POL={{add_to_array={{array=ROOT.visitors value=THIS}} add_to_array={{array=THIS.visitors value=ROOT}}}}
        add_to_array={{array=POL.explicit value=ROOT}}
    "#
        )),
        ger,
    );
    assert_eq!(w.script_vars.country_arrays[ger as usize]["locations"], [id.to_string()]);
    assert_eq!(w.script_vars.country_arrays[ger as usize]["visitors"], ["POL"]);
    assert_eq!(w.script_vars.country_arrays[pol as usize]["visitors"], ["GER"]);
    assert_eq!(w.script_vars.country_arrays[pol as usize]["explicit"], ["GER"]);
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_to_array={array=literals value=plain_word} add_to_array={array=literals value=42}"),
        ger,
    );
    assert_eq!(w.script_vars.country_arrays[ger as usize]["literals"], ["plain_word", "42"]);
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            r#"
        add_to_array={array=portraits value=0 index=0}
        set_variable={SOV_paranoia_portrait_index=1}
        set_temp_variable={SOV_generic_portrait_frame=SOV_paranoia_portrait_index}
        add_to_temp_variable={SOV_generic_portrait_frame=1}
        add_to_array={array=portraits value=SOV_generic_portrait_frame index=SOV_paranoia_portrait_index}
        if={limit={is_in_array={array=portraits value=SOV_generic_portrait_frame}} set_country_flag=stored_operand_consumed}
    "#,
        ),
        ger,
    );
    assert_eq!(w.script_vars.country_arrays[ger as usize]["portraits"], ["0", "2"]);
    assert!(w.script_vars.flags[ger as usize].contains("stored_operand_consumed"));
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            r#"
        add_to_array={array=loop_portraits value=0 index=0}
        set_temp_variable={i=0}
        while_loop_effect={limit={check_variable={i=12 compare=less_than}}
            add_to_array={loop_portraits=1} add_to_temp_variable={i=1}}
        set_variable={observed_iterations=i}
        set_variable={GER=12}
        add_to_array={array=tag_collision value=GER}
        add_to_array={array=numeric_collision value=var:GER}
        set_temp_variable={GER=9}
        add_to_array={array=tag_collision value=GER}
        add_to_array={array=numeric_collision value=temp_var:GER}
        if={limit={is_in_array={array=tag_collision value=GER}} set_country_flag=country_identity_consumed}
        if={limit={is_in_array={array=numeric_collision value=temp_var:GER}} set_country_flag=explicit_numeric_consumed}
    "#,
        ),
        ger,
    );
    let mut portraits = vec!["0".to_owned()];
    portraits.extend(std::iter::repeat_n("1".to_owned(), 12));
    assert_eq!(w.script_vars.country_arrays[ger as usize]["loop_portraits"], portraits);
    assert_eq!(w.script_vars.country_vars[ger as usize].get("observed_iterations"), Some(&12.0));
    assert_eq!(w.script_vars.country_arrays[ger as usize]["tag_collision"], ["GER", "GER"]);
    assert_eq!(w.script_vars.country_arrays[ger as usize]["numeric_collision"], ["12", "9"]);
    assert!(
        w.script_vars.flags[ger as usize].contains("country_identity_consumed")
            && w.script_vars.flags[ger as usize].contains("explicit_numeric_consumed")
    );
    let before_checks = crate::testkit::world_bytes(&w);
    for (comparison, expected) in [
        ("less_than", false),
        ("less_than_or_equals", true),
        ("greater_than", false),
        ("greater_than_or_equals", true),
        ("equals", true),
        ("not_equals", false),
    ] {
        for body in
            [format!("var=observed_iterations value=12 compare={comparison}"), format!("observed_iterations=12 compare={comparison}")]
        {
            assert_eq!(
                crate::script::conditions::trigger(&w, &script(&format!("check_variable={{{body}}}")), ger),
                Some(expected),
                "{body}"
            );
        }
    }
    assert_eq!(crate::script::conditions::trigger(&w, &script("check_variable={observed_iterations>11}"), ger), Some(true));
    for body in [
        "observed_iterations=12 compare=unknown",
        "var=observed_iterations value=12 compare=unknown",
        "observed_iterations=12 compare=less_than compare=equals",
        "observed_iterations=12 other=0 compare=less_than",
        "observed_iterations>12 compare=less_than",
        "var=observed_iterations value=12 value=13",
        "observed_iterations=missing_rhs compare=less_than",
        "var=observed_iterations value=missing_rhs compare=less_than",
    ] {
        assert_eq!(crate::script::conditions::trigger(&w, &script(&format!("check_variable={{{body}}}")), ger), None, "{body}");
    }
    assert_eq!(crate::testkit::world_bytes(&w), before_checks);
    let pol_state = w.state_owner.iter().position(|&c| c == pol).unwrap();
    let pol_id = w.st.states[pol_state].id;
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("POL={{{pol_id}={{GER={{add_to_array={{array=PREV.PREV.deep value=PREV}}}}}}}}")),
        ger,
    );
    assert_eq!(w.script_vars.country_arrays[pol as usize]["deep"], [pol_id.to_string()]);
    assert!(!w.script_vars.country_arrays[ger as usize].contains_key("deep"));
    crate::testkit::assert_world_unchanged!(
        w,
        crate::script::effect_dispatch::run_effects(&mut w, &script("add_to_array={array=PREV.PREV.no_previous value=GER}"), ger)
    );
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("every_core_state={ROOT={add_to_array={array=ROOT.from_core value=PREV}}}"),
        ger,
    );
    let mut actual =
        w.script_vars.country_arrays[ger as usize]["from_core"].iter().map(|id| id.parse::<u32>().unwrap()).collect::<Vec<_>>();
    let mut expected = (0..w.st.states.len())
        .filter(|&i| crate::sim::world_map_state::state_has_core(&w, CountryId(ger), i))
        .map(|i| w.st.states[i].id)
        .collect::<Vec<_>>();
    assert!(!expected.is_empty());
    actual.sort();
    expected.sort();
    assert_eq!(actual, expected, "state -> ROOT -> PREV must store real state IDs");
    for (token, root, scope) in [
        ("ROOT", NONE, Scope::Country(ger)),
        ("THIS", ger, Scope::Country(NONE)),
        ("THIS", ger, Scope::State(usize::MAX)),
        ("FROM", ger, Scope::Country(ger)),
        ("FROM.FROM", ger, Scope::Country(ger)),
        ("FROMFROM", ger, Scope::Country(ger)),
        ("PREV", ger, Scope::Country(ger)),
        ("", ger, Scope::Country(ger)),
    ] {
        assert_eq!(script_array_value(&w, token, root, scope), None, "{token}");
    }
    {
        let _typed = IsolatedCountries::enter_typed(&w, Some(Scope::State(state)), None, Some(Scope::State(state)));
        assert_eq!(script_array_value(&w, "ROOT", ger, Scope::State(state)), Some(id.to_string()));
        assert_eq!(script_array_value(&w, "THIS", ger, Scope::State(state)), Some(id.to_string()));
        for token in ["FROM.FROM", "FROMFROM"] {
            assert_eq!(script_array_value(&w, token, ger, Scope::State(state)), Some(id.to_string()));
        }
        assert_eq!(script_array_value(&w, "FROM", ger, Scope::State(state)), None);
        assert_eq!(
            state_arg_in(&w, &ScriptValue::Scalar("THIS".into()), ger, Scope::State(state)),
            Some(state),
            "actual typed THIS must not become country NONE"
        );
    }
    {
        let _from = CountryFrom::enter(&w, CountryId(pol));
        crate::script::effect_dispatch::run_effects(&mut w, &script("add_to_array={array=FROM.visitors value=FROM}"), ger);
    }
    assert_eq!(w.script_vars.country_arrays[pol as usize]["visitors"], ["GER", "POL"]);
    crate::assert_world_unchanged!(w, {
        crate::script::effect_dispatch::run_effects(&mut w, &script("add_to_array={array=FROM.visitors value=GER}"), ger);
    });
    assert_eq!(crate::script::conditions::trigger(&w, &script("is_in_array={array=UNKNOWN.visitors value=GER}"), ger), None);
    assert_eq!(crate::script::conditions::trigger(&w, &script("is_in_array={array=ROOT.visitors value=FROM}"), ger), None);
    assert_eq!(crate::script::conditions::trigger(&w, &script(r#"is_in_array={array=ROOT.visitors value=""}"#), ger), None);
}

#[test]
fn script_array_runtime_temporary_ordered_operations_same_frame_and_isolation() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let ger = data.tag("GER").unwrap();
    let before = crate::testkit::world_bytes(&w);
    {
        let _evaluation = variables::Evaluation::enter(&w).unwrap();
        crate::script::effect_dispatch::run_effects(
            &mut w,
            &script(
                "add_to_temp_array={array=t value=GER} add_to_temp_array={array=t value=GER index=0} add_to_temp_array={array=t value=POL index=1}",
            ),
            ger,
        );
        assert_eq!(variables::temp_array("t").unwrap(), ["GER", "POL", "GER"]);
        crate::script::effect_dispatch::run_effects(
            &mut w,
            &script(
                "add_to_temp_array={array=ROOT.t value=GER} add_to_temp_array={array=POL.t value=POL} remove_from_temp_array={array=GER.t index=0}",
            ),
            ger,
        );
        for (owner, expected) in [("GER", false), ("POL", true)] {
            let test = script(&format!("is_in_array={{array={owner}.t value=POL}}"));
            assert_eq!(crate::script::conditions::trigger(&w, &test, ger), Some(expected));
        }
        crate::script::effect_dispatch::run_effects(&mut w, &script("clear_temp_array=POL.t"), ger);
        assert_eq!(crate::script::conditions::trigger(&w, &script("is_in_array={array=POL.t value=POL}"), ger), Some(false));
        assert_eq!(variables::temp_array("t").unwrap(), ["GER", "POL", "GER"]);
        assert_eq!(crate::script::conditions::trigger(&w, &script("is_in_array={array=t value=POL}"), ger), Some(true));
        for bad in [
            "add_to_temp_array={array=t value=POL index=4}",
            "add_to_temp_array={array=t value=FROM}",
            "add_to_temp_array={array=t value=POL index=0.5}",
            r#"add_to_temp_array={array=t value=""}"#,
            "remove_from_temp_array={array=t index=0 value=POL}",
            "clear_temp_array=UNKNOWN.t",
        ] {
            crate::script::effect_dispatch::run_effects(&mut w, &script(bad), ger);
            assert_eq!(variables::temp_array("t").unwrap(), ["GER", "POL", "GER"]);
        }
        {
            let _isolated = variables::IsolatedEvaluation::enter();
            assert!(variables::temp_array("t").is_none());
            crate::script::effect_dispatch::run_effects(&mut w, &script("add_to_temp_array={array=t value=POL}"), ger);
            assert!(variables::temp_array("t").is_none());
        }
        assert_eq!(variables::temp_array("t").unwrap(), ["GER", "POL", "GER"]);
        crate::script::effect_dispatch::run_effects(
            &mut w,
            &script("remove_from_temp_array={array=t value=GER} remove_from_temp_array={array=t index=0} remove_from_temp_array={array=t}"),
            ger,
        );
        assert!(variables::temp_array("t").unwrap().is_empty());
        crate::script::effect_dispatch::run_effects(&mut w, &script("add_to_temp_array={array=t}"), ger);
        assert_eq!(variables::temp_array("t").unwrap(), ["GER"]);
        crate::script::effect_dispatch::run_effects(&mut w, &script("clear_temp_array=t"), ger);
        assert!(variables::temp_array("t").is_none());
    }
    assert!(variables::temp_array("t").is_none());
    assert_eq!(crate::testkit::world_bytes(&w), before);
    assert_eq!(crate::script::conditions::trigger(&w, &script("is_in_array={array=t value=POL}"), ger), Some(false));
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _evaluation = variables::Evaluation::enter(&w).unwrap();
        crate::script::effect_dispatch::run_effects(&mut w, &script("add_to_temp_array={array=t value=GER}"), ger);
        assert_eq!(variables::temp_array("t").unwrap(), ["GER"]);
        panic!("array frame unwind witness");
    }));
    assert!(panic.is_err());
    assert!(variables::temp_array("t").is_none());
    assert_eq!(crate::testkit::world_bytes(&w), before);
}

#[test]
fn script_array_runtime_state_reads_actual_context_unknown_and_query_immutability() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    let state = w.state_owner.iter().position(|&c| c == ger).unwrap();
    let id = w.st.states[state].id;
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("add_to_array={{array=places value={id}}} add_to_array={{array=places value={id}}}")),
        ger,
    );
    let before = crate::testkit::world_bytes(&w);
    for token in ["GER.places^0", "ROOT.places^1", "THIS.places^0"] {
        assert_eq!(crate::script::conditions::trigger(&w, &script(&format!("controls_state={token}")), ger), Some(true));
    }
    {
        let _from = CountryFrom::enter(&w, CountryId(ger));
        assert_eq!(crate::script::conditions::trigger(&w, &script("controls_state=FROM.places^1"), pol), Some(false));
    }
    for token in
        ["UNKNOWN.places^0", "GER.missing^0", "GER.places^2", "GER.places^-1", "GER.places^0.5", "GER.places^unknown", "FROM.places^0"]
    {
        assert_eq!(crate::script::conditions::trigger(&w, &script(&format!("controls_state={token}")), ger), None, "{token}");
    }
    assert_eq!(crate::testkit::world_bytes(&w), before);
    {
        let _evaluation = variables::Evaluation::enter(&w).unwrap();
        crate::script::effect_dispatch::run_effects(&mut w, &script(&format!("add_to_temp_array={{array=local value={id}}}")), ger);
        assert_eq!(crate::script::conditions::trigger(&w, &script("controls_state=local^0"), ger), Some(true));
    }
    assert_eq!(crate::script::conditions::trigger(&w, &script("controls_state=local^0"), ger), None);
}

#[test]
fn military_template_conditions_recover_from_empty_templates_and_fold_case() {
    let (mut w, data) = crate::testkit::world(WarMode::None);
    let ger = data.tag("GER").unwrap();
    let lower = crate::script::conditions::trigger(&w, &script("has_template_majority_unit=infantry"), ger);
    assert!(lower.is_some());
    assert_eq!(crate::script::conditions::trigger(&w, &script("has_template_majority_unit=INFANTRY"), ger), lower);
    let template = crate::sim::DivisionTemplate::default();
    assert_eq!(template.manpower_cost_from(&w.st.unit_data), 1000);
    w.training_state.templates[ger as usize].insert(0, template);
    assert_eq!(crate::script::conditions::trigger(&w, &script("ai_wants_divisions > -1"), ger), Some(true));
}
