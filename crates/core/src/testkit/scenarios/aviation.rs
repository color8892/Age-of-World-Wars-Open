use super::{
    AirMission, AirMissionAssessment, AirWing, AirWingType, AircraftDesignProfile, Bin, BorderWarSide, BuildingKind, CORE_ECONOMY_HOST,
    CORE_LAND_HOST, CORE_NAVAL_AIR_HOST, CountryId, Script, TransportFlight, TransportFlightBatch, TransportSortie, World,
};

pub fn step_air(w: &mut World) {
    crate::sim::air_navy::air_ops::step_air(w)
}

pub fn air_zone_in_range(w: &World, wing_type: AirWingType, base_state: u16, zone: u16) -> bool {
    crate::sim::cmd_air_navy::air_zone_in_range(w, wing_type, base_state, zone)
}

pub fn reinforce_wings_and_fleets(world: &mut World) {
    crate::sim::air_navy::reinforce_wings_and_fleets(world)
}

pub fn air_combat(world: &mut World) {
    aoww_sim_naval_air::air_navy::air_ops::air_combat(world, &CORE_NAVAL_AIR_HOST);
}

pub fn air_mission_base_assessment(w: &World, wing: &AirWing) -> AirMissionAssessment {
    crate::sim::air_operations::air_mission_base_assessment(w, wing)
}

pub fn air_mission_base_assessment_with_fuel_at(w: &World, wing: &AirWing, fuel_factor: f64, hour: Option<u64>) -> AirMissionAssessment {
    aoww_sim_naval_air::air_operations::air_mission_base_assessment_with_fuel_at(w, &CORE_NAVAL_AIR_HOST, wing, fuel_factor, hour)
}

pub fn prepare_air_flights_day(world: &mut World) {
    aoww_sim_naval_air::air_training::prepare_air_flights_day(world, &CORE_NAVAL_AIR_HOST);
}

pub fn aircraft_batch_payload(w: &World, wing: &AirWing, id: Option<u32>, key: &str) -> f64 {
    crate::sim::aircraft_designs::aircraft_batch_payload(w, wing, id, key)
}

pub fn aircraft_completed_strike_stat_at(w: &World, wing: &AirWing, province: usize, key: &str) -> f64 {
    crate::sim::aircraft_designs::aircraft_completed_strike_stat_at(w, wing, province, key)
}

pub fn aircraft_design_profile(w: &World, id: u32) -> Option<&AircraftDesignProfile> {
    crate::sim::aircraft_designs::aircraft_design_profile(w, id)
}

pub fn aircraft_design_profiles_valid(world: &World) -> bool {
    crate::sim::aircraft_designs::aircraft_design_profiles_valid(world)
}

pub fn aircraft_sorties_at(w: &World, wing: &AirWing, province: usize) -> u32 {
    crate::sim::aircraft_designs::aircraft_sorties_at(w, wing, province)
}

pub fn burn_fuel(w: &mut World) {
    crate::sim::production::burn_fuel(w)
}

pub fn tick_training_missions(w: &mut World) {
    crate::sim::training_missions::tick_training_missions(w)
}

pub fn air_strike_strength(world: &World, owner: CountryId, zone: u16, mission: AirMission, state: usize) -> f64 {
    aoww_sim_naval_air::air_operations::air_strike_strength(world, &CORE_NAVAL_AIR_HOST, owner, zone, mission, state)
}

pub fn state_air_recon(w: &mut World, b: &mut Bin) {
    crate::sim::air_recon::state_air_recon(w, b)
}

pub fn air_wing_experience_bonus(world: &World, wing: u32) -> crate::defines::AirWingExperienceModifiers {
    aoww_sim_naval_air::air_training::air_wing_experience_bonus(world, &CORE_NAVAL_AIR_HOST, wing)
}

pub fn award_air_combat_wing_xp(world: &mut World, sorties: &[(u32, u16, u16, u32)], zones: &std::collections::BTreeSet<u16>) {
    aoww_sim_naval_air::air_training::award_air_combat_wing_xp(world, &CORE_NAVAL_AIR_HOST, sorties, zones);
}

