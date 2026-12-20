use super::*;

#[test]
fn overlay_mask_reuses_buffers_and_excludes_passive_pixels() {
    let viewport = ui_scale::Viewport { logical: (3, 1), physical: (6, 2) };
    let mut lower = Image::new(3, 1);
    lower.rgba[0..4].copy_from_slice(&[40, 0, 0, 128]);
    let mut upper = Image::new(3, 1);
    upper.rgba[4..8].copy_from_slice(&[0, 30, 0, 255]);
    let original = lower.rgba.as_ptr();
    let mask = overlay_input_mask(viewport, Some(lower), &upper, true, None).unwrap();
    assert_eq!(mask.rgba.as_ptr(), original);
    upper.rgba[8..12].copy_from_slice(&[0, 0, 255, 255]); // passive tooltip
    assert_eq!(mask.pixel(0, 0)[3], 128);
    assert_eq!(mask.pixel(1, 0)[3], 255);
    assert_eq!(mask.pixel(2, 0)[3], 0);

    let identity = ui_scale::Viewport { logical: (3, 1), physical: (3, 1) };
    let reused = overlay_input_mask(identity, None, &upper, true, Some(mask)).unwrap();
    assert_eq!(reused.rgba.as_ptr(), original);
    assert_eq!(reused.rgba, upper.rgba);
    assert!(overlay_input_mask(identity, None, &upper, false, Some(reused)).is_none());
    let resized = overlay_input_mask(identity, None, &upper, true, Some(Image::new(2, 1))).unwrap();
    assert_eq!(resized.rgba, upper.rgba);
}

