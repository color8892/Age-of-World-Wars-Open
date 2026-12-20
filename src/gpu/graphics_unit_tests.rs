use super::*;
#[test]
fn graphics_native_full_mesh_is_procedural_bounded_and_not_a_giant_allocation() {
    let low = geometry((5632, 2048), 4).unwrap();
    let high = geometry((5632, 2048), 1).unwrap();
    assert_eq!(low.three_wrap_invocations, 4_328_448);
    assert_eq!(high.three_wrap_invocations, 69_218_304);
    assert_eq!(high.strip_vertices, 11266);
    assert!(geometry((u32::MAX, u32::MAX), 1).is_err());
}
#[test]
fn graphics_frame_deadlines_keep_redraw_after_dirty_resize_input_and_fifo_completion() {
    let t = Instant::now();
    let mut p = FramePacer::default();
    let (first, next) = p.schedule(t, Some(60_000));
    assert!(first);
    assert!(p.begin_frame(t, Some(60_000)));
    assert!(!p.begin_frame(t, Some(60_000)), "OS/hover/dirty redraw cannot bypass the reserved cadence");
    let next = next.unwrap();
    for _ in 0..10 {
        assert!(!p.schedule(t, Some(60_000)).0);
    }
    assert!(p.schedule(next, Some(60_000)).0);
    let end = next + Duration::from_millis(20);
    p.completed(end, Some(60_000));
    assert!(p.schedule(end, Some(60_000)).0, "FIFO completion already passed the original deadline: do not double-wait");
    assert!(!p.schedule(end, Some(60_000)).0, "one immediate request only, no spin");
    assert!(p.schedule(end + Duration::from_millis(17), Some(60_000)).0);
    p.reset();
    assert!(p.schedule(end, Some(60_000)).0);
}
#[test]
fn graphics_refresh_selects_exact_resolution_and_rate_without_unrelated_fallback() {
    let m =
        [VideoMode { size: (1920, 1080), millihertz: 60_000, depth: 32 }, VideoMode { size: (1920, 1080), millihertz: 144_000, depth: 32 }];
    assert_eq!(video_mode(&m, (1920, 1080), 144_000), Ok(1));
    assert_eq!(video_mode(&m, (1920, 1080), 0), Ok(1), "Auto resolves a real advertised rate before request/confirmation");
    assert!(video_mode(&m, (1600, 900), 60_000).is_err());
    assert!(video_mode(&m, (1920, 1080), 120_000).is_err());
}
#[test]
fn graphics_unknown_monitor_uses_bounded_maintenance_and_refresh_confirmation_is_exact() {
    let t = Instant::now();
    let mut p = FramePacer::default();
    let (draw, next) = p.schedule(t, None);
    assert!(draw);
    assert_eq!(next, Some(t + Duration::from_millis(100)));
    assert!(p.begin_frame(t, None));
    assert!(!p.schedule(t, None).0);
    assert!(p.schedule(t + Duration::from_millis(100), None).0);
    let target = VideoTuple { mode: super::super::config::WindowMode::Fullscreen, size: (1920, 1080), rate: 144_000 };
    let pending = RefreshPending::new(target, t);
    let actual = VideoObservation { mode: target.mode, size: target.size, rate: Some(target.rate) };
    assert_eq!(pending.observe(t, Some(actual)), RefreshObserved::Confirmed);
    for other in [
        VideoObservation { rate: Some(143_999), ..actual },
        VideoObservation { size: (1280, 720), ..actual },
        VideoObservation { mode: super::super::config::WindowMode::Windowed, ..actual },
    ] {
        assert_eq!(pending.observe(t, Some(other)), RefreshObserved::Pending);
        assert_eq!(pending.observe(t + Duration::from_secs(3), Some(other)), RefreshObserved::Rejected);
    }
    assert_eq!(pending.observe(t, None), RefreshObserved::Pending);
    assert_eq!(pending.observe(t + Duration::from_secs(3), None), RefreshObserved::Rejected);
}

#[test]
fn graphics_native_owner_gate_contains_cached_before_panic_and_rollback_failure() {
    use super::super::config::WindowMode;
    use std::cell::Cell;
    let owner = std::thread::current().id();
    let accepted = VideoTuple { mode: WindowMode::Windowed, size: (1600, 900), rate: 0 };
    let requested = VideoTuple { mode: WindowMode::Fullscreen, size: (1920, 1080), rate: 144_000 };
    let cached = Cell::new(accepted);
    let actual = Cell::new(accepted);
    let error = native_on_owner(owner, || {
        cached.set(requested);
        panic!("mock ChangeDisplaySettingsExW rejection after cached fullscreen write");
    });
    assert!(error.is_err());
    assert_eq!(cached.get(), requested);
    assert_eq!(actual.get(), accepted, "cached fullscreen is not OS acceptance");
    let rollback = native_on_owner(owner, || {
        cached.set(accepted);
        actual.set(accepted);
    });
    assert!(rollback.is_ok());
    let observed = VideoObservation { mode: actual.get().mode, size: actual.get().size, rate: None };
    assert!(accepted.matches(observed));
    assert!(!requested.matches(observed));
    let rollback_error = native_on_owner(owner, || {
        cached.set(accepted);
        panic!("mock reset rejected too");
    });
    assert!(rollback_error.is_err());
    let called = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let on_other = called.clone();
    let result =
        std::thread::spawn(move || native_on_owner(owner, || on_other.store(true, std::sync::atomic::Ordering::SeqCst))).join().unwrap();
    assert!(result.is_err());
    assert!(!called.load(std::sync::atomic::Ordering::SeqCst));
}
#[test]
fn graphics_pending_full_tuple_never_contaminates_accepted_config() {
    use super::super::config::{Config, WindowMode};
    let accepted = VideoTuple { mode: WindowMode::Windowed, size: (1280, 720), rate: 0 };
    let mut c = Config::default();
    accepted.write_config(&mut c);
    let t = Instant::now();
    for target in [
        VideoTuple { mode: WindowMode::Fullscreen, size: (1920, 1080), rate: 144_000 },
        VideoTuple { mode: WindowMode::Windowed, size: (800, 600), rate: 0 },
        VideoTuple { mode: WindowMode::Borderless, size: (3840, 2160), rate: 0 },
    ] {
        let pending = RefreshPending::new(target, t);
        c.gamma = 1.1;
        accepted.write_config(&mut c);
        assert_eq!(VideoTuple::from_config(&c), accepted);
        assert_eq!(pending.observe(t, None), RefreshObserved::Pending);
        assert_eq!(pending.observe(t + Duration::from_secs(3), None), RefreshObserved::Rejected);
        assert_eq!(c.gamma, 1.1);
        let actual = VideoObservation { mode: target.mode, size: target.size, rate: Some(target.rate) };
        assert_eq!(pending.observe(t, Some(actual)), RefreshObserved::Confirmed);
        assert_eq!(VideoTuple::from_config(&c), accepted, "only caller's explicit accepted transition can change disk projection");
    }
}
