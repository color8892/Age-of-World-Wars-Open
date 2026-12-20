//! Edits that other domains' rules make to the experience pools, kept on [`ExperienceState`] itself.
//!
//! World split plan, step 6 (air): an airborne flight pays command power when it is reserved and gets
//! it back when it is cancelled before take-off; ship designs and naval work orders pay naval experience.
//! Step 4's scattered land writes: army abilities and unit medals pay command power, and military spirits
//! pay army or naval experience.
//! Like the methods in `aoww_world::owner_methods`, these write at once and in the caller's order,
//! exactly as the code they replaced, so results do not change.
use super::ExperienceState;

impl ExperienceState {
    /// Take `n` command power from country `c`; a missing country is ignored.
    pub fn spend_command_power(&mut self, c: usize, n: i32) {
        if let Some(cp) = self.command_power.get_mut(c) {
            *cp -= n;
        }
    }

    /// Give `n` command power back to country `c`, saturating; a missing country is ignored.
    pub fn refund_command_power(&mut self, c: usize, n: i32) {
        if let Some(cp) = self.command_power.get_mut(c) {
            *cp = cp.saturating_add(n);
        }
    }

    /// Give `n` command power back to country `c`, saturating, but never above `cap`; a missing
    /// country is ignored.
    pub fn refund_command_power_capped(&mut self, c: usize, n: i32, cap: i32) {
        if let Some(cp) = self.command_power.get_mut(c) {
            *cp = cp.saturating_add(n).min(cap);
        }
    }

    /// Take `xp` army experience from country `c` for a military spirit; a missing country is ignored.
    pub fn spend_army_experience(&mut self, c: usize, xp: i32) {
        if let Some(slot) = self.army_experience.get_mut(c) {
            *slot -= xp;
        }
    }

    /// Take `xp` naval experience from country `c` for a ship design or work order; a missing country is ignored.
    pub fn spend_navy_experience(&mut self, c: usize, xp: i32) {
        if let Some(slot) = self.navy_experience.get_mut(c) {
            *slot -= xp;
        }
    }
}
