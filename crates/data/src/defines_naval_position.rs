//! Naval positioning inputs and endpoint effects. Native comments specify the
//! detection, size and joining terms. The official 2026 anniversary announcement
//! identifies the reveal endpoint as a submarine visibility penalty. Carrier
//! force comparison remains unresolved: loading its endpoints is not live combat
//! support. Endpoint interpolation follows their percentage scale.
use super::{DefinesError, Need};
use aoww_types::cast;
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct NavalPositionRules {
    pub base: f32,
    pub detection_factor: f32,
    pub detection_cap: f32,
    pub size_factor: f32,
    pub size_cap: f32,
    pub minimum_size: u32,
    pub carrier_factor: f32,
    pub carrier_cap: f32,
    pub carrier_planes: f32,
    pub join_factor: f32,
    pub join_cap: f32,
    pub join_decay: f32,
    pub damage_penalty: f32,
    pub screen_penalty: f32,
    pub aa_penalty: f32,
    pub sub_reveal: f32,
}
impl Default for NavalPositionRules {
    fn default() -> Self {
        Self {
            base: 1.0,
            detection_factor: 0.01,
            detection_cap: 0.25,
            size_factor: 0.25,
            size_cap: 0.75,
            minimum_size: 4,
            carrier_factor: 0.2,
            carrier_cap: 0.2,
            carrier_planes: 50.0,
            join_factor: 0.01,
            join_cap: 0.25,
            join_decay: 0.05,
            damage_penalty: 0.5,
            screen_penalty: 0.5,
            aa_penalty: 0.7,
            sub_reveal: 1.0,
        }
    }
}

/// Actual current combat-side data; carrier strength must come from owned
/// aircraft on participating decks, never hull deck capacity or fleet counts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PositioningSide {
    pub ships: u32,
    pub surface_detection: f32,
    pub joining_penalty: f32,
    /// Carrier air strength: ready deck planes, each carrier weighted by
    /// min(1, planes / carrier_planes).
    pub carrier_strength: f32,
    pub bonus: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PositioningEffects {
    pub positioning: f32,
    pub damage: f32,
    pub screening: f32,
    pub anti_air: f32,
    pub submarine_visibility: f32,
}

impl PositioningEffects {
    pub const FULL: Self = Self { positioning: 1.0, damage: 1.0, screening: 1.0, anti_air: 1.0, submarine_visibility: 1.0 };
}

impl NavalPositionRules {
    /// Persist proportions at one million units per 100%. Each native define is
    /// rounded once to the nearest unit (maximum absolute error 0.0000005);
    /// subsequent arrival accumulation and hourly decay are integer operations.
    pub fn joining_work(&self, previous: u32, hours: u32, arrivals: u32) -> u32 {
        let units = |value: f32| cast::f64_to_u64((value as f64 * 1_000_000.0).round().clamp(0.0, u32::MAX as f64));
        let decay = units(self.join_decay).saturating_mul(hours as u64);
        let added = units(self.join_factor).saturating_mul(arrivals as u64);
        aoww_types::cast::to_u32((previous as u64).saturating_sub(decay).saturating_add(added).min(units(self.join_cap)))
    }

