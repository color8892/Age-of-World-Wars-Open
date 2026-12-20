use super::*;
#[test]
fn inventory_rejects_hidden_and_ambiguous_controls() {
    let node = Control {
        id: "x".into(),
        name: "x".into(),
        role: "button".into(),
        rect: [0., 0., 10., 10.],
        enabled: None,
        value: None,
        focused: false,
        actions: vec!["click".into()],
        hit: "x".into(),
    };
    let mut tree = Tree::default();
    assert!(tree.find("x").is_err());
    tree.update(vec![node.clone()]);
    let revision = tree.revision;
    tree.update(vec![node.clone()]);
    assert_eq!(tree.revision, revision);
    assert_eq!(tree.find("x").unwrap().center(), (5., 5.));
    tree.update(vec![node.clone(), node]);
    assert!(tree.find("x").unwrap_err().contains("ambiguous"));
}
#[test]
fn fading_labels_refresh_without_invalidating_safe_input_targets() {
    let button = Control {
        id: "choose".into(),
        name: "Choose".into(),
        role: "button".into(),
        rect: [0., 0., 10., 10.],
        enabled: Some(true),
        value: None,
        focused: false,
        actions: vec!["click".into()],
        hit: "choose".into(),
    };
    let mut tree = Tree::default();
    tree.update(vec![button.clone()]);
    let revision = tree.revision;
    let mut label = button.clone();
    label.id = "notice".into();
    label.role = "label".into();
    label.name = "Saved".into();
    label.hit.clear();
    label.actions.clear();
    tree.update(vec![button.clone(), label]);
    assert_eq!(tree.revision, revision);
    assert_eq!(tree.content_revision, 2);
    assert_eq!(tree.controls.len(), 2, "notice remains observable");
    tree.update(vec![button.clone()]);
    assert_eq!(tree.revision, revision);
    let mut disabled = button.clone();
    disabled.enabled = Some(false);
    tree.update(vec![disabled]);
    assert_eq!(tree.revision, revision + 1);
    let mut moved = button;
    moved.rect[0] = 100.;
    tree.update(vec![moved]);
    assert_eq!(tree.revision, revision + 2);
}

#[test]
fn malformed_requests_do_not_become_actions() {
    for s in [r#"{"method":"ui.click"}"#, r#"{"id":1,"method":"ui.click","execute":true}"#] {
        assert!(serde_json::from_str::<Request>(s).is_err());
    }
}
