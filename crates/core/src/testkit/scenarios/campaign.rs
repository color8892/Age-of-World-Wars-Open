use super::AirMissionAssessment;
use super::AirWing;
use super::BTreeMap;
use super::BTreeSet;
use super::Bin;
use super::CORE_ECONOMY_HOST;
use super::CORE_LAND_HOST;
use super::CORE_NAVAL_AIR_HOST;
use super::CORE_POLITICS_HOST;
use super::Command;
use super::CommandError;
use super::CountryId;
use super::EquipmentLots;
use super::Script;
use super::Static;
use super::World;
use crate::sim::CasSource;
use crate::sim::Division;
use crate::sim::Fleet;
use crate::sim::HashMap;
use aoww_air_combat::Force;
use aoww_air_combat::Losses;
use aoww_data::defines::Defines;
use aoww_navy::naval_search::SearchAccess;
use aoww_navy::naval_search::SearchIdentity;
use aoww_navy::naval_search::SearchTarget;
use aoww_navy::naval_ship_runtime::ShipInstance;
use aoww_sim_land::land_anti_air::CasAaExposure;
use aoww_sim_naval_air::air_combat::rules;
use aoww_sim_naval_air::paradrop::ParadropPlan;
use aoww_sim_politics::branch_doctrine_mastery::BranchMasteryContribution;

pub use crate::sim::combat::move_test_support::move_one_with_airborne_modifiers;

pub fn air_mission_assessment_at(w: &World, wing: &AirWing, hour: u64) -> AirMissionAssessment {
    aoww_sim_naval_air::air_operations::air_mission_assessment_at(w, &CORE_NAVAL_AIR_HOST, wing, hour)
}

pub fn province_weight(st: &Static, p: usize) -> u64 {
    crate::sim::air_operations::province_weight(st, p)
}

pub fn gain_air_wing_xp(w: &mut World, id: u32, gain: f64, cap: f64) {
    aoww_sim_naval_air::air_training::gain_air_wing_xp(w, &CORE_NAVAL_AIR_HOST, id, gain, cap);
}

pub fn aircraft_batch_mission_supported(w: &World, wing: &AirWing, id: Option<u32>) -> bool {
    crate::sim::aircraft_designs::aircraft_batch_mission_supported(w, wing, id)
}

pub fn aircraft_wing_batches(w: &World, wing: &AirWing) -> Vec<(Option<u32>, u32)> {
    crate::sim::aircraft_designs::aircraft_wing_batches(w, wing)
}

pub fn add_timed_doctrine_mastery(w: &mut World, owner: CountryId, block: &Script, bonus: bool) -> Result<(), String> {
    crate::sim::branch_doctrine_mastery::add_timed_doctrine_mastery(w, owner, block, bonus)
}

pub fn doctrine_mastery_bank(w: &World, owner: CountryId, track: &str) -> u32 {
    crate::sim::branch_doctrine_mastery::doctrine_mastery_bank(w, owner, track)
}

pub fn doctrine_mastery_gain_factor(w: &World, owner: CountryId, track: &str) -> Option<f64> {
    crate::sim::branch_doctrine_mastery::doctrine_mastery_gain_factor(w, owner, track)
}

pub fn grant_script_doctrine_mastery(w: &mut World, owner: CountryId, block: &Script) -> Result<(), String> {
    crate::sim::branch_doctrine_mastery::grant_script_doctrine_mastery(w, owner, block)
}

pub fn prepare_active_air_unit_mastery(world: &World, hours: u32) -> Vec<BranchMasteryContribution> {
    crate::sim::branch_doctrine_mastery::prepare_active_air_unit_mastery(world, hours)
}

pub fn prepare_active_naval_mission_mastery(w: &World, hours: u32) -> Vec<BranchMasteryContribution> {
    crate::sim::branch_doctrine_mastery::prepare_active_naval_mission_mastery(w, hours)
}

pub fn prepare_naval_unit_mastery(w: &World, exposure: &[(u64, u32, bool)], training: bool) -> Vec<BranchMasteryContribution> {
    crate::sim::branch_doctrine_mastery::prepare_naval_unit_mastery(w, exposure, training)
}

pub fn settle_branch_unit_mastery(w: &mut World, prepared: &[BranchMasteryContribution], accepted_zones: &BTreeSet<u16>) {
    crate::sim::branch_doctrine_mastery::settle_branch_unit_mastery(w, prepared, accepted_zones)
}

