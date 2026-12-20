#![allow(clippy::missing_const_for_thread_local)]
use super::*;
include!("notices_app_tests.rs");
include!("notices_event_session_tests.rs");
include!("catalog_construction_app_tests.rs");
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Checkpoint {
    AfterSurfaceSize,
    AfterOverlay,
    BeforeRender,
}
std::thread_local! {
    static ACTIVE:std::cell::Cell<bool>=const {std::cell::Cell::new(false)};
    static FAULT:std::cell::Cell<Option<Checkpoint>>=const {std::cell::Cell::new(None)};
    static SEEN:std::cell::RefCell<Vec<Checkpoint>>=const {std::cell::RefCell::new(Vec::new())};
}
struct HookGuard;
impl Drop for HookGuard {
    fn drop(&mut self) {
        ACTIVE.with(|active| active.set(false));
        FAULT.with(|fault| fault.set(None));
        SEEN.with(|seen| seen.borrow_mut().clear());
    }
}
pub(super) fn checkpoint(app: &mut App, point: Checkpoint) {
    if !ACTIVE.with(|active| active.get()) {
        return;
    }
    SEEN.with(|seen| seen.borrow_mut().push(point));
    if FAULT.with(|fault| fault.get() == Some(point)) {
        FAULT.with(|fault| fault.set(None));
        // Actual App recovery/fatal/persistence path, using the absence of
        // a native window to fail recovery without calling any OS API.
        assert!(app.window.is_none() && app.renderer.is_none());
        app.reject_graphics_resize(format!("injected late video failure at {point:?}"));
    }
}
fn app_without_devices(dir: &Path, settings_path: &Path) -> App {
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
    assert!(app.window.is_none() && app.renderer.is_none());
    app
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "native CPU assets/App construction; no device required")]
fn actual_app_late_video_failure_stops_same_frame_and_preserves_accepted_disk_projection() {
    let dir = crate::testkit::game_dir().expect("native assets required, no silent skip");
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let path = std::env::temp_dir().join(format!("aoww-late-video-{}-{nonce}.txt", std::process::id()));
    let foreign = std::thread::spawn(|| std::thread::current().id()).join().unwrap();
    for point in [Checkpoint::AfterSurfaceSize, Checkpoint::AfterOverlay] {
        let cfg = Config { autosave_days: 0, corner_scrolling: false, ..Default::default() };
        cfg.save(&path).unwrap();
        let mut app = app_without_devices(&dir, &path);
        app.screen = frontend::Screen::Game;
        app.sim.paused.store(true, Ordering::Relaxed);
        let ticket = app.sim.barrier();
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.sim.published.lock().unwrap().completed_ticket < ticket {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        app.sync_simulation();
        assert!(app.window.is_none() && app.renderer.is_none());
        let accepted = app.accepted_video;
        let world = crate::testkit::world_bytes(&app.world);
        app.video_owner = Some(foreign);
        app.config.audio_master = 0.23;
        app.config.audio_music = 0.31;
        app.config.singleplayer[2] = true;
        app.refresh_pending = Some(graphics::RefreshPending::new(
            graphics::VideoTuple { mode: config::WindowMode::Fullscreen, size: (3840, 2160), rate: 144_000 },
            Instant::now(),
        ));
        let native_called = std::cell::Cell::new(false);
        assert!(graphics::native_on_owner(foreign, || native_called.set(true)).is_err());
        assert!(!native_called.get(), "wrong-owner guard rejects before a native call");
        let _hooks = HookGuard;
        ACTIVE.with(|active| active.set(true));
        let rendered = app.rendered_frame;
        FAULT.with(|fault| fault.set(Some(point)));
        SEEN.with(|seen| seen.borrow_mut().clear());
        app.frame();
        assert!(app.video_failed && app.quit);
        assert!(app.refresh_pending.is_none());
        assert_eq!(app.rendered_frame, rendered, "same frame cannot publish a rendered frame after late fatal cleanup");
        SEEN.with(|seen| {
            let seen = seen.borrow();
            assert!(seen.contains(&point));
            assert!(!seen.contains(&Checkpoint::BeforeRender), "no counter/object/GPU presentation entry after fatal");
            if point == Checkpoint::AfterSurfaceSize {
                assert!(!seen.contains(&Checkpoint::AfterOverlay));
            }
        });
        let error = app.error.as_deref().expect("fatal error must remain explicit");
        assert!(error.contains("OS狀態未確認") && error.contains("最後清理請求=Err"));
        assert_eq!(app.video_owner, Some(foreign));
        assert_eq!(app.accepted_video, accepted);
        let saved = Config::load(&path);
        assert_eq!(graphics::VideoTuple::from_config(&saved), accepted);
        assert_eq!(saved.audio_master, 0.23);
        assert_eq!(saved.audio_music, 0.31);
        assert!(saved.singleplayer[2]);
        assert_eq!(crate::testkit::world_bytes(&app.world), world, "no simulation or World changes from the fatal frame");
        app.shutdown_video();
        assert!(app.video_failed && app.quit);
        assert_eq!(app.accepted_video, accepted);
        assert_eq!(Config::load(&path), saved, "cleanup does not persist a fabricated recovered tuple");
        SEEN.with(|seen| seen.borrow_mut().clear());
        app.frame();
        SEEN.with(|seen| assert!(seen.borrow().is_empty(), "subsequent fatal frames return before all checkpoints"));
        assert!(app.window.is_none() && app.renderer.is_none());
        drop(app);
    }
    std::fs::remove_file(path).unwrap();
}
