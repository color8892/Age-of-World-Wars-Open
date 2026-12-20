use super::*;
#[test]
fn audio_defaults_invalid_values_and_normalized_save() {
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("aoww-audio-config-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("settings.txt");
    std::fs::write(&path, "mode=borderless\n").unwrap();
    let legacy = Config::load(&path);
    assert_eq!(legacy.audio_gains(), super::super::audio_engine::Gains::default());
    assert_eq!(legacy.mode, WindowMode::Borderless);
    for value in ["NaN", "inf", "-inf", "-0.1", "1.1", "nope"] {
        std::fs::write(&path, format!("audio_master={value}\naudio_music={value}\naudio_effects={value}\n")).unwrap();
        assert_eq!(Config::load(&path).audio_gains(), super::super::audio_engine::Gains::default());
    }
    let config = Config { audio_master: f32::NAN, audio_music: 0.0, audio_effects: 1.0, audio_events: false, ..Config::default() };
    config.save(&path).unwrap();
    let saved = Config::load(&path);
    assert_eq!(saved.audio_master, 0.8);
    assert_eq!(saved.audio_music, 0.0);
    assert_eq!(saved.audio_effects, 1.0);
    assert!(!saved.audio_events);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
