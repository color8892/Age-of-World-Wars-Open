use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NavalReconSpot {
    pub observer: u16,
    pub target: u16,
    pub ship: u64,
    pub zone: u16,
    /// Fleet identity when observed; zero for a ship travelling independently.
    pub fleet: u32,
    pub observed_hour: u64,
    pub quality_micro: u32,
}

crate::serde_saveable!(NavalReconSpot);
