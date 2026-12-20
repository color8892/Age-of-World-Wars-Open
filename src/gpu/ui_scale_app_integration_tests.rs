use super::*;
use crate::sim::CountryId;
#[cfg(feature = "real-data-tests")]
include!("military_spirits_app_tests.rs");
#[cfg(feature = "real-data-tests")]
include!("freshicon_fkeys_tests.rs");
#[cfg(feature = "real-data-tests")]
include!("freshicon_save_load_tests.rs");
#[cfg(feature = "real-data-tests")]
include!("freshicon_mio_event_tests.rs");

struct SettingsFile(PathBuf);
impl Drop for SettingsFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        if let Some(parent) = self.0.parent() {
            let _ = std::fs::remove_dir(parent);
        }
    }
}

fn offscreen_app(dir: &Path, settings_path: &Path) -> App {
    offscreen_app_case(dir, settings_path, "GER", assets::art::ArtMode::Original, Path::new(""))
}

fn offscreen_app_case(dir: &Path, settings_path: &Path, country: &str, art_mode: assets::art::ArtMode, art_dir: &Path) -> App {
    offscreen_app_case_with_map(dir, settings_path, country, art_mode, art_dir, || crate::map::load(dir).expect("load real map"))
}

fn offscreen_app_on_map(dir: &Path, settings_path: &Path, map: &crate::map::MapData) -> App {
    offscreen_app_case_with_map(dir, settings_path, "GER", assets::art::ArtMode::Original, Path::new(""), || map.clone())
}

