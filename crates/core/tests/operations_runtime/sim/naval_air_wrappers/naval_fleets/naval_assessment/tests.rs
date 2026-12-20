use crate::naval_ship_catalog::ShipRole;
use aoww_navy::naval_ship_runtime::ShipId;
/// Capture builds each observed hull through the per-pass index. With several
/// hulls of one design and a second pass over the same index (its fleet,
/// admiral, carrier and fuel caches warm), every hull equals its unindexed build.
#[test]
fn naval_strength_ship_indexed_matches_the_unindexed_build_bit_for_bit() {
    use crate::naval_ship_runtime::ShipDraft;
    let (mut w, own, enemy) = crate::testkit::observation::navy();
    let port = w.naval.runtime.ship(ShipId(own)).and_then(|s| s.home_port).expect("own home port");
    let mut ids = vec![own, enemy];
    for name in ["twin_a", "twin_b"] {
        let draft = ShipDraft {
            owner: 0,
            class: "search_screen".into(),
            role: ShipRole::Screen,
            hull: "search_screen".into(),
            variant: None,
            name: name.into(),
            fleet: None,
            home_port: Some(port),
            hp: 700.0,
            hp_max: 1000.0,
            experience: 0.0,
            pride: false,
        };
        ids.push(w.naval.runtime.register(draft).expect("registered hull").0);
    }
    let w = &w;
    let mut index = crate::sim::naval_ships::NavalLiveStatsIndex::new(w);
    let mut fuel = aoww_core::sim::test_runtime::naval_fuel_memo();
    for _ in 0..2 {
        for &id in &ids {
            let indexed = aoww_core::sim::test_runtime::naval_strength_ship_indexed(w, &mut index, &mut fuel, id);
            let single = aoww_core::sim::test_runtime::naval_strength_ship(w, id);
            assert!(single.is_some(), "ship {id} builds");
            assert_eq!(format!("{indexed:?}"), format!("{single:?}"), "ship {id}");
        }
    }
}

/// A search hull includes weather and live support. Their hourly modifiers
/// must never leak into strength fields that are independent of weather.
#[test]
fn search_capture_matches_a_fresh_strength_snapshot_in_bad_weather() {
    use aoww_core::sim::test_runtime::NavalSearchStatsCacheExt;
    use aoww_data::defines::NavalWeatherModifiers;
    let (mut w, own, enemy) = crate::testkit::observation::navy();
    crate::testkit::scenarios::tick_naval_search(&mut w, 32);
    let mut templates = std::mem::take(&mut w.naval.naval_search_stats_cache);
    assert!(!templates.entries.is_empty(), "the real tick built search templates");
    let storm = NavalWeatherModifiers { hit_chance: -0.45, speed: -0.35, detection: -0.75 };
    for weather in [None, Some(storm), Some(storm), None] {
        for id in [own, enemy] {
            let ship = w.naval.runtime.ship(ShipId(id)).expect("registered hull");
            let cached = templates.ship(&w, ship, 0, weather).expect("hull builds");
            let observed = aoww_sim_naval_air::naval_assessment::snapshot(&cached);
            let expected = aoww_core::sim::test_runtime::naval_strength_ship(&w, id).expect("strength builds");
            assert_eq!(observed, expected, "ship {id}");
        }
    }
}
