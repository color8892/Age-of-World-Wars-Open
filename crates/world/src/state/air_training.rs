use crate::types::AirMission;
use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AirWingFlight {
    pub wing: u32,
    pub owner: u16,
    pub xp_carry: u32,
    pub last_day: Option<u32>,
    pub mission: AirMission,
    pub pilot_count: u32,
    pub flight_count: u32,
    pub combat_day: Option<u32>,
    pub efficiency: u8,
    pub sorties: u32,
    pub fuel_used: i64,
    pub fuel_shortfall: bool,
    pub completion_day: Option<u32>,
    pub completion_sorties_micro: u64,
    /// Cumulative marine flight share, paid once and settled in real elapsed hours.
    pub naval_sorties_micro: u64,
}

crate::serde_saveable!(AirWingFlight);
