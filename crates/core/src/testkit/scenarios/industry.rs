use super::{
    AirBaseLocation, AirMission, AirWing, BuildingKind, CORE_ECONOMY_HOST, CORE_NAVAL_AIR_HOST, CORE_POLITICS_HOST, CountryId,
    EnergyReport, LicenseSource, PreparedProductionLicense, TargetedLookupError, TargetedPreview, World, res,
};

pub fn energy_class_weights_checked(w: &World) -> Result<Vec<[f64; 3]>, String> {
    aoww_sim_economy::energy::energy_class_weights_checked(w, &CORE_ECONOMY_HOST)
}

pub fn energy_demands_checked(w: &World, factories: &[i32]) -> Result<Vec<(f32, f32)>, String> {
    aoww_sim_economy::energy::energy_demands_checked(w, &CORE_ECONOMY_HOST, factories)
}

pub fn energy_factories(w: &World) -> Vec<i32> {
    crate::sim::energy::energy_factories(w)
}

pub fn energy_reports(w: &World) -> Vec<EnergyReport> {
    aoww_sim_economy::energy::energy_reports(w, &CORE_ECONOMY_HOST)
}

pub fn energy_reports_checked(world: &World) -> Result<Vec<EnergyReport>, String> {
    crate::sim::energy::energy_reports_checked(world)
}

pub fn factory_handovers(w: &World) -> Vec<(u16, u16, f64, f64)> {
    crate::sim::subject_levels::factory_handovers(w)
}

pub fn resource_need(w: &World) -> Vec<[i32; res::N]> {
    aoww_sim_economy::trade::resource_need(w, &CORE_ECONOMY_HOST)
}

pub use crate::sim::trade::economy;

pub fn controlled_factory_cap(w: &World, state: usize) -> i32 {
    crate::sim::occupation_threshold_schedule::controlled_factory_cap(w, state)
}

pub fn commit_named_license_import(
    w: &mut World,
    prepared: PreparedProductionLicense,
    local_id: u32,
) -> Result<u64, crate::sim::CommandError> {
    crate::sim::licenses::license_versions::commit_named_license_import(w, prepared, local_id)
}

pub fn licensed_equipment_production_speed(w: &World, owner: CountryId, id: u32) -> f64 {
    crate::sim::licenses::license_versions::licensed_equipment_production_speed(w, owner, id)
}

pub fn named_license_civs_paid(w: &World, buyer: CountryId) -> i64 {
    crate::sim::licenses::license_versions::named_license_civs_paid(w, buyer)
}

pub fn named_license_civs_received(w: &World, seller: CountryId) -> i64 {
    crate::sim::licenses::license_versions::named_license_civs_received(w, seller)
}

pub fn prepare_named_license_reply(
    w: &mut World,
    seller: CountryId,
    request: u64,
    accept: bool,
) -> Result<Option<PreparedProductionLicense>, crate::sim::CommandError> {
    crate::sim::licenses::license_versions::prepare_named_license_reply(w, seller, request, accept)
}

pub fn resolve_license_equipment_selector(
    w: &World,
    seller: CountryId,
    equipment: &str,
    version: Option<u32>,
    name: Option<&str>,
) -> Result<LicenseSource, crate::sim::CommandError> {
    crate::sim::licenses::license_versions::resolve_license_equipment_selector(w, seller, equipment, version, name)
}

pub fn resolve_script_license_equipment_selector(
    w: &World,
    seller: CountryId,
    equipment: &str,
    version: Option<u32>,
    name: Option<&str>,
    new_prioritised: bool,
) -> Result<LicenseSource, crate::sim::CommandError> {
    crate::sim::licenses::license_versions::resolve_script_license_equipment_selector(w, seller, equipment, version, name, new_prioritised)
}

pub fn tick_licenses(w: &mut World) {
    crate::sim::licenses::tick_licenses(w)
}

pub fn initialize_fixture_mio_policies(w: &mut World) {
    crate::sim::mio::initialize_fixture_mio_policies(w)
}

pub fn aircraft_ground_support_daylight(world: &World, owner: CountryId, province: usize) -> (f32, f32) {
    crate::sim::aircraft_designs::aircraft_ground_support_daylight(world, owner, province)
}

pub fn aircraft_test_world() -> World {
    crate::sim::aircraft_designs::aircraft_test_world()
}

pub use crate::sim::aircraft_designs::create_aircraft_design_with_mio;

pub use crate::sim::aircraft_designs::create_derived_aircraft_design;

pub use crate::sim::aircraft_designs::aircraft_model_stat;

pub use crate::sim::aircraft_designs::preview_derived_aircraft_design;

pub fn refresh_technology_effects(w: &mut World, country: CountryId) {
    crate::sim::research_eligibility::refresh_technology_effects(w, country)
}

