use super::{
    Bin, CORE_POLITICS_HOST, CommandError, CountryId, KINDS, LandEquipmentHourLoss, OccupationScope, ProjectState, Script, SpCtx, World,
    peace, res,
};

pub fn held_advisor_role(w: &World, owner: CountryId, token: &str) -> Result<Option<(u32, u32)>, String> {
    crate::sim::advisor_traits::held_advisor_role(w, owner, token)
}

pub fn ordered_advisor_traits<'a>(w: &'a World, character: &str, role: u32) -> Result<&'a [String], String> {
    crate::sim::advisor_traits::ordered_advisor_traits(w, character, role)
}

pub fn set_advisor(w: &mut World, owner: CountryId, character: u32, advisor: u32, seat: u32) {
    crate::sim::world_country::set_advisor(w, owner, character, advisor, seat)
}

pub fn revoke_idea(w: &mut World, c: u16, id: &str) -> bool {
    crate::sim::idea_lifecycle::revoke_idea(w, c, id)
}

pub fn grant_idea(w: &mut World, c: u16, id: &str) -> bool {
    crate::sim::idea_lifecycle::grant_idea(w, c, id)
}

pub fn recruit_existing_character(w: &mut World, country: CountryId, id: &str) -> Result<bool, String> {
    crate::sim::leader_traits::recruit_existing_character(w, country, id)
}

pub fn deployment_capital(w: &World, c: u16) -> Option<u32> {
    crate::sim::exile::deployment_capital(w, c)
}

pub fn exile_deployment_training_cap(w: &World, owner: CountryId) -> u16 {
    crate::sim::exile::exile_deployment_training_cap(w, owner)
}

pub fn exile_equipment_gap(w: &World, c: u16) -> [i64; KINDS] {
    crate::sim::exile::exile_equipment_gap(w, c)
}

pub fn gie_host_factories(w: &World) -> Vec<(i32, i32)> {
    crate::sim::exile::gie_host_factories(w)
}

pub fn grant_exile_army_leader(w: &mut World, exile: u16, recipient: u16) -> u32 {
    crate::sim::exile::grant_exile_army_leader(w, exile, recipient)
}

pub fn leader_level(w: &World, character: u32) -> u8 {
    crate::sim::leaders::leader_level(w, character)
}

pub fn record_peace_capture(w: &mut World, actor: u16, enemy: u16, province: u32) {
    crate::sim::peace::record_peace_capture(w, actor, enemy, province)
}

pub fn settle_peace_combat_credit(w: &mut World, credits: Vec<peace::PeaceCombatCredit>, losses: &[i32]) {
    crate::sim::peace_contribution::settle_peace_combat_credit(w, credits, losses)
}

pub fn economy_raw(w: &World) -> Vec<(i64, i64, i64)> {
    crate::sim::trade::economy_raw(w)
}

pub fn cleanup_and_recruit(w: &mut World) {
    crate::sim::world_recruitment::cleanup_and_recruit(w)
}

pub fn tick_exiles(w: &mut World) {
    crate::sim::exile::tick_exiles(w)
}

pub fn gie_host_for(w: &World, c: u16, enemies: &[u16]) -> Option<u16> {
    crate::sim::exile::gie_host_for(w, c, enemies)
}

pub fn occupation_threshold_effect(w: &mut World, script: &Script, context: OccupationScope) -> Result<(), String> {
    crate::script::occupation_thresholds::occupation_threshold_effect(w, script, context)
}

pub fn refresh_garrisons(w: &mut World) {
    aoww_sim_politics::occupation::refresh_garrisons(w, &CORE_POLITICS_HOST);
}

pub fn occupation_selected_country(w: &World, state: usize) -> Option<u16> {
    crate::sim::occupation_world_runtime::occupation_selected_country(w, state)
}

pub fn occupation_selected_eligibility(w: &World, state: usize, occupier: u16) -> Option<bool> {
    crate::sim::occupation_world_runtime::occupation_selected_eligibility(w, state, occupier)
}

pub fn legacy_resisting_country(w: &World, state: usize) -> u16 {
    aoww_world::inspection::legacy_resisting_country(w, state)
}

pub fn start_resistance(w: &mut World, state: usize, country: Option<u16>) -> Result<(), String> {
    crate::sim::value_flags::start_resistance(w, state, country)
}

pub fn return_control(w: &mut World) {
    crate::sim::occupation::return_control(w)
}

pub fn settle_land_equipment_credit(w: &mut World, credits: &[peace::PeaceCombatCredit], losses: Vec<LandEquipmentHourLoss>) {
    crate::sim::peace_equipment::settle_land_equipment_credit(w, credits, losses)
}

pub fn declare_war_with_generator(
    w: &mut World,
    attacker: CountryId,
    defender: CountryId,
    kind: Option<&str>,
    generator: Option<Vec<u32>>,
) -> Result<(), String> {
    crate::country_ai::diplomacy_war::declare_war_with_generator(w, attacker, defender, kind, generator)
}