pub fn award_air_ground_target(
    world: &mut World,
    owner: CountryId,
    mission: AirMission,
    province: usize,
    plane_limit: f64,
    hour: Option<u32>,
) {
    aoww_sim_naval_air::air_training::award_air_ground_target(world, &CORE_NAVAL_AIR_HOST, owner, mission, province, plane_limit, hour);
}

pub fn award_air_mission_completion(world: &mut World, id: u32, flown: f64) {
    aoww_sim_naval_air::air_training::award_air_mission_completion(world, &CORE_NAVAL_AIR_HOST, id, flown);
}

pub fn reconcile_air_wing_pilots(world: &mut World) {
    crate::sim::air_training::reconcile_air_wing_pilots(world)
}

pub fn state_air_flights(world: &mut World, b: &mut Bin) {
    crate::sim::air_training::state_air_flights(world, b)
}

pub fn state_naval_air_recon(w: &mut World, b: &mut Bin) {
    crate::sim::naval_air_recon::state_naval_air_recon(w, b)
}

pub use crate::sim::air_operations::air_mission_order_error;

pub use crate::sim::air_operations::air_mission_assessment;

pub fn add_air_wing_experience(world: &mut World, wing: u32, gain: i32) {
    crate::sim::raids::setup::add_air_wing_experience(world, wing, gain)
}

pub fn seal(payload: Vec<u8>) -> Vec<u8> {
    crate::save::seal(payload)
}

pub fn queue_repairs(w: &mut World, c: u16) -> usize {
    crate::country_ai::queue_repairs(w, c)
}

pub fn change_reactor_levels(w: &mut World, state: usize, kind: BuildingKind, change: i32) -> bool {
    crate::sim::nuclear::change_reactor_levels(w, state, kind, change)
}

pub fn damage_reactor(w: &mut World, state: usize, kind: BuildingKind, damage: f64) -> bool {
    crate::sim::nuclear::damage_reactor(w, state, kind, damage)
}

pub fn repair_reactor(w: &mut World, country: CountryId, state: usize, kind: BuildingKind) -> bool {
    crate::sim::nuclear::repair_reactor(w, country, state, kind)
}

pub fn tick_nuclear_production(w: &mut World) {
    crate::sim::nuclear::tick_nuclear_production(w)
}

pub fn character_scope_trigger(w: &World, s: &Script, root: u16, character: u32) -> Option<bool> {
    crate::script::character_scope_trigger(w, s, root, character)
}

pub fn border_hour_state_valid(w: &World) -> bool {
    crate::sim::border_war::border_hour_state_valid(w)
}

pub fn border_war_participant_ids(w: &World) -> std::collections::BTreeSet<u32> {
    crate::sim::border_war::border_war_participant_ids(w)
}

pub fn border_war_power(w: &World, side: &BorderWarSide, width: u32) -> (f64, Vec<usize>) {
    aoww_sim_land::border_war::border_war_power(w, &CORE_LAND_HOST, side, width)
}

pub fn reconcile_border_hour_units(w: &mut World) {
    crate::sim::border_war::reconcile_border_hour_units(w)
}

pub fn state_border_wars(world: &mut World, b: &mut Bin) {
    crate::sim::border_war::state_border_wars(world, b)
}

pub fn tick_border_wars_hour(world: &mut World, hour: u64) {
    crate::sim::border_war::tick_border_wars_hour(world, hour)
}

pub fn tick_border_wars(w: &mut World) {
    aoww_sim_land::border_war::tick_border_wars(w, &CORE_LAND_HOST);
}

pub fn select_border_war_leader(w: &World, country: CountryId, score: Option<&crate::pdx::Script>, root: u16) -> Option<u32> {
    crate::sim::border_war::select_border_war_leader(w, country, score, root)
}

pub fn character_in_border_war(w: &World, character: u32) -> bool {
    crate::sim::border_war::character_in_border_war(w, character)
}

pub fn add_leader_skill(w: &mut World, character: u32, stat: usize, points: i32) {
    crate::sim::leaders::add_leader_skill(w, character, stat, points)
}

