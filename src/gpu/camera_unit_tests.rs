use super::{Camera, MAX_DIST, MIN_DIST, WATER_HEIGHT};
use glam::Vec2;

#[test]
fn new_sets_expected_defaults() {
    let map_size = Vec2::new(5632.0, 2048.0);
    let cam = Camera::new(map_size);
    assert_eq!(cam.target, Vec2::new(2900.0, 520.0));
    assert_eq!(cam.dist, 700.0);
    assert!((cam.aspect - 16.0 / 9.0).abs() < 1e-6);
    assert_eq!(cam.map_size, map_size);
}

#[test]
fn zoom_clamps_to_min_and_max_distance() {
    let mut cam = Camera::new(Vec2::new(5632.0, 2048.0));
    cam.zoom(0.5);
    assert!((cam.dist - 350.0).abs() < 1e-5);

    cam.zoom(0.001);
    assert_eq!(cam.dist, MIN_DIST);

    cam.zoom(1000.0);
    assert_eq!(cam.dist, MAX_DIST);
}

#[test]
fn clamp_wraps_x_euclid_and_bounds_y() {
    let mut cam = Camera::new(Vec2::new(1000.0, 500.0));
    cam.target = Vec2::new(-150.0, -40.0);
    cam.clamp();
    assert!((cam.target.x - 850.0).abs() < 1e-5);
    assert_eq!(cam.target.y, 0.0);

    cam.target = Vec2::new(2250.0, 900.0);
    cam.clamp();
    assert!((cam.target.x - 250.0).abs() < 1e-5);
    assert_eq!(cam.target.y, 500.0);
}

#[test]
fn eye_sits_above_water_and_south_of_target_with_clamped_pitch() {
    let mut cam = Camera::new(Vec2::new(5632.0, 2048.0));
    cam.target = Vec2::new(100.0, 200.0);

    cam.dist = MIN_DIST * 0.5;
    let low = cam.eye();
    assert!((low.x - 100.0).abs() < 1e-5);
    assert!((low.y - (WATER_HEIGHT + cam.dist * 0.95_f32.sin())).abs() < 1e-4);
    assert!((low.z - (200.0 + cam.dist * 0.95_f32.cos())).abs() < 1e-4);

    cam.dist = MAX_DIST * 2.0;
    let high = cam.eye();
    assert!((high.y - (WATER_HEIGHT + cam.dist * 1.45_f32.sin())).abs() < 1e-3);
    assert!((high.z - (200.0 + cam.dist * 1.45_f32.cos())).abs() < 1e-3);
}

#[test]
fn pick_hits_target_at_screen_center_and_respects_directions() {
    let cam = Camera::new(Vec2::new(5632.0, 2048.0));
    let size = Vec2::new(1280.0, 720.0);

    let center = cam.pick(size * 0.5, size).expect("center should hit water plane");
    assert!((center.x - cam.target.x).abs() < 1e-2);
    assert!((center.y - cam.target.y).abs() < 1e-2);

    let right = cam.pick(Vec2::new(960.0, 360.0), size).expect("right of center should hit");
    assert!(right.x > center.x);

    let down = cam.pick(Vec2::new(640.0, 540.0), size).expect("below center should hit");
    assert!(down.y > center.y);
}

#[test]
fn pick_returns_none_for_ray_above_horizon_and_does_not_wrap_x() {
    let mut cam = Camera::new(Vec2::new(5632.0, 2048.0));
    cam.target = Vec2::new(5.0, 200.0);
    cam.dist = MIN_DIST;
    let size = Vec2::new(800.0, 600.0);

    assert!(cam.pick(Vec2::new(400.0, -1500.0), size).is_none());

    let left = cam.pick(Vec2::new(0.0, 300.0), size).expect("left of x=5 should hit");
    assert!(left.x < 0.0, "pick must not wrap x: got {}", left.x);
}
