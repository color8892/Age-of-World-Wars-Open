//! The static-data caches return exactly what a fresh computation returns.
//!
//! Test builds bypass the caches by default (see `cache_mode`); these tests switch them on and
//! compare every cached answer, including repeated hits, with the bypassed one.
use crate::script::test_runtime::focus_index;
use crate::script::test_runtime::surrender_progress_value;
use crate::sim::CountryId;
use crate::sim::WarMode;
use crate::testkit::cache_mode::{with_caches, without_caches};
use crate::testkit::scenarios::country_intel_modifier;
use crate::testkit::scenarios::radar_state_center;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn focus_index_cache_matches_the_linear_search() {
    let Some((w, _)) = crate::testkit::real_world(WarMode::None) else { return };
    let mut checked = 0;
    for (t, tree) in w.st.focus.trees.iter().enumerate() {
        for focus in &tree.focuses {
            let fresh = without_caches(|| focus_index(&w, t, &focus.id));
            for _ in 0..2 {
                assert_eq!(with_caches(|| focus_index(&w, t, &focus.id)), fresh, "tree {t} focus {}", focus.id);
            }
            checked += 1;
        }
        assert_eq!(with_caches(|| focus_index(&w, t, "no_such_focus")), None);
    }
    assert!(checked > 0, "the fixture has focuses to compare");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn surrender_vp_cache_matches_a_fresh_table() {
    let Some((w, _)) = crate::testkit::real_world(WarMode::None) else { return };
    for c in 0..w.alive.len() as u16 {
        let fresh = without_caches(|| surrender_progress_value(&w, c));
        for _ in 0..2 {
            assert_eq!(with_caches(|| surrender_progress_value(&w, c)).to_bits(), fresh.to_bits(), "country {c}");
        }
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn technology_index_cache_matches_a_full_rebuild() {
    let Some((w, _)) = crate::testkit::real_world(WarMode::None) else { return };
    let mut keys: Vec<&str> = w.st.intel_data.visibility.technology_modifiers.values().flat_map(|m| m.keys().map(String::as_str)).collect();
    keys.sort_unstable();
    keys.dedup();
    assert!(!keys.is_empty(), "the fixture has technology modifiers to compare");
    for key in keys {
        for owner in (0..w.alive.len() as u16).step_by(7) {
            let fresh = without_caches(|| country_intel_modifier(&w, CountryId(owner), key));
            for _ in 0..2 {
                assert_eq!(
                    with_caches(|| country_intel_modifier(&w, CountryId(owner), key)).map(f64::to_bits),
                    fresh.map(f64::to_bits),
                    "owner {owner} key {key}"
                );
            }
        }
    }
}

#[test]
#[cfg(feature = "real-data-tests")]
fn naval_design_fuel_cache_matches_a_fresh_table() {
    let (w, _, ship, _, _) = crate::testkit::sea_refuel_world();
    let fresh = without_caches(|| crate::sim::repair_ship_fuel::naval_ship_fuel_ratio(&w, ship));
    for _ in 0..3 {
        assert_eq!(with_caches(|| crate::sim::repair_ship_fuel::naval_ship_fuel_ratio(&w, ship)), fresh);
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn radar_state_center_cache_matches_the_uncached_centers() {
    let Some((w, _)) = crate::testkit::real_world(WarMode::None) else { return };
    for s in 0..w.st.states.len() {
        let fresh = without_caches(|| radar_state_center(&w, s));
        for _ in 0..2 {
            let cached = with_caches(|| radar_state_center(&w, s));
            assert_eq!(cached.map(|(x, y)| (x.to_bits(), y.to_bits())), fresh.map(|(x, y)| (x.to_bits(), y.to_bits())), "state {s}");
        }
    }
}
