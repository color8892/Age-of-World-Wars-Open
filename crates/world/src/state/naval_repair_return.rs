use crate::types::VoyagePhase;
use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FleetRepairPolicy {
    pub fleet: u32,
    pub owner: u16,
    pub priority: u8,
    pub split: bool,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NavalRepairReturn {
    pub ship: u64,
    pub owner: u16,
    pub origin: Option<u32>,
    pub group: u64,
    pub started_hour: u32,
    pub whole_fleet: bool,
    pub phase: VoyagePhase,
    pub route: Vec<u32>,
    pub leg: u32,
    pub progress_mm: u64,
    pub waiting_hours: u32,
    pub observed_hp: f32,
}

crate::serde_saveable!(FleetRepairPolicy, NavalRepairReturn);

impl NavalRepairReturn {
    pub fn position(&self) -> u32 {
        self.route.get(self.leg as usize).copied().unwrap_or_default()
    }
    pub fn destination(&self) -> u32 {
        self.route.last().copied().unwrap_or_default()
    }
}
