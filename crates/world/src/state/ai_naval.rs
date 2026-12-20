use aoww_save::{Bin, Saveable};

/// A saved lease proves which manual orders belong to this AI. The same record
/// follows a staged division through preparation, sailing and its actual landing.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AiNavalStaging {
    pub owner: u16,
    pub division: u32,
    pub port: u32,
    pub target: u32,
}

crate::serde_saveable!(AiNavalStaging);
