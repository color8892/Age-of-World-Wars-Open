//! Narrow adapters for operations private to the simulation.
use super::{
    Command, CountryId, World, civil_war, peace, subject_levels, targeted_economy, trade, world_autonomy, world_commands, world_map_state,
};
use crate::country_ai::diplomacy_war;

pub fn declare_war_relation(w: &mut World, attacker: CountryId, defender: CountryId) {
    diplomacy_war::declare_war_relation(w, attacker, defender);
}

pub fn declare_war_with_type(w: &mut World, attacker: CountryId, defender: CountryId, kind: Option<&str>) {
    diplomacy_war::declare_war_with_type(w, attacker, defender, kind);
}

pub fn call_ally(w: &mut World, caller: CountryId, ally: u16, enemy: u16) {
    diplomacy_war::call_ally(w, caller, ally, enemy);
}

pub fn check_capitulations(w: &mut World) {
    diplomacy_war::check_capitulations(w);
}

pub fn start_script_peace_conference(
    w: &mut World,
    winner: u16,
    loser: u16,
    factor: f64,
    winner_scope: &str,
    loser_scope: &str,
) -> Result<bool, String> {
    peace::limited::start_script_peace_conference(w, winner, loser, factor, winner_scope, loser_scope)
}

pub fn finish_peace_conference(w: &mut World, defeated: u16) {
    peace::finish_peace_conference(w, defeated);
}

pub fn has_truce(w: &World, a: u16, b: u16) -> bool {
    peace::lifecycle::has_truce(w, a, b)
}

pub fn set_script_truce(w: &mut World, a: u16, b: u16, days: f64) -> Result<(), String> {
    peace::lifecycle::set_script_truce(w, a, b, days)
}

pub fn make_white_peace(w: &mut World, a: u16, b: u16) -> Result<bool, String> {
    peace::lifecycle::make_white_peace(w, a, b)
}

pub fn peace_references_country(w: &World, id: u16) -> bool {
    peace::limited::peace_references_country(w, id)
}

pub fn set_subject_autonomy(w: &mut World, subject: CountryId, overlord: CountryId, id: &str, freedom: f64) -> bool {
    world_autonomy::set_subject_autonomy(w, subject, overlord, id, freedom)
}

pub fn set_state_core(w: &mut World, state: usize, country: CountryId, enabled: bool) {
    world_map_state::set_state_core(w, state, country, enabled);
}

pub fn free_dynamic_country(w: &World) -> Option<u16> {
    civil_war::free_dynamic_country(w)
}

pub fn tick_civil_wars(w: &mut World) {
    civil_war::tick_civil_wars(w);
}

pub fn factory_handovers(w: &World) -> Vec<(u16, u16, f64, f64)> {
    subject_levels::factory_handovers(w)
}

pub fn trade_terms(w: &World) -> targeted_economy::TradeTerms {
    targeted_economy::trade_terms(w)
}

pub fn trade_privilege(w: &World, seller: CountryId, buyer: CountryId) -> Option<(f64, f64)> {
    targeted_economy::trade_privilege(w, seller, buyer)
}

pub fn economy_raw(w: &World) -> Vec<(i64, i64, i64)> {
    trade::economy_raw(w)
}

pub fn apply(w: &mut World, command: &Command) {
    world_commands::apply(w, command);
}
