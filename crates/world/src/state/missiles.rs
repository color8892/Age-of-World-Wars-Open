use aoww_logistics::shipments as lend_lease_missiles;
use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MissileLauncher {
    pub id: u32,
    pub owner: u16,
    /// Exactly one actual platform: state index or stable named ship identity.
    pub state: Option<u32>,
    pub ship: Option<u64>,
    pub slot: u32,
    /// Empty launchers have model=0; loaded ammunition has a real EquipmentDesign.
    pub model: u32,
    pub count: u32,
    pub origins: Vec<lend_lease_missiles::MissileOriginLot>,
}

crate::serde_saveable!(MissileLauncher, MissileFlight);

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MissileFlight {
    pub design: u32,
    pub equipment: String,
    pub amount: u32,
    pub origin_x: f32,
    pub origin_y: f32,
    pub origins: Vec<lend_lease_missiles::MissileOriginLot>,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MissileStrike {
    pub id: u32,
    pub owner: u16,
    pub target: u32,
    pub source: u32,
    pub launcher: u32,
    pub launched_hour: u64,
    pub due_hour: u64,
    pub flight: MissileFlight,
    pub travel: crate::state::raids::RaidTravel,
    pub mission: u8,
    pub payload_micro: u64,
}
crate::serde_saveable!(MissileStrike, MissileResult);
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MissileResult {
    pub strike: MissileStrike,
    pub victim: u16,
    pub effective_payload_micro: u64,
    pub fort_levels: u32,
    pub military_levels: u32,
    pub civilian_levels: u32,
    pub railway_levels: u32,
}
