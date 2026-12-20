use super::*;
use crate::player::{ActionRequest, Runtime};
#[test]
fn explicit_player_strike_selection_uses_world_route_and_command_receipt() {
    let (mut world, _, wing, _, region) = crate::testkit::intel_operation_physical_fixture();
    let action:Action=serde_json::from_value(json!({"kind":"intel_coordinated_strike_prepare","operation":"operation_coordinated_strike","target":"GER","operatives":[0],"strategic_region":region,"wing":wing,"mission":"port_strike"})).unwrap();
    let mut runtime = Runtime::default();
    let request = ActionRequest { command_id: "selected-covert-source".into(), player_revision: runtime.revision, action };
    let receipt = runtime.execute(&mut world, 1, &request).unwrap();
    let before = aoww_core::sim::world_day::checksum(&world);
    assert_eq!(runtime.execute(&mut world, 1, &request).unwrap(), receipt);
    assert_eq!(aoww_core::sim::world_day::checksum(&world), before);
    let rows = query(&world, 1, &Query { topic: "intel_operation_effects".into(), ..Default::default() }, None).unwrap();
    assert_eq!(rows[0]["coordinated_strikes"][0]["strategic_region"], region);
    assert_eq!(rows[0]["coordinated_strikes"][0]["wing"], wing);
    let hidden = query(&world, 0, &Query { topic: "intel_operation_effects".into(), ..Default::default() }, None).unwrap();
    assert!(hidden[0]["coordinated_strikes"].as_array().unwrap().is_empty());
}
#[test]
fn player_strike_without_explicit_source_cannot_fall_back_to_a_region() {
    assert!(
        serde_json::from_value::<Action>(
            json!({"kind":"intel_coordinated_strike_prepare","operation":"operation_coordinated_strike","target":"GER","operatives":[0]})
        )
        .is_err()
    );
}
