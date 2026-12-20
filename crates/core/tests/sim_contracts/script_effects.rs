//! Synthetic interpreter contracts using the public effect and trigger APIs.
use aoww_core::sim::WarMode;
use aoww_core::testkit::script;
use rayon::prelude::*;

#[test]
fn for_loops_follow_documented_sequence_and_variable_operands() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "set_variable = { stop = 10 } for_loop_effect = { start = -3 end = stop add = 3 compare = less_than_or_equals value = index add_to_variable = { sum = index } add_to_variable = { visits = 1 } } set_variable = { last = index } POL = { for_loop_effect = { start = 3 end = 0 add = -1 compare = greater_than navy_experience = v } }",
        ),
        0,
    );
    assert_eq!(w.script_vars.country_vars[0].get("sum"), Some(&15.0));
    assert_eq!(w.script_vars.country_vars[0].get("visits"), Some(&5.0));
    assert_eq!(w.script_vars.country_vars[0].get("last"), Some(&9.0));
    assert_eq!(w.experience.navy_experience[1], 600);
}

#[test]
fn for_loop_break_invalid_inputs_and_shared_budget() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "for_loop_effect = { end = 100 break = stop set_temp_variable = { stop = 1 } add_to_variable = { visits = 1 } } for_loop_effect = { end = unknown add_to_variable = { visits = 1 } } for_loop_effect = { end = 2 compare = bogus add_to_variable = { visits = 1 } } for_loop_effect = { end = 2 value = {} add_to_variable = { visits = 1 } } for_loop_effect = { end = 1 add = 0 add_to_variable = { bounded = 1 } while_loop_effect = { limit = { always = yes } add_to_variable = { bounded = 1 } } }",
        ),
        0,
    );
    assert_eq!(w.script_vars.country_vars[0].get("visits"), Some(&1.0));
    assert_eq!(w.script_vars.country_vars[0].get("bounded"), Some(&4095.0));
}

#[test]
fn while_rewards_recheck_conditions_and_keep_root_scope_and_temp_values() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "set_temp_variable = { i = 0 } POL = { while_loop_effect = { limit = { check_variable = { i < 3 } } add_to_temp_variable = { i = 1 } navy_experience = i ROOT = { air_experience = i } } set_variable = { count = i } }",
        ),
        0,
    );
    assert_eq!(w.experience.navy_experience, vec![0, 600]);
    assert_eq!(w.air.experience, vec![600, 0]);
    assert_eq!(w.script_vars.country_vars[1].get("count"), Some(&3.0));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("air_experience = i"), 0);
    assert_eq!(w.air.experience[0], 600);
}

#[test]
fn custom_and_default_break_flags_stop_after_the_current_body() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "while_loop_effect = { limit = { always = yes } break = stop set_temp_variable = { stop = 1 } army_experience = 1 } WHILE_LOOP_EFFECT = { LIMIT = { always = yes } set_temp_variable = { break = 1 } army_experience = 2 } while_loop_effect = { limit = { always = yes } set_temp_variable = { break = 1 } army_experience = 3 }",
        ),
        0,
    );
    assert_eq!(w.experience.army_experience[0], 600);
    assert!(!w.script_vars.country_vars[0].contains_key("break"));
    assert!(!w.script_vars.country_vars[0].contains_key("stop"));
}

#[test]
fn false_unknown_and_malformed_conditions_do_not_run_rewards() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "while_loop_effect = { limit = { always = no } navy_experience = 1 } while_loop_effect = { limit = { unimplemented_loop_probe = yes } navy_experience = 2 } while_loop_effect = { navy_experience = 3 } while_loop_effect = { limit = yes navy_experience = 4 } while_loop_effect = { limit = { always = yes } break = {} navy_experience = 5 }",
        ),
        0,
    );
    assert_eq!(w.experience.navy_experience[0], 0);
}

