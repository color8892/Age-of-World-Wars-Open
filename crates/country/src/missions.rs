//! Missions running per country and their activation history.

use aoww_save::{Bin, Saveable};

/// A running mission: its index in the mission data and the days left.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ActiveMission {
    pub mission_idx: u16,
    pub days_left: u32,
}

impl Saveable for ActiveMission {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MissionState {
    /// Active missions per country.
    pub active_missions: Vec<Vec<ActiveMission>>,
    /// Previous activation condition, so missions start when it becomes true.
    pub mission_activation_seen: Vec<Vec<bool>>,
    pub mission_ever_activated: Vec<Vec<bool>>,
}

impl MissionState {
    /// No mission running; activation history sized for `missions` missions.
    pub fn new(countries: usize, missions: usize) -> Self {
        Self {
            active_missions: vec![Vec::new(); countries],
            mission_activation_seen: vec![vec![false; missions]; countries],
            mission_ever_activated: vec![vec![false; missions]; countries],
        }
    }

    /// Save format section: active missions, then the activation history.
    pub fn state(&mut self, b: &mut Bin, countries: usize) {
        b.vec_len(&mut self.active_missions, countries);
        b.vec_len(&mut self.mission_activation_seen, countries);
        b.vec_len(&mut self.mission_ever_activated, countries);
    }
}

#[cfg(test)]
#[path = "missions_unit_tests.rs"]
mod tests;
