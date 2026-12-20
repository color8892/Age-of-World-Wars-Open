use super::{
    BTreeMap, BTreeSet, Bin, CORE_ECONOMY_HOST, CORE_NAVAL_AIR_HOST, CombatShip, CommandError, CountryId, Flow, FlowReach, ForceCounts,
    GameData, NavalForce, NavalStrikeSync, NavalTransferPosition, SeaRoute, SeaSupplyFunding, Static, World,
};

pub fn loss_hub_trucks(w: &mut World, province: u32, count: i64) -> i64 {
    crate::sim::hub_trucks::loss_hub_trucks(w, province, count)
}

pub use crate::sim::supply::domestic_plan::current_domestic_supply_plan;

pub fn refresh_nuclear_supply_at(w: &mut World, hour: u64) {
    crate::sim::supply::refresh_nuclear_supply_at(w, hour)
}

pub fn refresh_truck_wear_rate_snapshot_at(w: &mut World, hour: u64) -> Result<bool, String> {
    crate::sim::truck_wear::refresh_truck_wear_rate_snapshot_at(w, hour)
}

pub fn truck_batch_reliability(w: &World, owner: CountryId, model: u32, delta: i32) -> Result<f64, String> {
    aoww_sim_economy::truck_wear::truck_batch_reliability(w, &CORE_ECONOMY_HOST, owner, model, delta)
}

pub fn truck_geographic_rate(w: &World, owner: CountryId, state: usize) -> Result<f64, String> {
    aoww_sim_economy::truck_wear::truck_geographic_rate(w, &CORE_ECONOMY_HOST, owner, state)
}

pub fn truck_wear_live_inputs_checked(w: &World) -> Result<(), String> {
    crate::sim::truck_wear::truck_wear_live_inputs_checked(w)
}

pub fn refresh_template_combat(w: &mut World) {
    crate::sim::world_country::refresh_template_combat(w)
}

pub fn supply(w: &mut World) {
    crate::sim::supply::supply(w)
}

pub fn set_fleet_hold(w: &mut World, owner: CountryId, id: u32, stay: bool) -> Result<(), CommandError> {
    crate::sim::naval_hold::set_fleet_hold(w, owner, id, stay)
}

pub fn state_naval_hold_orders(world: &mut World, b: &mut Bin) {
    crate::sim::naval_hold::state_naval_hold_orders(world, b)
}

pub fn validate_naval_hold_orders(w: &World) -> bool {
    crate::sim::naval_hold::validate_naval_hold_orders(w)
}

pub fn naval_effective_ship_speed(w: &World, id: u64, province: u32) -> f64 {
    crate::sim::naval_navigation::naval_effective_ship_speed(w, id, province)
}

pub fn move_named_fleet_to(w: &mut World, engine: u32, to: u16) {
    crate::sim::naval_ships::move_named_fleet_to(w, engine, to)
}

pub fn fleet_transfer_position(w: &World, fleet: u32) -> Option<NavalTransferPosition> {
    aoww_sim_naval_air::naval_transfer_voyages::fleet_transfer_position(w, fleet)
}

pub fn prepare_navy_fuel_buffers(w: &mut World, hour: u64) {
    crate::sim::unit_fuel::prepare::prepare_navy_fuel_buffers(w, hour)
}

pub fn clear_naval_organization_country(w: &mut World, owner: CountryId) {
    crate::sim::naval_organization::clear_naval_organization_country(w, owner)
}

pub fn reassign_parent_fleet(w: &mut World, owner: CountryId, parent: u32, taskforces: &[u32]) -> Result<(), CommandError> {
    crate::sim::naval_organization::reassign_parent_fleet(w, owner, parent, taskforces)
}

pub fn reconcile_naval_organization(w: &mut World) {
    crate::sim::naval_organization::reconcile_naval_organization(w)
}

pub fn remove_only_navy_role(w: &mut World, character: u32) -> bool {
    crate::sim::navy_role_removals::remove_only_navy_role(w, character)
}

pub fn sink(w: &mut World, owner: CountryId, z: u16, lost: NavalForce) {
    aoww_sim_naval_air::air_navy::navy_ops::sink(w, &CORE_NAVAL_AIR_HOST, owner, z, lost);
}

pub fn zone_force(w: &World, owner: CountryId, z: u16) -> NavalForce {
    aoww_sim_naval_air::air_navy::navy_ops::zone_force(w, &CORE_NAVAL_AIR_HOST, owner, z)
}

pub fn naval_work_day(w: &mut World, dockyards: &[i32]) -> Vec<(u32, i64)> {
    aoww_sim_naval_air::naval_construction::naval_work_day(w, &CORE_NAVAL_AIR_HOST, dockyards)
}

