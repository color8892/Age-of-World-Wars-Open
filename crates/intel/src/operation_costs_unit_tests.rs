use super::{pdx, read_operation};
#[test]
fn intelligence_flow_cost_parser_reads_physical_equipment_factory_days_refunds_and_groups() {
    let text = "equipment = { infantry_equipment = 100 civilian_factories = { amount = 3 days = 10 } } return_on_complete = yes cost_multiplier = 0.25 cost_modifiers = { target_sabotage_cost } phases = { infiltration_border = { base = 10 } }";
    let body = pdx::parse(text).0;
    let costs = read_operation(&body).unwrap();
    assert_eq!(costs.equipment.equipment["infantry_equipment"], 100);
    assert_eq!((costs.equipment.factories[0].amount, costs.equipment.factories[0].days), (3, 10));
    assert!(costs.equipment.return_on_complete);
    assert_eq!(costs.multiplier, Some(0.25));
    assert_eq!(costs.phases[0][0].id, "infiltration_border");
    assert_eq!(costs.modifiers, ["target_sabotage_cost"]);
}
