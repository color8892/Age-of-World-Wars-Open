//! Native shore firepower coefficients. Official Naval missions, revision
//! 101350, specifies percentage-point multiplication; the legacy Lua comment
//! describing division conflicts with that rule and the 1.17 balance notes.
use super::DefinesError;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
pub struct ShoreBombardmentRules {
    pub cap: f64,
    pub heavy_percent: f64,
    pub light_percent: f64,
}
impl Default for ShoreBombardmentRules {
    fn default() -> Self {
        Self { cap: 0.33, heavy_percent: 0.05, light_percent: 0.025 }
    }
}
impl ShoreBombardmentRules {
    /// Uncapped physical source. Cap only after all neighboring ships have
    /// contributed; surface screens with guns contribute too.
    pub fn power(&self, heavy: f32, light: f32) -> Option<f64> {
        if !heavy.is_finite() || !light.is_finite() {
            return None;
        }
        let power = (heavy.max(0.0) as f64 * self.heavy_percent + light.max(0.0) as f64 * self.light_percent) / 100.0;
        power.is_finite().then_some(power)
    }
}
pub(crate) fn load_sections(
    sections: &HashMap<String, HashMap<String, String>>,
    r: &mut ShoreBombardmentRules,
) -> Result<(), DefinesError> {
    let Some(section) = sections.get("NNAVY") else {
        return Ok(());
    };
    for (key, value) in [
        ("SHORE_BOMBARDMENT_CAP", &mut r.cap),
        ("HEAVY_GUN_ATTACK_TO_SHORE_BOMBARDMENT", &mut r.heavy_percent),
        ("LIGHT_GUN_ATTACK_TO_SHORE_BOMBARDMENT", &mut r.light_percent),
    ] {
        if let Some(raw) = section.get(key) {
            *value = raw
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite() && *n >= 0.0)
                .ok_or_else(|| DefinesError::from_args(format_args!("invalid NNavy.{key}")))?;
        }
    }
    ensure!(r.cap <= 1.0, "NNavy.SHORE_BOMBARDMENT_CAP must be a fraction in 0..1");
    Ok(())
}

#[cfg(test)]
#[path = "defines_naval_shore_unit_tests.rs"]
mod tests;
