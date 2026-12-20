use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SeaRefuelRuntime {
    pub next_id: u64,
    pub voyages: Vec<SeaRefuelVoyage>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SeaRefuelVoyage {
    pub id: u64,
    pub owner: u16,
    pub source_owner: u16,
    pub source_tag: String,
    pub fleet: u32,
    pub runtime_fleet: u64,
    pub source_port: u32,
    pub launched_hour: u64,
    pub last_nav_hour: u64,
    pub last_settle_hour: Option<u64>,
    pub finished_hour: Option<u64>,
    pub returning: bool,
    pub cancelled: bool,
    pub reason: String,
    pub route: Vec<u32>,
    pub leg: u32,
    pub progress_mm: u64,
    pub range_m: u64,
    pub speed_mm_hour: u64,
    pub initial_convoys: u32,
    pub convoys: u32,
    pub lost_convoys: u32,
    pub released_convoys: u32,
    pub loaded_micro: u64,
    pub cargo_micro: u64,
    pub delivered_micro: u64,
    pub lost_micro: u64,
    pub returned_micro: u64,
}

crate::serde_saveable!(SeaRefuelRuntime);

impl SeaRefuelVoyage {
    pub fn lose_boats(&mut self, loss: u32) {
        let loss = loss.min(self.convoys);
        if self.convoys == 0 {
            return;
        }
        let oil = aoww_types::cast::to_u64(self.cargo_micro as u128 * loss as u128 / self.convoys as u128);
        self.cargo_micro -= oil;
        self.lost_micro += oil;
        self.convoys -= loss;
        self.lost_convoys += loss;
    }
    pub fn active(&self) -> bool {
        self.finished_hour.is_none()
    }
    pub fn province(&self) -> Option<u32> {
        self.route.get(self.leg as usize).copied()
    }
    pub fn at_end(&self) -> bool {
        self.leg as usize + 1 == self.route.len() && self.progress_mm == 0
    }
}
