use super::AirMission;
use super::AirMissionAssessment;
use super::AirWing;
use super::BTreeMap;
use super::BTreeSet;
use super::Bin;
use super::CORE_LAND_HOST;
use super::CORE_NAVAL_AIR_HOST;
use super::CommandError;
use super::CountryId;
use super::Static;
use super::World;
use crate::sim::AceBonus;
use crate::sim::air_combat;
use crate::sim::equipment_inventory;
use aoww_air_combat::Force;
use aoww_air_combat::Losses;
use aoww_air_service::AircraftServiceLedger;
use aoww_air_service::SortieBatch;
use aoww_air_service::SortieError;
use aoww_data::aircraft_design_validation::SubmissionPreview;
use aoww_data::defines::Defines;
use aoww_navy::naval_ship_runtime::ShipId;
use aoww_sim_naval_air::aces::Sortie;
use aoww_sim_naval_air::air_combat::rules;
use aoww_sim_naval_air::air_defense::AirDetection;
use aoww_sim_naval_air::air_operations::AirMissionBatchCache;
use aoww_sim_naval_air::air_operations::AirOwnerContacts;
use aoww_sim_naval_air::aircraft_service::ModelSource;
use aoww_sim_naval_air::carrier_aircraft::BasePlaneTotals;
use aoww_sim_naval_air::maritime_search_memo::Counts;

pub fn ace_bonus(w: &World, wing: u32, count: u32) -> AceBonus {
    aoww_sim_naval_air::aces::ace_bonus(w, wing, count)
}

pub fn ace_combat_outcomes(w: &mut World, sorties: &[Sortie]) {
    aoww_sim_naval_air::aces::ace_combat_outcomes(w, &CORE_NAVAL_AIR_HOST, sorties);
}

pub fn ace_sorties(world: &World) -> Vec<Sortie> {
    aoww_sim_naval_air::aces::ace_sorties(world)
}

pub fn add_ace(w: &mut World, owner: CountryId, name: &str, surname: &str, callsign: &str, kind: &str) -> bool {
    crate::sim::aces::add_ace(w, owner, name, surname, callsign, kind)
}

pub fn tick_aces(world: &mut World) {
    crate::sim::aces::tick_aces(world)
}

pub fn air_detection_at(w: &World, owner: CountryId, zone: u16, hour: u64) -> AirDetection {
    aoww_sim_naval_air::air_defense::air_detection_at(w, &CORE_NAVAL_AIR_HOST, owner, zone, hour)
}

pub fn air_detection_with_assessments(
    w: &World,
    owner: CountryId,
    zone: u16,
    hour: u64,
    assessments: &[AirMissionAssessment],
) -> AirDetection {
    crate::sim::air_defense::air_detection_with_assessments(w, owner, zone, hour, assessments)
}

pub fn escorts_assigned(f: &Force, d: &Defines) -> u32 {
    aoww_sim_naval_air::air_combat::escorts_assigned(f, d)
}

pub fn settle_with_detection(
    zone: u16,
    day: u32,
    forces: &[Force],
    at_war: impl Fn(u16, u16) -> bool,
    d: &Defines,
    detected: impl Fn(u16) -> f64,
) -> Vec<Losses> {
    aoww_air_combat::settle_with_detection(zone, day, forces, at_war, &rules(d), detected)
}

pub fn enemy_aa_superiority_reduction(w: &World, owner: CountryId, zone: u16) -> i32 {
    aoww_sim_naval_air::air_defense::enemy_aa_superiority_reduction(w, owner, zone)
}

pub fn state_aa_strike_losses(w: &mut World, owner: CountryId, zone: u16, mission: AirMission, s: usize) -> u32 {
    aoww_sim_naval_air::air_defense::state_aa_strike_losses(w, &CORE_NAVAL_AIR_HOST, owner, zone, mission, s)
}

pub fn state_air_defense(w: &mut World, b: &mut Bin) {
    crate::sim::air_defense::state_air_defense(w, b)
}

pub fn accrue_air_field_experience(w: &mut World, owner: CountryId, gain: f64) {
    aoww_sim_naval_air::air_hour_runtime::accrue_air_field_experience(w, &CORE_NAVAL_AIR_HOST, owner, gain);
}

