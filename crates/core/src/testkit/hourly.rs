//! Hourly domain calls shared by Core unit and contract tests.
use super::World;

pub fn advance_airborne_flights(world: &mut World, hour: u64) {
    aoww_sim_naval_air::paradrop::advance_airborne_flights(world, crate::sim::naval_air_rules(), hour);
}

pub fn air_combat_hour(w: &mut World, hour: u64) {
    aoww_sim_naval_air::air_hour_runtime::air_combat_hour(w, crate::sim::naval_air_rules(), hour);
}

pub fn air_search_hour(world: &mut World, hour: u64) {
    aoww_sim_naval_air::air_hour_runtime::air_search_hour(world, crate::sim::naval_air_rules(), hour);
}

pub fn air_strikes_hour(world: &mut World, hour: u64) {
    aoww_sim_naval_air::air_hour_runtime::air_strikes_hour(world, crate::sim::naval_air_rules(), hour);
}

pub fn naval_operations_hour(w: &mut World, hour: u64) {
    aoww_sim_naval_air::air_navy::navy_ops::naval_operations_hour(w, crate::sim::naval_air_rules(), hour);
}

pub fn advance_naval_navigation(w: &mut World, hour: u64) {
    aoww_sim_naval_air::naval_navigation::advance_naval_navigation(w, crate::sim::naval_air_rules(), hour);
}

pub fn advance_naval_transfer_voyages(w: &mut World, hour: u64) {
    aoww_sim_naval_air::naval_transfer_voyages::advance_naval_transfer_voyages(w, crate::sim::naval_air_rules(), hour);
}

pub fn prepare_sea_supply(world: &mut World) {
    crate::sim::sea_supply::prepare_sea_supply(world)
}

pub fn tick_naval_search(world: &mut World, hour: u64) {
    let mut spotting_host = crate::sim::naval_spotting::CoreSpottingHost::new();
    aoww_sim_naval_air::naval_spotting::tick_naval_search(world, crate::sim::naval_air_rules(), &mut spotting_host, hour);
}

pub fn sea_supply_deliveries(w: &World) -> Vec<(u16, u32, u32)> {
    crate::sim::sea_supply::sea_supply_deliveries(w)
}
