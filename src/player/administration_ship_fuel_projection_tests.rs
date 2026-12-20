use super::*;
#[test]
fn ship_fuel_json_preserves_u64_identity_and_unknown_ratio_without_fake_unit_id() {
    let ship = u32::MAX as u64 + 37;
    let row = ship_fuel_row(crate::view::logistics::ShipFuelView { ship, ..Default::default() });
    assert_eq!(row["ship"].as_u64(), Some(ship));
    assert!(row.get("unit_id").is_none());
    assert!(row.get("branch").is_none());
    assert!(row.get("legacy_unmeasured").is_none());
    assert_eq!(row["fuel_state"], "measured", "historical counters remain measured independently of a missing current ratio");
    assert_eq!(row["fuel_per_mille"], Value::Null);
    assert_eq!(row["stored_micro"], 0);
    let measured = ship_fuel_row(crate::view::logistics::ShipFuelView { ship, fuel_per_mille: Some(0), ..Default::default() });
    assert_eq!(measured["fuel_state"], "measured");
    assert_eq!(measured["fuel_per_mille"], 0);
}
#[test]
fn player_ship_fuel_topic_is_read_only_and_empty_for_an_untracked_world() {
    let (w, _) = crate::testkit::coastal_world(crate::sim::WarMode::None);
    let before = aoww_core::sim::world_day::checksum(&w);
    let rows = crate::player::query(&w, 0, 0, &crate::player::Query { topic: "ship_fuel".into(), ..Default::default() }, None).unwrap();
    assert!(rows["items"].as_array().unwrap().is_empty());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}