pub fn air_search_detections(
    w: &World,
    keys: &[(u16, u16)],
    hour: u64,
    assessments: &[aoww_sim_naval_air::AirMissionAssessment],
) -> Vec<aoww_sim_naval_air::air_defense::AirDetection> {
    aoww_sim_naval_air::air_hour_runtime::air_search_detections(w, &CORE_NAVAL_AIR_HOST, keys, hour, assessments)
}

pub fn refresh_air_operation_presence_with_assessments(w: &mut World, assessments: &[aoww_sim_naval_air::AirMissionAssessment]) {
    aoww_sim_naval_air::air_navy::air_ops::refresh_air_operation_presence_with_assessments(w, &CORE_NAVAL_AIR_HOST, assessments);
}

pub fn refresh_air_presence_and_resolve_strikes(w: &mut World) {
    aoww_sim_naval_air::air_navy::air_ops::refresh_air_presence_and_resolve_strikes(w, &CORE_NAVAL_AIR_HOST);
}

pub fn step_navy(w: &mut World) {
    crate::sim::air_navy::navy_ops::step_navy(w)
}

pub fn air_mission_assessment_batch_at(w: &World, hour: u64) -> Vec<AirMissionAssessment> {
    aoww_sim_naval_air::air_operations::air_mission_assessment_batch_at(w, &CORE_NAVAL_AIR_HOST, hour)
}

pub fn air_mission_assessment_batch_where(w: &World, keep: impl FnMut(&AirWing) -> bool) -> Vec<Option<AirMissionAssessment>> {
    aoww_sim_naval_air::air_operations::air_mission_assessment_batch_where(w, &CORE_NAVAL_AIR_HOST, keep)
}

pub fn air_mission_assessment_cached_for_test(
    w: &World,
    wing: &AirWing,
    hour: u64,
    cache: &mut AirMissionBatchCache,
) -> AirMissionAssessment {
    aoww_sim_naval_air::air_operations::air_mission_assessment_cached_for_test(w, &CORE_NAVAL_AIR_HOST, wing, hour, cache)
}

pub fn air_mission_base_assessment_cached(w: &World, wing: &AirWing, cache: &mut AirMissionBatchCache) -> AirMissionAssessment {
    aoww_sim_naval_air::air_operations::air_mission_base_assessment_cached(w, &CORE_NAVAL_AIR_HOST, wing, cache)
}

pub fn air_mission_batch_cache(w: &World) -> AirMissionBatchCache {
    aoww_sim_naval_air::air_operations::air_mission_batch_cache(w)
}

pub fn air_owner_contacts(world: &World) -> AirOwnerContacts {
    crate::sim::air_operations::air_owner_contacts(world)
}

pub fn air_zone_coverage(w: &World, kind: crate::sim::AirWingType, base: u16, zone: u16) -> f64 {
    crate::sim::air_operations::air_zone_coverage(w, kind, base, zone)
}

pub fn cas_sorties_at(st: &Static, wings: &[AirWing], province: usize, owner: CountryId, hour: u32) -> f32 {
    crate::sim::air_operations::cas_sorties_at(st, wings, province, owner, hour)
}

pub fn daily_night_effect(night_factor: f32, night_fraction: f64) -> f64 {
    crate::sim::air_operations::daily_night_effect(night_factor, night_fraction)
}

pub fn fighter_sorties_at(st: &Static, wings: &[AirWing], province: usize, owner: CountryId) -> u32 {
    aoww_sim_naval_air::air_operations::fighter_sorties_at(st, wings, province, owner)
}

pub fn recon_areas(w: &World, wing: &AirWing) -> Vec<(usize, f64)> {
    aoww_sim_naval_air::air_recon::recon_areas(w, &CORE_NAVAL_AIR_HOST, wing)
}

pub fn tick_air_recon(world: &mut World) {
    aoww_sim_naval_air::air_recon::tick_air_recon(world, &CORE_NAVAL_AIR_HOST);
}

pub fn state_air_transport(w: &mut World, b: &mut Bin) {
    crate::sim::air_transport::state_air_transport(w, b)
}

pub fn transport_command_power_cost(w: &World, planes: u32, mission: usize) -> i32 {
    aoww_sim_naval_air::air_transport::transport_command_power_cost(w, planes, mission)
}

