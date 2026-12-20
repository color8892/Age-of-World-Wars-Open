use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LogisticsBuilding {
    pub province: u32,
    pub naval_extra: u8,
    pub hub_extra: u8,
}

crate::serde_saveable!(LogisticsBuilding);
