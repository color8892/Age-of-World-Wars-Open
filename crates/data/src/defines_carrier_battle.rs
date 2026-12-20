//! Native carrier-internal air combat timing, damage and offensive stance inputs.
use super::{DefinesError, Need};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub struct CarrierBattleRules {
    pub combat_delay: u32,
    pub air_damage_stats: f32,
    pub air_damage_scale: f32,
    pub strike_damage_multiplier: f32,
    pub defensive_fighters: f32,
    pub offensive_ratios: Vec<f32>,
    pub default_stance: u8,
    pub selected_stance_hours: u32,
    pub kamikaze_damage_mult: f32,
    pub kamikaze_losses_mult: f32,
    pub kamikaze_base_damage: f32,
    pub kamikaze_base_targeting: f32,
}
impl Default for CarrierBattleRules {
    fn default() -> Self {
        Self {
            combat_delay: 3,
            air_damage_stats: 0.5,
            air_damage_scale: 5.0,
            strike_damage_multiplier: 12.0,
            defensive_fighters: 0.35,
            offensive_ratios: vec![0.0, 0.25, 0.5, 0.75, 1.0],
            default_stance: 2,
            selected_stance_hours: 24,
            kamikaze_damage_mult: 20.0,
            kamikaze_losses_mult: 4.0,
            kamikaze_base_damage: 2.0,
            kamikaze_base_targeting: 2.0,
        }
    }
}
pub(crate) fn load_sections(
    sections: &HashMap<String, HashMap<String, String>>,
    rules: &mut CarrierBattleRules,
) -> Result<(), DefinesError> {
    if let Some(air) = sections.get("NAIR") {
        for (key, field) in [
            ("CARRIER_COMBAT_DAMAGE_STATS_MULTIPLIER", &mut rules.air_damage_stats),
            ("COMBAT_DAMAGE_SCALE_CARRIER", &mut rules.air_damage_scale),
            ("NAVAL_STRIKE_CARRIER_MULTIPLIER", &mut rules.strike_damage_multiplier),
            ("CARRIER_PERCENTAGE_DEFEND", &mut rules.defensive_fighters),
            ("AIR_NAVAL_KAMIKAZE_DAMAGE_MULT", &mut rules.kamikaze_damage_mult),
            ("AIR_NAVAL_KAMIKAZE_LOSSES_MULT", &mut rules.kamikaze_losses_mult),
            ("BASE_KAMIKAZE_DAMAGE", &mut rules.kamikaze_base_damage),
            ("BASE_KAMIKAZE_TARGETING", &mut rules.kamikaze_base_targeting),
        ] {
            if let Some(raw) = air.get(key) {
                *field = raw
                    .parse::<f32>()
                    .ok()
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .ok_or_else(|| DefinesError::from_args(format_args!("invalid NAir.{key}")))?;
            }
        }
        ensure!(rules.defensive_fighters <= 1.0, "invalid NAir.CARRIER_PERCENTAGE_DEFEND");
        if let Some(raw) = air.get("CARRIER_HOURS_DELAY_AFTER_EACH_COMBAT") {
            rules.combat_delay = raw.parse::<u32>().ok().filter(|v| *v > 0).need("invalid NAir carrier combat delay")?;
        }
    }
    if let Some(navy) = sections.get("NNAVY") {
        if let Some(raw) = navy.get("CARRIER_OFFENSIVE_STANCE_SORTIE_RATIO") {
            rules.offensive_ratios = raw
                .split(',')
                .map(|v| {
                    v.trim()
                        .parse::<f32>()
                        .ok()
                        .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
                        .need("invalid NNavy carrier stance ratio")
                })
                .collect::<Result<_, _>>()?;
            ensure!(!rules.offensive_ratios.is_empty() && rules.offensive_ratios.len() <= 256, "invalid NNavy carrier stance count");
        }
        if let Some(raw) = navy.get("CARRIER_OFFENSIVE_STANCE_DEFAULT_INDEX") {
            rules.default_stance = raw.parse::<u8>().need("invalid NNavy carrier default stance")?;
        }
        if let Some(raw) = navy.get("SELECTED_SORTIE_INITIAL_TIME") {
            rules.selected_stance_hours = raw.parse::<u32>().need("invalid NNavy selected sortie duration")?;
        }
        ensure!((rules.default_stance as usize) < rules.offensive_ratios.len(), "invalid NNavy carrier default stance index");
    }
    Ok(())
}

#[cfg(test)]
#[path = "defines_carrier_battle_unit_tests.rs"]
mod tests;
