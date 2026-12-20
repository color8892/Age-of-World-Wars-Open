use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FactionDoctrineSharing {
    pub leader: u16,
    pub folder: String,
    pub enabled: bool,
}

crate::serde_saveable!(FactionDoctrineSharing, FactionTheater);

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FactionTheater {
    pub id: u32,
    pub leader: u16,
    pub commander: u32,
    pub members: Vec<u16>,
    pub regions: Vec<u16>,
}