pub fn train_inventory_valid(w: &World) -> bool {
    crate::sim::train_inventory::train_inventory_valid(w)
}

pub fn completed_focus(w: &World, c: u16, id: &str) -> bool {
    crate::script::conditions::completed_focus(w, c, id)
}

pub fn assign_mio(w: &mut World, country: CountryId, line: u32, m: Option<u32>) -> bool {
    crate::sim::mio::assign_mio(w, country, line, m)
}

pub fn attach_mio_policy(w: &mut World, owner: CountryId, m: u32, policy: Option<u16>) -> bool {
    crate::sim::mio::attach_mio_policy(w, owner, m, policy)
}

pub fn cancel_research_with_mio(w: &mut World, country: CountryId, slot: u8) {
    crate::sim::mio::cancel_research_with_mio(w, country, slot)
}

pub fn change_research_mio(world: &mut World, country: CountryId, slot: u8, tech: u16, mio: Option<u32>) -> bool {
    crate::sim::mio::change_research_mio(world, country, slot, tech, mio)
}

pub fn reset_mios_of(w: &mut World, country: CountryId) {
    crate::sim::mio::reset_mios_of(w, country)
}

pub fn start_research_with_mio(w: &mut World, country: CountryId, slot: u8, tech: u16, mio: Option<u32>) -> bool {
    crate::sim::mio::start_research_with_mio(w, country, slot, tech, mio)
}

pub fn tick_mios(w: &mut World) {
    crate::sim::mio::tick_mios(w)
}

pub fn preview_research_days_with_mio(w: &World, country: CountryId, tech: u16, mio: Option<u32>) -> Option<u32> {
    crate::sim::research_eligibility::preview_research_days_with_mio(w, country, tech, mio)
}

pub fn targeted_preview(w: &mut World, actor: u16, category: &str, decision: &str) -> Result<TargetedPreview, TargetedLookupError> {
    aoww_sim_politics::targeted_decisions::targeted_preview(w, &CORE_POLITICS_HOST, actor, category, decision)
}

pub fn political_power_daily(w: &World, c: u16) -> f32 {
    crate::sim::world_country::political_power_daily(w, c)
}

pub fn complete_focus_by_id(w: &mut World, c: u16, focus_id: &str) {
    crate::sim::world_technology::complete_focus_by_id(w, c, focus_id)
}

pub fn air_wing_superiority_power(w: &World, wing: &AirWing) -> f64 {
    aoww_sim_naval_air::aircraft_designs::air_wing_superiority_power(w, &CORE_NAVAL_AIR_HOST, wing)
}

pub fn aircraft_batch_equipment_modifier(w: &World, wing: &AirWing, model: Option<u32>, key: &str) -> f64 {
    aoww_sim_naval_air::aircraft_designs::aircraft_batch_equipment_modifier(w, &CORE_NAVAL_AIR_HOST, wing, model, key)
}

pub fn aircraft_batch_has_target(w: &World, wing: &AirWing, id: Option<u32>) -> bool {
    aoww_sim_naval_air::aircraft_designs::aircraft_batch_has_target(w, &CORE_NAVAL_AIR_HOST, wing, id)
}

pub fn aircraft_batch_property(w: &World, wing: &AirWing, model: Option<u32>, key: &str) -> Option<f64> {
    crate::sim::aircraft_designs::aircraft_batch_property(w, wing, model, key)
}

pub fn aircraft_batch_superiority_power(w: &World, wing: &AirWing, model: Option<u32>) -> f64 {
    aoww_sim_naval_air::aircraft_designs::aircraft_batch_superiority_power(w, &CORE_NAVAL_AIR_HOST, wing, model)
}

pub fn aircraft_model_stat_for(w: &World, owner: CountryId, id: u32, mission: AirMission, key: &str) -> Option<f64> {
    aoww_sim_naval_air::aircraft_designs::aircraft_model_stat_for(w, &CORE_NAVAL_AIR_HOST, owner, id, mission, key)
}

pub fn aircraft_base_location(w: &World, wing: &AirWing) -> Option<AirBaseLocation> {
    aoww_sim_naval_air::carrier_aircraft::aircraft_base_location(w, &CORE_NAVAL_AIR_HOST, wing)
}

pub fn consumer_goods_factories(w: &World, c: u16) -> i64 {
    aoww_sim_economy::trade::consumer_goods_factories(w, &CORE_ECONOMY_HOST, c)
}

pub use crate::sim::trade::add_trade;

pub use crate::sim::trade::resource_production;

pub fn repair_nuclear_building(w: &mut World, country: CountryId, state: u32, province: u32, kind: BuildingKind) -> bool {
    crate::sim::nuclear_strikes::repair_nuclear_building(w, country, state, province, kind)
}
