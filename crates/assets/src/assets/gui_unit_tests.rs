use super::{Element, remove_named_elements};
use std::collections::HashMap;

#[test]
fn removes_named_controls_and_their_subtrees_recursively() {
    let mut nested = Element { name: "friends_button".into(), ..Default::default() };
    nested.children.push(Element { name: "friends_badge".into(), ..Default::default() });
    let mut root = Element { name: "main_menu".into(), ..Default::default() };
    root.children.push(nested);
    root.children.push(Element { name: "social_chat_window".into(), ..Default::default() });
    root.children.push(Element { name: "tutorial_wiki".into(), external_link: true, ..Default::default() });
    root.children.push(Element { name: "single_player_button".into(), ..Default::default() });
    let mut windows = HashMap::from([
        ("main_menu".into(), root),
        ("network_window".into(), Element { name: "network_window".into(), ..Default::default() }),
    ]);

    let removed = remove_named_elements(&mut windows, &["friends_button", "network_window"]);

    assert_eq!(removed, 2);
    assert!(!windows.contains_key("network_window"));
    assert_eq!(super::remove_named_prefixes(&mut windows, &["social_"]), 1);
    assert_eq!(super::remove_external_links(&mut windows), 1);
    let remaining = &windows["main_menu"].children;
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].name, "single_player_button");
}
