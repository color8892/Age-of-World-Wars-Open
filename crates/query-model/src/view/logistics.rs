//! Province logistics construction and unit fuel stores for front ends.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LogisticsPanel {
    pub owner: u16,
    pub national_available_micro: u64,
    pub buildings: Vec<LogisticsBuildingView>,
    pub fuel: Vec<UnitFuelView>,
    pub ship_fuel: Vec<ShipFuelView>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LogisticsBuildingView {
    pub province: u32,
    pub state: u32,
    pub naval_base_built: u8,
    pub naval_base_working: u8,
    pub hub_built: u8,
    pub hub_working: u8,
    pub added_port_levels: u8,
    pub added_hub_levels: u8,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UnitFuelView {
    pub branch: u8,
    pub id: u32,
    pub province: Option<u32>,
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
    pub requested_hourly_micro: u64,
    pub fuel_per_mille: u16,
    pub active: bool,
    pub route_available: bool,
    pub supply_per_mille: u16,
}

/// A real reserve hull's measured oil, separate from u32 army/task-force identities.
/// A missing ratio is unknown, never an assertion that the tank is empty or full.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShipFuelView {
    pub ship: u64,
    pub province: Option<u32>,
    pub phase: Option<aoww_world::types::VoyagePhase>,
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
    pub fuel_per_mille: Option<u16>,
    pub active: bool,
    pub route_available: bool,
    pub supply_per_mille: u16,
}
