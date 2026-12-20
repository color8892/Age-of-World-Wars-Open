use super::{HashMap, constants, parse_tech_block, pdx};

#[test]
fn tech_allow_parse_variations() {
    let (root_none, _) = pdx::parse("cost = 1");
    let consts = HashMap::new();
    let raw_none = parse_tech_block("tech_none", &root_none, &consts).unwrap();
    assert!(raw_none.allow.is_none());

    let (root_empty, _) = pdx::parse("allow = { }");
    let raw_empty = parse_tech_block("tech_empty", &root_empty, &consts).unwrap();
    assert!(raw_empty.allow.is_some());
    assert!(raw_empty.allow.as_ref().unwrap().items.is_empty());

    let (root_no, _) = pdx::parse("allow = { always = no }");
    let raw_no = parse_tech_block("tech_no", &root_no, &consts).unwrap();
    assert!(raw_no.allow.is_some());
    let s = raw_no.allow.as_ref().unwrap();
    assert_eq!(s.items.len(), 1);
    assert_eq!(s.items[0].key.as_deref(), Some("always"));
    assert_eq!(s.items[0].value.as_str(), Some("no"));
}

#[test]
fn tech_allow_constants_substituted() {
    let (root, _) = pdx::parse("@limit = 42\nallow = { num_of_military_factories > @limit }");
    let consts = constants(&root);
    let raw = parse_tech_block("tech_const", &root, &consts).unwrap();
    assert!(raw.allow.is_some());
    let s = raw.allow.as_ref().unwrap();
    assert_eq!(s.items.len(), 1);
    assert_eq!(s.items[0].key.as_deref(), Some("num_of_military_factories"));
    assert_eq!(s.items[0].value.as_f64(), Some(42.0));
}