pub fn transport_fuel_cost(w: &World, planes: u32, mission: usize) -> i64 {
    aoww_sim_naval_air::air_transport::transport_fuel_cost(w, planes, mission)
}

pub fn aircraft_ground_support_at(w: &World, owner: CountryId, province: usize, hour: u32) -> (f32, f32) {
    crate::sim::aircraft_designs::aircraft_ground_support_at(w, owner, province, hour)
}

pub fn aircraft_preview(
    w: &World,
    owner: CountryId,
    airframe: &str,
    modules: &BTreeMap<String, String>,
) -> Result<SubmissionPreview, CommandError> {
    crate::sim::aircraft_designs::aircraft_preview(w, owner, airframe, modules)
}

pub fn air_accidents(world: &mut World) {
    aoww_sim_naval_air::aircraft_service::air_accidents(world, &CORE_NAVAL_AIR_HOST);
}

pub fn air_wing_weather_accidents(world: &World, w: &AirWing) -> f64 {
    aoww_sim_naval_air::aircraft_service::air_wing_weather_accidents(world, &CORE_NAVAL_AIR_HOST, w)
}

pub fn aircraft_combat_group_role(w: &World, wing: &AirWing) -> Option<air_combat::GroupRole> {
    crate::sim::aircraft_service::aircraft_combat_group_role(w, wing)
}

pub fn aircraft_sortie_batches(
    w: &World,
    ledger: &AircraftServiceLedger,
    src: &ModelSource,
    wing: &AirWing,
    sorties: u32,
    efficiency: u8,
) -> Result<Vec<SortieBatch>, SortieError> {
    crate::sim::aircraft_service::aircraft_sortie_batches(w, ledger, src, wing, sorties, efficiency)
}

pub fn model_air_combat(w: &mut World) -> (std::collections::BTreeSet<u16>, std::collections::BTreeSet<u16>) {
    let host = crate::sim::naval_air_rules();
    let contacts = aoww_sim_naval_air::air_operations::air_owner_contacts(w, host);
    aoww_sim_naval_air::aircraft_service::operations::model_air_combat_with_contacts(w, host, &contacts)
}

pub fn aircraft_base_crowding_with_totals(world: &World, wing: &AirWing, base_totals: BasePlaneTotals<'_>) -> f64 {
    aoww_sim_naval_air::carrier_aircraft::aircraft_base_crowding_with_totals(world, &CORE_NAVAL_AIR_HOST, wing, base_totals)
}

pub fn battle_one(
    v: &crate::sim::combat::View,
    bt: &crate::sim::combat::BattleView,
    p: usize,
    pressure: i32,
) -> crate::sim::combat::CombatOut {
    aoww_sim_land::combat::side::battle_one(v, bt, &CORE_LAND_HOST, p, pressure)
}

pub fn cas_damage_reduction_for_division(w: &World, division: &crate::sim::Division) -> Option<f64> {
    crate::sim::intel_visibility::cas_damage_reduction_for_division(w, division)
}

pub fn receive_cargo_aircraft(
    w: &mut World,
    owner: CountryId,
    counts: &[i64; 5],
    models: &equipment_inventory::EquipmentLots,
) -> ([i64; 5], equipment_inventory::EquipmentLots) {
    crate::sim::lend_lease_aircraft::receive_cargo_aircraft(w, owner, counts, models)
}

pub fn naval_recon_targets(w: &World, observers: &BTreeSet<u16>, zone: u16, hour: u64) -> BTreeSet<ShipId> {
    aoww_sim_naval_air::naval_air_recon::naval_recon_targets(w, &CORE_NAVAL_AIR_HOST, observers, zone, hour)
}

pub fn tick_naval_air_recon(w: &mut World, hour: u64) {
    aoww_sim_naval_air::naval_air_recon::tick_naval_air_recon(w, &CORE_NAVAL_AIR_HOST, hour);
}

pub fn tick_naval_air_recon_counted(world: &mut World, hour: u64) -> Counts {
    aoww_sim_naval_air::naval_air_recon::tick_naval_air_recon_counted(world, &CORE_NAVAL_AIR_HOST, hour)
}