pub fn advance_naval_repair_returns(w: &mut World, hour: u32) {
    aoww_sim_naval_air::naval_repair_return::advance_naval_repair_returns(w, crate::sim::naval_air_rules(), hour);
}

pub fn repair_navigation_valid(w: &World, route: &[u32], leg: u32, progress_mm: u64) -> bool {
    aoww_sim_naval_air::naval_repair_return::repair_navigation_valid(w, route, leg, progress_mm)
}

pub fn repair_rendezvous(w: &World, owner: CountryId, origin: u32, from: u32) -> Option<Vec<u32>> {
    aoww_sim_naval_air::naval_repair_return::repair_rendezvous(w, &CORE_NAVAL_AIR_HOST, owner, origin, from)
}

pub fn named_naval_combat_hour(w: &mut World, hour: u32) -> BTreeSet<u16> {
    crate::sim::naval_ships::named_naval_combat_hour(w, hour)
}

pub fn begin_combat_repair_return(w: &mut World, id: u64, hour: u32) -> bool {
    aoww_sim_naval_air::naval_repair_return::begin_combat_repair_return(w, &CORE_NAVAL_AIR_HOST, id, hour)
}

pub fn naval_country_modifiers(w: &World, ship: &mut CombatShip) {
    aoww_sim_naval_air::naval_ships::naval_country_modifiers(w, &CORE_NAVAL_AIR_HOST, ship);
}

pub fn synchronize_naval_counts(w: &mut World, before: &[ForceCounts]) {
    aoww_sim_naval_air::naval_ships::synchronize_naval_counts(w, &CORE_NAVAL_AIR_HOST, before);
}

pub fn begin_naval_refit_voyage(w: &mut World, owner: CountryId, ship: u64, work: u64, port: u32) -> Result<(), String> {
    aoww_sim_naval_air::naval_refit_voyages::begin_naval_refit_voyage(w, &CORE_NAVAL_AIR_HOST, owner, ship, work, port)
}

pub fn state_naval_transfer_voyages(w: &mut World, b: &mut Bin) {
    crate::sim::naval_transfer_voyages::state_naval_transfer_voyages(w, b)
}

pub fn allied_port_allowances(w: &World) -> BTreeMap<(u16, u32), u32> {
    crate::sim::sea_supply::allied_port_allowances(w)
}

pub fn funded_sea_supply(w: &World, domestic: &crate::sim::supply::GroundSupplyPlan) -> SeaSupplyFunding {
    crate::sim::sea_supply::funded_sea_supply(w, domestic)
}

pub fn state_sea_supply(w: &mut World, b: &mut Bin) {
    crate::sim::sea_supply::state_sea_supply(w, b)
}

pub use crate::sim::supply::domestic_plan::domestic_supply_plan;

pub fn refresh_supply_demand(w: &mut World) {
    crate::sim::supply::domestic_plan::refresh_supply_demand(w)
}

pub fn rail_capacity_land(w: &mut World) {
    crate::sim::supply::seeds::rail_capacity_land(w)
}

pub use crate::sim::supply::seeds::supply_seeds;

pub fn spread_flow(st: &Static, supply_drop: &[i32], controller: &[aoww_types::CountryId], source: u32, seed: Flow, reach: &mut FlowReach) {
    crate::sim::spread_flow(st, supply_drop, controller, source, seed, reach)
}

pub fn convoy_route(w: &World, owner: CountryId, from: &[u32], to: &[u32], army: bool) -> Option<SeaRoute> {
    crate::sim::sea_access::convoy_route(w, owner, from, to, army)
}

pub fn convoy_route_open(w: &World, owner: CountryId, route: &SeaRoute, army: bool) -> bool {
    crate::sim::sea_access::convoy_route_open(w, owner, route, army)
}

pub fn invasion_sea_control(w: &World, owner: CountryId, route: &SeaRoute) -> bool {
    crate::sim::sea_access::invasion_sea_control(w, owner, route)
}

pub fn invasion_control_batch(w: &World, owner: CountryId) -> impl FnMut(&SeaRoute) -> bool + '_ {
    aoww_sim_naval_air::sea_access::invasion_control_batch(w, &CORE_NAVAL_AIR_HOST, owner)
}

pub fn sea_edge_allowed(w: &World, owner: CountryId, a: u32, b: u32, army: bool) -> bool {
    crate::sim::sea_access::sea_edge_allowed(w, owner, a, b, army)
}

pub fn rail_capacity_to_hubs(w: &mut World) {
    crate::sim::supply::seeds::rail_capacity_to_hubs(w)
}

pub fn damage_railway_edge(w: &mut World, a: u32, b: u32) -> bool {
    crate::sim::supply::railway::damage_railway_edge(w, a, b)
}

