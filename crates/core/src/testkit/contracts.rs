//! Scenario operations exercised by the integration contracts.
pub use crate::sim::border_war::load_border_war_traits;
use crate::{
    save::Bin,
    sim::{ConscriptionLaw, CountryId, World, targeted_runtime_state::TargetedRuntimeInstance},
    targeted_decision_candidates::TargetId,
};
pub fn tick_value_flags(w: &mut World) {
    crate::sim::value_flags::tick_value_flags(w)
}
pub fn resistance_mod_total(w: &World, state: usize, occupied: u16, occupier: u16) -> i32 {
    aoww_sim_politics::value_flags::resistance_mod_total(w, state, occupied, occupier)
}
pub fn country_intel_levels(w: &World, observer: u16, target: u16) -> [f64; 4] {
    crate::sim::intel_visibility::country_intel_levels(w, observer, target)
}
pub fn expire_local_intel_state_modifiers(w: &mut World) {
    crate::sim::intel_visibility::expire_local_intel_state_modifiers(w)
}
pub fn targeted_definition(
    w: &World,
    category: &str,
    decision: &str,
) -> Result<(u32, crate::targeted_decision_data::TargetedDecisionRecord), String> {
    crate::sim::targeted_runtime_state::targeted_definition(w, category, decision)
}
pub fn targeted_runtime_failure(w: &mut World, owner: CountryId, definition: u32, target: TargetId, error: String) -> String {
    crate::sim::targeted_runtime_state::targeted_runtime_failure(w, owner, definition, target, error)
}
pub fn reenable_targeted_instance(w: &mut World, owner: CountryId, category: &str, decision: &str, target: TargetId) -> Result<(), String> {
    crate::sim::targeted_runtime_state::reenable_targeted_instance(w, owner, category, decision, target)
}
pub fn selected_targeted_instances(w: &World, owner: CountryId) -> Result<impl Iterator<Item = &TargetedRuntimeInstance>, String> {
    crate::sim::targeted_runtime_state::selected_targeted_instances(w, owner)
}
pub fn ai_targeted_decisions(w: &mut World) {
    crate::sim::targeted_decision_ai::ai_targeted_decisions(w)
}
pub fn unit_leader_skill_bonus_factor(w: &World, ch: u32) -> f64 {
    crate::sim::character_traits::unit_leader_skill_bonus_factor(w, ch)
}
pub fn set_leader_role(w: &mut World, character: u32, role: u8) -> bool {
    crate::sim::leaders::set_leader_role(w, character, role)
}
pub fn tick_leader_sickness(w: &mut World) {
    crate::sim::leader_sickness::tick_leader_sickness(w)
}
pub fn reconcile_leader_sickness(w: &mut World) {
    crate::sim::leader_sickness::reconcile_leader_sickness(w)
}
pub fn state_leader_sickness(world: &mut World, b: &mut Bin) {
    crate::sim::leader_sickness::state_leader_sickness(world, b)
}
pub fn state_recruitment_inputs_checked(w: &World) -> Result<(), String> {
    crate::sim::state_recruitment::state_recruitment_inputs_checked(w)
}
pub fn add_direct_state_recruitment(w: &mut World, state: usize, value: f64) -> Result<(), String> {
    crate::sim::state_recruitment::add_direct_state_recruitment(w, state, value)
}
pub fn reconcile_timed_unit_leader_traits(w: &mut World) {
    crate::sim::timed_leader_traits::reconcile_timed_unit_leader_traits(w)
}
pub fn set_conscription_law(w: &mut World, country: CountryId, new_law: ConscriptionLaw) -> bool {
    crate::sim::world_commands::set_conscription_law(w, country, new_law)
}
pub fn settle_army_hq_defeat(w: &mut World, receipt: (u16, u32, u16, u32, u64)) {
    crate::script::captured_army_leaders::settle_army_hq_defeat(w, receipt)
}
pub fn army_leader_visible(w: &World, owner: CountryId, character: u32) -> Option<bool> {
    crate::script::captured_army_leaders::army_leader_visible(w, owner, character)
}
pub fn release_captured_army_leader(w: &mut World, character: u32) -> bool {
    crate::sim::captured_army_leaders::release_captured_army_leader(w, character)
}
pub fn reconcile_captured_army_leaders(w: &mut World) {
    crate::sim::captured_army_leaders::reconcile_captured_army_leaders(w)
}
pub fn become_exiled_in(w: &mut World, c: u16, host: u16, legitimacy: Option<f64>) -> bool {
    crate::sim::exile::become_exiled_in(w, c, host, legitimacy)
}
pub fn flies_from_host(w: &World, owner: CountryId, holder: CountryId) -> bool {
    crate::sim::exile::flies_from_host(w, owner, holder)
}
pub fn refresh_line_costs_of(w: &mut World, c: u16) {
    crate::sim::world_country::refresh_line_costs_of(w, c)
}
pub fn update_naval_operations(w: &mut World, resolve_combat: bool) {
    aoww_sim_naval_air::air_navy::navy_ops::update_naval_operations(w, crate::sim::naval_air_rules(), resolve_combat)
}
pub use crate::testkit::steps::{apply_army, cancel_training_at, sailing_route, tick_naval_invasions};