#[test]
fn nested_infinite_loops_share_a_budget_that_resets_for_the_next_chain() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let s = script(
        "while_loop_effect = { limit = { always = yes } add_to_variable = { count = 1 } while_loop_effect = { limit = { always = yes } add_to_variable = { count = 1 } } } add_to_variable = { after = 1 }",
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &s, 0);
    assert_eq!(w.script_vars.country_vars[0].get("count"), Some(&4096.0));
    assert_eq!(w.script_vars.country_vars[0].get("after"), Some(&1.0));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &s, 0);
    assert_eq!(w.script_vars.country_vars[0].get("count"), Some(&8192.0));
    assert_eq!(w.script_vars.country_vars[0].get("after"), Some(&2.0));
}

#[test]
fn permanent_arithmetic_uses_scoped_operands_and_skips_tooltips() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            r#"
            set_variable = { balance = 8 tooltip = unused }
            POL = { set_variable = { factor = 3 } }
            add_to_variable = { var = balance value = POL.factor }
            multiply_variable = { balance = 2 }
            divide_variable = { balance = 4 }
            subtract_from_variable = { balance = 0.2 }
            round_variable = balance
            clamp_variable = { var = balance min = 7 max = 9 }
            set_variable = { ROOT.copy = balance }
        "#,
        ),
        0,
    );
    assert_eq!(w.script_vars.country_vars[0].get("balance"), Some(&7.0));
    assert_eq!(w.script_vars.country_vars[0].get("copy"), Some(&7.0));
    assert_eq!(w.script_vars.country_vars[1].get("factor"), Some(&3.0));
    assert!(!w.script_vars.country_vars[0].contains_key("tooltip"));
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("check_variable = { balance = ROOT.copy POL.factor = 3 }"), 0),
        Some(true)
    );
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("check_variable = { balance = 7 POL.factor = 4 }"), 0), Some(false));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("clear_variable = ROOT.copy"), 1);
    assert!(!w.script_vars.country_vars[1].contains_key("copy"));
    assert!(w.script_vars.country_vars[0].contains_key("copy"), "ROOT is the caller, not a hardcoded country");
}

#[test]
fn expression_results_pay_real_rewards_and_do_not_leak_temp_values() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let manpower = w.pools.manpower[1];
    let pp = w.politics.political_power[1];
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            r#"
            set_variable = { base = 5 }
            set_temp_variable = { bonus = { value = base multiply = 2 add = 0.6 } }
            round_temp_variable = bonus
            clamp_temp_variable = { var = bonus max = 10 }
            POL = {
                if = { limit = { check_variable = { bonus = 10 } }
                    army_experience = bonus
                    add_manpower = { value = bonus multiply = 100 }
                    add_political_power = bonus
                }
                set_variable = { reward_record = bonus }
            }
        "#,
        ),
        0,
    );
    assert_eq!(w.experience.army_experience[1], 1000);
    assert_eq!(w.pools.manpower[1], manpower + 1000);
    assert_eq!(w.politics.political_power[1], pp + 1000);
    assert_eq!(w.script_vars.country_vars[1].get("reward_record"), Some(&10.0));
    assert!(!w.script_vars.country_vars[0].contains_key("bonus"));
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("army_experience = bonus"), 1);
    assert_eq!(w.experience.army_experience[1], 1000, "the next effect chain has no previous scratch values");
}

#[test]
fn trigger_arithmetic_is_read_only_and_thread_local() {
    let (w, _) = aoww_core::testkit::world(WarMode::None);
    let s = script(
        r#"
            set_temp_variable = { count = GER.num_armies }
            add_to_temp_variable = { count = 4 }
            multiply_temp_variable = { count = 3 }
            divide_temp_variable = { count = 2 }
            subtract_from_temp_variable = { count = 1 }
            check_variable = { count > 0 }
        "#,
    );
    let before = aoww_core::sim::world_day::checksum(&w);
    for threads in [1, 8] {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
        let results: Vec<_> = pool.install(|| (0..64).into_par_iter().map(|_| aoww_core::script::conditions::trigger(&w, &s, 0)).collect());
        assert!(results.iter().all(|r| *r == Some(true)));
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(w.script_vars.country_vars.iter().all(|v| !v.contains_key("count")));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("check_variable = { count = 0 }"), 0), Some(true));
}

