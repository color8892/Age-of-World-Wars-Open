use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CapturedArmyLeader {
    pub id: u64,
    pub character: u32,
    pub owner: u16,
    pub captor: u16,
    pub province: u32,
    pub captured_day: u32,
}

crate::serde_saveable!(CapturedArmyLeader);
