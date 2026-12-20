use aoww_country::ai::BuildingKind;
use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BombingRuntime {
    pub fractions: Vec<BombingDamage>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BombingDamage {
    pub state: u32,
    pub province: u32,
    pub other: u32,
    pub kind: BuildingKind,
    pub hp_micro: u64,
}

crate::serde_saveable!(BombingDamage, BombingRuntime);

/// Receipt in the existing engine's HP units (100 HP per building level).
/// Budget is pre building damage_factor; actual_damage is the quantized,
/// post-factor HP applied, capped by the exact working instances' remaining HP.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BombingOutcome {
    pub budget: f64,
    pub actual_damage: f64,
}

impl BombingDamage {
    pub fn key(&self) -> (u32, u32, u32, u8) {
        (self.state, self.province, self.other, self.kind as u8)
    }
}