pub fn repairable_railway_segments(w: &World, owner: CountryId) -> Vec<(u32, u32, u32, u8)> {
    crate::sim::supply::railway::repairable_railway_segments(w, owner)
}

pub fn set_hub_motorization(w: &mut World, owner: CountryId, province: u32, level: u8) {
    crate::sim::supply::railway::set_hub_motorization(w, owner, province, level)
}

pub fn spill_logistics_railway_damage(w: &mut World, target: usize, victim: CountryId, day: u32, zone: usize, train_damage_micro: u64) {
    crate::sim::supply::railway::spill_logistics_railway_damage(w, target, victim, day, zone, train_damage_micro)
}

pub fn tick_railway_conversion_cooldowns(w: &mut World) {
    crate::sim::supply::railway::tick_railway_conversion_cooldowns(w)
}

pub fn tick_supply_disruption(w: &mut World) {
    crate::sim::supply::railway::tick_supply_disruption(w)
}

pub fn resolve_history_mio(w: &World, owner: CountryId, token: &str) -> Option<u32> {
    crate::script::resolve_history_mio(w, owner, token)
}

pub fn resolve_naval_license_version(
    w: &World,
    source: u16,
    hull: &str,
    version: Option<u32>,
    name: Option<&str>,
) -> Result<Option<String>, CommandError> {
    crate::sim::naval_construction::designs::resolve_naval_license_version(w, source, hull, version, name)
}

pub fn validate_naval_production_design(w: &World, owner: CountryId, hull: &str, variant: Option<&str>) -> Result<(), CommandError> {
    crate::sim::naval_construction::designs::validate_naval_production_design(w, owner, hull, variant)
}

pub fn activate_pending_naval_history(w: &mut World, owner: CountryId) {
    crate::sim::naval_construction::naming_history::activate_pending_naval_history(w, owner)
}

pub fn initialize_naval_history(w: &mut World) {
    crate::sim::naval_construction::naming_history::initialize_naval_history(w)
}

pub fn naval_repair_schedule(world: &World, dockyards: &[i32]) -> crate::naval_repair_scheduler::RepairSchedule {
    aoww_sim_naval_air::naval_construction::naval_repair_schedule(world, &CORE_NAVAL_AIR_HOST, dockyards)
}

pub fn naval_resource_need(world: &World) -> Vec<[i32; crate::sim::res::N]> {
    crate::sim::naval_construction::naval_resource_need(world)
}

pub fn apply_named_naval_port_damage(world: &mut World, ship: u64, hp_loss: f32, sync: &mut NavalStrikeSync) -> Result<(), String> {
    aoww_sim_naval_air::naval_construction::work_orders::apply_named_naval_port_damage(world, &CORE_NAVAL_AIR_HOST, ship, hp_loss, sync)
}

pub fn queue_named_ship_with_mio(
    world: &mut World,
    owner: CountryId,
    hull: &str,
    variant: Option<&str>,
    name: &str,
    port: u32,
    dockyards: u32,
    design_mio: Option<u32>,
    manufacturer: Option<u32>,
) -> Result<u64, CommandError> {
    crate::sim::naval_construction::work_orders::queue_named_ship_with_mio(
        world,
        owner,
        hull,
        variant,
        name,
        port,
        dockyards,
        design_mio,
        manufacturer,
    )
}

pub fn queue_ship_refit_with_mio(
    w: &mut World,
    owner: CountryId,
    ship: u64,
    hull: &str,
    variant: Option<&str>,
    dockyards: u32,
    design_mio: Option<u32>,
    manufacturer: Option<u32>,
) -> Result<u64, CommandError> {
    crate::sim::naval_construction::work_orders::queue_ship_refit_with_mio(
        w,
        owner,
        ship,
        hull,
        variant,
        dockyards,
        design_mio,
        manufacturer,
    )
}

pub fn resolve_naval_work_design(
    w: &World,
    owner: CountryId,
    hull: &str,
    variant: Option<&str>,
) -> Result<crate::naval_ship_catalog::ResolvedDesign, CommandError> {
    crate::sim::naval_construction::work_orders::resolve_naval_work_design(w, owner, hull, variant)
}

pub fn set_naval_manufacturer(world: &mut World, owner: CountryId, id: u64, manufacturer: Option<u32>) -> Result<(), String> {
    aoww_sim_naval_air::naval_construction::work_orders::set_naval_manufacturer(world, &CORE_NAVAL_AIR_HOST, owner, id, manufacturer)
}

pub fn initialize_naval_ships(w: &mut World, data: &GameData, copies: u32) {
    crate::sim::naval_ships::initialize_naval_ships(w, data, copies)
}
