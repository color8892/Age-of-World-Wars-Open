use super::*;

/// Our own settings layout has every control this module clicks, shows or
/// moves by name, and each slider has the thumb button it positions.
#[cfg(feature = "gui")]
#[test]
fn own_settings_layout_has_every_wired_control() {
    fn walk<'a>(e: &'a Element, out: &mut Vec<&'a Element>) {
        out.push(e);
        for child in &e.children {
            walk(child, out);
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let windows = crate::assets::gui::load_all(&root);
    let mut all = Vec::new();
    walk(&windows[PANEL], &mut all);
    let mut wired: Vec<&str> = vec!["settings_tab_1", "settings_tab_2", "settings_tab_3", "settings_tab_4", "ApplyButton", "BackButton"];
    wired.extend(TABS);
    wired.extend(SLIDERS);
    wired.extend(SINGLEPLAYER_CONTROLS);
    wired.extend(FEATURE_BOXES.iter().map(|(control, _)| *control));
    for stepper in ["autosave", "language", "mode", "resolution", "ui_scaling", "multisample", "tex_quality", "refreshrate"] {
        let value = format!("{stepper}_value");
        assert!(all.iter().any(|e| e.name == value), "missing {value}");
    }
    for control in [
        "decrease_autosave_button",
        "increase_autosave_button",
        "decrease_language_button",
        "increase_language_button",
        "language_label",
        "decrease_mode_button",
        "increase_mode_button",
        "decrease_resolution_button",
        "increase_resolution_button",
        "decrease_ui_scaling_button",
        "increase_ui_scaling_button",
        "ui_scale_reset",
        "increase_multisample_button",
        "decrease_multisample_button",
        "increase_tex_quality_button",
        "decrease_tex_quality_button",
        "increase_refreshrate_button",
        "decrease_refreshrate_button",
        "vsync_checkbox",
        "full_map_res_checkbox",
        "hq_shaders_checkbox",
        "cities_checkbox",
        "shadows_checkbox",
        "water_refl_checkbox",
        "event_sounds_checkbox",
        "corner_scrolling_checkbox",
    ] {
        wired.push(control);
    }
    for name in wired {
        assert!(all.iter().any(|e| e.name == name), "settings layout lacks {name}");
    }
    for slider in SLIDERS {
        let element = all.iter().find(|e| e.name == slider).unwrap();
        assert!(element.children.iter().any(|c| c.name == "landslider_SliderButton"), "{slider} has no thumb");
    }
}

#[test]
fn the_current_size_is_always_in_the_list() {
    let s = SettingsUi::open(&Config::default(), (1600, 900), vec![(1920, 1080), (2560, 1440)]);
    assert!(s.sizes.contains(&(1600, 900)));
    // Biggest first, with the current one selectable.
    assert_eq!(s.sizes[0], (2560, 1440));
    assert_eq!(s.size(), (1600, 900));
    // Decreasing from the smallest wraps straight to the biggest.
    let mut s = s;
    s.size_idx = s.sizes.iter().position(|&x| x == (1600, 900)).unwrap();
    s.click("decrease_resolution_button");
    assert_eq!(s.size(), (2560, 1440));
}

#[test]
fn clicks_reach_the_video_controls_and_tabs_only() {
    let mut s = SettingsUi::open(&Config::default(), (1600, 900), vec![]);
    assert_eq!(s.click("settings_tab_2"), Some(Click::Handled));
    assert_eq!(s.tab, 1);
    assert_eq!(s.click("increase_mode_button"), Some(Click::Action(Action::Mode(WindowMode::Borderless))));
    assert_eq!(s.mode, WindowMode::Borderless);
    assert_eq!(s.click("vsync_checkbox"), Some(Click::Action(Action::Vsync(false))));
    assert_eq!(s.click("BackButton"), Some(Click::Action(Action::Close)));
    // Anything that is not this window's control is not a click here.
    assert_eq!(s.click("single_player_button"), None);
    assert_eq!(s.click("mastervolume_slider"), Some(Click::Handled));
}

#[test]
fn feature_checkboxes_toggle_and_restore() {
    let cfg = Config { disabled_features: vec!["weather".into()], ..Config::default() };
    let mut s = SettingsUi::open(&cfg, (1600, 900), vec![]);
    assert_eq!(s.click("weather_checkbox"), Some(Click::Action(Action::Feature("weather", true))));
    assert_eq!(s.disabled, Vec::<String>::new());
    assert_eq!(s.click("trees_checkbox"), Some(Click::Action(Action::Feature("trees", false))));
    assert_eq!(s.disabled, vec!["trees".to_owned()]);
}

#[test]
fn sliders_map_track_clicks_to_engine_values() {
    let mut s = SettingsUi::open(&Config::default(), (1600, 900), vec![]);
    // Gamma 1.0 sits 44% along the game's 0..100 slider.
    assert!((s.sliders[0] - 44.4).abs() < 0.1);
    // A click mid-track (the track spans x 100..200) is the middle value.
    let track = Rect { x: 100.0, y: 0.0, w: 100.0, h: 10.0 };
    assert_eq!(s.set_slider(0, 150.0, track), Action::Slider(0, 50.0));
    assert_eq!(s.set_slider(0, 100.0, track), Action::Slider(0, 0.0));
    assert_eq!(s.set_slider(0, 300.0, track), Action::Slider(0, 100.0));
}

#[test]
fn autosave_cycles_and_corner_scrolling_toggles() {
    // Monthly (30 days) is the game's default; the cycle runs through the
    // four intervals and the checkbox toggles the feature.
    let mut s = SettingsUi::open(&Config::default(), (1600, 900), vec![]);
    assert_eq!(s.click("increase_autosave_button"), Some(Click::Action(Action::Autosave(7))));
    assert_eq!(s.click("increase_autosave_button"), Some(Click::Action(Action::Autosave(1))));
    assert_eq!(s.click("increase_autosave_button"), Some(Click::Action(Action::Autosave(0))));
    assert_eq!(s.click("increase_autosave_button"), Some(Click::Action(Action::Autosave(30))));
    assert_eq!(s.click("decrease_autosave_button"), Some(Click::Action(Action::Autosave(0))));
    assert_eq!(s.click("corner_scrolling_checkbox"), Some(Click::Action(Action::CornerScroll(false))));
    assert!(!s.corner);
}

#[test]
fn language_selector_cycles_between_the_supported_packs() {
    for button in ["decrease_language_button", "increase_language_button"] {
        assert_eq!(super::super::audit::classify(button), super::super::audit::Status::Wired, "{button}");
    }
    let mut settings = SettingsUi::open(&Config::default(), (1600, 900), vec![]);
    assert_eq!(settings.click("increase_language_button"), Some(Click::Action(Action::Language("english"))));
    assert_eq!(settings.language, 1);
    assert_eq!(settings.click("decrease_language_button"), Some(Click::Action(Action::Language("simp_chinese"))));
    assert_eq!(settings.language, 0);

    let english = Config { language: "english".into(), ..Config::default() };
    assert_eq!(SettingsUi::open(&english, (1600, 900), vec![]).language, 1);
}

#[test]
fn settings_use_active_interface_language_even_with_a_pending_language_change() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("content/own");
    for (language, interval, quality, window) in
        [("english", "Monthly", "High LOD0", "Windowed"), ("simp_chinese", "每月", "高 LOD0", "窗口化")]
    {
        let loc = crate::assets::loc::Loc::load_with_overlay(&dir, language, None);
        let mut ui = Ui::new(&dir, Default::default(), loc);
        let cfg = Config { language: language.into(), autosave_days: 30, ..Config::default() };
        let mut settings = SettingsUi::open(&cfg, (1920, 1080), vec![]);
        settings.mode = WindowMode::Windowed;
        settings.graphics.texture = 0;
        settings.click("increase_language_button");
        settings.prepare(&mut ui);
        assert_eq!(ui.text_overrides["autosave_value"], interval);
        assert_eq!(ui.text_overrides["tex_quality_value"], quality);
        assert_eq!(ui.text_overrides["mode_value"], window);
        assert_eq!(ui.text_overrides["language_value"], if language == "english" { "简体中文" } else { "English" });
        assert_eq!(TABS.iter().filter(|tab| !ui.hidden.contains(**tab)).count(), 1);
    }
}

#[test]
fn resolution_cycling_wraps_around() {
    let mut s = SettingsUi::open(&Config::default(), (1600, 900), vec![(1920, 1080)]);
    // Sorted biggest first: 1920x1080, then 1600x900 (the current one).
    s.click("increase_resolution_button");
    assert_eq!(s.size(), (1920, 1080));
    s.click("increase_resolution_button");
    assert_eq!(s.size(), (1600, 900));
    s.click("decrease_resolution_button");
    assert_eq!(s.size(), (1920, 1080));
}
