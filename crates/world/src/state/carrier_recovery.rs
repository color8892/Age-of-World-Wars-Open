use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CarrierRecovery {
    pub wing: u32,
    pub owner: u16,
    pub carrier: u64,
    pub province: u32,
    pub launched_hour: u64,
    pub recover_hour: u64,
    pub range_px: f64,
    pub models: Vec<(u32, u32)>,
}

crate::serde_saveable!(CarrierRecovery);
