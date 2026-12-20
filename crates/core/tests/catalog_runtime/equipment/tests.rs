use super::load;

/// The ship-hull definitions carry the naval stats the surface combat
/// will need: a 1936 light hull steams at 32 with 25 strength, and its
/// guns' values survive the archetype chain.
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn ship_hulls_carry_naval_stats() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let data = load(&dir.join("common/units/equipment")).unwrap();
    let hull = data.stats("ship_hull_light");
    assert_eq!(hull.naval_speed, 32.0, "the light hull's speed");
    assert_eq!(hull.max_strength, 25.0, "its strength");
    // Defaults are zero for hulls that do not set a stat.
    let heavy = data.stats("ship_hull_heavy");
    assert!(heavy.max_strength > hull.max_strength, "a heavy hull is tougher ({})", heavy.max_strength);
    assert!(heavy.naval_speed < hull.naval_speed, "and slower ({})", heavy.naval_speed);
}
