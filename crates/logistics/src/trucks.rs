//! Supply trucks: hub truck reservations (count and model lots) and the
//! motorized last-mile wear ledger (sampled work, fractional carry), with
//! their save encoding. Core samples the work and applies the wear.

use crate::lots::EquipmentLots;
use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HubTruckAllocation {
    pub province: u32,
    pub owner: u16,
    pub held: i64,
    pub lots: EquipmentLots,
}

impl Saveable for HubTruckAllocation {
    fn state(&mut self, b: &mut Bin) {
        b.item(&mut self.province);
        b.item(&mut self.owner);
        b.item(&mut self.held);
        b.item(&mut self.lots);
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TruckWearState {
    pub last_hour: Option<u64>,
    pub work: Vec<TruckWearWork>,
    pub carry: Vec<TruckWearCarry>,
    /// Derived failure of the current projection; no valid save contains it.
    pub source_error: Option<String>,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TruckWearWork {
    pub hub: u32,
    pub owner: u16,
    pub model: u32,
    pub delta: i32,
    pub count: i64,
    pub rate_per_truck_hour: f64,
    pub utilization: f64,
    pub geography: Vec<(u16, f64)>,
    pub road_provinces: Vec<u32>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TruckWearCarry {
    pub hub: u32,
    pub owner: u16,
    pub model: u32,
    pub delta: i32,
    pub fraction: f64,
}
impl TruckWearCarry {
    pub fn key(&self) -> (u32, u16, u32, i32) {
        (self.hub, self.owner, self.model, self.delta)
    }
}
impl Saveable for TruckWearWork {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}
impl Saveable for TruckWearCarry {
    fn state(&mut self, b: &mut Bin) {
        b.item(&mut self.hub);
        b.item(&mut self.owner);
        b.item(&mut self.model);
        b.item(&mut self.delta);
        b.item(&mut self.fraction);
    }
}
impl Saveable for TruckWearState {
    fn state(&mut self, b: &mut Bin) {
        if !b.writing() {
            self.source_error = None;
        }
        b.item(&mut self.last_hour);
        b.vec(&mut self.work);
        b.vec(&mut self.carry);
    }
}

#[cfg(test)]
#[path = "trucks_unit_tests.rs"]
mod tests;
