//! Bind the production simulation hosts for fleet and unit-fuel contracts.
use crate::naval_ship_combat::CombatShip;
use crate::sim::{CommandError, CountryId, Division, Fleet, World, land_rules, naval_air_rules};
use aoww_sim_land::unit_fuel::types;
use aoww_sim_naval_air::{carrier_battle::CycleGroup, naval_assessment::NavalEngagementAssessment};
pub fn carrier_cycle_groups(world: &World, ship: u64, zone: u16, hour: u64, start: u64) -> Vec<CycleGroup> {
    aoww_sim_naval_air::carrier_battle::carrier_cycle_groups(world, naval_air_rules(), ship, zone, hour, start)
}
pub fn naval_engagement_assessment(w: &World, own: &[CombatShip], zone: u16, hour: u64) -> NavalEngagementAssessment {
    aoww_sim_naval_air::naval_assessment::naval_engagement_assessment(w, naval_air_rules(), own, zone, hour)
}
pub fn naval_engagement_will_at(w: &World, sides: &[Vec<CombatShip>], zone: u16, hour: u64) -> [(bool, bool); 2] {
    aoww_sim_naval_air::naval_assessment::naval_engagement_will_at(w, naval_air_rules(), sides, zone, hour)
}
pub fn record_naval_air_strength_observation(w: &mut World, observer: u16, id: u64, zone: u16, hour: u64) {
    aoww_sim_naval_air::naval_assessment::record_naval_air_strength_observation(w, naval_air_rules(), observer, id, zone, hour);
}
pub fn record_naval_convoy_observation(w: &mut World, observer: u16, target: u16, zone: u16, hour: u64) {
    aoww_sim_naval_air::naval_assessment::record_naval_convoy_observation(w, naval_air_rules(), observer, target, zone, hour);
}
pub fn create_naval_invasion(w: &mut World, owner: CountryId, target: u32, divisions: &[u32]) -> Result<u32, CommandError> {
    crate::sim::naval_invasion::create_naval_invasion(w, owner, target, divisions)
}
pub fn execute_naval_invasion(w: &mut World, owner: CountryId, plan: u32) -> Result<u32, CommandError> {
    crate::sim::naval_invasion::execute_naval_invasion(w, owner, plan)
}
pub fn unit_fuel_requests(w: &World, navy_only: bool, reachable: &[bool]) -> Vec<types::Request> {
    aoww_sim_land::unit_fuel::requests::unit_fuel_requests(w, land_rules(), navy_only, reachable)
}
pub fn unit_fuel_requests_with_ports(
    w: &World,
    navy_only: bool,
    reachable: &[bool],
    physical_port: impl Fn(&Fleet) -> Option<u32> + Sync,
) -> Vec<types::Request> {
    aoww_sim_land::unit_fuel::requests::unit_fuel_requests_with_ports(w, land_rules(), navy_only, reachable, physical_port)
}
pub fn fleet_fuel_ratio_with(w: &World, id: u32, designs: &mut types::DesignFuel) -> u16 {
    aoww_sim_land::unit_fuel::ratios::fleet_fuel_ratio_with(w, land_rules(), id, designs)
}
pub fn division_fuel_ratios(w: &World) -> Vec<(u32, u16)> {
    aoww_sim_land::unit_fuel::ratios::division_fuel_ratios(w, land_rules())
}
pub fn state_unit_fuel(w: &mut World, b: &mut aoww_save::Bin) {
    aoww_sim_land::unit_fuel::ratios::state_unit_fuel(w, land_rules(), b);
}
pub fn fleet_base_fuel_hour_with(w: &World, f: &Fleet, designs: &mut types::DesignFuel) -> f64 {
    aoww_sim_land::unit_fuel::base_fuel::fleet_base_fuel_hour_with(w, land_rules(), f, designs)
}
pub fn division_base_fuel_hour_with_representatives<'a>(
    w: &'a World,
    d: &Division,
    models: &mut std::collections::HashMap<types::FuelModelKey<'a>, f64>,
    enabled_by_owner: &mut std::collections::BTreeMap<u16, std::collections::HashSet<&'a str>>,
    representatives: Option<&mut types::FuelRepresentatives<'a>>,
) -> f64 {
    aoww_sim_land::unit_fuel::base_fuel::division_base_fuel_hour_with_representatives(
        w,
        land_rules(),
        d,
        models,
        enabled_by_owner,
        representatives,
    )
}
pub use crate::testkit::steps::current_domestic_supply_plan;
