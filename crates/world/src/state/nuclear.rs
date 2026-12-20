use aoww_country::ai::BuildingKind;
use aoww_save::{Bin, Saveable};

pub const NUCLEAR_PROGRESS_SCALE: u64 = 1_000_000_000_000;

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Reactor {
    pub state: u32,
    pub kind: u8,
    pub levels: u8,
    pub damaged: u8,
    pub damage_fraction: u16,
}

crate::serde_saveable!(Reactor);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NuclearProduction {
    pub progress: [u64; 2],
    pub last_day: Option<u32>,
}

impl Saveable for NuclearProduction {
    fn state(&mut self, b: &mut Bin) {
        for value in &mut self.progress {
            b.num(value);
        }
        b.item(&mut self.last_day);
    }
}

impl Reactor {
    pub fn building(&self) -> BuildingKind {
        BuildingKind::REACTORS.get(self.kind as usize).copied().unwrap_or(BuildingKind::NuclearReactor)
    }
    pub fn working(&self) -> u8 {
        self.levels.saturating_sub(self.damaged)
    }
}
