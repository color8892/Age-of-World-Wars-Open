use super::{AirWing, CORE_ECONOMY_HOST, CORE_NAVAL_AIR_HOST, CountryId, EnergyReport, Project, World};

pub fn character_country(w: &World, ch: u32) -> u16 {
    crate::script::character_country(w, ch)
}

pub fn construction_budget(w: &World, c: u16, civ: i64) -> (i64, f64) {
    crate::country_ai::construction_budget(w, c, civ)
}

pub fn energy_report(w: &World, c: usize) -> EnergyReport {
    crate::sim::energy::energy_report(w, c)
}

pub fn trade(w: &mut World) {
    crate::sim::trade::trade(w)
}

pub fn try_production(w: &mut World) -> Result<(), String> {
    crate::sim::production::try_production(w)
}

pub fn production(w: &mut World) {
    aoww_sim_economy::production::production(w, &CORE_ECONOMY_HOST);
}

pub fn production_licensing_valid(world: &World) -> bool {
    crate::sim::licenses::license_versions::production_licensing_valid(world)
}

pub fn init_mios(w: &mut World) {
    crate::sim::mio::init_mios(w)
}

pub fn unlock_mio_trait(w: &mut World, m: u32, t: usize, complete: bool) -> bool {
    crate::sim::mio::unlock_mio_trait(w, m, t, complete)
}

pub fn research(w: &mut World) {
    crate::sim::world_technology::research(w)
}

pub fn country_intel_modifier(w: &World, owner: CountryId, key: &str) -> Option<f64> {
    crate::sim::intel_visibility::country_intel_modifier(w, owner, key)
}

pub fn refresh_nuclear_supply(w: &mut World) {
    crate::sim::supply::refresh_nuclear_supply(w)
}

pub fn unseal(file: Vec<u8>) -> Vec<u8> {
    crate::save::unseal(file)
}

pub fn is_air_base_of(w: &World, s: usize, owner: CountryId) -> bool {
    crate::sim::air_navy::is_air_base_of(w, s, owner)
}

pub fn reconcile_forces(world: &mut World) {
    crate::sim::air_navy::reconcile_forces(world)
}

pub fn refresh_air_operation_presence(w: &mut World) {
    aoww_sim_naval_air::air_navy::air_ops::refresh_air_operation_presence(w, &CORE_NAVAL_AIR_HOST);
}

pub use crate::sim::aircraft_designs::create_aircraft_design;

pub fn aircraft_batch_reaches(w: &World, wing: &AirWing, id: Option<u32>, province: usize) -> bool {
    crate::sim::aircraft_designs::aircraft_batch_reaches(w, wing, id, province)
}

pub fn aircraft_strike_stat_at(w: &World, wing: &AirWing, province: usize, key: &str) -> f64 {
    crate::sim::aircraft_designs::aircraft_strike_stat_at(w, wing, province, key)
}

pub fn complete_project(w: &mut World, c: u16, p: Project) -> bool {
    crate::country_ai::complete_project(w, c, p)
}

pub fn sink_convoys(w: &mut World, owner: CountryId, requested: i32, zone: Option<u16>) -> i32 {
    aoww_sim_naval_air::naval_invasion::sink_convoys(w, &CORE_NAVAL_AIR_HOST, owner, requested, zone)
}

pub fn free_civs_without_intel(w: &World, c: u16, civ: i64) -> i64 {
    crate::sim::trade::free_civs_without_intel(w, c, civ)
}

pub fn economy_for_imports(w: &World) -> Vec<(i64, i64, i64)> {
    crate::sim::trade::economy_for_imports(w)
}

pub fn run_build_queue(w: &mut World, c: u16, civ: i64) {
    crate::country_ai::run_build_queue(w, c, civ)
}

pub fn retire_character_fully(w: &mut World, c: u16, character: &str) -> bool {
    crate::sim::leader_traits::retire_character_fully(w, c, character)
}
