use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AiAirborneStaging {
    pub division: u32,
    pub base: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AiAirborneOperation {
    pub owner: u16,
    pub target: u32,
    pub plan: Option<u32>,
    pub staged: Vec<AiAirborneStaging>,
    pub started_day: u32,
    pub expires_day: u32,
}

crate::serde_saveable!(AiAirborneStaging, AiAirborneOperation);
