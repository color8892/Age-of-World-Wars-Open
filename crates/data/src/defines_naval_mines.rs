//! Native mine constants. Rates and movement exposure are policy combinations.
use super::DefinesError;
use std::collections::HashMap;
#[derive(Clone, Debug)]
pub struct NavalMineRules {
    pub capacity: f64,
    pub laying: f64,
    pub sweeping: f64,
    pub peace_decay: f64,
    pub sweeper_reduction: f64,
    pub intel_reduction: f64,
    pub critical_chance: f64,
    pub critical_damage: f64,
    pub hp_damage: f64,
    pub org_damage: f64,
    pub air_laying: f64,
    pub air_sweeping: f64,
    pub air_laying_min: f64,
    pub air_sweeping_min: f64,
    pub dominance_planting: f64,
    pub dominance_sweeping: f64,
}
impl Default for NavalMineRules {
    fn default() -> Self {
        Self {
            capacity: 1000.0,
            laying: 0.01,
            sweeping: 0.009,
            peace_decay: 0.25,
            sweeper_reduction: 3.3,
            intel_reduction: 0.5,
            critical_chance: 0.14,
            critical_damage: 5.0,
            hp_damage: 50.0,
            org_damage: 0.5,
            air_laying: 0.025,
            air_sweeping: 0.025,
            air_laying_min: 0.001,
            air_sweeping_min: 0.001,
            dominance_planting: 0.2,
            dominance_sweeping: 0.2,
        }
    }
}
pub(crate) fn load_sections(sections: &HashMap<String, HashMap<String, String>>, r: &mut NavalMineRules) -> Result<(), DefinesError> {
    for (section, key, value) in [
        ("NNAVY", "NAVAL_MINES_IN_REGION_MAX", &mut r.capacity),
        ("NNAVY", "NAVAL_MINES_PLANTING_SPEED_MULT", &mut r.laying),
        ("NNAVY", "NAVAL_MINES_SWEEPING_SPEED_MULT", &mut r.sweeping),
        ("NNAVY", "NAVAL_MINES_DECAY_AT_PEACE_TIME", &mut r.peace_decay),
        ("NNAVY", "NAVAL_MINES_SWEEPERS_REDUCTION_ON_PENALTY_EFFECT", &mut r.sweeper_reduction),
        ("NNAVY", "NAVAL_MINES_INTEL_DIFF_FACTOR", &mut r.intel_reduction),
        ("NNAVY", "NAVAL_MINES_ACCIDENT_CRITICAL_HIT_CHANCES", &mut r.critical_chance),
        ("NNAVY", "NAVAL_MINES_ACCIDENT_CRITICAL_HIT_DAMAGE_SCALE", &mut r.critical_damage),
        ("NNAVY", "NAVAL_MINES_ACCIDENT_STRENGTH_LOSS", &mut r.hp_damage),
        ("NNAVY", "NAVAL_MINES_ACCIDENT_ORG_LOSS_FACTOR", &mut r.org_damage),
        ("NNAVY", "NAVAL_DOMINANCE_MINES_PLANTING_BONUS", &mut r.dominance_planting),
        ("NNAVY", "NAVAL_DOMINANCE_MINES_SWEEPING_BONUS", &mut r.dominance_sweeping),
        ("NAIR", "NAVAL_MINES_PLANTING_SPEED_MULT", &mut r.air_laying),
        ("NAIR", "NAVAL_MINES_SWEEPING_SPEED_MULT", &mut r.air_sweeping),
        ("NAIR", "NAVAL_MINES_PLANTING_SPEED_LOWER_BOUND", &mut r.air_laying_min),
        ("NAIR", "NAVAL_MINES_SWEEPING_SPEED_LOWER_BOUND", &mut r.air_sweeping_min),
    ] {
        if let Some(raw) = sections.get(section).and_then(|s| s.get(key)) {
            *value = raw
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v >= 0.0)
                .ok_or_else(|| DefinesError::from_args(format_args!("invalid {section}.{key}")))?;
        }
    }
    ensure!(r.capacity > 0.0, "invalid NNavy.NAVAL_MINES_IN_REGION_MAX");
    ensure!([r.peace_decay, r.intel_reduction, r.critical_chance].iter().all(|v| *v <= 1.0), "invalid mine probability/fraction");
    Ok(())
}

#[cfg(test)]
#[path = "defines_naval_mines_unit_tests.rs"]
mod tests;