#[test]
fn invalid_arithmetic_preserves_balances_and_unknowns_stay_unknown() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_variable = { balance = 12 }"), 0);
    for text in [
        // Computed/quoted zero remains outside the proved raw-zero domain.
        "divide_variable = { balance = \"0\" }",
        "multiply_variable = { balance = NaN }",
        "set_variable = { balance = missing_rhs }",
        "set_variable = { balance = 1 good = missing_rhs }",
        "set_variable = { balance = { value = 1e308 multiply = 1e308 } }",
        "add_to_variable = { UNKNOWN.balance = 10 }",
    ] {
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script(text), 0);
        assert_eq!(w.script_vars.country_vars[0].get("balance"), Some(&12.0), "{text}");
        assert!(!w.script_vars.country_vars[0].contains_key("good"));
    }
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("check_variable = { balance = missing_rhs }"), 0), None);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("divide_temp_variable = { n = 0 }"), 0), None);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("clamp_variable = { var = balance min = 20 max = 10 }"), 0);
    assert_eq!(w.script_vars.country_vars[0].get("balance"), Some(&20.0), "vanilla applies max first, then min");
}

#[test]
fn named_effects_override_legacy_stubs_and_share_scratch_context() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let data = std::sync::Arc::get_mut(&mut w.st).unwrap();
    let data = std::sync::Arc::make_mut(&mut data.decision_data);
    data.scripted_effects.insert(
        "bul_zveno_low_loyalty_increase_effect".into(),
        script("add_to_variable = { loyalty = increment } clamp_variable = { var = loyalty min = 0 max = 100 } army_experience = bonus"),
    );
    data.scripted_effects.insert("recursive_probe".into(), script("recursive_probe = yes"));
    data.scripted_effects.insert("argument_reward".into(), script("set_variable = { $NAME$ = $AMOUNT$ } army_experience = $NAME$"));
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "set_variable = { loyalty = 98 increment = 5 } set_temp_variable = { bonus = 2 } BUL_zveno_low_loyalty_increase_effect = yes",
        ),
        0,
    );
    assert_eq!(w.script_vars.country_vars[0].get("loyalty"), Some(&100.0));
    assert_eq!(w.experience.army_experience[0], 200);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("recursive_probe = yes army_experience = 1"), 0);
    assert_eq!(w.experience.army_experience[0], 300, "recursive scripts stop without losing the caller's remaining rewards");
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("argument_reward = { NAME = computed_reward AMOUNT = { value = 2 multiply = 3 } }"),
        0,
    );
    assert_eq!(w.script_vars.country_vars[0].get("computed_reward"), Some(&6.0));
    assert_eq!(w.experience.army_experience[0], 900);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("argument_reward = { NAME = computed_reward }"), 0);
    assert_eq!(w.experience.army_experience[0], 900, "missing arguments must reject the body before applying rewards");
}

#[test]
fn intelligence_flow_native_equipment_requirements_compare_real_stock_and_refuse_unknowns() {
    let (mut w, _) = aoww_core::testkit::world(aoww_core::sim::WarMode::None);
    w.equipment.stockpiles[0][0] = 5;
    w.pools.transports[0] = 0;
    w.pools.convoys[0] = 1;
    let before = aoww_core::testkit::world_bytes(&w);
    for (condition, expected) in [
        ("has_equipment = { transport_plane_equipment > 0 }", Some(false)),
        ("has_equipment = { transport_plane_equipment < 1 }", Some(true)),
        ("has_equipment = { infantry_equipment >= 5 convoy > 0 }", Some(true)),
        ("has_equipment = { infantry_equipment > 5 convoy > 0 }", Some(false)),
        ("has_equipment = { infantry_equipment == 5 }", Some(true)),
        ("has_equipment = { unknown_equipment > 0 }", None),
        ("has_equipment = { infantry_equipment = unknown_amount }", None),
        ("has_equipment = { }", None),
        ("has_equipment = { type = infantry_weapons amount = 5 }", Some(true)),
    ] {
        assert_eq!(aoww_core::script::conditions::trigger(&w, &script(condition), 0), expected, "{condition}");
    }
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    w.pools.transports[0] = 1;
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("ROOT = { has_equipment = { transport_plane_equipment > 0 } }"), 0),
        Some(true)
    );
}
