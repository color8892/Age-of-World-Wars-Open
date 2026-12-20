use super::*;
#[test]
fn doctrine_entries_keep_native_geometry_and_route_existing_folders() {
    let mut window = Element::default();
    for (i, name) in ["land_doctrine_button", "naval_doctrine_button", "air_doctrine_button"].into_iter().enumerate() {
        let button = Element { name: "button".into(), kind: "buttontype".into(), frame: 2, scale: 0.75, ..Default::default() };
        window.children.push(Element { name: name.into(), children: vec![button], ..Default::default() });
        assert!(matches!(click(name),Some(Action::OpenDoctrine(folder)) if folder == i));
        assert!(!HIDDEN.contains(&name));
    }
    window.children.push(Element {
        name: "unrelated".into(),
        children: vec![Element { name: "button".into(), ..Default::default() }],
        ..Default::default()
    });
    wire_doctrine_buttons(&mut window);
    for container in &window.children[..3] {
        assert_eq!(container.children[0].name, container.name);
        assert_eq!(container.children[0].frame, 2);
        assert_eq!(container.children[0].scale, 0.75);
    }
    assert_eq!(window.children[3].children[0].name, "button");
    assert!(HIDDEN.contains(&"special_forces_doctrine_button"));
}
