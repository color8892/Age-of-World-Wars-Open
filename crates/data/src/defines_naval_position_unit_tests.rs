#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed game data")]
fn installed_positioning_defines_drive_actual_endpoints_and_integer_clock() {
    let dir = crate::pdx::test_game_dir().expect("native game data required");
    let d = crate::defines::load(&dir.join("common/defines")).unwrap();
    let r = &d.naval_position;
    assert_eq!((r.base, r.detection_factor, r.detection_cap), (1.0, 0.01, 0.25));
    assert_eq!((r.size_factor, r.size_cap, r.minimum_size), (0.25, 0.75, 4));
    assert_eq!((r.join_factor, r.join_cap, r.join_decay), (0.01, 0.25, 0.05));
    assert_eq!(r.joining_work(0, 0, 25), 250_000);
    assert_eq!(r.joining_work(250_000, 1, 0), 200_000);
    let e = r.effects(
        PositioningSide { ships: 16, joining_penalty: 0.25, ..Default::default() },
        PositioningSide { ships: 4, ..Default::default() },
    );
    assert_eq!(e.positioning, 0.0);
    assert_eq!(e.damage, 0.5);
    assert_eq!(e.screening, 0.5);
    assert!((e.anti_air - 0.3).abs() < 1e-6);
}
use super::*;
#[test]
fn positioning_native_terms_and_endpoints_are_consumed() {
    let r = NavalPositionRules::default();
    let enemy = PositioningSide { ships: 4, ..Default::default() };
    let own = PositioningSide { ships: 16, joining_penalty: 0.25, ..Default::default() };
    let e = r.effects(own, enemy);
    assert_eq!(e.positioning, 0.0);
    assert_eq!(e.damage, 0.5);
    assert_eq!(e.screening, 0.5);
    assert!((e.anti_air - 0.3).abs() < 1e-6);
    assert_eq!(e.submarine_visibility, 2.0);
    let detected = r.effects(PositioningSide { surface_detection: 100.0, ..own }, enemy);
    assert_eq!(detected.positioning, 0.25);
    assert_eq!(
        r.effects(PositioningSide { ships: 3, ..Default::default() }, PositioningSide { ships: 1, ..Default::default() }).positioning,
        1.0
    );
}
#[test]
fn the_weaker_carrier_air_force_loses_positioning_up_to_the_cap() {
    let r = NavalPositionRules::default();
    let side = |carrier_strength: f32| PositioningSide { ships: 2, carrier_strength, ..Default::default() };
    assert_eq!(r.effects(side(100.0), side(100.0)).positioning, 1.0);
    assert_eq!(r.effects(side(100.0), side(0.0)).positioning, 1.0, "the stronger side keeps full positioning");
    assert!((r.effects(side(100.0), side(150.0)).positioning - 0.9).abs() < 1e-6, "half again as strong: 0.2 x 0.5");
    assert!((r.effects(side(100.0), side(500.0)).positioning - 0.8).abs() < 1e-6, "capped at 0.2");
    assert!((r.effects(side(0.0), side(10.0)).positioning - 0.8).abs() < 1e-6, "no own carrier air: the whole cap");
}
#[test]
fn join_decay_preserves_this_hours_arrivals() {
    let r = NavalPositionRules::default();
    assert_eq!(r.joining_work(0, 0, 100), 250_000);
    assert_eq!(r.joining_work(250_000, 2, 1), 160_000);
    assert_eq!(r.joining_work(250_000, 20, 0), 0);
}
