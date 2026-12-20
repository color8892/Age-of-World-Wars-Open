use super::*;
#[test]
fn ui_scale_legacy_invalid_and_save_normalization() {
    let dir = Path::new("target").join(format!("ui_scale_config_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.txt");
    std::fs::write(&path, "mode = borderless\nsize = 1920x1080\nlanguage = english\n").unwrap();
    let legacy = Config::load(&path);
    assert_eq!(legacy.ui_scale, 1.0);
    assert_eq!(legacy.mode, WindowMode::Borderless);
    assert_eq!(legacy.size, (1920, 1080));
    assert_eq!(legacy.language, "english");
    for value in ["NaN", "inf", "-inf", "-1", "0", "0.79", "1.51", "1e38", "nope"] {
        std::fs::write(&path, format!("ui_scale = {value}\n")).unwrap();
        assert_eq!(Config::load(&path).ui_scale, 1.0, "{value}");
    }
    for value in [0.8, 1.0, 1.15, 1.25, 1.5] {
        let config = Config { ui_scale: value, ..Config::default() };
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path), config);
    }
    for value in [f32::NAN, f32::INFINITY, -1.0, f32::MAX] {
        Config { ui_scale: value, ..Config::default() }.save(&path).unwrap();
        assert_eq!(Config::load(&path).ui_scale, 1.0);
    }
    std::fs::remove_dir_all(dir).unwrap();
}
