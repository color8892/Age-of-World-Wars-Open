//! Pure naval invasion plan, sailing, and landing progress models, independent of `World`.

use aoww_data::defines::Defines;
use aoww_data::modifiers::CountryMods;
use aoww_save::{Bin, Saveable};
use aoww_types::cast::{f64_to_f32, f64_to_u32, f64_to_u64};

/// A naval invasion plan: divisions that will sail to `target` after the preparation.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NavalInvasion {
    pub id: u32,
    pub owner: u16,
    pub target: u32,
    pub divisions: Vec<u32>,
    /// Preparation days still to go; the plan can be launched at 0.
    pub days_left: u16,
    /// Completed preparation work in thousandths of one unmodified day (v137).
    /// The displayed remaining days are derived from this and the live modifiers.
    pub preparation_work: u64,
}

/// A division at sea: it lands on `target` on `arrive_day`, using `convoys` meanwhile.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Sailing {
    pub division: u32,
    pub owner: u16,
    pub target: u32,
    pub arrive_day: u32,
    pub convoys: u32,
}

/// A division that landed from the sea at `land_hour` (hours of the game) and is still invading.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Landing {
    pub division: u32,
    pub land_hour: u32,
    /// Every non-support battalion is a marine one: no landing penalty.
    pub marines: bool,
    /// Integrated movement work and its last settled hour.
    pub clock: LandingClock,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LandingClock {
    pub last_hour: u32,
    /// Millionths of a movement-cost point, independent of subsequent speed modifiers.
    pub work: u64,
}

macro_rules! impl_serde_saveable {
    ($($t:ty),+ $(,)?) => {
        $(impl Saveable for $t {
            fn state(&mut self, b: &mut Bin) {
                b.serde_inline(self)
            }
        })+
    };
}

impl_serde_saveable!(LandingClock, Landing, NavalInvasion, Sailing);

impl Landing {
    pub fn new(division: u32, land_hour: u32, marines: bool) -> Self {
        Self { division, land_hour, marines, clock: LandingClock { last_hour: land_hour, work: 0 } }
    }

    pub fn required_work(d: &Defines) -> u64 {
        f64_to_u64((d.amphibious_invade_cost.max(f32::EPSILON) as f64 * 1_000_000.0).ceil().clamp(1.0, u64::MAX as f64))
    }

    fn work_per_hour(d: &Defines, m: &CountryMods) -> u64 {
        f64_to_u64(
            (d.amphibious_invade_speed as f64 * (1.0 + m.amphibious_invasion as f64).max(0.0) * 1_000_000.0)
                .round()
                .clamp(0.0, u64::MAX as f64),
        )
    }

    fn work_at(&self, hour: u32, d: &Defines, m: &CountryMods) -> u64 {
        let clock = self.clock;
        clock
            .work
            .saturating_add((hour.saturating_sub(clock.last_hour) as u64).saturating_mul(Self::work_per_hour(d, m)))
            .min(Self::required_work(d))
    }

    pub fn advance_to(&mut self, hour: u32, d: &Defines, m: &CountryMods) {
        if hour < self.clock.last_hour {
            return;
        }
        self.clock = LandingClock { last_hour: hour, work: self.work_at(hour, d, m) };
    }

    /// Invasion progress at `hour`: `AMPHIBIOUS_INVADE_SPEED_BASE` an hour towards `AMPHIBIOUS_INVADE_MOVEMENT_COST`.
    pub fn progress(&self, hour: u32, d: &Defines) -> f32 {
        self.progress_with_country(hour, d, &Default::default())
    }

    pub fn progress_with_country(&self, hour: u32, d: &Defines, m: &CountryMods) -> f32 {
        f64_to_f32(self.work_at(hour, d, m) as f64 / Self::required_work(d) as f64)
    }

    /// The negative national penalty and positive transport-tech defence both reduce loss.
    /// Defines document the tech coefficient; the multiplicative composition is an estimate.
    pub fn penalty_with_country(&self, d: &Defines, m: &CountryMods) -> f32 {
        if self.marines {
            return 1.0;
        }
        let loss_scale = (1.0 + m.naval_invasion_penalty - m.amphibious_invasion_defence * d.amphibious_landing_penalty_decrease).max(0.0);
        (1.0 + d.amphibious_landing_penalty * loss_scale).clamp(0.0, 1.0)
    }