pub fn tick_daily_doctrine_mastery(w: &mut World) {
    crate::sim::branch_doctrine_mastery::tick_daily_doctrine_mastery(w)
}

pub fn use_doctrine_mastery_bank(w: &mut World, owner: CountryId, track: &str, amount: f64) -> Result<(), crate::sim::CommandError> {
    crate::sim::branch_doctrine_mastery::use_doctrine_mastery_bank(w, owner, track, amount)
}

pub fn apply_carrier_cycle_losses(w: &mut World, losses: &BTreeMap<(u16, u32, u32), u32>) -> bool {
    aoww_sim_naval_air::carrier_battle::apply_carrier_cycle_losses(w, &CORE_NAVAL_AIR_HOST, losses)
}

pub fn set_carrier_offensive_stance(w: &mut World, owner: CountryId, ship: u64, stance: u8) -> Result<(), CommandError> {
    crate::sim::carrier_battle::set_carrier_offensive_stance(w, owner, ship, stance)
}

pub fn settle(zone: u16, day: u32, forces: &[Force], at_war: impl Fn(u16, u16) -> bool, d: &Defines) -> Vec<Losses> {
    aoww_air_combat::settle(zone, day, forces, at_war, &rules(d))
}

pub fn tick_carrier_recoveries(world: &mut World, hour: u64) {
    crate::sim::carrier_recovery::tick_carrier_recoveries(world, hour)
}

pub fn cas_window_sources(world: &crate::sim::World, front: &[u32], absolute_hour: u32) -> Vec<CasSource> {
    crate::sim::combat::cas::cas_window_sources(world, front, absolute_hour)
}

pub fn civilian_construction_coverage(
    w: &World,
    own: f32,
    total_civ: i64,
    received: &[(u16, i64)],
    coverage: impl Fn(usize) -> f32,
) -> f32 {
    crate::sim::energy::civilian_construction_coverage(w, own, total_civ, received, coverage)
}

pub fn energy_demand(w: &World, c: usize, factories: i32) -> (f32, f32) {
    aoww_sim_economy::energy::energy_demand(w, &CORE_ECONOMY_HOST, c, factories)
}

pub fn energy_inputs_checked(w: &World) -> Result<(), String> {
    crate::sim::energy::energy_inputs_checked(w)
}

pub fn state_energy_consumption_modifier(w: &World, owner: CountryId, state: usize) -> Option<f64> {
    aoww_sim_economy::energy::state_energy_consumption_modifier(w, &CORE_ECONOMY_HOST, owner, state)
}

pub fn add_faction_initiative(w: &mut World, owner: CountryId, amount: f64) -> Result<(), String> {
    crate::sim::faction_theaters::add_faction_initiative(w, owner, amount)
}

pub fn faction_theater_unit_mastery_bonus(w: &World, owner: CountryId, province: u32) -> Option<f64> {
    aoww_sim_politics::faction_theaters::faction_theater_unit_mastery_bonus(w, &CORE_POLITICS_HOST, owner, province)
}

pub fn tick_ideas(w: &mut World) {
    crate::sim::idea_lifecycle::tick_ideas(w)
}

pub fn land_aa_receipts_valid(w: &World) -> bool {
    crate::sim::land_anti_air::land_aa_receipts_valid(w)
}

pub fn rounded_loss(key: (u16, u32, Option<u32>, u32), planes: f64, expected: f64, available: u32) -> u32 {
    aoww_sim_land::land_anti_air::rounded_loss(key, planes, expected, available)
}

pub fn settle_land_aa_losses(world: &mut World, rows: &[CasAaExposure]) -> bool {
    crate::sim::land_anti_air::settle_land_aa_losses(world, rows)
}

pub fn equipment_delivery_ratio(w: &World, d: &Division) -> u16 {
    aoww_sim_economy::logistics_runtime::equipment_delivery_ratio(w, &CORE_ECONOMY_HOST, d)
}

pub fn equipment_delivery_ratio_with_reach(w: &World, d: &Division, reach: &[bool]) -> u16 {
    aoww_sim_economy::logistics_runtime::equipment_delivery_ratio_with_reach(w, &CORE_ECONOMY_HOST, d, reach)
}

pub fn equipment_delivery_ratios(w: &World) -> HashMap<u32, u16> {
    crate::sim::logistics_runtime::equipment_delivery_ratios(w)
}

pub fn reinforcement_route_days(w: &World, owner: CountryId) -> Vec<f32> {
    aoww_sim_economy::logistics_runtime::reinforcement_route_days(w, &CORE_ECONOMY_HOST, owner)
}

