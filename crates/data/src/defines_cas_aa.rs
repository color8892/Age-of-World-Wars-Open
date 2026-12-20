//! CAS damage reduction from enemy anti-air, an engine rule (docs/air.md#cas-aa-curve).
//!
//! A saturating curve: `clamp(factor × defense × AA^p / (AA^p + steepness), 0, cap)` with
//! `p = CAS_AA_CURVE_EXPONENT`. The other parameters are defines: `ENEMY_AIR_SUPERIORITY_DEFENSE`
//! and `_STEEPNESS` set the shape, the CAS reduction factor and cap scale and bound it. Loss
//! sampling and hourly cadence are separate.
use super::Defines;
use aoww_types::cast;

/// Exponent of the anti-air term: below the half-point the reduction grows faster than
/// linearly, then it saturates. The developer's published comparison chart uses 1.5.
pub const CAS_AA_CURVE_EXPONENT: f64 = 1.5;

fn reduction(aa: f64, defense: f64, steepness: f64, factor: f64, cap: f64) -> f64 {
    if aa.is_nan() || aa <= 0.0 {
        return 0.0;
    }
    let power = aa.powf(CAS_AA_CURVE_EXPONENT);
    let denominator = power + steepness;
    if denominator.is_nan() || denominator <= 0.0 {
        return 0.0;
    }
    (factor * defense * power / denominator).min(cap).max(0.0)
}

impl Defines {
    /// The share of CAS damage that enemy anti-air removes. It does not depend on the
    /// shoot-down chance (`cas_aa_target_chance`).
    pub fn cas_aa_damage_reduction(&self, aa: f32) -> f32 {
        if !aa.is_finite() || aa <= 0.0 {
            return 0.0;
        }
        cast::f64_to_f32(reduction(
            aa as f64,
            self.air_superiority_defense as f64,
            self.air_superiority_defense_steepness as f64,
            self.bombing.cas_aa_reduction_factor as f64,
            self.bombing.cas_aa_max_reduction as f64,
        ))
    }
}
#[cfg(test)]
#[path = "defines_cas_aa_unit_tests.rs"]
mod tests;
