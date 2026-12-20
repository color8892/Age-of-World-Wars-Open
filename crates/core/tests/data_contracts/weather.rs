#[test]
fn air_operations_static_rules_read_installed_data_and_synthetic_overrides() {
    let dir = std::env::temp_dir().join(format!("aoww-air-rules-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("defines")).unwrap();
    std::fs::create_dir_all(dir.join("modifiers")).unwrap();
    std::fs::write(dir.join("defines/00.lua"), "NDefines.NAir.CAS_NIGHT_ATTACK_FACTOR = 0.2\n").unwrap();
    std::fs::write(dir.join("modifiers/00.txt"), "weather_rain_heavy = { air_mission_efficiency = -0.4 naval_hit_chance = -0.35 naval_speed_factor = -0.12 naval_detection = -0.25 }\nweather_blizzard = { air_mission_efficiency = -0.6 naval_hit_chance = -0.15 naval_speed_factor = -0.18 naval_detection = -0.4 }\nnight = { air_attack_factor = -0.7 air_bombing_targetting = -0.8 }\n").unwrap();
    let d = aoww_core::defines::load(&dir.join("defines")).unwrap();
    assert_eq!((d.air_cas_night_factor, d.air_rain_efficiency), (0.2, 0.6));
    assert!((d.air_attack_night_factor - 0.3).abs() < 1e-6);
    assert!((d.air_bombing_night_factor - 0.2).abs() < 1e-6);
    assert_eq!((d.naval_rain_weather.hit_chance, d.naval_rain_weather.speed, d.naval_rain_weather.detection), (-0.35, -0.12, -0.25));
    assert_eq!(
        (d.naval_blizzard_weather.hit_chance, d.naval_blizzard_weather.speed, d.naval_blizzard_weather.detection),
        (-0.15, -0.18, -0.4)
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn naval_weather_present_nonfinite_data_is_rejected() {
    let dir = std::env::temp_dir().join(format!("aoww-naval-weather-invalid-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("defines")).unwrap();
    std::fs::create_dir_all(dir.join("modifiers")).unwrap();
    std::fs::write(dir.join("modifiers/00.txt"), "weather_rain_heavy = { naval_hit_chance = NaN }").unwrap();
    let result = aoww_core::defines::load(&dir.join("defines"));
    std::fs::remove_dir_all(dir).unwrap();
    assert!(result.is_err());
}