fn offscreen_app_case_with_map(
    dir: &Path,
    settings_path: &Path,
    country: &str,
    art_mode: assets::art::ArtMode,
    art_dir: &Path,
    load_map: impl FnOnce() -> crate::map::MapData,
) -> App {
    // Same loaders and constructor as interactive play; no copied World,
    // renderer implementation or hand-built parallel App initializer.
    let data = crate::game_data::load(dir).expect("load real game data");
    let map = Arc::new(load_map());
    let world = crate::sim::new_world(map, &data, crate::sim::WarMode::None, 1.0);
    let player = data.tag(country).expect("requested native fixture country");
    let sim = SimRunner::start(world.clone(), rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap());
    let setup = Setup {
        art_mode,
        art_dir: art_dir.to_owned(),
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

fn click_physical_control(app: &mut App, id: &str) {
    // Read published physical bounds and dispatch through the exact input
    // route used by native pointers and RPC ui.click, including occlusion.
    let node = app.control_tree.find(id).expect(id).clone();
    let (x, y) = node.center();
    app.input_cursor(winit::dpi::PhysicalPosition::new(x as f64, y as f64));
    assert_eq!(app.button_at_cursor().as_deref(), Some(id));
    app.pointer_click(id).expect("physical control click");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires real data and an offscreen GPU; run in an isolated child process")]
fn ui_scale_real_app_click_frame_persist_and_reopen_offscreen() {
    const CHILD_MARKER: &str = "AOWW_UI_SCALE_APP_GPU_CHILD";
    const SELECTOR: &str = "gpu::ui_scale_app_integration_tests::ui_scale_real_app_click_frame_persist_and_reopen_offscreen";
    if std::env::var(CHILD_MARKER).as_deref() != Ok("1") {
        // Every full-suite invocation isolates this GPU fixture, including
        // the default parallel libtest runner. The child selects only this
        // same test and constructs App/GPU after the marker gate below.
        let child = std::process::Command::new(std::env::current_exe().expect("current test executable"))
            .args(["--exact", SELECTOR, "--test-threads=1", "--nocapture"])
            .env(CHILD_MARKER, "1")
            .output()
            .expect("launch isolated UI-scale App GPU test");
        let stdout = String::from_utf8_lossy(&child.stdout);
        let stderr = String::from_utf8_lossy(&child.stderr);
        print!("{stdout}");
        eprint!("{stderr}");
        assert!(child.status.success(), "isolated UI-scale App GPU test failed: {}", child.status);
        assert!(
            stdout.lines().any(|line| line.starts_with("test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured;")),
            "isolated UI-scale child must report exactly one passing test, not an empty selector or ignored test"
        );
        return;
    }
    let dir = crate::testkit::game_dir().expect("real data is required for the offscreen UI-scale test");
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let test_dir = Path::new("target").join(format!("ui_scale_app_{}_{nonce}", std::process::id()));
    std::fs::create_dir(&test_dir).expect("fixture needs a fresh settings directory");
    let settings_file = SettingsFile(test_dir.join("settings.txt"));
    Config { autosave_days: 0, ..Config::default() }.save(&settings_file.0).unwrap();
    let mut app = offscreen_app(&dir, &settings_file.0);
    for (screen_index, screen) in [frontend::Screen::MainMenu, frontend::Screen::Game].into_iter().enumerate() {
        app.screen = screen;
        app.config.ui_scale = 1.0;
        app.open_settings();
        app.settings.as_mut().unwrap().tab = 1;
        app.overlay_dirty = true;
        app.frame();
        let before_frame = app.rendered_frame;
        let before_size = app.ui_viewport().logical;
        let before_bounds = app.control_tree.find("increase_ui_scaling_button").unwrap().rect;
        click_physical_control(&mut app, "increase_ui_scaling_button");
        assert_eq!(app.config.ui_scale, 1.05, "input -> click_menu -> apply_settings");
        assert!(app.overlay_dirty);
        assert_eq!(Config::load(&settings_file.0).ui_scale, 1.05, "real consumer persisted into test-only path");
        app.frame();
        assert!(app.rendered_frame > before_frame);
        assert_ne!(app.ui_viewport().logical, before_size, "next frame consumes live scale");
        let canvas = app.ui_canvas.as_ref().unwrap();
        assert_eq!((canvas.width, canvas.height), app.ui_viewport().logical);
        assert_ne!(app.control_tree.find("increase_ui_scaling_button").unwrap().rect, before_bounds);
        let capture = app.renderer.as_ref().unwrap().capture().expect("offscreen GPU frame");
        assert_eq!((capture.width, capture.height), app.config.size);
        let png_path = test_dir.join(format!("ui-scale-105-screen-{screen_index}.png"));
        let file = std::fs::OpenOptions::new().create_new(true).write(true).open(&png_path).unwrap();
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), capture.width, capture.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(&capture.rgba).unwrap();
        eprintln!("UI scale visual evidence: {}", png_path.display());
        assert_eq!(app.ui.text_overrides["ui_scaling_value"], "105%");
        // This second click validates the transformed published hit after
        // the first non-identity frame, rather than testing identity only.
        click_physical_control(&mut app, "increase_ui_scaling_button");
        assert_eq!(app.config.ui_scale, 1.1);
        app.frame();
        click_physical_control(&mut app, "BackButton");
        assert!(app.settings.is_none());
        app.config.ui_scale = 1.0;
        app.config = Config::load(&settings_file.0);
        app.open_settings();
        app.settings.as_mut().unwrap().tab = 1;
        app.overlay_dirty = true;
        app.frame();
        assert_eq!(app.settings.as_ref().unwrap().ui_scale, 1.1);
        assert_eq!(app.ui.text_overrides["ui_scaling_value"], "110%");
        assert!(app.window.is_none());
    }
    // Audio settings use the same real physical slider -> click_menu ->
    // apply_settings -> Config path, while offscreen App keeps devices shut.
    assert!(!app.audio.started());
    app.config.audio_master = 0.95;
    let (recording, audio_commands) = audio_engine::Controller::recording(app.config.audio_gains());
    app.audio = recording;
    app.open_settings();
    app.settings.as_mut().unwrap().tab = 2;
    app.overlay_dirty = true;
    app.frame();
    click_physical_control(&mut app, "mastervolume_slider_landslider_TrackButton");
    assert!((app.config.audio_master - 0.95).abs() > 0.1);
    assert_eq!(Config::load(&settings_file.0).audio_master, app.config.audio_master);
    app.frame();
    click_physical_control(&mut app, "event_sounds_checkbox");
    assert!(!app.config.audio_events);
    click_physical_control(&mut app, "BackButton");
    app.config = Config::load(&settings_file.0);
    app.open_settings();
    assert!(!app.settings.as_ref().unwrap().event_sounds);
    assert!((app.settings.as_ref().unwrap().sliders[3] - app.config.audio_master * 100.0).abs() < 0.01);
    assert!(!app.audio.started(), "offscreen fixture must never open a device");
    let observed: Vec<_> = audio_commands.try_iter().collect();
    assert!(
        observed.iter().any(|command| matches!(command,audio_engine::Command::Gains(g) if g.master==app.config.audio_master&&!g.events)),
        "App settings action must reach the backend command consumer"
    );
    app.settings.as_mut().unwrap().tab = 2;
    app.overlay_dirty = true;
    app.frame();
    let back = app.control_tree.find("BackButton").unwrap().clone();
    let (x, y) = back.center();
    app.ui.hovered = None;
    app.input_cursor(winit::dpi::PhysicalPosition::new(x as f64, y as f64));
    let hover_once: Vec<_> = audio_commands.try_iter().collect();
    if let Some(id) = app.ui.sound_bindings.get("BackButton").and_then(|binding| binding.1.as_deref()) {
        assert_eq!(hover_once.iter().filter(|command| matches!(command,audio_engine::Command::Effect(sound) if sound==id)).count(), 1);
    }
    app.input_cursor(winit::dpi::PhysicalPosition::new(x as f64, y as f64));
    app.frame();
    assert!(
        !audio_commands.try_iter().any(|command| matches!(command, audio_engine::Command::Effect(_))),
        "unchanged hover/frame must not replay sounds"
    );
    // Deterministic edge fixture on the real App input gate. Modal input
    // capture must be off, otherwise over_ui would return true before the
    // alpha lookup and hide this regression.
    app.settings = None;
    app.config.ui_scale = 1.25;
    let viewport = app.ui_viewport();
    assert_eq!(viewport.logical, (1280, 720));
    let mut mask = Image::new(viewport.logical.0, viewport.logical.1);
    mask.rgba[8..12].copy_from_slice(&[210, 40, 80, 255]); // logical (2,0)
    let mut physical = viewport.present(&mask);
    assert_eq!(physical.pixel(2, 0)[3], 255);
    assert_eq!(physical.pixel(1, 0)[3], 0);
    // A physical world annotation is visible but absent from the UI mask.
    let marker = ((11 * physical.width + 11) * 4) as usize;
    physical.rgba[marker..marker + 4].copy_from_slice(&[0, 255, 0, 255]);
    app.renderer.as_mut().unwrap().set_overlay(&physical);
    app.ui_canvas = Some(mask);
    for fraction in [0.0, 0.01, 0.49, 0.99] {
        app.input_cursor(winit::dpi::PhysicalPosition::new(2.0 + fraction, 0.0));
        assert!(app.over_ui(), "rendered opaque boundary cannot pass input through to the map");
        app.input_cursor(winit::dpi::PhysicalPosition::new(1.0 + fraction, 0.0));
        assert!(!app.over_ui(), "adjacent displayed transparent pixel stays map reachable");
    }
    app.input_cursor(winit::dpi::PhysicalPosition::new(11.2, 11.2));
    assert!(!app.over_ui(), "physical world annotation must not intercept map input");
    for point in [(-0.01, 0.0), (0.0, -0.01), (1600.0, 0.0), (0.0, 900.0)] {
        app.input_cursor(winit::dpi::PhysicalPosition::new(point.0, point.1));
        assert!(!app.over_ui());
    }
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "native data and offscreen GPU required")]
fn event_app_physical_choice_and_scroll() {
    const MARK: &str = "AOWW_EVENT_APP_CHILD";
    const NAME: &str = "gpu::ui_scale_app_integration_tests::event_app_physical_choice_and_scroll";
    if std::env::var(MARK).as_deref() != Ok("1") {
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", NAME, "--test-threads=1", "--nocapture"])
            .env(MARK, "1")
            .output()
            .unwrap();
        print!("{}", String::from_utf8_lossy(&child.stdout));
        eprint!("{}", String::from_utf8_lossy(&child.stderr));
        assert!(child.status.success());
        assert!(String::from_utf8_lossy(&child.stdout).contains("test result: ok. 1 passed; 0 failed; 0 ignored"));
        return;
    }
    let dir = crate::testkit::game_dir().unwrap();
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let path = Path::new("target").join(format!("event_app_{}_{nonce}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    let settings = SettingsFile(path.join("settings.txt"));
    Config { autosave_days: 0, ..Config::default() }.save(&settings.0).unwrap();
    let mut app = offscreen_app(&dir, &settings.0);
    app.screen = frontend::Screen::Game;
    let mut world = (*app.world).clone();
    let ger = app.player;
    let pol = app.data.tag("POL").unwrap();
    let script = |s: &str| crate::pdx::Script::from_block(&crate::pdx::parse(s).0, &Default::default());
    let defs = Arc::make_mut(&mut Arc::make_mut(&mut world.st).events);
    let id = defs.events.len() as u32;
    let mut event = defs.events[0].clone();
    event.id = "test.app_event".into();
    event.trigger = None;
    event.immediate = None;
    event.after = None;
    event.news = false;
    event.hidden = false;
    event.triggered_only = true;
    event.fire_only_once = false;
    event.title = "App event".into();
    event.desc = (0..50).map(|n| format!("long description {n} ")).collect();
    event.options = vec![crate::events::EventOption {
        name: "blocked".into(),
        ai_chance: None,
        trigger: Some(script("always = no")),
        effects: script("set_country_flag=wrong"),
    }];
    for n in 1..=6 {
        event.options.push(crate::events::EventOption {
            name: if n <= 2 {
                format!("choice {n}")
            } else if n == 6 {
                (0..20).map(|i| format!("choice {n} line {i}\n")).collect()
            } else {
                format!("choice {n}\nsecond\nthird\nfourth")
            },
            ai_chance: None,
            trigger: Some(script("FROM = { tag = POL }")),
            effects: script("set_country_flag=accepted"),
        });
    }
    defs.insert(event.id.clone(), id);
    defs.events.push(event);
    app.data.events = (*world.st.events).clone();
    world.session.human_country = Some(ger);
    world.focus.manual[ger as usize] = true;
    aoww_core::script::effect_dispatch::run_effects(&mut world, &script("GER = { country_event = { id = test.app_event days = 0 } }"), pol);
    aoww_core::sim::world_day::step_day(&mut world);
    let bytes = crate::testkit::world_bytes(&world);
    let checksum = aoww_core::sim::world_day::checksum(&world);
    let _ = shot_snapshot(&world, ger);
    assert_eq!(bytes, crate::testkit::world_bytes(&world));
    assert_eq!(checksum, aoww_core::sim::world_day::checksum(&world));
    app.sim = SimRunner::start(world.clone(), rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap());
    app.sim.player.store(ger as u32, Ordering::Relaxed);
    app.mode_changed = true;
    let wait = |app: &mut App| {
        let ticket = app.sim.barrier();
        let start = Instant::now();
        while app.sim.published.lock().unwrap().completed_ticket < ticket {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        }
        app.sync_simulation();
    };
    wait(&mut app);
    assert_eq!(app.snap.player_event_choices, vec![1, 2, 3, 4, 5, 6]);
    app.config.ui_scale = 1.25;
    app.overlay_dirty = true;
    app.frame();
    assert!(app.window.is_none());
    assert!(app.control_tree.find("event_option_0").is_err());
    assert!(app.control_tree.find("event_option_1").is_ok());
    assert!(app.control_tree.find("event_option_2").is_ok());
    let max = event_ui::page_count(&mut app.ui, &app.windows, &app.snap, &app.data.events, &app.data, ger);
    for _ in 0..max {
        if app.control_tree.find("event_option_6").is_ok() {
            break;
        }
        app.input_scroll(winit::event::MouseScrollDelta::LineDelta(0.0, -1.0));
        app.frame();
    }
    assert!(app.event_scroll > 0);
    click_physical_control(&mut app, "event_option_6");
    wait(&mut app);
    app.frame();
    assert_eq!(aoww_core::script::conditions::trigger(&app.world, &script("has_country_flag=accepted"), ger), Some(true));
    assert_ne!(app.snap.player_event, Some((id, pol)));
    let save = path.join("event.aoww");
    aoww_core::sim::save_state::save_to(&app.world, &save).unwrap();
    let mut restored = world.clone();
    aoww_core::sim::save_state::load_from(&mut restored, &save).unwrap();
    let mut original = (*app.world).clone();
    assert_eq!(crate::testkit::world_bytes(&original), crate::testkit::world_bytes(&restored));
    aoww_core::sim::world_day::step_day(&mut original);
    aoww_core::sim::world_day::step_day(&mut restored);
    assert_eq!(aoww_core::sim::world_day::checksum(&original), aoww_core::sim::world_day::checksum(&restored));
    assert_eq!(crate::testkit::world_bytes(&original), crate::testkit::world_bytes(&restored));
    std::fs::remove_file(save).unwrap();
    let mut operative = (*app.world).clone();
    let owner = app.data.tag("ENG").unwrap();
    for c in [owner, ger] {
        operative.people.agency[c as usize] = Some(crate::sim::Agency { created: true, ..Default::default() });
    }
    aoww_core::script::effect_dispatch::run_effects(
        &mut operative,
        &script("create_operative_leader = { name = Alice gender = female traits = { operative_tough } bypass_recruitment = yes }"),
        owner,
    );
    assert!(aoww_core::sim::operative_events::operative_event_test_capture(&mut operative, CountryId(owner), 0, ger));
    // The earlier country-event flow advanced this fixture past day zero.
    // This hook consumes an absolute military hour, not an elapsed delay.
    let due_hour = (operative.day as u64 * 24).saturating_add(24);
    aoww_core::sim::operative_events::operative_event_test_settle(&mut operative, due_hour);
    app.sim = SimRunner::start(operative, rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap());
    app.sim.player.store(ger as u32, Ordering::Relaxed);
    app.mode_changed = true;
    wait(&mut app);
    let delivered = app.snap.operative_event.as_ref().expect("actual operative delivery");
    let dispatch = delivered.dispatch_id;
    let choice = delivered.choices.first().unwrap().index;
    app.event_scroll = 0;
    app.overlay_dirty = true;
    app.frame();
    click_physical_control(&mut app, &format!("operative_event_option_{choice}"));
    wait(&mut app);
    app.frame();
    assert!(app.snap.operative_event.as_ref().is_none_or(|next| next.dispatch_id != dispatch));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "native assets and offscreen App required; centralized isolated verification")]
fn singleplayer_settings_actual_app_consumes_persisted_values_without_offscreen_wall_clock() {
    const MARKER: &str = "AOWW_SINGLEPLAYER_SETTINGS_GPU_CHILD";
    if std::env::var(MARKER).as_deref() != Ok("1") {
        let child=std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact","gpu::ui_scale_app_integration_tests::singleplayer_settings_actual_app_consumes_persisted_values_without_offscreen_wall_clock","--test-threads=1","--nocapture"]).env(MARKER,"1").output().expect("isolated singleplayer settings fixture");
        let stdout = String::from_utf8_lossy(&child.stdout);
        print!("{stdout}");
        assert!(child.status.success(), "{}\n{}", stdout, String::from_utf8_lossy(&child.stderr));
        assert!(stdout.lines().any(|line| line.starts_with("test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured;")));
        return;
    }
    let dir = crate::testkit::game_dir().expect("AOWW_REQUIRE_DATA: native data required");
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let path = std::env::temp_dir().join(format!("aoww-singleplayer-settings-{}-{nonce}.txt", std::process::id()));
    Config { autosave_days: 0, ..Config::default() }.save(&path).unwrap();
    // Reuse parsing only within this fixed-data case. Each App gets an owned
    // map copy and still constructs a fresh World, runner and GPU resources.
    let map = crate::map::load(&dir).expect("load real map");
    let mut app = offscreen_app_on_map(&dir, &path, &map);
    let world_bytes = crate::testkit::world_bytes(&app.world);
    app.screen = frontend::Screen::Game;
    app.open_settings();
    for (i, control) in settings_ui::SINGLEPLAYER_CONTROLS.iter().enumerate() {
        app.settings.as_mut().unwrap().tab = if i == 0 { 3 } else { 0 };
        app.overlay_dirty = true;
        app.frame();
        click_physical_control(&mut app, control);
        assert!(app.config.singleplayer[i], "physical control -> settings -> actual App consumer");
    }
    app.settings = None;
    assert_eq!(crate::testkit::world_bytes(&app.world), world_bytes, "settings cannot alter World/save state");
    assert_eq!(Config::load(&path).singleplayer, [true; 5]);
    assert!(app.window.is_none());
    app.screen = frontend::Screen::Game;
    app.frame();
    assert_eq!(app.qol_clock_minute, None, "offscreen renderer is not a native clock session");
    assert!(!app.ui.labels.iter().any(|(text, _)| text.starts_with("UTC ")));
    let mut canvas = Image::new(1280, 720);
    singleplayer_settings::draw_clock(&mut app.ui, &mut canvas, 3661);
    assert!(app.ui.labels.iter().any(|(text, _)| text == "UTC 01:01"));
    let reopened = Config::load(&path);
    assert_eq!(settings_ui::SettingsUi::open(&reopened, (1280, 720), vec![]).singleplayer, [true; 5]);
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.qol_policy_pending.is_some_and(|ticket| app.sim.popup_pause_receipt().0 < ticket) {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.sim.popup_pause_receipt().1);
    drop(app);
    // Reconstruct a complete new App/GPU/runtime from the persisted file.
    let mut app = offscreen_app_on_map(&dir, &path, &map);
    assert_eq!(crate::testkit::world_bytes(&app.world), world_bytes, "reopen constructs a fresh initial World");
    assert_eq!(app.config.singleplayer, [true; 5]);
    assert!(app.window.is_none());
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.sim.popup_pause_receipt().0 == 0 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.sim.popup_pause_receipt().1);
    app.screen = frontend::Screen::Game;
    app.panel = None;
    app.settings = None;
    app.mode = MapMode::Air;
    app.mode_changed = true;
    app.config.singleplayer[0] = false;
    app.config.singleplayer[1] = false;
    app.config.singleplayer[2] = false;
    app.overlay_dirty = true;
    app.frame();
    let size = app.renderer.as_ref().unwrap().size();
    let mut picks = Vec::new();
    'scan: for y in (180..size.1.saturating_sub(100)).step_by(60) {
        for x in (100..size.0 / 2).step_by(60) {
            let point = Vec2::new(x as f32, y as f32);
            let province = app.province_at(point);
            if province == 0 || picks.iter().any(|(_, p, _)| *p == province) {
                continue;
            }
            let Some(region) = app.data.regions.regions.iter().find(|r| r.provinces.contains(&province)) else {
                continue;
            };
            if picks.iter().any(|(_, _, id)| *id == region.id) {
                continue;
            }
            let Some(anchor) = singleplayer_settings::region_anchor(
                &region.provinces,
                &app.unit_pos,
                crate::query::app::map_geometry(&app.world).width as f32,
            ) else {
                continue;
            };
            let Some(label) = app.project(anchor) else {
                continue;
            };
            if label.x < 0.0 || label.x > size.0 as f32 || label.y < 140.0 || label.y > size.1 as f32 - 60.0 {
                continue;
            }
            picks.push((point, province, region.id));
            if picks.len() == 2 {
                break 'scan;
            }
        }
    }
    assert_eq!(picks.len(), 2, "fixture requires two real visible provinces in different strategic regions");
    let mut previous_tooltip = None;
    for (point, province, region_id) in &picks {
        app.overlay_dirty = false;
        app.overlay_at = Instant::now() - Duration::from_millis(60);
        app.input_cursor(winit::dpi::PhysicalPosition::new(point.x as f64, point.y as f64));
        app.frame();
        assert_eq!(app.hovered, *province);
        let description = app.describe(*province);
        let tooltip = app
            .ui
            .labels
            .iter()
            .find(|(text, _)| *text == description)
            .expect("real hover tooltip must refresh through input_cursor -> frame")
            .1;
        if let Some(previous) = previous_tooltip {
            assert_ne!((tooltip.x, tooltip.y), previous, "unlocked tooltip follows cursor");
        }
        previous_tooltip = Some((tooltip.x, tooltip.y));
        let region = app.data.regions.regions.iter().find(|r| r.id == *region_id).unwrap();
        let name = app.ui.loc.resolve(&region.name);
        assert!(app.ui.labels.iter().any(|(text, _)| *text == name), "hover-only strategic region label must use current picked region");
    }
    // Same-province pointer movement also changes unlocked tooltip position.
    let (point, province, _) = picks[1];
    let same = point + Vec2::new(2.0, 0.0);
    assert_eq!(app.province_at(same), province);
    app.overlay_dirty = false;
    app.overlay_at = Instant::now() - Duration::from_millis(60);
    app.input_cursor(winit::dpi::PhysicalPosition::new(same.x as f64, same.y as f64));
    app.frame();
    let description = app.describe(province);
    assert_ne!(app.ui.labels.iter().find(|(text, _)| *text == description).unwrap().1.x, previous_tooltip.unwrap().0);
    app.apply_settings(settings_ui::Action::Singleplayer(2, true));
    app.frame();
    let locked = app.ui.labels.iter().find(|(text, _)| *text == description).unwrap().1;
    assert!((locked.x + locked.w - app.ui_viewport().logical.0 as f32 + 14.0).abs() < 1.0, "locked tooltip is right anchored");
    app.apply_settings(settings_ui::Action::Singleplayer(1, true));
    app.frame();
    let names =
        app.ui.labels.iter().filter(|(text, _)| app.data.regions.regions.iter().any(|r| app.ui.loc.resolve(&r.name) == *text)).count();
    assert!(names >= 2, "all-regions consumer adds multiple actual labels");
    let appearances = crate::query::presentation::country_appearances(&app.world);
    let off = units::build_atlas_with_nato(&mut app.ui, &dir, &appearances, app.counter_color, false);
    let on = units::build_atlas_with_nato(&mut app.ui, &dir, &appearances, app.counter_color, true);
    assert_eq!(on.image.height, off.image.height + 27, "only one bounded shared-symbol row");
    let base = units::nato_symbol_base(appearances.len(), true).unwrap();
    for symbol in 0..5 {
        let cell = base + symbol;
        assert!(on.image.pixel((cell % 16) * 66 + 9, (cell / 16) * 27 + 8)[3] > 0);
    }
    singleplayer_map_tooltip_stays_passive_across_real_frames(&mut app);
    drop(app);
    std::fs::remove_file(path).unwrap();
}

