//! Native fuel-flow limits; airport scheduling duration is an explicit runtime interpretation.
use super::{DefinesError, Need};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SupplyRoutingRules {
    pub air_max_fuel_flow_mult: f32,
    pub army_max_fuel_flow_mult: f32,
    pub navy_max_fuel_flow_mult: f32,
    pub underway_replenishment_range_factor: f32,
    pub underway_replenishment_convoy_cost_per_fuel: f32,
    pub fuel_lease_convoy_ratio: f32,
    pub unit_fuel_capacity_hours: f32,
    pub army_fuel_cost_mult: f32,
    pub army_combat_fuel_mult: f32,
    pub army_movement_fuel_mult: f32,
    pub army_training_fuel_mult: f32,
    pub army_idle_fuel_mult: f32,
    pub army_naval_transfer_fuel_mult: f32,
    pub army_strategic_deployment_fuel_mult: f32,
    pub fuel_penalty_start_ratio: f32,
    pub army_out_of_fuel_equipment_mult: f32,
    pub army_out_of_fuel_speed_mult: f32,
    pub surplus_supply_ratio_for_zero_fuel_flow: f32,
    pub navy_fuel_cost_mult: f32,
    pub navy_combat_fuel_cost: f32,
    pub navy_on_base_fuel_cost: f32,
    pub navy_hold_mission_movement_cost: f32,
    pub navy_strike_force_on_base_fuel_cost: f32,
    pub navy_mission_fuel_costs: [f32; 10],
    pub navy_out_of_fuel_speed_factor: f32,
    pub navy_out_of_fuel_attack_factor: f32,
    pub navy_out_of_fuel_torpedo_factor: f32,
}
impl Default for SupplyRoutingRules {
    fn default() -> Self {
        Self {
            air_max_fuel_flow_mult: 1.0,
            army_max_fuel_flow_mult: 2.0,
            navy_max_fuel_flow_mult: 2.0,
            underway_replenishment_range_factor: 0.4,
            underway_replenishment_convoy_cost_per_fuel: 0.28,
            fuel_lease_convoy_ratio: 0.0005,
            unit_fuel_capacity_hours: 96.0,
            army_fuel_cost_mult: 0.5,
            army_combat_fuel_mult: 1.0,
            army_movement_fuel_mult: 1.0,
            army_training_fuel_mult: 1.0,
            army_idle_fuel_mult: 0.0,
            army_naval_transfer_fuel_mult: 0.0,
            army_strategic_deployment_fuel_mult: 0.0,
            fuel_penalty_start_ratio: 0.25,
            army_out_of_fuel_equipment_mult: 0.1,
            army_out_of_fuel_speed_mult: 0.4,
            surplus_supply_ratio_for_zero_fuel_flow: 0.5,
            navy_fuel_cost_mult: 0.1,
            navy_combat_fuel_cost: 2.0,
            navy_on_base_fuel_cost: 0.0,
            navy_hold_mission_movement_cost: 1.0,
            navy_strike_force_on_base_fuel_cost: 0.25,
            navy_mission_fuel_costs: [0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.6, 0.0, 1.0],
            navy_out_of_fuel_speed_factor: -0.75,
            navy_out_of_fuel_attack_factor: -0.5,
            navy_out_of_fuel_torpedo_factor: -0.8,
        }
    }
}
pub(crate) fn load_sections(
    sections: &HashMap<String, HashMap<String, String>>,
    rules: &mut SupplyRoutingRules,
) -> Result<(), DefinesError> {
    let fields = [
        ("NNAVY", "UNDERWAY_REPLENISHMENT_RANGE_FACTOR", &mut rules.underway_replenishment_range_factor),
        ("NNAVY", "UNDERWAY_REPLENISHMENT_CONVOY_COST_PER_FUEL", &mut rules.underway_replenishment_convoy_cost_per_fuel),
        ("NDIPLOMACY", "FUEL_LEASE_CONVOY_RATIO", &mut rules.fuel_lease_convoy_ratio),
        ("NAIR", "MAX_FUEL_FLOW_MULT", &mut rules.air_max_fuel_flow_mult),
        ("NMILITARY", "ARMY_MAX_FUEL_FLOW_MULT", &mut rules.army_max_fuel_flow_mult),
        ("NMILITARY", "FUEL_CAPACITY_DEFAULT_HOURS", &mut rules.unit_fuel_capacity_hours),
        ("NMILITARY", "ARMY_FUEL_COST_MULT", &mut rules.army_fuel_cost_mult),
        ("NMILITARY", "ARMY_COMBAT_FUEL_MULT", &mut rules.army_combat_fuel_mult),
        ("NMILITARY", "ARMY_MOVEMENT_FUEL_MULT", &mut rules.army_movement_fuel_mult),
        ("NMILITARY", "ARMY_TRAINING_FUEL_MULT", &mut rules.army_training_fuel_mult),
        ("NMILITARY", "ARMY_IDLE_FUEL_MULT", &mut rules.army_idle_fuel_mult),
        ("NMILITARY", "ARMY_NAVAL_TRANSFER_FUEL_MULT", &mut rules.army_naval_transfer_fuel_mult),
        ("NMILITARY", "ARMY_STRATEGIC_DEPLOYMENT_FUEL_MULT", &mut rules.army_strategic_deployment_fuel_mult),
        ("NMILITARY", "FUEL_PENALTY_START_RATIO", &mut rules.fuel_penalty_start_ratio),
        ("NMILITARY", "OUT_OF_FUEL_EQUIPMENT_MULT", &mut rules.army_out_of_fuel_equipment_mult),
        ("NMILITARY", "OUT_OF_FUEL_SPEED_MULT", &mut rules.army_out_of_fuel_speed_mult),
        ("NMILITARY", "SURPLUS_SUPPLY_RATIO_FOR_ZERO_FUEL_FLOW", &mut rules.surplus_supply_ratio_for_zero_fuel_flow),
        ("NNAVY", "MAX_FUEL_FLOW_MULT", &mut rules.navy_max_fuel_flow_mult),
        ("NNAVY", "FUEL_COST_MULT", &mut rules.navy_fuel_cost_mult),
        ("NNAVY", "IN_COMBAT_FUEL_COST", &mut rules.navy_combat_fuel_cost),
        ("NNAVY", "ON_BASE_FUEL_COST", &mut rules.navy_on_base_fuel_cost),
        ("NNAVY", "HOLD_MISSION_MOVEMENT_COST", &mut rules.navy_hold_mission_movement_cost),
        ("NNAVY", "STRIKE_FORCE_ON_BASE_FUEL_COST_FACTOR", &mut rules.navy_strike_force_on_base_fuel_cost),
    ];
    for (section, key, dst) in fields {
        if let Some(raw) = sections.get(section).and_then(|s| s.get(key)) {
            *dst = raw
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite() && *v >= 0.0)
                .ok_or_else(|| DefinesError::from_args(format_args!("invalid {section}.{key}")))?;
        }
    }
    for (key, dst) in [
        ("OUT_OF_FUEL_SPEED_FACTOR", &mut rules.navy_out_of_fuel_speed_factor),
        ("OUT_OF_FUEL_ATTACK_FACTOR", &mut rules.navy_out_of_fuel_attack_factor),
        ("OUT_OF_FUEL_TORPEDO_FACTOR", &mut rules.navy_out_of_fuel_torpedo_factor),
    ] {
        if let Some(raw) = sections.get("NNAVY").and_then(|s| s.get(key)) {
            *dst = raw.parse::<f32>().ok().filter(|v| v.is_finite()).need("invalid navy fuel penalty")?;
        }
    }
    if let Some(raw) = sections.get("NNAVY").and_then(|s| s.get("MISSION_FUEL_COSTS")) {
        let parsed = raw
            .split(',')
            .map(|v| v.parse::<f32>().ok().filter(|v| v.is_finite() && *v >= 0.0).need("invalid navy mission fuel costs"))
            .collect::<Result<Vec<f32>, _>>()?;
        rules.navy_mission_fuel_costs = parsed.try_into().need("navy fuel costs must have ten missions")?;
    }
    Ok(())
}
#[cfg(test)]
#[path = "defines_supply_unit_tests.rs"]
mod tests;