    pub fn effects(&self, own: PositioningSide, enemy: PositioningSide) -> PositioningEffects {
        let detection = ((own.surface_detection - enemy.surface_detection).max(0.0) * self.detection_factor).min(self.detection_cap);
        let size = if own.ships >= self.minimum_size {
            ((own.ships as f32 / enemy.ships.max(1) as f32 - 1.0).max(0.0) * self.size_factor).min(self.size_cap)
        } else {
            0.0
        };
        // Engine rule (docs/navy.md#carrier-positioning): the weaker carrier air
        // force loses carrier_factor x (enemy / own - 1), at most carrier_cap;
        // with no carrier air of its own against some, the whole cap.
        let carrier = if enemy.carrier_strength <= 0.0 || enemy.carrier_strength <= own.carrier_strength {
            0.0
        } else if own.carrier_strength <= 0.0 {
            self.carrier_cap
        } else {
            ((enemy.carrier_strength / own.carrier_strength - 1.0) * self.carrier_factor).min(self.carrier_cap)
        };
        let positioning = (self.base + detection + own.bonus - size - carrier - own.joining_penalty.min(self.join_cap)).clamp(0.0, 1.0);
        let missing = 1.0 - positioning;
        PositioningEffects {
            positioning,
            damage: 1.0 - missing * self.damage_penalty,
            screening: 1.0 - missing * self.screen_penalty,
            anti_air: 1.0 - missing * self.aa_penalty,
            // Paradox's 2026 anniversary notes explicitly call this a +100%
            // submarine VISIBILITY penalty. It changes the stealth denominator,
            // not the final reveal probability.
            submarine_visibility: 1.0 + missing * self.sub_reveal,
        }
    }
}

pub(crate) fn load_sections(sections: &HashMap<String, HashMap<String, String>>, r: &mut NavalPositionRules) -> Result<(), DefinesError> {
    for (section, key, value) in [
        ("NNAVY", "BASE_POSITIONING", &mut r.base),
        ("NNAVY", "RELATIVE_SURFACE_DETECTION_TO_POSITIONING_FACTOR", &mut r.detection_factor),
        ("NNAVY", "MAX_POSITIONING_BONUS_FROM_SURFACE_DETECTION", &mut r.detection_cap),
        ("NNAVY", "HIGHER_SHIP_RATIO_POSITIONING_PENALTY_FACTOR", &mut r.size_factor),
        ("NNAVY", "MAX_POSITIONING_PENALTY_FROM_HIGHER_SHIP_RATIO", &mut r.size_cap),
        ("NNAVY", "HIGHER_CARRIER_RATIO_POSITIONING_PENALTY_FACTOR", &mut r.carrier_factor),
        ("NNAVY", "MAX_CARRIER_RATIO_POSITIONING_PENALTY_FACTOR", &mut r.carrier_cap),
        ("NAIR", "CARRIER_PLANES_AMOUNT_FOR_POSITIONING", &mut r.carrier_planes),
        ("NNAVY", "POSITIONING_PENALTY_FOR_SHIPS_JOINED_COMBAT_AFTER_IT_STARTS", &mut r.join_factor),
        ("NNAVY", "MAX_POSITIONING_PENALTY_FOR_NEWLY_JOINED_SHIPS", &mut r.join_cap),
        ("NNAVY", "POSITIONING_PENALTY_HOURLY_DECAY_FOR_NEWLY_JOINED_SHIPS", &mut r.join_decay),
        ("NNAVY", "DAMAGE_PENALTY_ON_MINIMUM_POSITIONING", &mut r.damage_penalty),
        ("NNAVY", "SCREENING_EFFICIENCY_PENALTY_ON_MINIMUM_POSITIONING", &mut r.screen_penalty),
        ("NNAVY", "AA_EFFICIENCY_PENALTY_ON_MINIMUM_POSITIONING", &mut r.aa_penalty),
        ("NNAVY", "SUBMARINE_REVEAL_ON_MINIMUM_POSITIONING", &mut r.sub_reveal),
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
    if let Some(raw) = sections.get("NNAVY").and_then(|s| s.get("MIN_SHIPS_FOR_HIGHER_SHIP_RATIO_PENALTY")) {
        r.minimum_size = raw.trim().parse().need("invalid NNavy.MIN_SHIPS_FOR_HIGHER_SHIP_RATIO_PENALTY")?;
    }
    ensure!(r.carrier_planes > 0.0, "invalid NAir.CARRIER_PLANES_AMOUNT_FOR_POSITIONING");
    ensure!([r.damage_penalty, r.screen_penalty, r.aa_penalty].iter().all(|v| *v <= 1.0), "invalid naval positioning penalties");
    Ok(())
}

#[cfg(test)]
#[path = "defines_naval_position_unit_tests.rs"]
mod tests;
