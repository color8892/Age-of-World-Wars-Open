//! Native per-ship organisation conversion and hourly recovery constants.
use super::{DefinesError, Need};
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct NavalConditionRules {
    pub damage_to_org: f32,
    pub recovery_per_hour: f32,
    pub attrition_strength: f32,
    pub attrition_org: f32,
    pub attrition_chance: f32,
    pub attrition_moving: f32,
    pub support_recovery_strength: f32,
    pub air_damage_to_org: f32,
    pub strike_agility_factor: f32,
    pub screens_per_capital: f32,
    pub retreat_chance: f32,
    pub minimum_combat_hours: u64,
    pub chase_resign_hours: u64,
    pub capital_retreat: f32,
    pub retreat_strength: [f32; 3],
    pub escape_base: f32,
    pub escape_speed: f32,
    pub escape_per_day: f32,
    pub escape_duration_cap: f32,
    pub escape_sub: f32,
    pub escape_hidden_sub: f32,
    pub join_repair: [f32; 5],
    pub sub_escape_ratios: [f32; 5],
    pub convoy_strength_factor: f32,
    /// Native percentages normalized to fractions for low/medium contact quality.
    pub intel_strength_half_range: [f32; 2],
}
impl Default for NavalConditionRules {
    fn default() -> Self {
        Self {
            damage_to_org: 1.0,
            recovery_per_hour: 0.2,
            attrition_strength: 0.03,
            attrition_org: 0.01,
            attrition_chance: 0.2,
            attrition_moving: 1.2,
            support_recovery_strength: 0.01,
            air_damage_to_org: 1.5,
            strike_agility_factor: 0.02,
            screens_per_capital: 3.0,
            retreat_chance: 0.2,
            minimum_combat_hours: 8,
            chase_resign_hours: 8,
            capital_retreat: 0.5,
            retreat_strength: [0.9, 0.6, 0.4],
            escape_base: 0.05,
            escape_speed: 0.5,
            escape_per_day: 0.015,
            escape_duration_cap: 0.5,
            escape_sub: 0.1,
            escape_hidden_sub: 0.35,
            join_repair: [0.0, 0.5, 0.7, 0.9, 0.0],
            sub_escape_ratios: [1000.0, 3.0, 1.0, 0.5, 0.1],
            convoy_strength_factor: 0.3,
            intel_strength_half_range: [0.2, 0.1],
        }
    }
}
pub(crate) fn load_sections(sections: &HashMap<String, HashMap<String, String>>, r: &mut NavalConditionRules) -> Result<(), DefinesError> {
    let keys = ["INTEL_LEVEL_LOW_STRENGTH_ESTIMATE_HALF_RANGE_PERCENTAGE", "INTEL_LEVEL_MEDIUM_STRENGTH_ESTIMATE_HALF_RANGE_PERCENTAGE"];
    for (slot, key) in r.intel_strength_half_range.iter_mut().zip(keys) {
        if let Some(raw) = sections.get("NNAVY").and_then(|s| s.get(key)) {
            *slot = raw
                .trim()
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite() && (0.0..=100.0).contains(v))
                .ok_or_else(|| DefinesError::from_args(format_args!("invalid NNavy.{key}")))?
                / 100.0;
        }
    }
    for (key, slot) in [("MIN_REPAIR_FOR_JOINING_COMBATS", &mut r.join_repair), ("SUBMARINE_ESCAPE_RATIOS", &mut r.sub_escape_ratios)] {
        if let Some(raw) = sections.get("NNAVY").and_then(|s| s.get(key)) {
            let values = raw
                .split(',')
                .map(str::parse::<f32>)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| DefinesError::from_args(format_args!("invalid NNavy.{key}")))?;
            let values: [f32; 5] =
                values.try_into().map_err(|_| DefinesError::from_args(format_args!("NNavy.{key} requires five values")))?;
            ensure!(values.iter().all(|v| v.is_finite() && *v >= 0.0), "invalid NNavy.{key}");
            if key == "MIN_REPAIR_FOR_JOINING_COMBATS" {
                ensure!(values.iter().all(|v| *v <= 1.0), "invalid NNavy.{key} percentage");
            }
            *slot = values;
        }
    }
    let [low, medium, high] = &mut r.retreat_strength;
    for (section, key, value) in [
        ("NNAVY", "COMBAT_DAMAGE_TO_ORG_FACTOR", &mut r.damage_to_org),
        ("NMILITARY", "SHIP_MORALE_TO_ORG_REGAIN_BASE", &mut r.recovery_per_hour),
        ("NAIR", "NAVAL_STRIKE_DAMAGE_TO_ORG", &mut r.air_damage_to_org),
        ("NAIR", "AIR_AGILITY_TO_NAVAL_STRIKE_AGILITY", &mut r.strike_agility_factor),
        ("NNAVY", "SCREEN_RATIO_FOR_FULL_SCREENING_FOR_CAPITALS", &mut r.screens_per_capital),
        ("NNAVY", "COMBAT_RETREAT_DECISION_CHANCE", &mut r.retreat_chance),
        ("NNAVY", "CAPITAL_SHIP_COMBAT_RETREAT_MULT", &mut r.capital_retreat),
        ("NNAVY", "REPAIR_AND_RETURN_PRIO_LOW_COMBAT", low),
        ("NNAVY", "REPAIR_AND_RETURN_PRIO_MEDIUM_COMBAT", medium),
        ("NNAVY", "REPAIR_AND_RETURN_PRIO_HIGH_COMBAT", high),
        ("NNAVY", "ATTRITION_DAMAGE_STR", &mut r.attrition_strength),
        ("NNAVY", "ATTRITION_DAMAGE_ORG", &mut r.attrition_org),
        ("NNAVY", "ATTRITION_STR_DAMAGE_CHANCE", &mut r.attrition_chance),
        ("NNAVY", "ATTRITION_WHILE_MOVING_FACTOR", &mut r.attrition_moving),
        ("NNAVY", "SUPPORT_SHIP_RECOVERY_BASE_STRENGTH_FACTOR", &mut r.support_recovery_strength),
        ("NNAVY", "BASE_ESCAPE_SPEED", &mut r.escape_base),
        ("NNAVY", "SPEED_TO_ESCAPE_SPEED", &mut r.escape_speed),
        ("NNAVY", "ESCAPE_SPEED_PER_COMBAT_DAY", &mut r.escape_per_day),
        ("NNAVY", "MAX_ESCAPE_SPEED_FROM_COMBAT_DURATION", &mut r.escape_duration_cap),
        ("NNAVY", "ESCAPE_SPEED_SUB_BASE", &mut r.escape_sub),
        ("NNAVY", "ESCAPE_SPEED_HIDDEN_SUB", &mut r.escape_hidden_sub),
        ("NNAVY", "AGGRESSION_CONVOY_STRENGTH_FACTOR", &mut r.convoy_strength_factor),
    ] {
        if let Some(raw) = sections.get(section).and_then(|s| s.get(key)) {
            *value = raw
                .trim()
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite() && *v >= 0.0)
                .ok_or_else(|| DefinesError::from_args(format_args!("invalid {section}.{key}")))?;
        }
    }
    if let Some(raw) = sections.get("NNAVY").and_then(|s| s.get("COMBAT_MIN_DURATION")) {
        r.minimum_combat_hours = raw.trim().parse().need("invalid NNavy.COMBAT_MIN_DURATION")?;
    }
    if let Some(raw) = sections.get("NNAVY").and_then(|s| s.get("COMBAT_CHASE_RESIGNATION_HOURS")) {
        r.chase_resign_hours = raw.trim().parse::<u64>().need("invalid NNavy.COMBAT_CHASE_RESIGNATION_HOURS")?;
    }
    ensure!(r.retreat_chance <= 1.0 && r.retreat_strength.iter().all(|v| *v <= 1.0), "invalid naval retreat percentages");
    ensure!(r.screens_per_capital > 0.0, "invalid NNavy.SCREEN_RATIO_FOR_FULL_SCREENING_FOR_CAPITALS");
    ensure!(
        r.intel_strength_half_range[0] >= r.intel_strength_half_range[1],
        "naval low contact estimate must be at least as uncertain as medium"
    );
    Ok(())
}

#[cfg(test)]
#[path = "defines_naval_condition_unit_tests.rs"]
mod tests;
