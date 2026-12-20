use super::*;
#[test]
fn scale_buttons_saturate_and_reopen_from_config() {
    let mut settings = SettingsUi::open(&Config::default(), (1600, 900), vec![]);
    for button in ["decrease_ui_scaling_button", "increase_ui_scaling_button", "ui_scale_reset"] {
        assert!(super::super::audit::wired(button), "settings handler must be in the control registry: {button}");
    }
    assert!(!UNSUPPORTED.contains(&"increase_ui_scaling_button"));
    assert!(!UNSUPPORTED.contains(&"decrease_ui_scaling_button"));
    assert_eq!(settings.click("increase_ui_scaling_button"), Some(Click::Action(Action::UiScale(1.05))));
    assert_eq!(settings.click("decrease_ui_scaling_button"), Some(Click::Action(Action::UiScale(1.0))));
    for _ in 0..100 {
        settings.click("increase_ui_scaling_button");
    }
    assert_eq!(settings.ui_scale, 1.5);
    for _ in 0..100 {
        settings.click("decrease_ui_scaling_button");
    }
    assert_eq!(settings.ui_scale, 0.8);
    assert_eq!(settings.click("ui_scale_reset"), Some(Click::Action(Action::UiScale(1.0))));
    let config = Config { ui_scale: 1.15, ..Config::default() };
    assert_eq!(SettingsUi::open(&config, (1600, 900), vec![]).ui_scale, 1.15);
}
#[test]
fn singleplayer_checkboxes_route_and_chat_tree_is_fully_removed() {
    let mut settings = SettingsUi::open(&Config::default(), (1280, 720), vec![]);
    for (i, id) in SINGLEPLAYER_CONTROLS.iter().enumerate() {
        assert!(!UNSUPPORTED.contains(id));
        assert_eq!(settings.click(id), Some(Click::Action(Action::Singleplayer(i, true))));
    }
    let mut ui = Ui::new(
        std::path::Path::new("missing"),
        Default::default(),
        crate::assets::loc::Loc { language: "l_english".into(), entries: Default::default() },
    );
    settings.prepare(&mut ui);
    for control in SINGLEPLAYER_CONTROLS {
        assert_eq!(ui.frame_overrides[control], 2);
    }
    let mut windows = HashMap::new();
    windows.insert(
        "root".into(),
        Element {
            name: "root".into(),
            children: CHAT_ONLY
                .iter()
                .map(|name| Element {
                    name: (*name).into(),
                    children: vec![Element { name: "nested".into(), ..Default::default() }],
                    ..Default::default()
                })
                .chain(std::iter::once(Element { name: "accessibility_ingameclock".into(), ..Default::default() }))
                .collect(),
            ..Default::default()
        },
    );
    remove_online_elements(&mut windows);
    fn scan(e: &Element) {
        assert!(!CHAT_ONLY.contains(&e.name.as_str()));
        for child in &e.children {
            scan(child);
        }
    }
    #[expect(clippy::iter_over_hash_type, reason = "asserts on every window; order does not matter")]
    for e in windows.values() {
        scan(e);
    }
    assert_eq!(windows["root"].children.len(), 1);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "native GUI tree required; centralized validation")]
fn native_settings_tree_has_no_multiplayer_chat_accessibility_residue() {
    let dir = crate::testkit::game_dir().expect("AOWW_REQUIRE_DATA: native GUI required");
    let mut windows = crate::assets::gui::load_all(&dir);
    remove_online_elements(&mut windows);
    fn scan(e: &Element) {
        assert!(!CHAT_ONLY.contains(&e.name.as_str()), "{}", e.name);
        for child in &e.children {
            scan(child);
        }
    }
    #[expect(clippy::iter_over_hash_type, reason = "asserts on every window; order does not matter")]
    for e in windows.values() {
        scan(e);
    }
}
