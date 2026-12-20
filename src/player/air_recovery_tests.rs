//! Player-facing air recovery JSON preserves unknown aircraft provenance without exposing enemy wings.
use super::*;
use crate::sim::{AirWingType, WarMode};
use std::sync::Arc;

#[test]
fn player_air_json_reports_unknown_recovery_without_leaking_enemy_wings_or_mutating_state() {
    let data = crate::testkit::grid_data(12, 3, &["AAA", "BBB"], 0, 10);
    let mut world = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 3, 0)), &data, WarMode::None, 1.0);

    // These fixture wings have no named aircraft-model assignment, so their
    // recovery type and rate are genuinely unknown to the query layer.
    let own = crate::sim::AirWing {
        id: world.air.air_service.next_wing_id,
        owner: 0,
        base_state: 0,
        wing_type: AirWingType::Fighter,
        count: 12,
        ..Default::default()
    };
    let enemy = crate::sim::AirWing {
        id: world.air.air_service.next_wing_id + 1,
        owner: 1,
        base_state: 1,
        wing_type: AirWingType::Fighter,
        count: 31,
        ..Default::default()
    };
    world.air.air_service.next_wing_id += 2;
    world.pools.fighters[0] = own.count as i32;
    world.pools.fighters[1] = enemy.count as i32;
    world.air.wings.extend([own, enemy]);

    let before = crate::testkit::world_bytes(&world);
    let response = crate::player::query(&world, 0, 7, &Query { topic: "air".into(), ..Default::default() }, None).unwrap();
    let rows = response["items"].as_array().unwrap();
    let own_row = rows.iter().find(|row| row["kind"] == "wing" && row["id"] == own.id).expect("the player's wing is included");
    assert_eq!(own_row["region_recovery"], json!({"aircraft_type": null, "daily_gain": null, "type_known": false}));
    assert!(rows.iter().all(|row| row["id"] != enemy.id), "the player's air query must not contain an enemy wing");
    assert!(crate::query::air_recovery::wing(&world, 0, enemy.id).is_none());
    assert_eq!(crate::testkit::world_bytes(&world), before, "player query is read-only");
}