fn offscreen_app(dir: &Path, settings_path: &Path) -> App {
    // Same loaders and constructor as interactive play; no copied World,
    // renderer implementation or hand-built parallel App initializer.
    let data = crate::game_data::load(dir).expect("load real game data");
    let map = Arc::new(crate::map::load(dir).expect("load real map"));
    let world = crate::sim::new_world(map, &data, crate::sim::WarMode::None, 1.0);
    let player = data.tag("GER").expect("GER fixture");
    let sim = SimRunner::start(world.clone(), rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap());
    let setup = Setup {
        art_mode: assets::art::ArtMode::Original,
        art_dir: PathBuf::new(),
        game_dir: dir.to_owned(),
        language: "english".into(),
        config: Config::load(settings_path),
        world,
        data,
        sim,
        player,
        menu: true,
        automation: false,
    };
    let loaded = load_play_assets(setup, &crate::entry::StartupProgress::new()).expect("load play assets");
    let mut app = prepare_app(loaded).expect("prepare real App");
    app.test_settings_path = Some(settings_path.to_owned());
    let textures = app.textures.take().expect("map textures");
    let provinces = crate::query::app::map_geometry(&app.world).num_provinces();
    let mut renderer = pollster::block_on(Renderer::new(None, app.config.size, &textures, provinces))
        .expect("offscreen GPU is required for this integration test");
    renderer.set_graphics(app.config.graphics).expect("apply saved graphics in offscreen App fixture");
    renderer.set_counter_atlas(&units::build_atlas_with_nato(
        &mut app.ui,
        dir,
        &crate::query::presentation::country_appearances(&app.world),
        app.counter_color,
        app.config.singleplayer[3],
    ));
    renderer.set_supply_atlas(&supply::build_atlas(&mut app.ui));
    renderer.set_battle_atlas(&battles::build_atlas(&mut app.ui));
    if let Some(objects) = &app.objects {
        renderer.set_objects(objects).expect("offscreen object resources");
    }
    app.renderer = Some(renderer);
    app.sync_simulation();
    assert!(app.window.is_none(), "fixture must never create a native window");
    app
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "native assets/offscreen GPU; root centralized lane only")]
fn audio_modal_hides_real_region_plan_and_command_bar_consumers_then_restores_them() {
    const MARKER: &str = "AOWW_AUDIO_MODAL_OVERLAY_CHILD";
    if std::env::var(MARKER).as_deref() != Ok("1") {
        let output=std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact","gpu::app_overlay::audio_modal_overlay_tests::audio_modal_hides_real_region_plan_and_command_bar_consumers_then_restores_them","--test-threads=1","--nocapture"]).env(MARKER,"1").output().expect("isolated actual App fixture");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{}\n{}", stdout, String::from_utf8_lossy(&output.stderr));
        assert!(stdout.lines().any(|line| line.starts_with("test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured;")));
        return;
    }
    let dir = crate::testkit::game_dir().expect("native assets required, no silent skip");
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let settings = std::env::temp_dir().join(format!("aoww-audio-modal-overlay-{}-{nonce}.txt", std::process::id()));
    Config { autosave_days: 0, corner_scrolling: false, ..Default::default() }.save(&settings).unwrap();
    let mut app = offscreen_app(&dir, &settings);
    app.sim.paused.store(true, Ordering::Relaxed);
    let ticket = app.sim.barrier();
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.sim.published.lock().unwrap().completed_ticket < ticket {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    app.sync_simulation();
    app.screen = frontend::Screen::Game;
    app.panel = None;
    app.settings = None;
    app.day_night = false;
    app.renderer.as_mut().unwrap().animation_time = Some(0.0);
    assert!(app.window.is_none());
    let size = app.renderer.as_ref().unwrap().size();
    let mut points = Vec::new();
    for (x, y) in [(size.0 / 2 - 80, size.1 / 2), (size.0 / 2 + 80, size.1 / 2 + 50)] {
        let province = app.province_at(Vec2::new(x as f32, y as f32));
        assert_ne!(province, 0);
        points.push(province);
    }
    assert_ne!(points[0], points[1], "two actual visible map points for a real preview line");
    for (mode, scale) in [(MapMode::Air, 1.0), (MapMode::Naval, 1.25)] {
        app.config.ui_scale = scale;
        app.mode = mode;
        app.mode_changed = true;
        app.audio.open = false;
        app.config.singleplayer[1] = true;
        let mut draw = PlanDraw::new(crate::sim::LineKind::Offensive);
        draw.points = points.clone();
        draw.path = points.clone();
        app.plan_draw = Some(draw);
        app.overlay_dirty = true;
        app.frame();
        assert!(!app.plan_lines().is_empty(), "real projected preview consumer");
        assert!(app.ui.hits.iter().any(|hit| hit.name.starts_with("cmdbar_")), "actual command bar is present before the modal");
        let visible_regions = app
            .ui
            .labels
            .iter()
            .filter(|(text, _)| {
                app.data
                    .regions
                    .regions
                    .iter()
                    .any(|region| (!matches!(mode, MapMode::Naval) || region.has_sea) && app.ui.loc.resolve(&region.name) == *text)
            })
            .map(|(text, _)| text.clone())
            .collect::<std::collections::BTreeSet<_>>();
        assert!(!visible_regions.is_empty(), "native visible region label fixture must be nonempty");
        app.audio.open = true;
        app.config.singleplayer[1] = false;
        app.plan_draw = None;
        app.overlay_dirty = true;
        app.frame();
        assert!(app.ui.hits.iter().any(|hit| hit.name == "audio_close"));
        let modal = app.renderer.as_ref().unwrap().capture().unwrap();
        // Toggle live sources while the actual modal remains open. Neither
        // labels nor map action hits nor final GPU pixels may leak over it.
        app.config.singleplayer[1] = true;
        let mut draw = PlanDraw::new(crate::sim::LineKind::Offensive);
        draw.points = points.clone();
        draw.path = points.clone();
        app.plan_draw = Some(draw);
        app.overlay_dirty = true;
        app.frame();
        assert!(app.over_ui());
        assert!(!app.ui.hits.iter().any(|hit| hit.name.starts_with("cmdbar_")));
        assert!(!app.ui.labels.iter().any(|(text, _)| visible_regions.contains(text)));
        assert_eq!(
            modal.rgba,
            app.renderer.as_ref().unwrap().capture().unwrap().rgba,
            "real resolved/UI composite must ignore map region/preview sources while audio is modal"
        );
        let close = app.ui.hits.iter().find(|hit| hit.name == "audio_close").unwrap().rect;
        let bounds = app.ui_viewport().physical_rect([close.x, close.y, close.w, close.h]);
        app.input_cursor(winit::dpi::PhysicalPosition::new((bounds[0] + bounds[2] / 2.0) as f64, (bounds[1] + bounds[3] / 2.0) as f64));
        app.input_mouse(ElementState::Pressed, MouseButton::Left);
        app.input_mouse(ElementState::Released, MouseButton::Left);
        assert!(!app.audio.open, "actual close control dispatch");
        app.frame();
        assert!(app.ui.hits.iter().any(|hit| hit.name.starts_with("cmdbar_")));
        assert!(app.ui.labels.iter().any(|(text, _)| visible_regions.contains(text)), "map annotation presentation resumes after closing");
        app.plan_draw = None;
    }
    drop(app);
    std::fs::remove_file(settings).unwrap();
}

#[test]
fn identity_passive_annotations_preserve_only_the_first_logical_layer() {
    let viewport = ui_scale::Viewport { logical: (3, 1), physical: (3, 1) };
    let mut lower = Image::new(3, 1);
    lower.rgba[0..4].copy_from_slice(&[40, 0, 0, 128]);
    let mut upper = Image::new(3, 1);
    upper.rgba[8..12].copy_from_slice(&[0, 25, 0, 87]);
    let mut reference = viewport.present(&lower);
    let mut logical = None;
    for i in [0, 4] {
        let canvas = super::super::app_overlay_hud::passive_canvas(&mut lower, &mut logical);
        canvas.rgba[i..i + 4].copy_from_slice(&[0, 0, 255, 255]);
    }
    viewport.blend(&mut reference, &upper);
    let mask = overlay_input_mask(viewport, logical, &upper, false, None).unwrap();
    assert_eq!(mask.rgba, reference.rgba);
    assert_eq!(lower.pixel(1, 0)[3], 255);
    assert_eq!(mask.pixel(1, 0)[3], 0);
}
