//! Experience per country: army, naval and air pools with their fractional
//! carries, command power, and today's unit-generated doctrine mastery.

use aoww_save::{Bin, Saveable};

/// Current-day unit contribution for one country/track. Saving the credited
/// amount prevents combat, training and border wars from each paying a fresh
/// daily ceiling, including when a current-day save is resumed.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct UnitMasteryDaily {
    pub day: u32,
    pub country: u16,
    pub track: String,
    /// Effective manpower-days, in millionths (training already weighted).
    pub contribution_micro: u64,
    /// Cumulative natural mastery paid today, in thousandths.
    pub credited: u32,
}

impl Saveable for UnitMasteryDaily {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExperienceState {
    /// Army experience, in hundredths of an experience point, capped at 500 XP.
    /// Scripted focus/event effects award or remove this pool.
    pub army_experience: Vec<i32>,
    /// Scripted national naval/air XP, in hundredths (v84).
    pub navy_experience: Vec<i32>,
    /// Fractional natural naval/air XP below one hundredth (v85).
    pub branch_experience_carry: Vec<[u32; 2]>,
    /// Fractional exercise XP, in millionths of a point (less than 0.01 XP).
    pub army_training_xp_carry: Vec<i64>,
    /// The interpolated division count of exercise experience, per country, in millionths (v142).
    pub army_training_divisions: Vec<i64>,
    pub command_power: Vec<i32>,
    pub unit_mastery_daily: Vec<UnitMasteryDaily>,
}

mod owner_methods;

#[cfg(test)]
#[path = "experience_unit_tests.rs"]
mod tests;
