use super::weekly_manpower_tech_rows;
use crate::sim::CountryId;
use crate::testkit::cache_mode::{with_caches, without_caches};
use aoww_core::sim::test_runtime::live_weekly_manpower;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn weekly_manpower_tech_cache_matches_a_fresh_build() {
    let Some((w, _)) = crate::testkit::real_world(crate::sim::WarMode::None) else { return };
    let fresh = without_caches(|| weekly_manpower_tech_rows(&w.st));
    for _ in 0..2 {
        assert_eq!(with_caches(|| weekly_manpower_tech_rows(&w.st)), fresh);
    }
    for owner in (0..w.alive.len() as u16).step_by(9) {
        let plain = without_caches(|| live_weekly_manpower(&w, CountryId(owner)));
        let cached = with_caches(|| live_weekly_manpower(&w, CountryId(owner)));
        assert_eq!(cached.map(f64::to_bits), plain.map(f64::to_bits), "owner {owner}");
    }
}
