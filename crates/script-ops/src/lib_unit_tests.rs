use super::{ArrayEdit, Script, bind_script, edit_array};
use std::collections::BTreeMap;

fn parse(text: &str) -> Script {
    let (block, warnings) = aoww_script::parse(text);
    assert!(warnings.is_empty());
    Script::from_block(&block, &Default::default())
}

#[test]
fn binding_keeps_nested_values_and_rejects_unresolved_names() {
    let args = parse("name=outer payload={inner=ok}");
    let bound = bind_script(&parse("prefix_$name$={child=$payload$}"), &args).unwrap();
    let nested = bound.get("prefix_outer").unwrap().as_block().unwrap();
    assert_eq!(nested.get("child").unwrap().as_block().unwrap().get_str("inner"), Some("ok"));
    for example in ["prefix_$$=1", "key=$missing$", "bad_$name=yes", "key=$payload$_suffix"] {
        assert!(bind_script(&parse(example), &args).is_none());
    }
}

#[test]
fn edits_keep_duplicates_and_invalid_indices_are_atomic() {
    let mut arrays = BTreeMap::new();
    let insert = |i| ArrayEdit::Insert { value: "x".into(), index: Some(i) };
    assert!(!edit_array(&mut arrays, "a", insert(1)));
    assert!(arrays.is_empty());
    assert!(edit_array(&mut arrays, "a", insert(0)));
    assert!(edit_array(&mut arrays, "a", insert(0)));
    assert!(!edit_array(&mut arrays, "a", ArrayEdit::Remove { value: Some("y".into()), index: Some(0) }));
    assert_eq!(arrays["a"], ["x", "x"]);
    assert!(edit_array(&mut arrays, "a", ArrayEdit::Remove { value: Some("x".into()), index: None }));
    assert_eq!(arrays["a"], ["x"]);
}

#[test]
fn conditional_flow_preserves_unknown_and_skips_inactive_limits() {
    use super::flow::{EffectChain, SkipKeys, all_items, any};
    assert_eq!(any([None, Some(false)].into_iter()), None);
    assert_eq!(any([None, Some(true)].into_iter()), Some(true));
    assert_eq!(any(std::iter::empty()), None);
    for text in ["else={always=no}", "else_if={limit={} always=no}"] {
        let orphan = parse(text);
        assert_eq!(
            all_items(&orphan.items, SkipKeys::None, || false, &mut |_, _, _| unreachable!(), &mut |_, _| unreachable!()),
            Some(true)
        );
    }
    let bad = parse("if={limit={} limit={}}");
    assert_eq!(all_items(&bad.items, SkipKeys::None, || true, &mut |_, _, _| unreachable!(), &mut |_, _| unreachable!()), None);
    let orphan = parse("else > 1");
    assert_eq!(all_items(&orphan.items, SkipKeys::None, || true, &mut |_, _, _| unreachable!(), &mut |_, _| unreachable!()), None);
    let mut chain = EffectChain::default();
    assert_eq!(chain.select("else_if", || unreachable!()), Ok(false));
    assert_eq!(chain.select("else_if", || unreachable!()), Ok(false));
    assert_eq!(chain.select("else", || unreachable!()), Ok(false));
    assert_eq!(chain.select("if", || Some(true)), Ok(true));
    assert_eq!(chain.select("else_if", || unreachable!()), Ok(false));
    assert_eq!(chain.select("else", || unreachable!()), Ok(false));
    assert_eq!(chain.select("if", || Some(false)), Ok(false));
    assert_eq!(chain.select("else_if", || None), Err("else_if.limit"));
}

#[test]
fn uncertain_limit_does_not_turn_a_failed_body_into_a_definite_failure() {
    use super::flow::{SkipKeys, all_items};
    let script = parse("IF={LIMIT={unknown=yes} fail=yes} ELSE={pass=yes}");
    let mut calls = Vec::new();
    let result = all_items(&script.items, SkipKeys::None, || false, &mut |_, _, _| unreachable!(), &mut |items, skip| {
        calls.push(items.len());
        match skip {
            SkipKeys::None => None,
            SkipKeys::Limit => Some(items.len() == 1),
            _ => unreachable!(),
        }
    });
    assert_eq!(calls, [1, 2, 1]);
    assert_eq!(result, None);
}

