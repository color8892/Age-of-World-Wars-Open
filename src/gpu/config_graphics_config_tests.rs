use super::*;
#[test]
fn graphics_config_roundtrip_and_invalid_capability_values() {
    let dir = std::env::temp_dir().join(format!("aoww_graphics_config_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("isolated.txt");
    let config = Config {
        mode: WindowMode::Fullscreen,
        refresh_millihertz: 144_000,
        graphics: super::super::graphics::Graphics {
            samples: 8,
            texture: 2,
            full_map_res: true,
            hq_shaders: false,
            cities: false,
            shadows: true,
            water_reflections: false,
        },
        ..Default::default()
    };
    config.save(&path).unwrap();
    assert_eq!(Config::load(&path), config);
    for bad in ["multisample = 3\ntexture_quality = 9\n", "multisample = nope\ntexture_quality = -1\n"] {
        std::fs::write(&path, bad).unwrap();
        assert_eq!(Config::load(&path).graphics, Default::default());
    }
    std::fs::remove_dir_all(dir).unwrap();
}
