use super::BTreeMap;
use super::BTreeSet;
use super::Bin;
use super::CORE_LAND_HOST;
use super::CORE_NAVAL_AIR_HOST;
use super::CountryId;
use super::World;
use crate::sim::Fleet;
use crate::sim::NavalAdmiralSkillModifiers;

pub fn reseal(file: Vec<u8>) -> Vec<u8> {
    crate::save::reseal(file)
}

pub fn fleet_combat(w: &mut World) {
    aoww_sim_naval_air::air_navy::navy_ops::fleet_combat(w, &CORE_NAVAL_AIR_HOST);
}

pub fn create_explicit_navy_leader(w: &mut World, country: CountryId, b: &crate::pdx::Script) -> Result<u32, String> {
    crate::sim::generated_navy_leaders::create_explicit_navy_leader(w, country, b)
}

pub fn generated_navy_leaders_valid(w: &World) -> bool {
    crate::sim::generated_navy_leaders::generated_navy_leaders_valid(w)
}

pub fn state_generated_navy_leaders(w: &mut World, b: &mut Bin) {
    crate::sim::generated_navy_leaders::state_generated_navy_leaders(w, b)
}

pub fn naval_ship_admiral_modifiers(w: &World, ship: u64) -> NavalAdmiralSkillModifiers {
    aoww_sim_naval_air::naval_admiral_skills::naval_ship_admiral_modifiers(w, &CORE_NAVAL_AIR_HOST, ship)
}

pub fn naval_ship_trait_modifiers(w: &World, ship: u64) -> BTreeMap<String, f32> {
    crate::sim::naval_admiral_traits::naval_ship_trait_modifiers(w, ship)
}

pub fn advance_naval_refit_voyages(world: &mut World, hour: u64) {
    aoww_sim_naval_air::naval_refit_voyages::advance_naval_refit_voyages(world, crate::sim::naval_air_rules(), hour);
}

pub fn naval_ship_fighter_sortie_experience(w: &World, ship: u64) -> f32 {
    aoww_sim_naval_air::naval_ships::naval_ship_fighter_sortie_experience(w, &CORE_NAVAL_AIR_HOST, ship)
}

pub fn process_named_naval_hours(w: &mut World, first_hour: u32, hours: u32) -> BTreeSet<u16> {
    crate::sim::naval_ships::process_named_naval_hours(w, first_hour, hours)
}

pub fn repair_named_ships(w: &mut World) {
    crate::sim::naval_ships::repair_named_ships(w)
}

pub fn join_repair_ship_fuel(w: &mut World, ship: u64, fleet: Option<u32>) {
    aoww_sim_naval_air::repair_ship_fuel::join_repair_ship_fuel(w, &super::CORE_NAVAL_AIR_HOST, ship, fleet)
}

pub fn reconcile_repair_ship_fuel(w: &mut World) {
    crate::sim::repair_ship_fuel::reconcile_repair_ship_fuel(w)
}

pub fn settle_naval_ship_fuel_event(w: &mut World, ships: &[u64], hour: u64, combat: bool) {
    crate::sim::unit_fuel::activity::settle_naval_ship_fuel_event(w, ships, hour, combat)
}

pub fn fleet_detach_base_micro(w: &World, f: &Fleet) -> u64 {
    crate::sim::unit_fuel::buffers::fleet_detach_base_micro(w, f)
}

pub fn prepare_unit_fuel_at(w: &mut World, hour: u64, navy_only: bool, reach: &[bool]) {
    aoww_sim_land::unit_fuel::prepare::prepare_unit_fuel_at(w, &CORE_LAND_HOST, hour, navy_only, reach);
}
