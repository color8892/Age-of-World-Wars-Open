//! Air-wing naming, reinforcement filter policies, and split share math.

use crate::SortieBatch;
use aoww_save::{Bin, Saveable};
use std::collections::BTreeMap;

/// Four native wing reinforcement priority rules.
pub const AIR_REINFORCEMENT_RULES: [(&str, u8); 4] = [("reserve", 0), ("regular", 1), ("elite", 2), ("specialized", 3)];

/// Explicit user-assigned label following a live wing id.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AirWingName {
    pub wing: u32,
    pub name: String,
}

impl Saveable for AirWingName {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

/// Non-default reinforcement priority and specialized model whitelist for a wing.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AirReinforcement {
    pub wing: u32,
    pub rule: u8,
    pub models: Vec<Option<u32>>,
}

impl Saveable for AirReinforcement {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

/// Conserve proportional integer share `(value * part) / total` when splitting a wing.
pub fn proportional_share(value: u64, part: u32, total: u32) -> u64 {
    if total == 0 {
        return 0;
    }
    aoww_save::cast::to_u64((u128::from(value) * u128::from(part)) / u128::from(total))
}

/// Validate sortedness and non-blank identities of saved wing name rows.
pub fn air_wing_name_rows_valid(rows: &[AirWingName], single_live_wing: impl Fn(u32) -> bool) -> bool {
    rows.is_sorted_by(|a, b| a.wing < b.wing) && rows.iter().all(|r| r.wing != 0 && !r.name.trim().is_empty() && single_live_wing(r.wing))
}

/// Recovery curve after a wing region change, linear across `hours` from `1 - penalty`.
pub fn region_recovery_hours_for_gain(penalty: f32, gain: f32, hours: u64) -> f64 {
    let start = 1.0_f64 - penalty as f64;
    (start + gain as f64 * (hours as f64 / 24.0)).clamp(start, 1.0)
}

/// Homogeneous air subtype identifier when all profile types agree on one known role.
pub fn air_region_recovery_subtype(profile_batches: impl IntoIterator<Item = (Vec<String>, u32)>, wing_count: u32) -> Option<&'static str> {
    let mut subtype = None;
    let mut count = 0u64;
    for (types, n) in profile_batches.into_iter().filter(|(_, n)| *n > 0) {
        let mut batch_type = None;
        for kind in types {
            let current = match kind.as_str() {
                "fighter" => "fighter",
                "cas" => "cas",
                "naval_bomber" => "naval_bomber",
                "tactical_bomber" => "tactical_bomber",
                "strategic_bomber" => "strategic_bomber",
                _ => return None,
            };
            if batch_type.is_some_and(|old| old != current) {
                return None;
            }
            batch_type = Some(current);
        }
        let current = batch_type?;
        if subtype.is_some_and(|old| old != current) {
            return None;
        }
        subtype = Some(current);
        count += n as u64;
    }
    if count == 0 || count != wing_count as u64 {
        return None;
    }
    subtype
}

/// Strategic bomber damage multiplier left after a country's static defence bonus.
pub fn bomber_defence_scale(air_strategic_bomber_defence: f32) -> f64 {
    (1.0 - f64::from(air_strategic_bomber_defence)).max(0.0)
}

/// Compute anonymous and per-donor fractional provenance for flown model batches.
pub fn origin_flight_shares(
    wing_origins: &[(u32, u16, u32)],
    held_for_model: impl Fn(u32) -> u32,
    batches: &[(Option<u32>, u32)],
) -> (f64, Vec<(u16, f64)>) {
    let mut anonymous = 0.0;
    let mut donors = BTreeMap::<u16, f64>::new();
    for &(model, flown) in batches {
        let Some(model) = model else {
            anonymous += flown as f64;
            continue;
        };
        let held = held_for_model(model);
        if held == 0 {
            continue;
        }
        for &(_, sender, count) in wing_origins.iter().filter(|&&(id, _, _)| id == model) {
            *donors.entry(sender).or_default() += flown as f64 * count as f64 / held as f64;
        }
    }
    (anonymous, donors.into_iter().collect())
}

/// Filter sortie batches by reachability and reapportion `sorties` via largest remainder.
pub fn rebalance_filtered_sortie_batches(
    mut batches: Vec<SortieBatch>,
    sorties: u32,
    mut batch_allowed: impl FnMut(Option<u32>) -> bool,
) -> Vec<SortieBatch> {
    batches.retain(|b| batch_allowed(b.model));
    let physical: u64 = batches.iter().map(|b| b.planes as u64).sum();
    if physical == 0 {
        return Vec::new();
    }
    let target = (sorties as u64).min(physical);
    let mut remainders = Vec::new();
    let mut assigned = 0u64;
    for (i, b) in batches.iter_mut().enumerate() {
        let numerator = u64::from(b.planes) * target;
        b.planes = aoww_save::cast::to_u32(numerator / physical);
        assigned += u64::from(b.planes);
        remainders.push((numerator % physical, b.model.unwrap_or(u32::MAX), i));
    }
    remainders.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    for &(_, _, i) in remainders.iter().take(aoww_save::cast::to_usize(target - assigned)) {
        if let Some(batch) = batches.get_mut(i) {
            batch.planes += 1;
        }
    }
    batches.retain(|b| b.planes > 0);
    batches
}

#[cfg(test)]
#[path = "wing_policy_unit_tests.rs"]
mod tests;