pub fn commit_transport_flight(world: &mut World, flight: TransportFlight, mission: usize) -> Result<(), String> {
    aoww_sim_naval_air::transport_planes::commit_transport_flight(world, &CORE_NAVAL_AIR_HOST, flight, mission)
}

pub fn intercept_air_supply_transports(world: &mut World) {
    aoww_sim_naval_air::transport_planes::intercept_air_supply_transports(world, &CORE_NAVAL_AIR_HOST);
}

pub fn transport_flight_batches(w: &World, wing: &AirWing, requested: u32, targets: &[usize]) -> Option<Vec<TransportFlightBatch>> {
    aoww_sim_naval_air::transport_planes::transport_flight_batches(w, &CORE_NAVAL_AIR_HOST, wing, requested, targets)
}

pub fn transport_interception(
    w: &World,
    wing: &AirWing,
    sorties: u32,
    provinces: &[usize],
    zones: &[u16],
    distance: f64,
) -> TransportSortie {
    aoww_sim_naval_air::transport_planes::transport_interception(w, &CORE_NAVAL_AIR_HOST, wing, sorties, provinces, zones, distance)
}

pub fn transport_interception_batches(
    w: &World,
    wing: &AirWing,
    batches: Vec<TransportFlightBatch>,
    provinces: &[usize],
    zones: &[u16],
    distance: f64,
) -> TransportFlight {
    aoww_sim_naval_air::transport_planes::transport_interception_batches(w, &CORE_NAVAL_AIR_HOST, wing, batches, provinces, zones, distance)
}

pub fn aircraft_coverage_fraction(w: &World, wing: &AirWing, province: usize) -> f64 {
    crate::sim::aircraft_designs::aircraft_coverage_fraction(w, wing, province)
}

pub fn reconcile_carrier_air_wings(world: &mut World) {
    crate::sim::carrier_aircraft::reconcile_carrier_air_wings(world)
}

pub fn paradrop_air_route_provinces(w: &World, base_state: u16, target: usize) -> Option<Vec<usize>> {
    crate::sim::paradrop::paradrop_air_route_provinces(w, base_state, target)
}

pub fn paradrop_air_route_zones(w: &World, base_state: u16, target: usize) -> Option<Vec<u16>> {
    aoww_sim_naval_air::paradrop::paradrop_air_route_zones(w, base_state, target)
}

pub fn deliver_air_supply(w: &mut World) {
    aoww_sim_economy::supply::railway::deliver_air_supply(w, &CORE_ECONOMY_HOST);
}

pub fn establish_attache(w: &mut World, sender: CountryId, receiver: CountryId) -> bool {
    crate::sim::attache::establish_attache(w, sender, receiver)
}

pub fn add_unit_doctrine_mastery(w: &mut World, owner: CountryId, track: &str, amount: f64) {
    aoww_sim_land::unit_doctrine_mastery::add_unit_doctrine_mastery(w, &CORE_LAND_HOST, owner, track, amount);
}

pub fn gain_land_unit_mastery(w: &mut World, exposure: &[(u32, u32)], training: bool) {
    crate::sim::unit_doctrine_mastery::gain_land_unit_mastery(w, exposure, training)
}

pub fn state_unit_mastery(w: &mut World, b: &mut Bin) {
    crate::sim::unit_doctrine_mastery::state_unit_mastery(w, b)
}

pub fn unit_mastery_month_days(w: &World) -> u32 {
    aoww_sim_land::unit_doctrine_mastery::unit_mastery_month_days(w, &CORE_LAND_HOST)
}

pub fn set_grand_doctrine(w: &mut World, owner: CountryId, doctrine: &str) {
    crate::sim::air_navy::set_grand_doctrine(w, owner, doctrine)
}

pub fn assign_battle_plans(w: &mut World) {
    crate::sim::battle_plan::assign_battle_plans(w)
}

pub use crate::sim::equipment_combat::named_division_combat;

pub use crate::atomic_slices::atomic_i32;
