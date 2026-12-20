use aoww_country::ai::BuildingKind;
use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NuclearStrike {
    pub id: u32,
    pub actor: u16,
    pub target: u32,
    pub kind: u8,
    pub launched_hour: u64,
    pub due_hour: u64,
}

crate::serde_saveable!(NuclearStrike, NuclearResult, NuclearBuildingDamage);

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NuclearResult {
    pub strike: NuclearStrike,
    pub victim: u16,
    pub strength_damage: i64,
    pub aircraft_lost: u32,
    pub war_support_lost: u16,
}

/// Additional repairable buildings whose working levels previously had no damage
/// ledger. Province=0 is canonical for state-level records.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NuclearBuildingDamage {
    pub state: u32,
    pub province: u32,
    pub kind: BuildingKind,
    pub levels: u16,
}
