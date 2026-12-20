use super::*;

#[test]
fn row_keys_preserve_both_hidden_lists_and_unnamed_containers() {
    let element = |name: &str| Element { name: name.into(), ..Default::default() };
    let original = Element { children: vec![element("navy"), element("air"), element("row")], ..Default::default() };
    let keyed = keyed(&original, "17", &[&["navy"], &["air"]]);
    assert_eq!(keyed.name, "");
    assert_eq!(keyed.children.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["navy", "air", "row_17"]);
    assert_eq!(original.children[2].name, "row");
    assert_eq!(super::keyed(&original, "17", &[]).children[0].name, "navy_17");
}

#[test]
fn mutable_lookup_keeps_depth_first_first_match() {
    let mut root = Element {
        children: vec![
            Element { children: vec![Element { name: "same".into(), ..Default::default() }], ..Default::default() },
            Element { name: "same".into(), ..Default::default() },
        ],
        ..Default::default()
    };
    find_mut(&mut root, "same").unwrap().name = "changed".into();
    assert_eq!(root.children[0].children[0].name, "changed");
    assert_eq!(root.children[1].name, "same");
}
