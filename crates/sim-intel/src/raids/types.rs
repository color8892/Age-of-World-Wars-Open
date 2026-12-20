pub use aoww_world::state::raids::{ActiveRaid, RaidCargo, RaidHistory, RaidTravel, RaidUnit, WingExperience};

#[derive(Clone, Copy, Debug)]
pub struct RaidContext {
    pub id: Option<u32>,
    pub actor: u16,
    pub victim: u16,
    pub target: u32,
    pub source: u32,
    pub unit: RaidUnit,
    pub target_leader: Option<u32>,
    pub target_capture: Option<u64>,
    pub origin_ship: Option<u64>,
}
