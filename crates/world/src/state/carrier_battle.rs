use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CarrierBattleDeck {
    pub ship: u64,
    pub owner: u16,
    pub stance: Option<u8>,
    pub battle_start_hour: Option<u64>,
    pub last_cycle_hour: Option<u64>,
    pub sorties: u32,
    pub fuel_used: i64,
    pub air_losses: u32,
}

crate::serde_saveable!(CarrierBattleDeck);
