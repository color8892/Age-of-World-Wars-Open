use aoww_save::{Bin, Saveable};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NavalShipFuelBuffer {
    pub owner: u16,
    pub ship: u64,
    pub capacity_micro: u64,
    pub stored_micro: u64,
    pub transferred_micro: u64,
    pub consumed_micro: u64,
    pub lost_micro: u64,
    pub transferred_in_micro: u64,
    pub transferred_out_micro: u64,
    pub returned_micro: u64,
    pub last_refill_hour: Option<u64>,
    pub last_consume_hour: Option<u64>,
}

crate::serde_saveable!(NavalShipFuelBuffer);

/// Invocation-local only; discard before payment, combat, or callbacks.
pub struct NavalFuelRatioMemo {
    pub values: BTreeMap<u64, Option<u16>>,
    pub runtime_to_fleet: Option<std::collections::HashMap<u64, u32>>,
}

impl NavalShipFuelBuffer {
    pub fn key(&self) -> (u16, u64) {
        (self.owner, self.ship)
    }
}

/// Apply the two live inputs to a resolved model's base consumption.
/// Movement, search, and the stock ledger must round in the same order.
pub fn ship_fuel_with_modifiers(w: &crate::World, ship: &aoww_navy::naval_ship_runtime::ShipInstance, mut fuel: f64) -> f64 {
    if let Some(snapshot) = w.naval.equipment_snapshots.get(&ship.id.0) {
        fuel *= (1.0 + snapshot.bonus("fuel_consumption")).max(0.0);
    }
    // The `navy_fuel_consumption_factor` of the country.
    if let Some(m) = w.countries.country_mods.get(ship.owner as usize) {
        fuel *= (1.0 + f64::from(m.navy_fuel_consumption)).max(0.0);
    }
    fuel
}
