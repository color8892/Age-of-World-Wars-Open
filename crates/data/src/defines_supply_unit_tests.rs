#[cfg(feature = "real-data-tests")]
#[test]
fn installed_supply_routing_air_fuel_flow_matches_native_data() {
    let dir = crate::pdx::test_game_dir().expect("requires installed game files");
    let d = crate::defines::load(&dir.join("common/defines")).unwrap();
    assert_eq!(d.supply_routing.air_max_fuel_flow_mult, 1.0);
    assert_eq!(d.supply_routing.navy_hold_mission_movement_cost, 1.0);
    let tooltip = std::fs::read_to_string(dir.join("localisation/english/unit_l_english.yml")).unwrap();
    assert!(
        tooltip.contains("TASK_FORCE_UNDERWAY_REPLENISHMENT_DESC:")
            && tooltip.contains("Convoys will come to the task force while underway to refill their tanks"),
        "native port-only refueling has an explicit, separately enabled underway-convoy exception"
    );
    assert_eq!(d.node_flow_bonus_per_rail_level, 0.34);
    assert_eq!(d.railway_base_flow, 10.0);
    assert_eq!(d.railway_flow_per_level, 5.0);
    assert_eq!(d.naval_base_flow, 5.0);
    assert_eq!(d.naval_flow_per_level, 3.0);
}
use super::*;
#[test]
fn supply_routing_loads_air_flow_from_its_own_namespace() {
    let sections = HashMap::from([
        ("NAIR".into(), HashMap::from([("MAX_FUEL_FLOW_MULT".into(), "0.7".into())])),
        ("NMILITARY".into(), HashMap::from([("ARMY_MAX_FUEL_FLOW_MULT".into(), "2".into())])),
    ]);
    let mut rules = SupplyRoutingRules::default();
    load_sections(&sections, &mut rules).unwrap();
    assert_eq!(rules.air_max_fuel_flow_mult, 0.7);
}
#[test]
fn supply_routing_rejects_present_invalid_air_flow() {
    for value in ["NaN", "-1", "unknown"] {
        let sections = HashMap::from([("NAIR".into(), HashMap::from([("MAX_FUEL_FLOW_MULT".into(), value.into())]))]);
        assert!(load_sections(&sections, &mut SupplyRoutingRules::default()).is_err());
    }
}
#[test]
fn supply_routing_hold_movement_loads_native_namespace_and_rejects_invalid() {
    assert_eq!(SupplyRoutingRules::default().navy_hold_mission_movement_cost, 1.0);
    for value in ["0", "0.375", "2.5"] {
        let sections = HashMap::from([("NNAVY".into(), HashMap::from([("HOLD_MISSION_MOVEMENT_COST".into(), value.into())]))]);
        let mut rules = SupplyRoutingRules::default();
        load_sections(&sections, &mut rules).unwrap();
        assert_eq!(rules.navy_hold_mission_movement_cost, value.parse::<f32>().unwrap());
    }
    for value in ["NaN", "inf", "-1", "unknown"] {
        let sections = HashMap::from([("NNAVY".into(), HashMap::from([("HOLD_MISSION_MOVEMENT_COST".into(), value.into())]))]);
        assert!(load_sections(&sections, &mut SupplyRoutingRules::default()).is_err());
    }
}
