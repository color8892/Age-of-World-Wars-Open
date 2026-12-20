//! Native army-HQ deployment delays, communications curves and requisition limits.
use super::{DefinesError, Need};
use aoww_types::cast;
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct ArmyHqRules {
    pub deploy_days: f64,
    pub deploy_min_days: f64,
    pub redeploy_days: f64,
    pub withdraw_days: f64,
    pub withdraw_min_days: f64,
    pub reference_manpower: f64,
    pub manpower_exponent: f64,
    pub comms_max_distance: u32,
    pub planning_cap: Vec<f64>,
    pub planning_speed: Vec<f64>,
    pub leader_mod: Vec<f64>,
    pub ability: Vec<f64>,
    pub no_hq_planning_cap: f64,
    pub no_hq_planning_speed: f64,
    pub no_hq_leader_mod: f64,
    pub no_hq_ability: f64,
    pub rank_exp_level_factor: f64,
    pub requisition_min_remaining: f64,
    pub line_width: usize,
    pub line_height: usize,
    pub support_width: usize,
    pub support_height: usize,
}
impl Default for ArmyHqRules {
    fn default() -> Self {
        Self {
            deploy_days: 3.0,
            deploy_min_days: 1.0,
            redeploy_days: 15.0,
            withdraw_days: 3.0,
            withdraw_min_days: 1.0,
            reference_manpower: 2000.0,
            manpower_exponent: 1.4,
            comms_max_distance: 4,
            planning_cap: vec![1.0, 0.95, 0.9, 0.85, 0.8],
            planning_speed: vec![1.0, 0.95, 0.9, 0.85, 0.8],
            leader_mod: vec![1.06, 1.04, 1.02, 1.01, 1.0],
            ability: vec![1.06, 1.04, 1.02, 1.01, 1.0],
            no_hq_planning_cap: 0.8,
            no_hq_planning_speed: 0.8,
            no_hq_leader_mod: 1.0,
            no_hq_ability: 1.0,
            rank_exp_level_factor: 0.5,
            requisition_min_remaining: 0.1,
            line_width: 1,
            line_height: 4,
            support_width: 1,
            support_height: 4,
        }
    }
}
impl ArmyHqRules {
    /// Delays use the published manpower reference and exponent. Round upward
    /// to the next simulation hour rather than dropping a positive cooldown.
    pub fn cooldown_hours(&self, manpower: i64, withdraw: bool) -> u64 {
        let (base, minimum) =
            if withdraw { (self.withdraw_days, self.withdraw_min_days) } else { (self.deploy_days, self.deploy_min_days) };
        if base == 0.0 {
            return 0;
        }
        cast::f64_to_u64(
            (base * (manpower.max(0) as f64 / self.reference_manpower).powf(self.manpower_exponent))
                .max(minimum)
                .mul_add(24.0, 0.0)
                .ceil()
                .clamp(0.0, u64::MAX as f64),
        )
    }
    pub fn communications(&self, curve: &[f64], distance: Option<u32>, missing: f64) -> f64 {
        // Distances past the curve use its last entry. An empty curve now yields `missing`
        // instead of panicking on `curve.len() - 1`.
        distance.and_then(|d| curve.get(d.min(self.comms_max_distance) as usize).or(curve.last()).copied()).unwrap_or(missing)
    }
}

pub(crate) fn load_sections(sections: &HashMap<String, HashMap<String, String>>, r: &mut ArmyHqRules) -> Result<(), DefinesError> {
    let Some(m) = sections.get("NMILITARY") else { return Ok(()) };
    for (key, field) in [
        ("UNIT_LEADER_MODIFIER_COOLDOWN_ON_DEPLOY", &mut r.deploy_days),
        ("UNIT_LEADER_MODIFIER_COOLDOWN_ON_DEPLOY_MIN", &mut r.deploy_min_days),
        ("UNIT_LEADER_MODIFIER_COOLDOWN_ON_REDEPLOY", &mut r.redeploy_days),
        ("UNIT_LEADER_MODIFIER_COOLDOWN_ON_WITHDRAW", &mut r.withdraw_days),
        ("UNIT_LEADER_MODIFIER_COOLDOWN_ON_WITHDRAW_MIN", &mut r.withdraw_min_days),
        ("UNIT_LEADER_MODIFIER_COOLDOWN_REFERENCE_MANPOWER", &mut r.reference_manpower),
        ("UNIT_LEADER_MODIFIER_COOLDOWN_MANPOWER_EXPONENT", &mut r.manpower_exponent),
        ("PLANNING_CAP_NO_HQ_SCALING", &mut r.no_hq_planning_cap),
        ("PLANNING_SPEED_NO_HQ_SCALING", &mut r.no_hq_planning_speed),
        ("LEADER_MOD_NO_HQ_SCALING", &mut r.no_hq_leader_mod),
        ("ABILITY_NO_HQ_SCALING", &mut r.no_hq_ability),
        ("GENERAL_RANK_TO_ARMY_HQ_EXP_LEVEL_FACTOR", &mut r.rank_exp_level_factor),
    ] {
        if let Some(raw) = m.get(key) {
            *field = raw
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v >= 0.0)
                .ok_or_else(|| DefinesError::from_args(format_args!("invalid NMilitary.{key}")))?;
        }
    }
    if let Some(raw) = m.get("ARMY_HQ_REQUISITION_MINIMUM_REMAINING_PERCENTAGE") {
        r.requisition_min_remaining =
            raw.parse::<f64>().ok().filter(|v| v.is_finite() && (0.0..=100.0).contains(v)).need("invalid HQ requisition percentage")?
                / 100.0;
    }
    if let Some(raw) = m.get("COMMS_MAX_DISTANCE") {
        r.comms_max_distance = raw.parse().need("invalid HQ communications distance")?;
    }
    for (key, field) in [
        ("MAX_HQ_BATTALION_WIDTH", &mut r.line_width),
        ("MAX_HQ_BATTALION_HEIGHT", &mut r.line_height),
        ("MAX_HQ_SUPPORT_WIDTH", &mut r.support_width),
        ("MAX_HQ_SUPPORT_HEIGHT", &mut r.support_height),
    ] {
        if let Some(raw) = m.get(key) {
            *field = raw.parse().need("invalid HQ template dimension")?;
        }
    }
    for (key, curve) in [
        ("PLANNING_CAP_COMMS_SCALING", &mut r.planning_cap),
        ("PLANNING_SPEED_COMMS_SCALING", &mut r.planning_speed),
        ("LEADER_MOD_COMMS_SCALING", &mut r.leader_mod),
        ("ABILITY_COMMS_SCALING", &mut r.ability),
    ] {
        if let Some(raw) = m.get(key) {
            *curve = raw
                .split(',')
                .map(|v| {
                    v.trim()
                        .parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite() && *v >= 0.0)
                        .ok_or_else(|| DefinesError::from_args(format_args!("invalid NMilitary.{key}")))
                })
                .collect::<Result<_, _>>()?;
        }
        ensure!(!curve.is_empty(), "empty HQ communications curve");
    }
    ensure!(
        r.reference_manpower > 0.0
            && r.manpower_exponent > 0.0
            && r.line_width > 0
            && r.line_height > 0
            && r.support_width > 0
            && r.support_height > 0,
        "invalid HQ scaling or dimensions"
    );
    Ok(())
}

#[cfg(test)]
#[path = "defines_army_hq_unit_tests.rs"]
mod tests;
