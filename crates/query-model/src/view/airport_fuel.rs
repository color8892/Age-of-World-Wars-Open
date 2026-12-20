//! Physical airport fuel stores and pending daily scheduling exposed to clients.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AirportFuelPanel {
    pub owner: u16,
    pub national_available_micro: u64,
    pub bases: Vec<AirportFuelView>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AirportFuelView {
    pub province: u32,
    pub capacity_micro: u64,
    pub stored_micro: u64,
    pub transferred_micro: u64,
    pub consumed_micro: u64,
    pub lost_micro: u64,
    pub last_refill_day: Option<u32>,
    pub planned_fuel_micro: u64,
    pub refill_pending: bool,
    pub base_available: bool,
    pub route_available: bool,
    pub supply_per_mille: u16,
}
