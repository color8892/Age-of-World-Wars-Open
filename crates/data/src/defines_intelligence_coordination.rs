//! Native costs/thresholds only. Appointment authority and rounding are engine rules.
use super::{DefinesError, Need};
use aoww_types::cast;
use aoww_types::slice::Pairs;
use std::collections::HashMap;
#[derive(Clone, Debug, PartialEq)]
pub struct SpymasterRules {
    pub min_upgrades: u32,
    pub cooldown_days: u32,
    pub pp_cost: i32,
    pub initiative_cost: f64,
    pub member_slots: Vec<(f64, u32)>,
}
pub(super) fn from_sections(sections: &HashMap<String, HashMap<String, String>>) -> Result<Option<SpymasterRules>, DefinesError> {
    let (Some(o), Some(d)) = (sections.get("NOPERATIVES"), sections.get("NDIPLOMACY")) else {
        return Ok(None);
    };
    let number = |map: &HashMap<String, String>, key: &str| -> Result<Option<f64>, DefinesError> {
        let Some(raw) = map.get(key) else {
            return Ok(None);
        };
        let value = raw
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v >= 0.0)
            .ok_or_else(|| DefinesError::from_args(format_args!("invalid spymaster define {key}")))?;
        Ok(Some(value))
    };
    let integer = |map: &HashMap<String, String>, key: &str| -> Result<Option<u32>, DefinesError> {
        let Some(v) = number(map, key)? else {
            return Ok(None);
        };
        ensure!(v.fract() == 0.0 && v <= u32::MAX as f64, "invalid integer spymaster define {key}");
        Ok(Some(cast::f64_to_u32(v)))
    };
    let (Some(min_upgrades), Some(cooldown_days), Some(pp)) = (
        integer(o, "BECOME_SPYMASTER_MIN_UPGRADES")?,
        integer(d, "ASSUME_FACTION_SPYMASTER_COOLDOWN_DAYS")?,
        integer(o, "BECOME_SPYMASTER_PP_COST")?,
    ) else {
        return Ok(None);
    };
    ensure!(pp <= i32::MAX as u32 / 100, "spymaster PP cost too large");
    let Some(initiative_cost) = number(o, "BECOME_SPYMASTER_FI_COST")? else {
        return Ok(None);
    };
    let Some(raw) = o.get("OPERATIVE_SLOTS_FROM_FACTION_MEMBERS_FOR_SPY_MASTER") else {
        return Ok(None);
    };
    let values = raw
        .split(',')
        .map(|v| v.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0).need("invalid spymaster slot table"))
        .collect::<Result<Vec<f64>, _>>()?;
    ensure!(!values.is_empty() && values.len().is_multiple_of(2), "invalid spymaster slot pairs");
    let mut member_slots = Vec::with_capacity(values.len() / 2);
    for p in values.as_chunks::<2>().0 {
        ensure!(p[1].fract() == 0.0 && p[1] <= u32::MAX as f64, "invalid slot factory threshold");
        member_slots.push((p[0], cast::f64_to_u32(p[1])));
    }
    ensure!(
        member_slots.first().is_some_and(|first| first.1 == 0) && !member_slots.pairs().any(|w| w[0].1 >= w[1].1),
        "unordered spymaster thresholds"
    );
    Ok(Some(SpymasterRules { min_upgrades, cooldown_days, pp_cost: aoww_types::cast::to_i32(pp) * 100, initiative_cost, member_slots }))
}

#[cfg(test)]
#[path = "defines_intelligence_coordination_unit_tests.rs"]
mod tests;
