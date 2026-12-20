//! Native NNavy/NIntel search constants; composition is a user-selected policy.
use super::{DefinesError, Need};
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct NavalSearchRules {
    pub base: f64,
    pub radar: f64,
    pub navy: f64,
    pub air: f64,
    pub crypto: f64,
    pub navy_detection: f64,
    pub air_detection: f64,
    pub airwing_size: f64,
    pub minimum: f64,
    pub low: f64,
    pub medium: f64,
    pub visibility: f64,
    pub returning_visibility: f64,
    pub catching_speed: f64,
    pub fleeing_speed: f64,
    pub fleeing_enemy_spotting: f64,
    pub crypto_min: f64,
    pub crypto_max: f64,
    pub drop_hours: u64,
    pub surface_multiplier: f64,
    pub sub_multiplier: f64,
    pub sub_initial_base: f64,
    pub sub_initial_spotting: f64,
    pub sub_initial_speed: f64,
    pub sub_initial_power: f64,
    pub air_missions: Vec<f64>,
}
impl Default for NavalSearchRules {
    fn default() -> Self {
        Self {
            base: 1.0,
            radar: 5.0,
            navy: 10.0,
            air: 20.0,
            crypto: 10.0,
            navy_detection: 0.1,
            air_detection: 0.025,
            airwing_size: 100.0,
            minimum: 0.01,
            low: 10.0,
            medium: 70.0,
            visibility: 0.1,
            returning_visibility: 0.9,
            catching_speed: 0.2,
            fleeing_speed: 0.5,
            fleeing_enemy_spotting: 0.8,
            crypto_min: 5.0,
            crypto_max: 40.0,
            drop_hours: 4,
            surface_multiplier: 1.0,
            sub_multiplier: 1.0,
            sub_initial_base: 5.0,
            sub_initial_spotting: 0.5,
            sub_initial_speed: 2.0,
            sub_initial_power: 1.5,
            air_missions: vec![0.5, 0.25, 0.0, 0.0, 0.5, 0.0, 0.0, 0.25, 0.0, 0.0, 0.0, 0.0, 0.25, 0.5, 1.0, 1.5, 0.0, 0.0],
        }
    }
}
impl NavalSearchRules {
    /// User-selected continuous interpolation; native data supplies endpoints.
    pub fn crypto_fraction(&self, diff: f64) -> f64 {
        if !diff.is_finite() || diff.abs() <= self.crypto_min {
            return 0.0;
        }
        diff.signum() * ((diff.abs() - self.crypto_min) / (self.crypto_max - self.crypto_min)).clamp(0.0, 1.0)
    }
    /// User-selected visibility applied to the whole source sum, then the
    /// native signed speed adjustment and positive hourly minimum.
    /// Repair visibility is applied per physical ship by the caller before
    /// aggregation. Fleeing instead changes the enemy observer's spotting,
    /// and adds the native speed-difference reduction; it is not a repair flag.
    pub fn progress(
        &self,
        base: f64,
        visibility: f64,
        running_away: bool,
        sub: bool,
        own_speed: Option<f64>,
        target_speed: Option<f64>,
    ) -> f64 {
        let speed = match (own_speed, target_speed) {
            (Some(a), Some(b)) => {
                (a - b).max(0.0) * self.catching_speed - if running_away { (b - a).max(0.0) * self.fleeing_speed } else { 0.0 }
            }
            _ => 0.0,
        };
        (base
            * visibility
            * if running_away { self.fleeing_enemy_spotting } else { 1.0 }
            * if sub { self.sub_multiplier } else { self.surface_multiplier }
            + speed)
            .max(self.minimum)
    }
}
pub(crate) fn load_sections(sections: &HashMap<String, HashMap<String, String>>, r: &mut NavalSearchRules) -> Result<(), DefinesError> {
    if let Some(n) = sections.get("NNAVY") {
        for (key, field) in [
            ("BASE_SPOTTING", &mut r.base),
            ("BASE_SPOTTING_FROM_RADAR", &mut r.radar),
            ("BASE_SPOTTING_FROM_NAVY", &mut r.navy),
            ("BASE_SPOTTING_FROM_AIR", &mut r.air),
            ("BASE_SPOTTING_FROM_DECRYPTION", &mut r.crypto),
            ("NAVY_SPOTTER_DETECTION_FACTOR", &mut r.navy_detection),
            ("AIR_SPOTTER_DETECTION_FACTOR", &mut r.air_detection),
            ("AIR_SPOTTER_NORMALIZED_AIRWING_SIZE", &mut r.airwing_size),
            ("MIN_SPOTTING_PROGRESS", &mut r.minimum),
            ("SPOTTING_MISSION_DETECTION_THRESHOLD_LOW", &mut r.low),
            ("SPOTTING_MISSION_DETECTION_THRESHOLD_MEDIUM", &mut r.medium),
            ("VISIBILITY_MULTIPLIER_FOR_SPOTTING", &mut r.visibility),
            ("NAVY_VISIBILITY_BONUS_ON_RETURN_FOR_REPAIR", &mut r.returning_visibility),
            ("SPOTTING_SPEED_MULT_FOR_CATCHING_UP", &mut r.catching_speed),
            ("SPOTTING_SPEED_MULT_FOR_RUNNING_AWAY", &mut r.fleeing_speed),
            ("SPOTTING_ENEMY_SPOTTING_MULTIPLIER_FOR_RUNNING_AWAY", &mut r.fleeing_enemy_spotting),
            ("SPOTTING_MULTIPLIER_FOR_SURFACE", &mut r.surface_multiplier),
            ("SPOTTING_MULTIPLIER_FOR_SUB", &mut r.sub_multiplier),
            ("SUB_DETECTION_CHANCE_BASE", &mut r.sub_initial_base),
            ("SUB_DETECTION_CHANCE_BASE_SPOTTING_EFFECT", &mut r.sub_initial_spotting),
            ("SUB_DETECTION_CHANCE_SPOTTING_SPEED_EFFECT", &mut r.sub_initial_speed),
            ("SUB_DETECTION_CHANCE_BASE_SPOTTING_POW_EFFECT", &mut r.sub_initial_power),
        ] {
            if let Some(raw) = n.get(key) {
                *field = raw
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .ok_or_else(|| DefinesError::from_args(format_args!("invalid NNavy.{key}")))?;
            }
        }
        if let Some(raw) = n.get("AIR_MISSION_SPOTTING_FACTORS") {
            r.air_missions = raw
                .split(',')
                .map(|v| {
                    v.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0).need("invalid NNavy.AIR_MISSION_SPOTTING_FACTORS")
                })
                .collect::<Result<_, _>>()?;
            ensure!(r.air_missions.len() >= 16, "incomplete NNavy.AIR_MISSION_SPOTTING_FACTORS");
        }
    }
    if let Some(n) = sections.get("NINTEL") {
        for (key, field) in [
            ("NAVY_INTEL_BASE_SPOTTING_BONUS_MIN_INTEL_FOR_BONUS", &mut r.crypto_min),
            ("NAVY_INTEL_BASE_SPOTTING_BONUS_MAX_INTEL_FOR_BONUS", &mut r.crypto_max),
        ] {
            if let Some(raw) = n.get(key) {
                *field = raw
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .ok_or_else(|| DefinesError::from_args(format_args!("invalid NIntel.{key}")))?;
            }
        }
    }
    if let Some(raw) = sections.get("NMILITARY").and_then(|n| n.get("SPOTTING_QUALITY_DROP_HOURS")) {
        r.drop_hours = raw.trim().parse().need("invalid NMilitary.SPOTTING_QUALITY_DROP_HOURS")?;
    }
    ensure!(
        r.airwing_size > 0.0 && r.minimum > 0.0 && r.low < r.medium && r.medium < 100.0 && r.crypto_min < r.crypto_max && r.drop_hours > 0,
        "invalid naval search endpoints"
    );
    Ok(())
}

#[cfg(test)]
#[path = "defines_naval_search_unit_tests.rs"]
mod tests;
