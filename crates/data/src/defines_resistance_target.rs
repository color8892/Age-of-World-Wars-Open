//! Resistance target floor and compliance term. Engine rule:
//! docs/country.md#compliance-resistance-rule.
use super::DefinesError;
use aoww_types::cast;
use std::collections::HashMap;

/// Hundredths of a percentage point per unit of the `_raw` define fields (script-number scale).
const RAW_PER_HUNDREDTH: i64 = 1_000;

/// A define as a script number (five decimal places), rounded to the nearest unit.
pub(super) fn read_raw(section: &HashMap<String, String>, key: &str, fallback: i64) -> Result<i64, DefinesError> {
    if !section.contains_key(key) {
        return Ok(fallback);
    }
    let value = super::get_f(section, key).ok_or_else(|| DefinesError::from_args(format_args!("invalid NResistance.{key}")))?;
    let scaled = (value * 100_000.0).round();
    ensure!(scaled.is_finite() && scaled.abs() < 9.0e18, "invalid NResistance.{key}");
    Ok(cast::f64_to_i64(scaled))
}

/// Resistance target in hundredths of a percentage point. `pre` is the target before
/// compliance and `compliance` the state's compliance, both in hundredths; `cap_raw` (a
/// percentage) and `coefficient_raw` (points of target per point of compliance) are the
/// `_raw` defines. The positive floor applies first, then `compliance × coefficient` is added,
/// truncated toward zero to a hundredth (the one rounding step), and the result is kept in
/// 0–100 %. `None` on overflow.
pub fn finish(pre: i64, compliance: i64, cap_raw: i64, coefficient_raw: i64) -> Option<i64> {
    let cap = cap_raw / RAW_PER_HUNDREDTH;
    let pre = if cap > 0 { pre.max(cap) } else { pre };
    let term = compliance.checked_mul(coefficient_raw)? / 100_000;
    Some(pre.checked_add(term)?.clamp(0, 10_000))
}

#[cfg(test)]
#[path = "defines_resistance_target_unit_tests.rs"]
mod tests;
