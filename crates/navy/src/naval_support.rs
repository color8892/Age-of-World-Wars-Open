//! Support-ship effects, crew cohorts, and conserved micro-wear runtime.

use crate::save::serde_saveable;

/// Static modifier effects granted to ships backed by naval support vessels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NavalSupportEffects {
    pub general_ratio: f64,
    pub repair_ratio: f64,
    pub organisation: f64,
    pub range: f64,
    pub morale: f64,
    pub critical_effect: f64,
    pub recovery_chance: f64,
    pub attrition: f64,
}

/// Conserved fractional HP and organisation wear carry for a ship.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ShipWearCarry {
    pub ship: u64,
    pub hp_micro: u64,
    pub org_micro: u64,
}

/// Funded physical support-ship crew cohort.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SupportCrew {
    pub ship: u64,
    pub owner: u16,
    pub required: u32,
    pub staffed: u32,
    pub pending_owner: Option<u16>,
}

/// Saved support-ship crews, natural-wear carry, and transient pending exposure.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NavalSupportRuntime {
    pub last_hour: Option<u64>,
    pub wear: Vec<ShipWearCarry>,
    pub crews: Vec<SupportCrew>,
    #[serde(skip)]
    pub pending_start: Option<u64>,
    #[serde(skip)]
    pub pending: Vec<NavalWearExposure>,
}

/// Hourly HP/org attrition rate snapshot frozen at an interval start.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NavalWearExposure {
    pub ship: u64,
    pub owner: u16,
    pub hp_per_hour_micro: u64,
    pub org_per_hour_micro: u64,
}

serde_saveable!(ShipWearCarry, SupportCrew, NavalSupportRuntime);

impl NavalSupportRuntime {
    /// Accumulate frozen hourly wear across `elapsed` hours for one ship, updating
    /// fractional carry in-place and returning whole HP and milli-org deltas.
    pub fn accumulate_wear(&mut self, exposure: &NavalWearExposure, elapsed: u64) -> (f32, f32) {
        let i = match self.wear.binary_search_by_key(&exposure.ship, |r| r.ship) {
            Ok(i) => i,
            Err(i) => {
                self.wear.insert(i, ShipWearCarry { ship: exposure.ship, ..Default::default() });
                i
            }
        };
        let Some(row) = self.wear.get_mut(i) else {
            return (0.0, 0.0);
        };
        let hp = row.hp_micro.saturating_add(exposure.hp_per_hour_micro.saturating_mul(elapsed));
        let org = row.org_micro.saturating_add(exposure.org_per_hour_micro.saturating_mul(elapsed));
        row.hp_micro = hp % 1_000_000;
        row.org_micro = org % 1000;
        let hp_loss = (hp / 1_000_000) as f32;
        let org_loss = (org / 1000) as f32 / 1000.0;
        (hp_loss, org_loss)
    }
}