#[test]
fn nested_calls_share_temps_but_isolated_and_foreign_frames_restore_them() {
    use crate::evaluation::{Evaluation, IsolatedEvaluation, evaluation_frames_empty, store_temp, store_temp_mio, temp, temp_mio};
    let (world, other) = (1u8, 2u8);
    let outer = Evaluation::enter(&world).unwrap();
    store_temp("n", Some(4.0));
    store_temp_mio("n", 17);
    {
        let _same = Evaluation::enter(&world).unwrap();
        assert_eq!(temp_mio("n"), Some(17));
        store_temp("n", Some(8.0));
        let _foreign = Evaluation::enter(&other).unwrap();
        assert_eq!(temp("n"), None);
    }
    {
        let _isolation = IsolatedEvaluation::enter();
        assert!(evaluation_frames_empty());
        let _inner = Evaluation::enter(&world).unwrap();
        assert_eq!(temp("n"), None);
    }
    assert_eq!(temp("n"), Some(8.0));
    assert_eq!(temp_mio("n"), None);
    drop(outer);
    assert!(evaluation_frames_empty());
}

#[test]
fn recursion_and_iteration_limits_reset_only_after_the_outer_call() {
    use crate::evaluation::{Evaluation, take_loop_iteration};
    let world = 42;
    let mut stack: Vec<_> = (0..64).map(|_| Evaluation::enter(&world).unwrap()).collect();
    assert!(Evaluation::enter(&world).is_none());
    assert!((0..4096).all(|_| take_loop_iteration()));
    stack.pop();
    assert!(!take_loop_iteration());
    drop(stack);
    let _again = Evaluation::enter(&world).unwrap();
    assert!(take_loop_iteration());
}

#[test]
fn comparisons_distinguish_default_equality_from_shorthand_and_reject_duplicates() {
    let test = |source| crate::numeric::check_variable(&parse(source), &|_| Some(3.0), &|v| v.as_str()?.parse().ok());
    assert_eq!(test("var=x value=2"), Some(false));
    assert_eq!(test("x=2"), Some(true));
    assert_eq!(test("x=2 compare=greater_than compare=equals"), None);
    assert_eq!(test("var=x value=3.0000001"), Some(true));
    assert_eq!(test("x=NaN"), None);
}

#[test]
fn expressions_stop_on_invalid_division_and_updates_keep_native_zero_rules() {
    use crate::numeric::{arithmetic, expression, update_entries};
    let block = parse("value=3 add=2 multiply=4 clamp={max=15}");
    assert_eq!(expression(&block, &|v| v.as_str()?.parse().ok()), Some(15.0));
    for valid in ["clamp={min=2 max=4}", "clamp={max=4 min=2}"] {
        assert_eq!(expression(&parse(&format!("value=5 {valid}")), &|v| v.as_str()?.parse().ok()), Some(4.0));
    }
    for expr in [
        "clamp={max=10 max=NaN}",
        "clamp={min=1 min=2}",
        "clamp={max=3 min=1 max=2}",
        "min=NaN",
        "max=-inf",
        "min=inf",
        "clamp={}",
        "clamp={maximum=1}",
        "clamp={min=NaN}",
    ] {
        let script = parse(&format!("value=5 {expr}"));
        assert_eq!(expression(&script, &|v| v.as_str()?.parse().ok()), None, "{expr}");
    }
    let bad = parse("divide=0 add=unreachable");
    assert_eq!(
        expression(&bad, &|v| {
            assert_eq!(v.as_str(), Some("0"));
            Some(0.0)
        }),
        None
    );
    assert_eq!(arithmetic("divide_variable", 5.0, 0.0, || true), Some(0.0));
    assert_eq!(arithmetic("divide_temp_variable", 5.0, 0.0, || true), None);
    assert_eq!(arithmetic("multiply_variable", f64::MAX, 2.0, || false), None);
    let input = aoww_script::ScriptValue::Block(parse("x=2 tooltip=id y=4"));
    let entries = update_entries(&input, false).unwrap();
    assert_eq!(entries.iter().map(|e| e.0).collect::<Vec<_>>(), ["x", "y"]);
}