    /// (multiplier on attack and breakthrough, multiplier on defence) at `hour`: the attack scale runs from
    /// `AMPHIBIOUS_INVADE_ATTACK_LOW` to `_HIGH` with the progress; the `AMPHIBIOUS_LANDING_PENALTY` cuts every
    /// number of a division that is not all marines, until the invasion is over (progress 1: both 1.0).
    pub fn modifiers(&self, hour: u32, d: &Defines) -> (f32, f32) {
        self.modifiers_with_country(hour, d, &Default::default())
    }

    pub fn modifiers_with_country(&self, hour: u32, d: &Defines, m: &CountryMods) -> (f32, f32) {
        let progress = self.progress_with_country(hour, d, m);
        if progress >= 1.0 {
            return (1.0, 1.0);
        }
        let penalty = self.penalty_with_country(d, m);
        let scale = d.amphibious_invade_attack_low + (d.amphibious_invade_attack_high - d.amphibious_invade_attack_low) * progress;
        let defence = d.amphibious_invade_defend_low + (d.amphibious_invade_defend_high - d.amphibious_invade_defend_low) * progress;
        (scale * penalty, defence * penalty)
    }

    /// Actual battalion/support amphibious attack offsets the landing penalty.
    /// Country/transport-tech penalty composition retains the documented estimate.
    pub fn attack_penalty_with_unit(&self, d: &Defines, m: &CountryMods, attack: f32) -> f32 {
        let loss_scale = (1.0 + m.naval_invasion_penalty - m.amphibious_invasion_defence * d.amphibious_landing_penalty_decrease).max(0.0);
        (1.0 + d.amphibious_landing_penalty * loss_scale + attack).max(0.0)
    }

    pub fn defence_penalty_with_unit(&self, d: &Defines, m: &CountryMods, defence: f32) -> f32 {
        (self.penalty_with_country(d, m) + defence).max(0.0)
    }

    pub fn modifiers_with_unit(&self, hour: u32, d: &Defines, m: &CountryMods, attack: f32, defence: f32) -> (f32, f32) {
        let progress = self.progress_with_country(hour, d, m);
        if progress >= 1.0 {
            return (1.0, 1.0);
        }
        let attack_scale = d.amphibious_invade_attack_low + (d.amphibious_invade_attack_high - d.amphibious_invade_attack_low) * progress;
        let defence_scale = d.amphibious_invade_defend_low + (d.amphibious_invade_defend_high - d.amphibious_invade_defend_low) * progress;
        (attack_scale * self.attack_penalty_with_unit(d, m, attack), defence_scale * self.defence_penalty_with_unit(d, m, defence))
    }
}

/// `convoy_1`: `naval_speed = 12` knots, 1.852 km/h each, all day.
pub const CONVOY_KM_PER_DAY: f32 = 12.0 * 1.852 * 24.0;

pub fn naval_invasion_plan_cap(base_cap: u32, mod_cap: f32) -> u32 {
    f64_to_u32((base_cap as f64 + mod_cap as f64).clamp(0.0, u32::MAX as f64).floor())
}

pub fn naval_invasion_division_cap(base_cap: u32, mod_cap: f32) -> u32 {
    f64_to_u32((base_cap as f64 + mod_cap as f64).clamp(0.0, u32::MAX as f64).floor())
}

pub fn naval_invasion_capacity(plan_cap: u32, division_cap: u32, mod_capacity: f32) -> u64 {
    let base = plan_cap as u64 * division_cap as u64;
    f64_to_u64((base as f64 + mod_capacity as f64).clamp(0.0, u64::MAX as f64).floor())
}

pub fn naval_preparation_work_and_rate(base_prepare_days: u32, m: &CountryMods) -> (u64, u64) {
    let days = (base_prepare_days as f64 + m.naval_invasion_prep_days as f64).max(0.0) * (1.0 + m.invasion_preparation as f64).max(0.0);
    let work = f64_to_u64((days * 1000.0).ceil().clamp(0.0, u64::MAX as f64));
    let rate = f64_to_u64(((1.0 + m.naval_invasion_prep_speed as f64).max(0.0) * 1000.0).round().clamp(0.0, u64::MAX as f64));
    (work, rate)
}

pub fn invasion_remaining_days(required: u64, completed: u64, rate: u64) -> u16 {
    let remaining = required.saturating_sub(completed);
    if remaining == 0 {
        return 0;
    }
    if rate == 0 {
        return u16::MAX;
    }
    aoww_types::cast::to_u16(remaining.div_ceil(rate).min(u16::MAX as u64))
}

#[cfg(test)]
#[path = "naval_invasion_unit_tests.rs"]
mod tests;
