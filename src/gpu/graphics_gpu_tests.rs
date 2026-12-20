//! GPU contract drafts; device-only offscreen. No Window, listener, App or user Config.
//! NOT_RUN until the parent runs the centralized App real-data-tests lane.
use super::*;
fn solid(color: [u8; 4]) -> Image {
    let mut i = Image::new(64, 64);
    for p in i.rgba.as_chunks_mut::<4>().0 {
        p.copy_from_slice(&color);
    }
    i
}
fn fixture() -> MapTextures {
    let mut heightmap = vec![110; 64 * 64];
    let mut terrain = vec![0; 64 * 64];
    for y in 0..64 {
        for x in 0..64 {
            let i = y * 64 + x;
            if x >= 48 {
                heightmap[i] = 0;
            } else if (18..30).contains(&x) && (16..40).contains(&y) {
                heightmap[i] = 250;
            } else if (x + y) % 7 == 0 {
                heightmap[i] = 145;
            }
            terrain[i] = ((x + y) % 2) as u8;
        }
    }
    let mut atlas = solid([90, 130, 70, 255]);
    for y in 0..64 {
        for x in 0..64 {
            let i = (y * 64 + x) * 4;
            let c = if (x + y) % 2 == 0 { [40, 110, 55, 255] } else { [160, 190, 110, 255] };
            atlas.rgba[i..i + 4].copy_from_slice(&c);
        }
    }
    let mut table = [0; 256];
    table[1] = 1;
    MapTextures {
        width: 64,
        height: 64,
        heightmap,
        terrain,
        rivers: vec![254; 4096],
        provinces: vec![1; 4096],
        colormap: solid([100, 120, 90, 180]),
        watermap: solid([35, 65, 115, 255]),
        atlas,
        atlas_normal: solid([240, 100, 220, 255]),
        water_normal: solid([255, 255, 255, 255]),
        fow_noise: solid([100, 100, 100, 255]),
        citylights: solid([80, 60, 30, 0]),
        normals: solid([128, 128, 255, 255]),
        tile_of_terrain: table,
    }
}
fn camera() -> Camera {
    Camera { target: glam::Vec2::new(32.0, 32.0), dist: 80.0, aspect: 1.0, map_size: glam::Vec2::splat(64.0) }
}
fn shot(r: &mut Renderer, c: &Camera, q: Graphics) -> Image {
    r.set_graphics(q).unwrap();
    assert!(r.render(c, 0, 0));
    r.capture().unwrap()
}
fn artifact(name: &str, img: &Image) {
    if let Some(dir) = std::env::var_os("AOWW_GRAPHICS_TEST_OUTPUT") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{name}.png"));
        let f = std::fs::File::create(path).unwrap();
        let mut enc = png::Encoder::new(f, img.width, img.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&img.rgba).unwrap();
    }
}
#[test]
fn graphics_offscreen_quality_has_real_pixel_consumers_and_preserves_native_ui() {
    let map = fixture();
    let c = camera();
    let mut r = pollster::block_on(Renderer::new(None, (128, 128), &map, 2)).expect("offscreen GPU required: no silent skip");
    r.animation_time = Some(0.0);
    r.clock = (170.0, 0.0);
    r.fog = false;
    r.weather = false;
    let base = Graphics::default();
    let original = shot(&mut r, &c, base);
    artifact("default", &original);
    for (name, q) in [
        ("hq", Graphics { hq_shaders: false, ..base }),
        ("texture_lod", Graphics { texture: 2, ..base }),
        ("full_geometry", Graphics { full_map_res: true, ..base }),
        ("heightfield_shadow", Graphics { shadows: true, ..base }),
        ("sky_reflections", Graphics { water_reflections: false, ..base }),
    ] {
        let changed = shot(&mut r, &c, q);
        assert_ne!(original.rgba, changed.rgba, "{name} must consume the setting in actual map pixels");
        artifact(name, &changed);
    }
    r.clock = (170.0, 12.0);
    let night = shot(&mut r, &c, base);
    let dark = shot(&mut r, &c, Graphics { cities: false, ..base });
    assert_ne!(night.rgba, dark.rgba, "city lights must really disappear at night");
    artifact("cities_off", &dark);
    // A full-size premultiplied HUD checker uses native 1x pixels after world resolve.
    for samples in r.supported_samples().to_vec() {
        let q = Graphics { samples, texture: 2, full_map_res: true, hq_shaders: false, shadows: true, ..base };
        r.overlay = None;
        let world = shot(&mut r, &c, q);
        let mut ui = Image::new(128, 128);
        for y in 8..24 {
            for x in 8..24 {
                let at = (y * 128 + x) * 4;
                let color = if (x + y) % 2 == 0 { [240, 20, 30, 255] } else { [10, 230, 40, 255] };
                ui.rgba[at..at + 4].copy_from_slice(&color);
            }
        }
        ui.rgba[(30 * 128 + 30) * 4..(30 * 128 + 30) * 4 + 4].copy_from_slice(&[64, 32, 16, 128]);
        r.set_overlay(&ui);
        let composed = shot(&mut r, &c, q);
        for y in 8..24 {
            for x in 8..24 {
                assert_eq!(composed.pixel(x, y), ui.pixel(x, y), "UI checker blurred by world quality/MSAA {samples}");
            }
        }
        let under = world.pixel(30, 30);
        let actual = composed.pixel(30, 30);
        for channel in 0..3 {
            let expected = [64, 32, 16][channel] as f32 + under[channel] as f32 * 127.0 / 255.0;
            assert!((actual[channel] as f32 - expected).abs() <= 1.1, "premultiplied alpha {samples}: {actual:?}/{under:?}");
        }
        artifact(&format!("native_ui_msaa_{samples}"), &composed);
        // Same size: the texture is rewritten in place, not left stale.
        ui.rgba[(10 * 128 + 10) * 4..(10 * 128 + 10) * 4 + 4].copy_from_slice(&[5, 6, 200, 255]);
        r.set_overlay(&ui);
        assert_eq!(shot(&mut r, &c, q).pixel(10, 10), [5, 6, 200, 255], "reused overlay texture must show new pixels {samples}");
    }
}
#[test]
fn graphics_offscreen_capability_resize_and_config_reopen_are_transactional() {
    let map = fixture();
    let c = camera();
    let mut r = pollster::block_on(Renderer::new(None, (128, 128), &map, 2)).expect("offscreen GPU required");
    r.animation_time = Some(0.0);
    let samples = *r.supported_samples().last().unwrap();
    let q = Graphics { samples, texture: 1, full_map_res: true, hq_shaders: false, cities: false, shadows: true, water_reflections: false };
    r.set_graphics(q).unwrap();
    let validation = r.device.push_error_scope(wgpu::ErrorFilter::Validation);
    assert!(r.render(&c, 0, 0));
    r.capture().unwrap();
    assert!(pollster::block_on(validation.pop()).is_none(), "all pipelines and depth/color attachments must use selected samples");
    assert_eq!(r.msaa_color.is_some(), samples > 1);
    let before = r.graphics();
    assert!(r.set_graphics(Graphics { samples: 3, ..q }).is_err());
    assert_eq!(r.graphics(), before);
    for sample in [1, 2, 4, 8] {
        if !r.supported_samples().contains(&sample) {
            assert!(r.set_graphics(Graphics { samples: sample, ..q }).is_err());
            assert_eq!(r.graphics(), before);
        }
    }
    let old = r.size();
    let too_large = r.device.limits().max_texture_dimension_2d + 1;
    assert!(r.resize(too_large, 128).is_err());
    assert_eq!(r.size(), old);
    assert_eq!(r.graphics(), q);
    r.resize(0, 0).unwrap();
    assert_eq!(r.size(), old);
    r.resize(96, 96).unwrap();
    assert_eq!(r.size(), (96, 96));
    assert_eq!(r.graphics_attachment_bytes(), 96 * 96 * 4 * samples as u64 * if samples > 1 { 2 } else { 1 });
    assert!(r.overlay.is_none());
    assert!(r.render(&c, 0, 0));
    let live = r.capture().unwrap();
    assert_eq!((live.width, live.height), (96, 96));
    let dir = std::env::temp_dir().join(format!("aoww_graphics_reopen_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("isolated-settings.txt");
    let config = super::super::config::Config { graphics: q, ..Default::default() };
    config.save(&path).unwrap();
    let loaded = super::super::config::Config::load(&path);
    assert_eq!(loaded, config);
    let mut reopened = pollster::block_on(Renderer::new(None, (96, 96), &map, 2)).unwrap();
    reopened.animation_time = Some(0.0);
    reopened.set_graphics(loaded.graphics).unwrap();
    assert!(reopened.render(&c, 0, 0));
    assert_eq!(live.rgba, reopened.capture().unwrap().rgba, "saved/reopened graphics must reach actual renderer");
    std::fs::remove_dir_all(dir).unwrap();
    eprintln!(
        "GRAPHICS_CAPABILITY samples={:?} tested={} output=96x96 world_attachment_bytes={} UI=1x",
        r.supported_samples(),
        samples,
        r.graphics_attachment_bytes()
    );
}