#[test]
fn isolated_scope_distinguishes_unbound_tokens_and_preserves_caller_history() {
    use crate::scope::{IsolatedCountries, Scope, ScopeTrail, previous_scope, resolve_isolated_scope};
    let world = 12;
    let other = 13;
    let root = Scope::Country(2);
    let target = Scope::State(7);
    let _caller = ScopeTrail::enter(root);
    let _state = ScopeTrail::enter(target);
    {
        let _frame = IsolatedCountries::targeted(&world, root, target);
        let _enter = ScopeTrail::enter(root);
        let _same = ScopeTrail::enter(root);
        assert_eq!(resolve_isolated_scope(&world, "PrEv", root), Some(Some(root)));
        assert_eq!(resolve_isolated_scope(&world, "from.FROM.From", root), Some(Some(target)));
        assert_eq!(resolve_isolated_scope(&world, "from..from", root), None);
        assert_eq!(resolve_isolated_scope(&other, "root", root), None);
        let _nested = IsolatedCountries::enter_typed(&world, Some(target), None, None);
        assert_eq!(resolve_isolated_scope(&world, "from", target), Some(None));
        assert_eq!(resolve_isolated_scope(&world, "this", target), Some(Some(target)));
    }
    assert_eq!(previous_scope(&world, target), Some(root));
}

#[test]
fn occupation_scope_and_hook_restore_previous_chain_on_unwind() {
    use crate::scope::{IsolatedCountries, SavedTrail, Scope, ScopeTrail, resolve_isolated_scope};
    let world = 1;
    let state = Scope::State(17);
    let _frame = IsolatedCountries::occupation(&world, state, 3, 4);
    let _enter = ScopeTrail::enter(state);
    let _child = ScopeTrail::enter(Scope::Unit(8));
    let current = Scope::Character(9);
    let _leaf = ScopeTrail::enter(current);
    let result = std::panic::catch_unwind(|| {
        let _hook = SavedTrail::enter(4, 5);
        let _frame = IsolatedCountries::targeted(&world, Scope::Country(1), Scope::Country(2));
        panic!("abort nested invocation");
    });
    assert!(result.is_err());
    assert_eq!(resolve_isolated_scope(&world, "prev", current), Some(Some(Scope::Unit(8))));
    assert_eq!(resolve_isolated_scope(&world, "prev.prev", current), Some(Some(state)));
    assert_eq!(crate::scope::previous_scope_n(&world, current, 4), None);
    assert_eq!(resolve_isolated_scope(&world, "prev.prev.", current), None);
    assert_eq!(resolve_isolated_scope(&world, "from.from", current), Some(Some(Scope::Country(4))));
    assert_eq!(resolve_isolated_scope(&world, "from.from.from", current), None);
}

#[test]
fn effect_scan_is_conservative_and_isolated_controls_require_blocks() {
    use crate::flow::{script_may_affect_recruitment, valid_isolated_control};
    use aoww_script::{Op, ScriptValue};
    assert!(!script_may_affect_recruitment(&parse("IF={ limit={x=yes} log=ok }")));
    assert!(script_may_affect_recruitment(&parse("hidden_effect={unknown=yes}")));
    let block = ScriptValue::Block(parse("x=yes"));
    assert!(valid_isolated_control("or", Op::Eq, &block));
    assert!(!valid_isolated_control("or", Op::Ne, &block));
    assert!(!valid_isolated_control("not", Op::Eq, &ScriptValue::Scalar("yes".into())));
}