// Called by the isolated native offscreen actual-App draft above. This is
// deliberately a real input_cursor -> frame -> UI labels/mask/input route,
// including redraws past the 20Hz gate with an unchanged cursor.
fn singleplayer_map_tooltip_stays_passive_across_real_frames(app: &mut App) {
    app.config.singleplayer[0] = false;
    app.config.singleplayer[1] = false;
    app.config.corner_scrolling = false;
    app.panel = None;
    app.settings = None;
    app.ingame_menu = false;
    app.help = false;
    app.save_dialog = None;
    app.notice = None;
    app.news = None;
    app.ui_press = None;
    app.press = None;
    app.box_start = None;
    for (mode, scale) in [(MapMode::Political, 1.0), (MapMode::Air, 1.25)] {
        app.mode = mode;
        app.mode_changed = true;
        app.config.ui_scale = scale;
        for locked in [false, true] {
            app.config.singleplayer[2] = locked;
            app.hovered = 0;
            app.panel = None;
            app.context_menu = None;
            app.unit_map_order = None;
            app.plan_draw = None;
            app.selection.clear();
            app.overlay_dirty = true;
            app.refresh_overlay(true);
            let viewport = app.ui_viewport();
            let size = viewport.physical;
            let mut chosen = None;
            let mut tip_dims: Option<(f32, f32, f32, f32)> = None;
            let mut nearest: Option<(f32, Vec2, u32, Vec2, assets::ui::Rect)> = None;
            let minimap = minimap_rect(&app.ui);
            let view = view_fraction(&app.camera, size);
            let (mut no_province, mut blocked_ui, mut outside_tip, mut transparent) = (0usize, 0usize, 0usize, 0usize);
            // Only one successful candidate needs a GPU frame. Rejected
            // geometry/pick/UI candidates use the real current UI mask.
            // Keep the coarse search, then inspect a bounded 2-pixel
            // grid near the lower edge and the original excluded margin.
            // Both passes require real UI exclusion and native alpha.
            'search: for (bottom, margin, stride) in [(260, 12, 12), (64, 4, 2)] {
                for y in (size.1.saturating_sub(bottom)..size.1.saturating_sub(margin)).step_by(stride) {
                    for x in (size.0.saturating_sub(520)..size.0.saturating_sub(margin)).step_by(stride) {
                        let point = Vec2::new(x as f32, y as f32);
                        let province = app.province_at(point);
                        if province == 0 {
                            no_province += 1;
                            continue;
                        }
                        app.input_cursor(winit::dpi::PhysicalPosition::new(point.x as f64, point.y as f64));
                        if app.over_ui() || app.button_at_cursor().is_some() {
                            blocked_ui += 1;
                            continue;
                        }
                        let text = app.describe(province);
                        let font = app.ui.font("hoi_16mbs").expect("native tooltip font");
                        let (width, lines) = wrap_lines(&font, &text, 420.0);
                        let (bw, bh) = (width + 20.0, lines as f32 * font.line_height.max(1) as f32 + 12.0);
                        tip_dims = Some(match tip_dims {
                            Some((min_w, max_w, min_h, max_h)) => (min_w.min(bw), max_w.max(bw), min_h.min(bh), max_h.max(bh)),
                            None => (bw, bw, bh, bh),
                        });
                        let cursor = viewport.logical_point(point);
                        let (ax, ay) = singleplayer_settings::tooltip_anchor(locked, viewport.logical, cursor.to_array());
                        let bg = assets::ui::Rect {
                            x: ax.min(viewport.logical.0 as f32 - bw - 4.0).max(0.0),
                            y: ay.min(viewport.logical.1 as f32 - bh - 4.0).max(0.0),
                            w: bw,
                            h: bh,
                        };
                        let dx = (bg.x - cursor.x).max(0.0).max(cursor.x - (bg.x + bg.w));
                        let dy = (bg.y - cursor.y).max(0.0).max(cursor.y - (bg.y + bg.h));
                        let distance_sq = dx * dx + dy * dy;
                        if nearest.as_ref().is_none_or(|(best, ..)| distance_sq < *best) {
                            nearest = Some((distance_sq, point, province, cursor, bg));
                        }
                        if !bg.contains(cursor.x, cursor.y) {
                            outside_tip += 1;
                            continue;
                        }
                        // Native tooltip pixels, not rectangle geometry, must
                        // cover this exact alpha-input sample. No synthetic
                        // alpha is painted, even if the native sprite is absent.
                        let mut tooltip_pixels = Image::new(viewport.logical.0, viewport.logical.1);
                        draw_tooltip(&mut app.ui, &mut tooltip_pixels, ax, ay, &text);
                        let (sx, sy) = viewport.logical_pixel(point).unwrap();
                        if tooltip_pixels.pixel(sx, sy)[3] <= 8 {
                            transparent += 1;
                            continue;
                        }
                        chosen = Some((point, province, text, bg, tooltip_pixels.pixel(sx, sy)[3]));
                        break 'search;
                    }
                }
            }
            // If this camera view has no witness, move a real province
            // with a measured native description to a genuinely free HUD
            // pixel. No World, text, sprite, mask or input is fabricated.
            if chosen.is_none() {
                let saved_target = app.camera.target;
                let mut gaps = Vec::new();
                'gaps: for y in (size.1.saturating_sub(260)..size.1.saturating_sub(4)).step_by(16).rev() {
                    let mut row_gaps = 0;
                    for x in (size.0.saturating_sub(520)..size.0.saturating_sub(4)).step_by(8) {
                        let point = Vec2::new(x as f32, y as f32);
                        app.input_cursor(winit::dpi::PhysicalPosition::new(point.x as f64, point.y as f64));
                        if !app.over_ui() && app.button_at_cursor().is_none() {
                            gaps.push(point);
                            row_gaps += 1;
                            if gaps.len() == 256 {
                                break 'gaps;
                            }
                            if row_gaps == 16 {
                                break;
                            }
                        }
                    }
                }
                let font = app.ui.font("hoi_16mbs").expect("native tooltip font");
                let mut sources: Vec<(u32, Vec2, String, f32, f32)> = Vec::new();
                let map = crate::query::app::map_geometry(&app.world);
                let map_width = map.width as f32;
                if map.width > 0 && map.height > 0 {
                    for (p, &[x, _, z]) in app.unit_pos.iter().enumerate().skip(1).take(map.defs.len().saturating_sub(1)) {
                        if !x.is_finite() || !z.is_finite() || crate::query::presentation::map_province_at(&app.world, x, z) != p as u32 {
                            continue;
                        }
                        let province = p as u32;
                        let text = app.describe(province);
                        let (width, lines) = wrap_lines(&font, &text, 420.0);
                        let (bw, bh) = (width + 20.0, lines as f32 * font.line_height.max(1) as f32 + 12.0);
                        sources.push((province, Vec2::new(x, z), text, bw, bh));
                    }
                }
                let source_candidates = sources.len();
                sources.sort_by(|a, b| b.4.total_cmp(&a.4).then_with(|| b.3.total_cmp(&a.3)));
                sources.truncate(24);
                let source_sizes: Vec<_> = sources.iter().map(|(id, _, _, bw, bh)| (*id, *bw, *bh)).collect();
                let gap_bounds = gaps.iter().copied().fold(None, |bounds: Option<(Vec2, Vec2)>, point| {
                    Some(match bounds {
                        Some((min, max)) => (min.min(point), max.max(point)),
                        None => (point, point),
                    })
                });
                println!(
                    "tooltip pan inputs: mode={mode:?} scale={scale} locked={locked} source_sizes={source_sizes:?} gap_bounds={gap_bounds:?}"
                );
                let mut attempts = 0usize;
                let (mut pick_none, mut ui_blocked, mut wrong_province, mut alpha_transparent) = (0usize, 0usize, 0usize, 0usize);
                'pan: for &gap in &gaps {
                    let cursor = viewport.logical_point(gap);
                    let (ax, ay) = singleplayer_settings::tooltip_anchor(locked, viewport.logical, cursor.to_array());
                    for (province, source, text, bw, bh) in &sources {
                        let bg = assets::ui::Rect {
                            x: ax.min(viewport.logical.0 as f32 - bw - 4.0).max(0.0),
                            y: ay.min(viewport.logical.1 as f32 - bh - 4.0).max(0.0),
                            w: *bw,
                            h: *bh,
                        };
                        if !bg.contains(cursor.x, cursor.y) {
                            continue;
                        }
                        if attempts == 48 {
                            break 'pan;
                        }
                        attempts += 1;
                        app.camera.target = saved_target;
                        let screen = Vec2::new(size.0 as f32, size.1 as f32);
                        let Some(to) = app.camera.pick(gap, screen) else {
                            pick_none += 1;
                            continue;
                        };
                        let dx = (source.x - to.x + map_width * 0.5).rem_euclid(map_width) - map_width * 0.5;
                        app.camera.target += Vec2::new(dx, source.y - to.y);
                        app.camera.clamp();
                        app.hovered = 0;
                        app.overlay_dirty = true;
                        app.refresh_overlay(true);
                        app.input_cursor(winit::dpi::PhysicalPosition::new(gap.x as f64, gap.y as f64));
                        if app.over_ui() || app.button_at_cursor().is_some() {
                            ui_blocked += 1;
                            continue;
                        }
                        if app.province_at(gap) != *province {
                            wrong_province += 1;
                            continue;
                        }
                        let mut tooltip_pixels = Image::new(viewport.logical.0, viewport.logical.1);
                        draw_tooltip(&mut app.ui, &mut tooltip_pixels, ax, ay, text);
                        let (sx, sy) = viewport.logical_pixel(gap).unwrap();
                        let alpha = tooltip_pixels.pixel(sx, sy)[3];
                        if alpha <= 8 {
                            alpha_transparent += 1;
                            continue;
                        }
                        chosen = Some((gap, *province, text.clone(), bg, alpha));
                        break 'pan;
                    }
                }
                println!(
                    "tooltip pan fallback: mode={mode:?} scale={scale} locked={locked} gaps={} source_candidates={source_candidates} sources={} attempts={attempts} pick_none={pick_none} ui_blocked={ui_blocked} wrong_province={wrong_province} alpha_transparent={alpha_transparent} found={}",
                    gaps.len(),
                    sources.len(),
                    chosen.is_some()
                );
                if chosen.is_none() {
                    app.camera.target = saved_target;
                    app.hovered = 0;
                    app.overlay_dirty = true;
                    app.refresh_overlay(true);
                }
            }
            println!(
                "tooltip search context: mode={mode:?} scale={scale} locked={locked} physical={:?} logical={:?} tip_dims_min_w_max_w_min_h_max_h={tip_dims:?} nearest_distance_sq_physical_point_province_logical_cursor_bg={nearest:?} minimap_logical={minimap:?} view={view:?} camera_target=({},{}) camera_dist={} camera_aspect={} map_size=({},{})",
                viewport.physical,
                viewport.logical,
                app.camera.target.x,
                app.camera.target.y,
                app.camera.dist,
                app.camera.aspect,
                app.camera.map_size.x,
                app.camera.map_size.y
            );
            let (point,province,text,bg,tooltip_alpha)=chosen.unwrap_or_else(||panic!("native opaque tooltip witness missing: mode={mode:?} scale={scale} locked={locked} physical={:?} logical={:?} no_province={no_province} blocked_ui={blocked_ui} outside_tip={outside_tip} transparent={transparent} accepted=0",viewport.physical,viewport.logical));
            println!(
                "tooltip witness: mode={mode:?} scale={scale} locked={locked} physical={:?} logical={:?} no_province={no_province} blocked_ui={blocked_ui} outside_tip={outside_tip} transparent={transparent} accepted=1 point={point:?} province={province} alpha={tooltip_alpha}",
                viewport.physical, viewport.logical
            );
            assert!(tooltip_alpha > 8, "old tooltip-in-mask path must self-occlude this exact sample");
            // The alpha probe appended Ui.labels. Force a full actual-App
            // refresh so those probe labels cannot satisfy the assertions.
            app.overlay_dirty = true;
            app.overlay_at = Instant::now() - Duration::from_millis(60);
            app.frame();
            let initial = app.ui.labels.iter().find(|(label, _)| label == &text).expect("visible map tooltip").1;
            for frame in 0..8 {
                // The exact same physical cursor remains covered by the tip.
                // Alternate in-gate and >50ms redraws; force only the redraw,
                // never freeze or overwrite the picked province.
                app.overlay_at = Instant::now() - Duration::from_millis(if frame % 2 == 0 { 10 } else { 60 });
                app.qol_map_dirty = true;
                app.overlay_dirty = frame % 3 == 2;
                app.input_cursor(winit::dpi::PhysicalPosition::new(point.x as f64, point.y as f64));
                app.frame();
                assert_eq!(app.hovered, province, "passive tooltip cannot oscillate hover to zero");
                assert!(!app.over_ui(), "tooltip and region annotations are absent from the input alpha mask");
                let (sx, sy) = viewport.logical_pixel(point).unwrap();
                assert!(
                    app.ui_canvas.as_ref().unwrap().pixel(sx, sy)[3] <= 8,
                    "actual App input mask excludes the native tooltip's opaque cursor sample"
                );
                let rect = app.ui.labels.iter().find(|(label, _)| label == &text).expect("tooltip persists across fixed-cursor frames").1;
                assert_eq!((rect.x, rect.y, rect.w, rect.h), (initial.x, initial.y, initial.w, initial.h));
                let cursor = app.ui_cursor();
                assert!(bg.contains(cursor.x, cursor.y));
            }
            // Complete a real map click through press AND release. Use
            // the existing authorized query, not an invented expected id.
            assert!(app.plan_draw.is_none() && app.unit_map_order.is_none() && app.context_menu.is_none());
            assert!(!app.raids.open && !app.paradrop.open && !app.invasion.open);
            assert!(!app.shift());
            app.selected = 0;
            app.selection.clear();
            let expected_units = crate::query::presentation::units_at(&app.snap, app.player, province);
            app.input_mouse(ElementState::Pressed, MouseButton::Left);
            assert_eq!(app.press, Some(point));
            assert_eq!(app.box_start, Some(point));
            assert!(app.ui_press.is_none());
            app.input_mouse(ElementState::Released, MouseButton::Left);
            assert_eq!(app.selected, province, "click_map selected the real picked province on release");
            assert_eq!(app.selection, expected_units, "real own-unit selection projection must be consumed");
            if expected_units.is_empty() && crate::query::presentation::is_land(&app.world, province as usize) {
                assert_eq!(app.panel.as_deref(), Some(state_ui::PANEL));
                assert_eq!(app.state_view_prov, province);
            }
            assert!(app.press.is_none() && app.box_start.is_none() && app.ui_press.is_none());
            app.panel = None;
            app.overlay_dirty = true;
            app.frame();
            // A genuine ordinary nonmodal UI alpha pixel must still block
            // map input. No clickable hit can independently make this pass.
            assert!(
                app.settings.is_none()
                    && !app.help
                    && app.save_dialog.is_none()
                    && app.licenses_ui.is_none()
                    && app.market_ui.is_none()
                    && app.game_rules_ui.is_none()
                    && app.name_edit.is_none()
                    && app.fleet_editor.is_none()
                    && app.parent_fleet_editor.is_none()
                    && app.lend_lease_ui.is_none()
                    && app.air_batches.is_none()
                    && app.deploy.colonial.is_none()
                    && !app.prod.conversion_open
            );
            let mut ordinary_ui = None;
            'ui_pixel: for y in (20..size.1.min(150)).step_by(4) {
                for x in (100..size.0.saturating_sub(100)).step_by(4) {
                    let ui_point = Vec2::new(x as f32, y as f32);
                    let under_ui = app.province_at(ui_point);
                    if under_ui == 0 || under_ui == province {
                        continue;
                    }
                    app.input_cursor(winit::dpi::PhysicalPosition::new(ui_point.x as f64, ui_point.y as f64));
                    let (sx, sy) = viewport.logical_pixel(ui_point).unwrap();
                    if app.ui_canvas.as_ref().unwrap().pixel(sx, sy)[3] > 8 && app.button_at_cursor().is_none() {
                        ordinary_ui = Some(ui_point);
                        break 'ui_pixel;
                    }
                }
            }
            let ordinary_ui = ordinary_ui.expect("actual ordinary HUD alpha pixel without a button hit over a real province");
            assert_eq!(app.cursor, ordinary_ui);
            assert!(app.over_ui());
            assert!(app.button_at_cursor().is_none());
            assert_eq!(app.screen, frontend::Screen::Game);
            assert!(!app.ingame_menu);
            assert!(app.snap.player_event.is_none() && app.snap.operative_event.is_none());
            let (sx, sy) = viewport.logical_pixel(ordinary_ui).unwrap();
            assert!(
                app.ui_canvas.as_ref().unwrap().pixel(sx, sy)[3] > 8,
                "ordinary nonmodal UI input blocking has a real sampled-alpha witness"
            );
            let selected = app.selected;
            let selection = app.selection.clone();
            app.input_mouse(ElementState::Pressed, MouseButton::Left);
            assert!(app.press.is_none() && app.box_start.is_none(), "ordinary UI alpha consumes the press before map drag");
            app.input_mouse(ElementState::Released, MouseButton::Left);
            assert_eq!(app.selected, selected);
            assert_eq!(app.selection, selection);
            assert!(app.panel.is_none());
            // Restore the actual passive map-tooltip point for the separate
            // modal policy test. This is not the ordinary-alpha witness.
            app.input_cursor(winit::dpi::PhysicalPosition::new(point.x as f64, point.y as f64));
            app.overlay_dirty = true;
            app.frame();
            assert!(!app.over_ui());
            // A real modal still blocks that same map press and suppresses
            // the passive tooltip; no blanket alpha-ignore workaround.
            app.help = true;
            app.overlay_dirty = true;
            app.frame();
            assert!(app.over_ui());
            assert!(!app.ui.labels.iter().any(|(label, _)| label == &text));
            let help_title = app.ui.loc.text("ENGINE_HELP_TITLE");
            assert!(app.windows.contains_key(help_ui::PANEL));
            assert!(
                app.ui.labels.iter().any(|(label, _)| label == &help_title),
                "real native help window was drawn, separately from its modal input policy"
            );
            app.input_mouse(ElementState::Pressed, MouseButton::Left);
            assert!(app.press.is_none());
            app.ui_press = None;
            app.help = false;
            app.overlay_dirty = true;
        }
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native assets and an offscreen GPU; isolated child")]
fn graphics_real_app_controls_apply_persist_reject_and_reopen_offscreen() {
    const MARKER: &str = "AOWW_GRAPHICS_APP_CHILD";
    const SELECTOR: &str = "gpu::ui_scale_app_integration_tests::graphics_real_app_controls_apply_persist_reject_and_reopen_offscreen";
    if std::env::var(MARKER).as_deref() != Ok("1") {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", SELECTOR, "--test-threads=1", "--nocapture"])
            .env(MARKER, "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&result.stdout);
        print!("{stdout}");
        eprint!("{}", String::from_utf8_lossy(&result.stderr));
        assert!(result.status.success());
        assert!(stdout.lines().any(|l| l.starts_with("test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured;")));
        return;
    }
    let dir = crate::testkit::game_dir().expect("native game data required");
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let temporary = Path::new("target").join(format!("graphics_app_{}_{nonce}", std::process::id()));
    std::fs::create_dir(&temporary).unwrap();
    let file = SettingsFile(temporary.join("settings.txt"));
    Config { autosave_days: 0, ..Default::default() }.save(&file.0).unwrap();
    let map = crate::map::load(&dir).expect("load real map");
    let mut app = offscreen_app_on_map(&dir, &file.0, &map);
    let world_bytes = crate::testkit::world_bytes(&app.world);
    app.open_settings();
    app.settings.as_mut().unwrap().tab = 1;
    app.overlay_dirty = true;
    app.frame();
    for id in [
        "hq_shaders_checkbox",
        "cities_checkbox",
        "shadows_checkbox",
        "water_refl_checkbox",
        "decrease_tex_quality_button",
        "increase_multisample_button",
    ] {
        click_physical_control(&mut app, id);
        let quality = app.config.graphics;
        assert_eq!(app.renderer.as_ref().unwrap().graphics(), quality);
        assert_eq!(Config::load(&file.0).graphics, quality);
        app.frame();
        assert!(app.control_tree.find(id).is_ok());
    }
    let before = std::fs::read(&file.0).unwrap();
    let config = app.config.clone();
    app.apply_settings(settings_ui::Action::Graphics(graphics::Graphics { samples: 3, ..config.graphics }));
    assert_eq!(app.config, config);
    assert_eq!(std::fs::read(&file.0).unwrap(), before);
    assert_eq!(app.renderer.as_ref().unwrap().graphics(), config.graphics);
    app.apply_settings(settings_ui::Action::RefreshRate(144_000));
    assert_eq!(app.config, config, "offscreen has no monitor: no pretend success");
    assert_eq!(std::fs::read(&file.0).unwrap(), before);
    assert!(app.notice.as_ref().unwrap().0.contains("顯示器"));
    app.apply_settings(settings_ui::Action::Apply);
    assert_eq!(app.config, config, "repeated Apply must not silently change unrelated settings");
    for action in [
        settings_ui::Action::Mode(config::WindowMode::Fullscreen),
        settings_ui::Action::Size((1920, 1080)),
        settings_ui::Action::RefreshRate(0),
    ] {
        app.apply_settings(action);
        assert_eq!(app.config, config);
        assert_eq!(std::fs::read(&file.0).unwrap(), before, "every video tuple mutation requires the same real-owner confirmation path");
    }

    // Component witness for a pending OS request: unrelated edits persist
    // immediately, but requested/unconfirmed video fields must not leak.
    let pending = graphics::RefreshPending::new(
        graphics::VideoTuple { mode: config::WindowMode::Fullscreen, size: (1920, 1080), rate: 144_000 },
        Instant::now() - Duration::from_secs(4),
    );
    app.refresh_pending = Some(pending);
    // Defense-in-depth: even accidentally contaminated runtime fields
    // cannot write an unaccepted startup/pending tuple through any save route.
    app.config.mode = config::WindowMode::Fullscreen;
    app.config.size = (1920, 1080);
    app.config.refresh_millihertz = 144_000;
    app.persist_settings().unwrap();
    let projected = Config::load(&file.0);
    assert_eq!((projected.mode, projected.size, projected.refresh_millihertz), (config.mode, config.size, config.refresh_millihertz));
    app.accepted_video.write_config(&mut app.config);
    app.apply_settings(settings_ui::Action::Slider(0, 50.0));
    let edited = app.config.clone();
    assert_ne!(edited.gamma, config.gamma);
    let saved = Config::load(&file.0);
    assert_eq!((saved.mode, saved.size, saved.refresh_millihertz), (config.mode, config.size, config.refresh_millihertz));
    app.poll_refresh_confirmation();
    assert!(app.refresh_pending.is_none());
    assert_eq!(app.config, edited, "video rejection must preserve unrelated edits");
    assert!(
        app.video_failed && app.quit && app.error.as_ref().unwrap().contains("OS狀態未確認"),
        "no native owner for rollback: explicit fatal, never pretend recovery"
    );
    // The saved gamma uses the existing two-decimal Config contract.
    let config = Config::load(&file.0);
    drop(app);
    let mut reopened = offscreen_app_on_map(&dir, &file.0, &map);
    assert_eq!(crate::testkit::world_bytes(&reopened.world), world_bytes, "reopen constructs a fresh initial World");
    assert_eq!(reopened.config, config);
    assert_eq!(reopened.renderer.as_ref().unwrap().graphics(), config.graphics);
    reopened.open_settings();
    reopened.settings.as_mut().unwrap().tab = 1;
    reopened.overlay_dirty = true;
    reopened.frame();
    assert_eq!(reopened.settings.as_ref().unwrap().graphics, config.graphics);
    assert!(reopened.window.is_none());
    assert!(reopened.automation.is_none());
    assert_eq!(reopened.test_settings_path.as_ref(), Some(&file.0));
}
