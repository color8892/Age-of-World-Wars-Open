//! Native NNavy ship-experience gains and static experience modifier endpoints.
//! Runtime interpolation and conversion into the saved 0..1 factor are documented
//! separately; this loader never substitutes army or air gains for naval values.
use super::{DefinesError, Need};
use crate::pdx;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavyShipExperienceRules {
    pub training_daily: f32,
    pub mission_daily: f32,
    pub combat_hour: f32,
    pub scale: f32,
    pub combat_non_carrier: f32,
    pub combat_carrier: f32,
    pub min_strength: f32,
    pub damage: [f32; 2],
    pub defense: [f32; 2],
    pub fighter_sortie: [f32; 2],
    pub pride_gain: f32,
    /// Vanilla mission order, not the engine's enum discriminants.
    pub mission_ratios: [f32; 10],
}

impl Default for NavyShipExperienceRules {
    fn default() -> Self {
        Self {
            training_daily: 0.3,
            mission_daily: 0.3,
            combat_hour: 10.0,
            scale: 1.0,
            combat_non_carrier: 0.04,
            combat_carrier: 0.08,
            min_strength: 0.1,
            damage: [-0.1, 0.3],
            defense: [-0.1, 0.2],
            fighter_sortie: [-0.1, 0.2],
            pride_gain: 0.25,
            mission_ratios: [0.0, 0.2, 0.05, 0.2, 0.2, 0.2, 0.2, 1.0, 0.0, 0.005],
        }
    }
}

pub(crate) fn load_sections(
    sections: &HashMap<String, HashMap<String, String>>,
    rules: &mut NavyShipExperienceRules,
) -> Result<(), DefinesError> {
    let Some(navy) = sections.get("NNAVY") else {
        return Ok(());
    };
    for (key, field) in [
        ("TRAINING_EXPERIENCE_FACTOR", &mut rules.training_daily),
        ("MISSION_DAILY_EXP_GAIN_PER_SHIP", &mut rules.mission_daily),
        ("UNIT_EXPERIENCE_PER_COMBAT_HOUR", &mut rules.combat_hour),
        ("UNIT_EXPERIENCE_SCALE", &mut rules.scale),
        ("EXPERIENCE_FACTOR_NON_CARRIER_GAIN", &mut rules.combat_non_carrier),
        ("EXPERIENCE_FACTOR_CARRIER_GAIN", &mut rules.combat_carrier),
        ("TRAINING_MIN_STRENGTH", &mut rules.min_strength),
    ] {
        if let Some(raw) = navy.get(key) {
            let value = raw
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite() && *v >= 0.0)
                .ok_or_else(|| DefinesError::from_args(format_args!("invalid NNavy.{key}")))?;
            if key == "TRAINING_MIN_STRENGTH" {
                ensure!(value <= 1.0, "invalid NNavy.{key}");
            }
            *field = value;
        }
    }
    if let Some(raw) = navy.get("MISSION_EXP_RATIOS") {
        let values = raw
            .split(',')
            .map(|value| {
                value.trim().parse::<f32>().ok().filter(|v| v.is_finite() && *v >= 0.0).need("invalid NNavy.MISSION_EXP_RATIOS entry")
            })
            .collect::<Result<Vec<_>, _>>()?;
        ensure!(values.len() == rules.mission_ratios.len(), "invalid NNavy.MISSION_EXP_RATIOS length");
        rules.mission_ratios.copy_from_slice(&values);
    }
    Ok(())
}

pub(crate) fn load_modifiers(root: &pdx::Block<'_>, rules: &mut NavyShipExperienceRules) -> Result<(), DefinesError> {
    for item in &root.items {
        let (key, field) = match item.key {
            Some("ship_experience_malus_min") => ("naval_damage_factor", &mut rules.damage[0]),
            Some("ship_experience_bonus_max") => ("naval_damage_factor", &mut rules.damage[1]),
            Some("carrier_experience_malus_min") => ("fighter_sortie_efficiency", &mut rules.fighter_sortie[0]),
            Some("carrier_experience_bonus_max") => ("fighter_sortie_efficiency", &mut rules.fighter_sortie[1]),
            Some("pride_of_the_fleet") => ("experience_gain_navy_unit_factor", &mut rules.pride_gain),
            _ => continue,
        };
        let block = item.value.as_block().need("ship experience modifier requires a block")?;
        if let Some(raw) = block.get(key) {
            *field = raw
                .as_str()
                .and_then(|value| value.parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .ok_or_else(|| DefinesError::from_args(format_args!("invalid {}.{key}", item.key.unwrap_or("?"))))?;
        }
        let defense = match item.key {
            Some("ship_experience_malus_min") => Some(&mut rules.defense[0]),
            Some("ship_experience_bonus_max") => Some(&mut rules.defense[1]),
            _ => None,
        };
        if let Some(field) = defense
            && let Some(raw) = block.get("naval_defense_factor")
        {
            *field = raw
                .as_str()
                .and_then(|value| value.parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .ok_or_else(|| DefinesError::from_args(format_args!("invalid {}.naval_defense_factor", item.key.unwrap_or("?"))))?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "defines_navy_experience_unit_tests.rs"]
mod tests;
