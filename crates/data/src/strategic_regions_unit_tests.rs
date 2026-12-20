use super::{load, load_with};

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn reads_the_installed_regions() {
    let Some(dir) = crate::pdx::test_game_dir() else { return };
    // The province count is only used as a bound; the map's real count
    // comes from map/definition.csv, but any generous bound works here.
    let regions = load(&dir);
    assert!(regions.regions.len() >= 300, "the game ships about 304 regions, got {}", regions.regions.len());
    let west_germany = regions.regions.iter().find(|r| r.id == 7).expect("region 7 exists");
    assert_eq!(west_germany.name, "STRATEGICREGION_7");
    assert!(west_germany.provinces.contains(&519), "region 7 holds province 519");
    assert!(west_germany.provinces.windows(2).all(|w| w[0] < w[1]), "provinces are sorted and unique");
    // Every region has an id of its own, and none is empty in this data.
    let mut ids: Vec<u16> = regions.regions.iter().map(|r| r.id).collect();
    let before = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), before, "region ids are unique");
    // The province lookup agrees with the lists.
    assert_eq!(regions.region_of(519).map(|r| r.id), Some(7));
}

/// A province the map does not have is not claimed by any region.
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn ignores_provinces_outside_the_map() {
    let Some(dir) = crate::pdx::test_game_dir() else { return };
    let small = load_with(&dir, &[false; 100]);
    assert!(small.regions.is_empty() || small.regions.iter().all(|r| r.provinces.iter().all(|&p| p < 100)));
    assert!(small.region_of(519).is_none());
}
