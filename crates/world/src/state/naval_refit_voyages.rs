use crate::types::VoyagePhase;
use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NavalRefitVoyage {
    pub ship: u64,
    pub work: u64,
    pub owner: u16,
    pub origin: Option<u32>,
    pub origin_runtime: Option<u64>,
    pub fleet: u32,
    pub port: u32,
    pub phase: VoyagePhase,
    pub cancelled: bool,
}

crate::serde_saveable!(NavalRefitVoyage);
