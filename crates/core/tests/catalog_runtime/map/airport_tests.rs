use super::AirBaseLocation;
use super::load;
use aoww_core::map::test_runtime::air_base_placements;
use aoww_core::map::test_runtime::building_placements;
#[test]
fn rocket_site_positions_use_native_spawn_identity_and_never_borrow_airport_coordinates() {
    let mut pixels = vec![0; 60];
    pixels[11] = 9;
    pixels[42] = 4;
    let text = "2;rocket_site_spawn;1.75;10;4.20;0;0\n2;air_base;2.20;10;1.50;0;0";
    let sites = building_placements(text, 10, 6, &pixels, "rocket_site_spawn").unwrap();
    let airports = air_base_placements(text, 10, 6, &pixels).unwrap();
    assert_eq!(sites[&2].province, 9);
    assert_eq!(airports[&2].province, 4);
    assert_ne!(sites[&2].position, airports[&2].position);
    for bad in [format!("{text}\n2;rocket_site_spawn;1;10;4;0;0"), text.replace("1.75", "nan"), text.replace("4.20", "6")] {
        assert!(building_placements(&bad, 10, 6, &pixels, "rocket_site_spawn").is_err());
    }
}
#[test]
fn rocket_site_border_anchor_preserves_physical_coordinates_and_fallback_is_state_capital() {
    let mut map = crate::testkit::grid_map(6, 3, 0);
    let position = map.centroid[2];
    map.rocket_sites.insert(7, AirBaseLocation { province: 9, position });
    map.air_bases.insert(7, AirBaseLocation { province: 3, position: map.centroid[3] });
    assert_eq!(map.rocket_site_in_state(7, &[1, 2, 3], 1), Some(AirBaseLocation { province: 2, position }));
    assert_eq!(map.rocket_site_in_state(8, &[1, 2, 3], 1).unwrap().province, 1);
}
#[test]
fn airport_placements_use_state_identity_flip_z_and_reject_malformed_or_duplicate_data() {
    let mut pixels = vec![0; 60];
    pixels[11] = 9;
    let row = "2;air_base;1.75;10;4.20;0;0";
    let bases = air_base_placements(row, 10, 6, &pixels).unwrap();
    let base = bases[&2];
    assert_eq!(base.province, 9);
    assert_eq!(base.position.0, 1.75);
    assert!((base.position.1 - 1.8).abs() < 0.00001);
    for text in [
        format!("{row}\n{row}"),
        row.replace("1.75", "nan"),
        row.replace("4.20", "-1"),
        row.replace("1.75", "10"),
        "2;air_base;1;2;3".into(),
    ] {
        assert!(air_base_placements(&text, 10, 6, &pixels).is_err(), "{text}");
    }
}
#[test]
fn border_placements_keep_real_coordinates_and_missing_placements_use_capital() {
    let mut map = crate::testkit::grid_map(6, 3, 0);
    let position = map.centroid[2];
    map.air_bases.insert(7, AirBaseLocation { province: 9, position });
    assert_eq!(map.air_base_in_state(7, &[1, 2, 3], 1), Some(AirBaseLocation { province: 2, position }));
    assert_eq!(map.air_base_in_state(8, &[1, 2, 3], 1).unwrap().province, 1);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed game data")]
fn installed_airports_are_loaded_from_native_model_positions() {
    let Some(dir) = crate::testkit::game_dir() else {
        return;
    };
    let map = load(&dir).unwrap();
    let text = crate::pdx::read_text(&dir.join("map/buildings.txt")).unwrap();
    let rows = text.lines().filter(|l| l.split(';').nth(1) == Some("air_base")).count();
    assert!(rows > 0);
    assert_eq!(map.air_bases.len(), rows);
    let rocket_rows = text.lines().filter(|l| l.split(';').nth(1) == Some("rocket_site_spawn")).count();
    assert!(rocket_rows > 0);
    assert_eq!(map.rocket_sites.len(), rocket_rows);
    assert!((map.air_bases[&1].position.0 - 2948.38).abs() < 0.01);
    let defines = crate::defines::load(&dir.join("common/defines")).unwrap();
    assert_eq!(defines.raid_unit_speed_multiplier, 0.1);
    assert_eq!(defines.raid_naval_commando_distance, 1500.0);
}