pub fn set_script_truce(w: &mut World, a: u16, b: u16, days: f64) -> Result<(), String> {
    crate::sim::peace::lifecycle::set_script_truce(w, a, b, days)
}

pub fn truce_break_cost(w: &World, joiner: u16, enemy: u16) -> Option<i32> {
    crate::sim::peace::lifecycle::truce_break_cost(w, joiner, enemy)
}

pub fn settle_war_join(w: &mut World, joiner: u16, enemy: u16) -> bool {
    crate::sim::peace::lifecycle::settle_war_join(w, joiner, enemy)
}

pub fn queue_state_repairs(w: &mut World, c: u16, state: u16) -> usize {
    crate::country_ai::queue_state_repairs(w, c, state)
}

pub fn sp_weight(w: &World, script: &Script, ctx: SpCtx) -> f64 {
    crate::script::special_projects::sp_weight(w, script, ctx)
}

pub fn add_breakthrough(w: &mut World, c: u16, spec: Option<u8>, points: f64) {
    crate::sim::special_projects::add_breakthrough(w, c, spec, points)
}

pub fn add_scientist_level(w: &mut World, s: usize, spec: u8, levels: i64) {
    crate::sim::special_projects::add_scientist_level(w, s, spec, levels)
}

pub fn add_scientist_record(
    w: &mut World,
    ch: u32,
    role: &crate::characters::ScientistRole,
    default_level: u8,
    generated: Option<String>,
) -> usize {
    crate::sim::special_projects::add_scientist_record(w, ch, role, default_level, generated)
}

pub fn add_scientist_xp(w: &mut World, s: usize, spec: u8, xp: f64) {
    crate::sim::special_projects::add_scientist_xp(w, s, spec, xp)
}

pub fn add_special_project_facility(w: &mut World, province: u32, kind: crate::country_ai::BuildingKind) -> bool {
    crate::sim::special_projects::add_special_project_facility(w, province, kind)
}

pub fn assign_scientist(w: &mut World, c: u16, f: usize, s: Option<u32>) -> Result<(), CommandError> {
    crate::sim::special_projects::assign_scientist(w, c, f, s)
}

pub fn cancel_special_project(w: &mut World, c: u16, f: usize) -> Result<(), CommandError> {
    crate::sim::special_projects::cancel_special_project(w, c, f)
}

pub fn complete_special_project(w: &mut World, c: u16, p: u16, facility: Option<usize>, scripted: bool) -> bool {
    crate::sim::special_projects::complete_special_project(w, c, p, facility, scripted)
}

pub fn generate_scientist(w: &mut World, c: u16, role: &crate::characters::ScientistRole) -> usize {
    crate::sim::special_projects::generate_scientist(w, c, role)
}

pub fn project_state_mut(w: &mut World, c: u16, p: u16) -> &mut ProjectState {
    crate::sim::special_projects::project_state_mut(w, c, p)
}

pub fn remove_special_project_facility(w: &mut World, province: u32, kind: crate::country_ai::BuildingKind) {
    crate::sim::special_projects::remove_special_project_facility(w, province, kind)
}

pub fn reset_special_projects_of(w: &mut World, c: u16) {
    crate::sim::special_projects::reset_special_projects_of(w, c)
}

pub fn roll_prototype_reward(world: &mut World, f: usize, c: u16, p: u16, before: i64) {
    aoww_sim_politics::special_projects::roll_prototype_reward(world, &CORE_POLITICS_HOST, f, c, p, before);
}

pub fn scientist_of_character(w: &World, ch: u32) -> Option<usize> {
    crate::sim::special_projects::scientist_of_character(w, ch)
}

pub fn special_project_resource_demand(w: &World, country: CountryId) -> [f64; res::N] {
    crate::sim::special_projects::special_project_resource_demand(w, country)
}

pub fn start_special_project(w: &mut World, c: u16, f: usize, p: u16) -> Result<(), CommandError> {
    crate::sim::special_projects::start_special_project(w, c, f, p)
}

pub fn state_special_projects(w: &mut World, b: &mut Bin) {
    crate::sim::special_projects::state_special_projects(w, b)
}

pub fn tick_special_project_ai(world: &mut World) {
    crate::sim::special_projects::tick_special_project_ai(world)
}

pub fn state_supportive_scientists(w: &mut World, b: &mut Bin) {
    crate::sim::save_state::sections::state_supportive_scientists(w, b)
}

pub fn support_scientist(w: &mut World, country: CountryId, scientist: u32, facility: Option<u32>) -> Result<(), CommandError> {
    crate::sim::supportive_scientists::support_scientist(w, country, scientist, facility)
}

pub use crate::country_ai::construction_free_factories;

pub use crate::country_ai::queueable_levels;

pub fn tick_special_projects(w: &mut World) {
    crate::sim::special_projects::tick_special_projects(w)
}
