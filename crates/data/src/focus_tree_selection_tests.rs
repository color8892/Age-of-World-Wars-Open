use super::*;
use std::collections::HashMap;

fn data(source: &str) -> FocusData {
    let parsed = pdx::parse(source).0;
    let (trees, shared) = parse_file(&parsed, &Default::default());
    let shared: HashMap<String, PendingFocus> = shared.into_iter().collect();
    let children = shared_children(&shared);
    FocusData { trees: trees.into_iter().map(|t| finish_tree(t, &shared, &children)).collect(), ..Default::default() }
}
fn evaluate(s: &pdx::Script, goe: bool) -> Option<bool> {
    let mut result = true;
    for item in &s.items {
        result &= match item.key.as_deref()? {
            "tag" => item.value.as_str()? == "RAJ",
            "has_dlc" => item.value.as_str()? == "GOE" && goe,
            "NOT" => !evaluate(item.value.as_block()?, goe)?,
            "unknown" => return None,
            _ => return None,
        };
    }
    Some(result)
}
#[test]
fn dlc_exclusivity_and_default() {
    let d = data(
        "focus_tree={id=old country={factor=0 modifier={add=10 tag=RAJ NOT={has_dlc=GOE}}}} focus_tree={id=new country={factor=0 modifier={add=10 tag=RAJ has_dlc=GOE}}} focus_tree={id=fallback default=yes}",
    );
    assert_eq!(d.select_tree(|s| evaluate(s, false)), Ok(Some(0)));
    assert_eq!(d.select_tree(|s| evaluate(s, true)), Ok(Some(1)));
    assert_eq!(d.select_tree(|_| Some(false)), Ok(Some(2)));
}
#[test]
fn ordered_operations_and_stable_tie() {
    let d = data("focus_tree={id=a country={base=2 modifier={add=3} modifier={factor=2}}} focus_tree={id=b country={factor=10}}");
    assert_eq!(d.select_tree(|_| Some(true)), Ok(Some(0)));
}
#[test]
fn unknown_and_malformed_are_errors_false_ignores_value() {
    let d = data("focus_tree={id=a country={factor=0 modifier={add=bad tag=RAJ}}}");
    assert!(d.select_tree(|_| Some(true)).is_err());
    assert_eq!(d.select_tree(|_| Some(false)), Ok(None));
    let d = data("focus_tree={id=a country={factor=0 modifier={add=1 unknown=yes}}}");
    assert!(d.select_tree(|s| evaluate(s, true)).is_err());
    for source in [
        "focus_tree={id=a country=bad}",
        "focus_tree={id=a country={factor=NaN}}",
        "focus_tree={id=a country={factor=1 modifier={add=1 factor=2}}}",
        "focus_tree={id=a country={factor=1 modifier!={add=1}}}",
    ] {
        assert!(data(source).select_tree(|_| Some(true)).is_err());
    }
}
