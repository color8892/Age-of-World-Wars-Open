use super::*;

#[test]
fn config_roundtrips_through_the_file() {
    let dir = std::path::Path::new("target").join(format!("config_test_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("aoww-settings.txt");
    let c = Config {
        singleplayer: [true; 5],
        mode: WindowMode::Borderless,
        size: (2560, 1440),
        vsync: false,
        language: "english".into(),
        dismissed_alerts: vec!["supply".into(), "equipment".into()],
        disabled_features: vec!["weather".into(), "rivers".into()],
        gamma: 1.15,
        autosave_days: 7,
        corner_scrolling: false,
        pan_speed: 1.5,
        zoom_step: 0.8,
        ui_scale: 1.15,
        audio_master: 0.65,
        audio_music: 0.35,
        audio_effects: 0.55,
        audio_events: false,
        audio_root: Some(PathBuf::from("local-audio")),
        pack: Some("open_map_1936".into()),
        graphics: super::super::graphics::Graphics { samples: 4, texture: 2, shadows: true, ..Default::default() },
        refresh_millihertz: 0,
    };
    c.save(&path).unwrap();
    assert_eq!(Config::load(&path), c);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn pack_key_keeps_only_valid_names_and_survives_other_settings_changes() {
    let dir = std::path::Path::new("target").join(format!("config_test_pack_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("aoww-settings.txt");
    std::fs::write(&path, "pack = open_map_1936\nvsync = no\n").unwrap();
    let config = Config::load(&path);
    assert_eq!(config.pack.as_deref(), Some("open_map_1936"));
    // The Esc menu rewrites the file after any change; a hand-written pack line must not vanish.
    Config { vsync: true, ..config }.save(&path).unwrap();
    assert_eq!(Config::load(&path).pack.as_deref(), Some("open_map_1936"));
    for bad in ["../elsewhere", "a/b", "", "con"] {
        std::fs::write(&path, format!("pack = {bad}\n")).unwrap();
        assert_eq!(Config::load(&path).pack, None, "{bad:?}");
    }
    assert!(Config { pack: Some("a/b".into()), ..Config::default() }.save(&path).is_err());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn missing_and_malformed_files_give_defaults() {
    let dir = std::path::Path::new("target").join(format!("config_test_missing_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    assert_eq!(Config::load(&dir.join("absent.txt")), Config::default());
    let bad = dir.join("bad.txt");
    std::fs::write(&bad, "mode = nonsense\nsize = nope\nvsync = whatever\ngarbage\n").unwrap();
    let c = Config::load(&bad);
    assert_eq!(c.mode, WindowMode::Windowed);
    assert_eq!(c.size, (1600, 900));
    // An unknown value keeps vsync on (anything but `no` does).
    assert!(c.vsync);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn modes_cycle_both_ways() {
    assert_eq!(WindowMode::Windowed.next(), WindowMode::Borderless);
    assert_eq!(WindowMode::Borderless.next(), WindowMode::Fullscreen);
    assert_eq!(WindowMode::Fullscreen.next(), WindowMode::Windowed);
    assert_eq!(WindowMode::Windowed.prev(), WindowMode::Fullscreen);
    assert_eq!(WindowMode::Fullscreen.prev(), WindowMode::Borderless);
}