pub fn reinforcement_route_days_with_sea(w: &World, owner: CountryId, sea: &[crate::sim::sea_supply::FundedSeaSupplyRoute]) -> Vec<f32> {
    crate::sim::logistics_runtime::reinforcement_route_days_with_sea(w, owner, sea)
}

pub fn reinforcement_sea_routes(w: &World) -> Vec<crate::sim::sea_supply::FundedSeaSupplyRoute> {
    crate::sim::logistics_runtime::reinforcement_sea_routes(w)
}

pub fn reinforcement_speed(days: f32, d: &crate::defines::Defines) -> f64 {
    aoww_sim_economy::logistics_runtime::reinforcement_speed(days, d)
}

pub fn state_logistics_buildings(w: &mut World, b: &mut Bin) {
    crate::sim::logistics_runtime::state_logistics_buildings(w, b)
}

pub fn military_spirit_cost_factor(w: &World, owner: CountryId, key: &str) -> Result<f64, String> {
    aoww_sim_land::military_spirit_cost::military_spirit_cost_factor(w, &CORE_LAND_HOST, owner, key)
}

pub fn set_military_spirit(w: &mut World, owner: CountryId, id: &str) -> Result<(), CommandError> {
    crate::sim::military_spirits::set_military_spirit(w, owner, id)
}

pub fn naval_recon_ship_zone(w: &World, id: u64) -> Option<u16> {
    crate::sim::naval_air_recon::naval_recon_ship_zone(w, id)
}

pub fn prune_naval_condition(w: &mut World) {
    aoww_sim_naval_air::naval_condition::prune_naval_condition(w, &CORE_NAVAL_AIR_HOST);
}

pub fn naval_refit_docked(w: &World, ship: u64, port: u32) -> bool {
    aoww_sim_naval_air::naval_refit_voyages::naval_refit_docked(w, ship, port)
}

pub fn naval_search_identity(w: &World, target: SearchTarget) -> Option<SearchIdentity> {
    aoww_sim_naval_air::naval_spotting::naval_search_identity(w, &CORE_NAVAL_AIR_HOST, target)
}

pub fn naval_search_ship_allowed(w: &World, observer: u16, ship: u64, hour: u64, access: SearchAccess) -> bool {
    aoww_sim_naval_air::naval_spotting::naval_search_ship_allowed(w, &CORE_NAVAL_AIR_HOST, observer, ship, hour, access)
}

pub fn navy_leader_has_trait(w: &World, ch: u32, name: &str) -> bool {
    crate::sim::navy_character_traits::navy_leader_has_trait(w, ch, name)
}

pub fn schedule_nuclear_strike(w: &mut World, actor: u16, target: u32, kind: u8, consume: bool) -> Result<u32, String> {
    crate::sim::nuclear_strikes::schedule_nuclear_strike(w, actor, target, kind, consume)
}

pub fn tick_resistance_activity(world: &mut World) {
    crate::sim::occupation::tick_resistance_activity(world)
}

pub fn prospective_airborne_flight(
    w: &World,
    owner: CountryId,
    division: u32,
    target: u32,
    plan: &ParadropPlan,
) -> Result<aoww_world::state::airborne_flight::AirborneFlight, String> {
    aoww_sim_naval_air::paradrop::prospective_airborne_flight(w, &CORE_NAVAL_AIR_HOST, owner, division, target, plan)
}

pub fn port_strike(w: &mut World, zone: usize, owner: CountryId, attackers: i32, zone_states: &[usize]) {
    crate::sim::port_strike::port_strike(w, zone, owner, attackers, zone_states)
}

pub fn docked_enemy_ships(w: &World, owner: CountryId, s: usize) -> Vec<(u64, f32)> {
    aoww_sim_naval_air::port_strike::docked_enemy_ships(w, owner, s)
}

pub fn ship_strike_profile(w: &World, ship: &crate::naval_ship_runtime::ShipInstance) -> (f64, f64) {
    crate::sim::port_strike::ship_strike_profile(w, ship)
}

pub fn tick_raid_travel(world: &mut World, hour: u64) {
    crate::sim::raids::execution::tick_raid_travel(world, hour)
}

pub fn change_state_resource(w: &mut World, state: usize, resource: usize, amount: i32, days: u32) -> Result<(), &'static str> {
    crate::sim::resource_effects::change_state_resource(w, state, resource, amount, days)
}

