use super::*;

#[test]
fn script_scalar_provenance_excludes_quoted_substituted_and_computed_values() {
    let (root, _) = parse(r#"literal = 0.000019 quoted = "0.000019" substituted = @n nested = { token = -40 }"#);
    let constants = std::collections::HashMap::from([("@n", 0.000019)]);
    let script = Script::from_block(&root, &constants);
    assert_eq!(script.get("literal").unwrap().original_scalar(), Some("0.000019"));
    assert_eq!(script.get("quoted").unwrap().as_str(), Some("0.000019"));
    assert_eq!(script.get("quoted").unwrap().original_scalar(), None);
    assert_eq!(script.get("substituted").unwrap().original_scalar(), None);
    assert_eq!(script.get("substituted").unwrap().as_f64(), Some(0.000019));
    assert_eq!(script.get("nested").unwrap().as_block().unwrap().get("token").unwrap().original_scalar(), Some("-40"));
    assert_eq!(ScriptValue::Scalar("50".into()).original_scalar(), None);
}

#[test]
fn parses_common_forms() {
    let src = r#"
            # comment
            state = {
                id = 64
                name = "STATE_64"
                history = { owner = GER 1939.1.1 = { buildings = { arms_factory = 10 } } }
                provinces = { 375 478 3367 }
                color = rgb { 1 2 3 }
                limit = { date > 1936.1.1 num_of_factories >= 10 tag != GER }
            }
        "#;
    let (root, warnings) = parse(src);
    assert!(warnings.is_empty(), "{warnings:?}");
    let state = root.get_block("state").unwrap();
    assert_eq!(state.get_i64("id"), Some(64));
    assert_eq!(state.get_str("name"), Some("STATE_64"));
    assert_eq!(state.get_block("history").unwrap().get_str("owner"), Some("GER"));
    let provs: Vec<_> = state.get_block("provinces").unwrap().values().filter_map(|v| v.as_i64()).collect();
    assert_eq!(provs, vec![375, 478, 3367]);
    assert!(matches!(state.get("color"), Some(Value::Tagged("rgb", _))));
    let limit = state.get_block("limit").unwrap();
    assert_eq!(limit.items[0].op, Op::Gt);
    assert_eq!(limit.items[1].op, Op::Ge);
    assert_eq!(limit.items[2].op, Op::Ne);
}

#[test]
fn tolerates_broken_braces() {
    let (root, warnings) = parse("a = { b = 1 } } c = 2 d = { e = 3");
    assert_eq!(root.get_i64("c"), Some(2));
    assert!(root.get_block("d").is_some());
    assert_eq!(warnings.len(), 2);
}
