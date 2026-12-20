use aoww_save::{Bin, Saveable};

pub const PARADROP_MISSION_INDEX: usize = 6;

pub const AIR_SUPPLY_MISSION_INDEX: usize = 10;

/// Supply capacity dropped by one actual flight. It stays in this province,
/// independent of the continued existence, mission or base of its source wing.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AirSupplyDrop {
    pub wing: u32,
    pub owner: u16,
    pub province: u32,
    pub dropped_hour: u32,
    pub expires_hour: u32,
    /// Hundredths of supply, as in World::supply.
    pub supply: i32,
}

crate::serde_saveable!(AirSupplyDrop);

impl AirSupplyDrop {
    pub fn key(&self) -> (u32, u32, u32) {
        (self.dropped_hour, self.wing, self.province)
    }
    pub fn active(&self, hour: u32) -> bool {
        hour >= self.dropped_hour && hour < self.expires_hour
    }
}
