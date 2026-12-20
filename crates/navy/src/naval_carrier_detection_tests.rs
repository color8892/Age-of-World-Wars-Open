//! Source contract: fitted hangar stats remain separate from ordinary detection.
use super::*;
#[test]
fn published_hangar_example_has_independent_surface_and_submarine_channels() {
    let s = ShipStats {
        surface_detection: 9.0,
        sub_detection: 2.0,
        carrier_surface_detection: 15.0,
        carrier_sub_detection: 6.0,
        ..Default::default()
    };
    // Independent expected values are the official 2025-07-29 worked example.
    assert_eq!(s.published_carrier_detection(0, 60), Some((0.0, 0.0)));
    assert_eq!(s.published_carrier_detection(30, 60), Some((7.5, 3.0)));
    assert_eq!(s.published_carrier_detection(60, 60), Some((15.0, 6.0)));
    assert_eq!((s.surface_detection, s.sub_detection), (9.0, 2.0));
    assert_eq!(s.published_carrier_detection(61, 60), None, "no invented overload cap or extrapolation");
    assert_eq!(s.published_carrier_detection(0, 0), None);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires fitted original regular/mega/escort hangars")]
fn native_hangar_modules_survive_actual_design_composition_and_equipment_bonus() {
    let dir = std::path::PathBuf::from(std::env::var("AOWW_DATA_DIR").expect("native game-data path required"));
    let cat = ShipCatalog::load(&dir).unwrap();
    for (hull, module, surface, sub) in [
        ("ship_hull_carrier_1", "ship_deck_space", 8.0, 4.0),
        ("ship_hull_mega_carrier", "big_ship_deck_space", 10.0, 4.0),
        ("ship_hull_escort_carrier", "ship_escort_deck_space", 5.0, 7.0),
    ] {
        // Production previews start from resolved, actually fitted modules;
        // raw defaults may contain obsolete empty slot declarations.
        let mut fit = cat.resolve("ENG", hull, None, &NoDlc).unwrap().modules;
        fit.insert("fixed_ship_deck_slot_1".into(), module.into());
        let design = cat.compose_design(hull, &fit, &BTreeMap::new(), true).unwrap();
        assert_eq!((design.stats.carrier_surface_detection, design.stats.carrier_sub_detection), (surface, sub), "{hull}");
        let before = (design.stats.surface_detection, design.stats.sub_detection);
        let mut stats = design.stats;
        stats.apply_equipment_bonus(&BTreeMap::from([("carrier_surface_detection".into(), 0.25), ("carrier_sub_detection".into(), 0.5)]));
        assert_eq!((stats.surface_detection, stats.sub_detection), before, "hangar modifiers must not alter ordinary detection");
        assert_eq!((stats.carrier_surface_detection, stats.carrier_sub_detection), (surface * 1.25, sub * 1.5));
        assert_eq!(stats.published_carrier_detection(10, 20), Some((surface * 0.625, sub * 0.75)));
    }
}