pub fn add_timed_unit_leader_trait(w: &mut World, character: u32, name: &str, days: u32, hour: u64) -> bool {
    crate::sim::timed_leader_traits::add_timed_unit_leader_trait(w, character, name, days, hour)
}

pub fn tick_timed_unit_leader_traits(w: &mut World, hour: u64) {
    crate::sim::timed_leader_traits::tick_timed_unit_leader_traits(w, hour)
}

pub fn sea_trade_ports(w: &World, owner: CountryId) -> Vec<u32> {
    crate::sim::trade::sea_trade_ports(w, owner)
}

pub fn add_train_stock(w: &mut World, owner: CountryId, model: Option<u32>, amount: i64) -> Result<i64, String> {
    crate::sim::train_inventory::add_train_stock(w, owner, model, amount)
}

pub fn clear_train_inventory_owner(w: &mut World, owner: CountryId) -> Result<(), String> {
    aoww_sim_land::train_inventory::clear_train_inventory_owner(w, &CORE_LAND_HOST, owner)
}

pub fn put_train_stock(w: &mut World, owner: CountryId, amount: i64, lots: EquipmentLots) -> Result<(), String> {
    crate::sim::train_inventory::put_train_stock(w, owner, amount, lots)
}

pub fn take_train_stock(w: &mut World, owner: CountryId, want: i64) -> Result<(i64, EquipmentLots), String> {
    crate::sim::train_inventory::take_train_stock(w, owner, want)
}

pub fn transfer_train_stock(w: &mut World, from: u16, to: u16, want: i64) -> Result<i64, String> {
    crate::sim::train_inventory::transfer_train_stock(w, from, to, want)
}

pub fn award_theater_mastery_transfer(w: &mut World, recipient: u16, track: &str, milli: f64) {
    aoww_sim_land::unit_doctrine_mastery::award_theater_mastery_transfer(w, &CORE_LAND_HOST, recipient, track, milli);
}

pub fn raw_unit_mastery_milli(w: &World, contribution: u64, day: u32) -> u32 {
    aoww_sim_land::unit_doctrine_mastery::raw_unit_mastery_milli(w, &CORE_LAND_HOST, contribution, day)
}

pub fn naval_fleet_in_combat_hour(w: &World, f: &Fleet, hour: u64) -> bool {
    crate::sim::unit_fuel::activity::naval_fleet_in_combat_hour(w, f, hour)
}

pub fn naval_ship_base_fuel_hour(w: &World, ship: &ShipInstance) -> f64 {
    crate::sim::unit_fuel::base_fuel::naval_ship_base_fuel_hour(w, ship)
}

pub fn reconcile_unit_fuel_buffers(w: &mut World) {
    crate::sim::unit_fuel::buffers::reconcile_unit_fuel_buffers(w)
}

pub fn prepare_unit_fuel_hour(w: &mut World, hour: u64) {
    aoww_sim_land::unit_fuel::prepare::prepare_unit_fuel_hour(w, &CORE_LAND_HOST, hour);
}

pub fn prepare_unit_fuel_hour_with_reach(w: &mut World, hour: u64, reach: &[bool]) {
    crate::sim::unit_fuel::prepare::prepare_unit_fuel_hour_with_reach(w, hour, reach)
}

pub fn unit_fuel_valid(w: &World) -> bool {
    crate::sim::unit_fuel::ratios::unit_fuel_valid(w)
}

pub fn clear_war_goal_origins_of(w: &mut World, country: CountryId) {
    crate::sim::war_goal_origins::clear_war_goal_origins_of(w, country)
}

pub fn prune_war_goal_origins(w: &mut World) {
    crate::sim::war_goal_origins::prune_war_goal_origins(w)
}

pub fn war_goal_origins_valid(w: &World) -> bool {
    aoww_sim_politics::war_goal_origins::war_goal_origins_valid(w)
}

pub fn tick_army_exercise(w: &mut World) {
    crate::sim::world_army::tick_army_exercise(w)
}

pub fn apply(w: &mut World, cmd: &Command) {
    crate::sim::world_commands::apply(w, cmd)
}

pub fn set_state_core(w: &mut World, state: usize, country: CountryId, enabled: bool) {
    crate::sim::world_map_state::set_state_core(w, state, country, enabled)
}

pub fn reinforce_divisions(w: &mut World, st: &Static) {
    crate::sim::world_recruitment::reinforce_divisions(w, st)
}
