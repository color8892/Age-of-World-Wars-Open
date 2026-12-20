use crate::pdx::ScriptValue;
use crate::sim::WarMode;
use aoww_core::script::contract::Scope;
use aoww_core::script::test_runtime::clamp_country_variable_updates;
use aoww_core::script::test_runtime::variable_updates;

use crate::testkit::script;

#[test]
fn raw_variable_arithmetic_preserves_integer_rounding_copy_and_invalidation() {
    let (mut world, _) = crate::testkit::world(WarMode::None);
    for (effect, expected) in [
        ("set_variable = { balance = -1.23456 }", -123456),
        ("add_to_variable = { balance = 0.000019 }", -123455), // five decimal places: 0.00001
        ("subtract_from_variable = { balance = 0.00001 }", -123456),
        ("multiply_variable = { balance = 0.5 }", -61728),
        ("divide_variable = { balance = 3 }", -20576),
        ("set_variable = { copy = BALANCE }", -20576),
    ] {
        crate::script::effect_dispatch::run_effects(&mut world, &script(effect), 0);
        let key = if effect.contains("copy") { "copy" } else { "balance" };
        assert_eq!(world.script_vars.country_vars[0].known_raw(key), Some(expected), "{effect}");
    }
    for (value, expected) in [("-1.5", -200000), ("1.5", 200000), ("-1.49999", -100000)] {
        crate::script::effect_dispatch::run_effects(
            &mut world,
            &script(&format!("set_variable = {{ balance = {value} }} round_variable = balance")),
            0,
        );
        assert_eq!(world.script_vars.country_vars[0].known_raw("balance"), Some(expected));
    }
    crate::script::effect_dispatch::run_effects(&mut world, &script("set_variable = { balance = { value = 7 multiply = 2 } }"), 0);
    assert_eq!(world.script_vars.country_vars[0].get("balance"), Some(&14.0));
    assert_eq!(world.script_vars.country_vars[0].known_raw("balance"), None);
    crate::script::effect_dispatch::run_effects(&mut world, &script("set_variable = { Balance = 5 } clear_variable = balance"), 0);
    assert_eq!(world.script_vars.country_vars[0].known_raw("BALANCE"), Some(0));
    assert!(!world.script_vars.country_vars[0].contains_key("Balance"));
}

#[test]
fn raw_variable_owner_original_zero_division_writes_known_zero() {
    let (mut world, _) = crate::testkit::world(WarMode::None);
    crate::script::effect_dispatch::run_effects(
        &mut world,
        &script("set_variable = { balance = 9 } divide_variable = { var = balance value = 0 }"),
        0,
    );
    assert_eq!(world.script_vars.country_vars[0].get("balance"), Some(&0.0));
    assert_eq!(world.script_vars.country_vars[0].known_raw("balance"), Some(0));
    assert!(world.script_vars.country_vars[0].contains_key("balance"), "division writes a present zero, not a clear tombstone");
}

#[test]
fn raw_variable_zero_division_preserves_unsupported_scope_and_operand_boundaries() {
    let (mut world, _) = crate::testkit::world(WarMode::None);
    crate::script::effect_dispatch::run_effects(&mut world, &script("set_variable = { balance = 9 }"), 0);
    let original = ScriptValue::Block(script("var = balance value = 0"));
    assert!(variable_updates(&world, "divide_variable", &original, 0, Scope::State(0)).is_none());
    for (effect, text) in [
        ("divide_variable", "var = POL.balance value = 0"),
        ("divide_variable", "var = global.balance value = 0"),
        ("divide_temp_variable", "var = balance value = 0"),
        ("divide_variable", "balance = 0 other = 1"),
        ("divide_variable", "var = balance value = \"0\""),
    ] {
        let value = ScriptValue::Block(script(text));
        assert!(variable_updates(&world, effect, &value, 0, Scope::Country(0)).is_none(), "{effect}: {text}");
    }
    let mut computed = script("divide_variable = { balance = 0 }");
    let ScriptValue::Block(block) = &mut computed.items[0].value else { unreachable!() };
    block.items[0].value = ScriptValue::Scalar("0".into());
    crate::script::effect_dispatch::run_effects(&mut world, &computed, 0);
    assert_eq!(world.script_vars.country_vars[0].get("balance"), Some(&9.0));
    assert_eq!(world.script_vars.country_vars[0].known_raw("balance"), Some(900_000));
    world.script_vars.country_vars[0].insert("balance".into(), 9.0);
    assert!(
        variable_updates(&world, "divide_variable", &original, 0, Scope::Country(0)).is_none(),
        "unrepresented old value cannot enter the proved raw domain"
    );
}

#[test]
fn raw_variable_clamp_optional_bounds_keep_unresolved_and_invalid_domains_unknown() {
    let (mut world, _) = crate::testkit::world(WarMode::None);
    for (bounds, expected) in [("min = 10", 1_000_000), ("max = 5", 500_000), ("min = 6 max = 8", 800_000)] {
        crate::script::effect_dispatch::run_effects(
            &mut world,
            &script(&format!("set_variable = {{ balance = 9 }} clamp_variable = {{ var = balance {bounds} }}")),
            0,
        );
        assert_eq!(world.script_vars.country_vars[0].known_raw("balance"), Some(expected), "{bounds}");
    }
    for bounds in ["", "min = 10 max = 5", "min = unknown_bound"] {
        crate::script::effect_dispatch::run_effects(&mut world, &script("set_variable = { balance = 9 }"), 0);
        let parsed = script(&format!("clamp_variable = {{ var = balance {bounds} }}"));
        assert_eq!(
            clamp_country_variable_updates(&world, &parsed.items[0].value, &[(0, "balance".into(), Some(9.0))]),
            vec![None],
            "{bounds}"
        );
    }
}
