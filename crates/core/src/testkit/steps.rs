//! Test-only access to individual simulation phases. Keep production visibility unchanged.
use super::economy_host::CORE_ECONOMY_HOST;
use super::intel_host::CORE_INTEL_HOST;
use super::naval_air_host::CORE_NAVAL_AIR_HOST;
pub use super::occupation_threshold_refresh::{OccupationRefreshError, OccupationThresholdTarget};
use super::politics_host::CORE_POLITICS_HOST;
use super::{
    AirWing, AirWingType, Command, CommandError, CountryId, EquipmentType, KINDS, PeaceAction, ResearchBonus, ResearchEligibility,
    equipment_inventory,
};
use super::{Bin, Header, World};
use super::{aircraft_service::ModelSource, peace::WarContributionKind, value_flags::ResistanceRule};
use crate::diplomacy::RequestKind;
use crate::occupation_runtime::CountryPair;
use crate::pdx::{Script, ScriptValue};
use aoww_sim_naval_air::{
    airborne_flight::{AirborneEvent, AirbornePath},
    bombing_budget::{BombingDamage, BombingOutcome},
};

pub fn railway_graph_valid(w: &World) -> bool {
    super::save_state::railway_graph_valid(w)
}

pub fn normalize_for_save(w: &mut World) {
    super::save_state::normalize_for_save(w)
}

pub fn state_all(w: &mut World, b: &mut Bin) {
    super::save_state::sections::state_all(w, b)
}
pub fn save_header(w: &World) -> Header {
    super::save_state::save_header(w)
}

pub fn expire_decisions(w: &mut World) {
    crate::sim::world_decisions::expire_decisions(w)
}

pub fn take_decision(w: &mut World, owner: CountryId, d: u16) {
    crate::sim::world_decisions::take_decision(w, owner, d)
}

pub fn declare_war(w: &mut World, attacker: CountryId, defender: CountryId) {
    crate::country_ai::diplomacy_war::declare_war(w, attacker, defender)
}

pub fn respond_diplomatic_request(w: &mut World, to: u16, from: u16, kind: RequestKind, accept: bool) {
    crate::diplomacy::respond_diplomatic_request(w, to, from, kind, accept)
}

pub fn send_diplomatic_request(w: &mut World, from: u16, to: u16, kind: RequestKind) {
    crate::diplomacy::send_diplomatic_request(w, from, to, kind)
}

pub fn tick_diplomacy_requests(w: &mut World) {
    crate::diplomacy::tick_diplomacy_requests(w)
}

pub fn fire_periodic_on_actions(w: &mut World) {
    crate::script::event_dispatch::fire_periodic_on_actions(w)
}

pub fn autonomy_rank(w: &World, id: &str) -> Option<f64> {
    crate::sim::world_autonomy::autonomy_rank(w, id)
}

pub fn is_faction_leader(w: &World, c: u16) -> bool {
    crate::sim::world_autonomy::is_faction_leader(w, c)
}

pub fn state_building_slots(w: &World, s: usize) -> i32 {
    crate::country_ai::state_building_slots(w, s)
}

pub fn set_sub_doctrine(w: &mut World, owner: CountryId, track: &str, sub: &str, paid: bool) -> Result<(), CommandError> {
    crate::sim::doctrine_progress::set_sub_doctrine(w, owner, track, sub, paid)
}

pub fn ai_accepts_attache(w: &World, sender: CountryId, receiver: CountryId) -> bool {
    crate::sim::attache::ai_accepts_attache(w, sender, receiver)
}

pub fn make_dynamic_country(w: &mut World, c: u16, original: u16, like: Option<u16>) {
    crate::sim::civil_war::make_dynamic_country(w, c, original, like)
}

pub fn ai_license_acceptance(w: &World, seller: CountryId, buyer: CountryId, equipment: Option<&str>) -> f64 {
    crate::sim::license_acceptance::ai_license_acceptance(w, seller, buyer, equipment)
}

pub fn diplomatic_opinion_milli(w: &World, from: u16, to: u16) -> Option<i64> {
    crate::sim::opinion_modifiers::diplomatic_opinion_milli(w, from, to)
}

pub fn tick_license_replies(w: &mut World) {
    crate::sim::relations::tick_license_replies(w)
}

pub fn add_power_balance_value(w: &mut World, c: u16, id: &str, delta: f64) -> bool {
    crate::sim::power_balance::add_power_balance_value(w, c, id, delta)
}

pub fn bop_starting_compliance_raw(w: &World, owner: aoww_types::CountryId) -> Result<i64, String> {
    crate::sim::power_balance::bop_starting_compliance_raw(w, owner)
}

pub fn power_balance_daily_change(w: &World, c: u16) -> f64 {
    crate::sim::power_balance::power_balance_daily_change(w, c)
}

pub fn remove_power_balance(w: &mut World, c: u16, id: &str) -> bool {
    crate::sim::power_balance::remove_power_balance(w, c, id)
}

pub fn set_power_balance(w: &mut World, c: u16, id: &str, left: Option<&str>, right: Option<&str>, value: Option<f64>) -> bool {
    crate::sim::power_balance::set_power_balance(w, c, id, left, right, value)
}

pub fn set_power_balance_modifier(w: &mut World, c: u16, id: &str, modifier: &str, on: bool) -> bool {
    crate::sim::power_balance::set_power_balance_modifier(w, c, id, modifier, on)
}

pub fn tick_power_balance(w: &mut World) {
    crate::sim::power_balance::tick_power_balance(w)
}

pub fn create_license(w: &mut World, licensor: u16, licensee: u16, equipment: &str, cost_factor: f64) -> bool {
    crate::sim::licenses::create_license(w, licensor, licensee, equipment, cost_factor)
}

pub fn license_line_speed(w: &World, c: usize) -> [f64; KINDS] {
    crate::sim::licenses::license_line_speed(w, c)
}

pub fn license_train_line_speed(w: &World, c: usize) -> f64 {
    crate::sim::licenses::license_train_line_speed(w, c)
}

pub fn relation_license_modifier(w: &World, owner: CountryId, target: u16, key: &str) -> Option<f64> {
    crate::sim::relation_modifiers::relation_license_modifier(w, owner, target, key)
}

pub fn create_dynamic_country_effect(w: &mut World, block: &Script, original: Option<u16>, copy_tag: Option<u16>) -> Option<u16> {
    crate::sim::civil_war::create_dynamic_country_effect(w, block, original, copy_tag)
}

pub fn resistance_eligibility(w: &World, state: usize, occupier: u16) -> Option<bool> {
    crate::sim::resistance_rules::resistance_eligibility(w, state, occupier)
}

pub fn resistance_eligibility_for(w: &World, state: usize, occupier: u16, occupied: u16) -> Option<bool> {
    crate::sim::resistance_rules::resistance_eligibility_for(w, state, occupier, occupied)
}

pub fn add_resistance_rule(w: &mut World, rule: ResistanceRule, clear: bool) {
    crate::sim::value_flags::add_resistance_rule(w, rule, clear)
}

pub fn construct_advisor_trait_roles(w: &mut World, character: u32) {
    aoww_sim_politics::advisor_traits::construct_advisor_trait_roles(w, character)
}

pub fn change_character_trait(w: &mut World, ch: u32, name: &str, add: bool, slot: Option<&str>, ideology: Option<&str>) -> bool {
    crate::sim::character_traits::change_character_trait(w, ch, name, add, slot, ideology)
}

pub fn country_starting_compliance_raw(w: &World, owner: CountryId) -> Result<i64, String> {
    crate::sim::starting_compliance::country_starting_compliance_raw(w, owner)
}

pub fn tick_targeted_decisions(w: &mut World) {
    crate::sim::targeted_decisions::tick_targeted_decisions(w)
}

pub fn airborne_ordered_path(w: &World, owner: CountryId, from: u32, to: u32) -> Result<AirbornePath, String> {
    aoww_sim_naval_air::airborne_flight::airborne_ordered_path(w, &CORE_NAVAL_AIR_HOST, owner, from, to)
}

pub fn clear_airborne_country(world: &mut World, owner: CountryId) {
    crate::sim::airborne_flight::clear_airborne_country(world, owner)
}

pub fn next_airborne_flight_event(world: &mut World, hour: u64) -> Option<AirborneEvent> {
    aoww_sim_naval_air::airborne_flight::next_airborne_flight_event(world, &CORE_NAVAL_AIR_HOST, hour)
}

pub fn reroute_airborne_wing(world: &mut World, id: u64, wing_id: u32, path: AirbornePath, returning: bool) -> Result<(), String> {
    aoww_sim_naval_air::airborne_flight::reroute_airborne_wing(world, &CORE_NAVAL_AIR_HOST, id, wing_id, path, returning)
}

pub fn hours_batch(w: &mut World, start_hour: u32, count: u32) {
    crate::sim::world_hourly::hours_batch(w, start_hour, count, &mut Default::default(), &mut Default::default())
        .expect("test hourly simulation failed")
}

pub fn bombing_levels(w: &World, t: &BombingDamage) -> u32 {
    aoww_sim_naval_air::bombing_budget::bombing_levels(w, &CORE_NAVAL_AIR_HOST, t)
}

pub fn state_bombing_runtime(w: &mut World, b: &mut Bin) {
    crate::sim::bombing_budget::state_bombing_runtime(w, b)
}

pub fn strategic_bombing_budget(w: &mut World, state: usize, payload: f64, window_hours: f64) -> f64 {
    aoww_sim_naval_air::bombing_budget::strategic_bombing_budget(w, &CORE_NAVAL_AIR_HOST, state, payload, window_hours)
}

pub fn strategic_bombing_outcome(w: &mut World, state: usize, payload: f64, window_hours: f64) -> BombingOutcome {
    aoww_sim_naval_air::bombing_budget::strategic_bombing_outcome(w, &CORE_NAVAL_AIR_HOST, state, payload, window_hours)
}

pub fn new_wing(w: &mut World, owner: CountryId, base_state: u16, wing_type: AirWingType, count: u32) -> AirWing {
    crate::sim::air_navy::new_wing(w, owner, base_state, wing_type, count)
}

pub fn change_named_aircraft_stock(w: &mut World, owner: CountryId, id: u32, kind: EquipmentType, amount: i64) -> Result<(), String> {
    crate::sim::aircraft_service::operations::change_named_aircraft_stock(w, owner, id, kind, amount)
}

pub fn service_source(w: &World) -> ModelSource {
    crate::sim::aircraft_service::service_source(w)
}

pub fn assign_aircraft_models(w: &mut World, owner: CountryId, wing: u32, batches: &[(Option<u32>, u32)]) -> Result<(), CommandError> {
    crate::sim::aircraft_service::transfers::assign_aircraft_models(w, owner, wing, batches)
}

pub fn synchronize_aircraft_service(w: &mut World) -> Result<(), String> {
    crate::sim::aircraft_service::transfers::synchronize_aircraft_service(w)
}

pub fn production(w: &mut World) {
    aoww_sim_economy::production::production(w, &CORE_ECONOMY_HOST);
}

pub fn change_named_missile_stock(w: &mut World, owner: CountryId, design: u32, amount: i64) -> Result<(), String> {
    crate::sim::missiles::change_named_missile_stock(w, owner, design, amount)
}

pub fn reset_missiles_of(w: &mut World, country: CountryId) {
    crate::sim::missiles::reset_missiles_of(w, country)
}

pub fn sea_trade_route(w: &World, buyer: CountryId, seller: CountryId) -> Option<crate::sea_route::SeaRoute> {
    crate::sim::trade::sea_trade_route(w, buyer, seller)
}

pub fn draw_cargo_aircraft(
    w: &mut World,
    owner: CountryId,
    p: usize,
    want: i64,
    selected: &equipment_inventory::EquipmentLots,
) -> (i64, equipment_inventory::EquipmentLots) {
    crate::sim::lend_lease_aircraft::draw_cargo_aircraft(w, owner, p, want, selected)
}

pub fn active_targeted_combat_modifiers(w: &World, actor: u16, enemy: u16) -> (f32, f32, f32) {
    aoww_sim_politics::decision_lifecycle::active_targeted_combat_modifiers(w, &CORE_POLITICS_HOST, actor, enemy)
}

pub fn network_intel_levels(w: &World, owner: CountryId, target: u16) -> [f64; 4] {
    aoww_sim_intel::intel_networks::network_intel_levels(w, owner, target)
}

pub fn set_intel_network_quiet(w: &mut World, owner: CountryId, target: u16, quiet: bool) -> Result<(), CommandError> {
    crate::sim::intel_networks::set_intel_network_quiet(w, owner, target, quiet)
}

pub fn tick_intel_networks(w: &mut World) {
    crate::sim::intel_networks::tick_intel_networks(w)
}

pub fn tick_operative_mission_experience(w: &mut World, owner: CountryId) {
    crate::sim::operative_lifecycle::tick_operative_mission_experience(w, owner)
}

pub fn remove_operative(w: &mut World, country: CountryId, slot: u8) -> bool {
    crate::sim::operative_recruitment::remove_operative(w, country, slot)
}

pub fn tick_intel(w: &mut World) {
    crate::sim::world_intelligence::tick_intel(w)
}

pub fn hours(w: &mut World) {
    crate::sim::hourly::hours(w).expect("test hourly simulation failed")
}

pub fn radar_intel_levels(w: &World, observer: u16, target: u16) -> [f64; 4] {
    aoww_sim_intel::intel_sources::radar_intel_levels(&CORE_INTEL_HOST, w, observer, target)
}

pub fn record_air_combat_intel(w: &mut World, observer: u16, target: u16, planes: u32) {
    crate::sim::intel_sources::record_air_combat_intel(w, observer, target, planes)
}

pub fn record_land_combat_intel(
    w: &mut World,
    observer: u16,
    target: u16,
    committed: u32,
    reserve: u32,
    retreating: u32,
    planes: u32,
    recon: f64,
) {
    crate::sim::intel_sources::record_land_combat_intel(w, observer, target, committed, reserve, retreating, planes, recon)
}

pub fn record_naval_air_intel(w: &mut World, observer: u16, target: u16, internal: u32, external: u32) {
    crate::sim::intel_sources::record_naval_air_intel(w, observer, target, internal, external)
}

pub fn record_naval_combat_intel(
    w: &mut World,
    observer: u16,
    target: u16,
    submarines: u32,
    screens: u32,
    capitals: u32,
    internal_planes: u32,
    external_planes: u32,
    trade_convoys: u32,
    transfer_convoys: u32,
) {
    crate::sim::intel_sources::record_naval_combat_intel(
        w,
        observer,
        target,
        submarines,
        screens,
        capitals,
        internal_planes,
        external_planes,
        trade_convoys,
        transfer_convoys,
    )
}

pub fn settle_land_retreat_intel(w: &mut World, receipts: Vec<(u32, u32, u16, u16, u16, u32)>) {
    crate::sim::intel_sources::settle_land_retreat_intel(w, receipts)
}

pub fn tick_intel_source_pools(w: &mut World) {
    crate::sim::intel_sources::tick_intel_source_pools(w)
}

pub fn send_volunteers(w: &mut World, sender: CountryId, receiver: CountryId, ids: &[u32]) -> Result<(), CommandError> {
    crate::sim::volunteers::send_volunteers(w, sender, receiver, ids)
}

pub fn tick_volunteers(w: &mut World, hour: u64) {
    crate::sim::volunteers::tick_volunteers(w, hour)
}

pub fn refresh_armies(w: &mut World) {
    super::world_army::refresh_armies(w);
}

pub fn rebuild_front(w: &mut World) {
    crate::sim::world_army::rebuild_front(w)
}

pub fn add_country_collaboration_raw(w: &mut World, builder: u16, target: u16, delta: i64) -> Result<bool, String> {
    crate::sim::country_collaboration::add_country_collaboration_raw(w, builder, target, delta)
}

pub fn clear_country_collaboration(w: &mut World, country: CountryId) {
    crate::sim::country_collaboration::clear_country_collaboration(w, country)
}

pub fn country_collaboration_raw(w: &World, builder: u16, target: u16) -> Result<i64, String> {
    crate::sim::country_collaboration::country_collaboration_raw(w, builder, target)
}

pub fn set_country_collaboration_raw(w: &mut World, builder: u16, target: u16, raw: i64) -> Result<bool, String> {
    crate::sim::country_collaboration::set_country_collaboration_raw(w, builder, target, raw)
}

pub fn state_country_collaboration(w: &mut World, b: &mut Bin) {
    crate::sim::country_collaboration::state_country_collaboration(w, b)
}

pub fn add_faction_influence_ratio(w: &mut World, country: CountryId, ratio: f64) {
    crate::sim::faction_influence::add_faction_influence_ratio(w, country, ratio)
}

pub fn add_faction_influence_score(w: &mut World, country: CountryId, points: f64) {
    crate::sim::faction_influence::add_faction_influence_score(w, country, points)
}

pub fn focuses(world: &mut World) {
    crate::sim::world_technology::focuses(world)
}

pub fn hold_peace_conference(w: &mut World, c: u16) -> bool {
    crate::sim::peace::hold_peace_conference(w, c)
}

pub fn record_war_contribution(w: &mut World, actor: u16, enemy: u16, kind: WarContributionKind, amount: f64) -> f64 {
    crate::sim::peace::record_war_contribution(w, actor, enemy, kind, amount)
}

pub fn refresh_occupation_threshold_group(w: &mut World, countries: CountryPair) -> Result<(), OccupationRefreshError> {
    crate::sim::occupation_threshold_refresh::refresh_occupation_threshold_group(w, countries)
}

pub fn refresh_occupation_threshold_pair(
    w: &mut World,
    target: OccupationThresholdTarget,
    resistance_raw: i64,
    compliance_raw: i64,
) -> Result<(), OccupationRefreshError> {
    crate::sim::occupation_threshold_refresh::refresh_occupation_threshold_pair(w, target, resistance_raw, compliance_raw)
}

pub fn clear_occupation_runtime_country(w: &mut World, country: CountryId) {
    crate::sim::occupation_world_runtime::clear_occupation_runtime_country(w, country)
}

pub fn core_occupation_active(w: &World, occupier: u16, occupied: u16, id: &str) -> Option<bool> {
    crate::sim::occupation_world_runtime::core_occupation_active(w, occupier, occupied, id)
}

pub fn occupation_identity_candidate(w: &World, state: usize) -> Result<Option<u16>, String> {
    crate::sim::occupation_world_runtime::occupation_identity_candidate(w, state)
}

pub fn rebuild_occupation_groups(w: &mut World) -> Result<(), String> {
    crate::sim::occupation_world_runtime::rebuild_occupation_groups(w)
}

pub fn peace_cost_modifier_answer(
    w: &World,
    defeated: u16,
    bidder: u16,
    state: u32,
    recipient: u16,
    _action: PeaceAction,
    enable: &Script,
) -> Option<bool> {
    crate::script::peace_context::peace_cost_modifier_answer(w, defeated, bidder, state, recipient, _action, enable)
}

pub fn set_faction_rule(w: &mut World, country: CountryId, id: &str) -> bool {
    crate::sim::faction_membership::set_faction_rule(w, country, id)
}

pub fn tick_peace_conferences(w: &mut World) {
    crate::sim::peace::tick_peace_conferences(w)
}

pub fn record_war_goal_origin(w: &mut World, owner: CountryId, target: u16, kinds: Vec<String>, untyped: bool) -> Result<(), String> {
    aoww_sim_politics::war_goal_origins::record_war_goal_origin(w, owner, target, kinds, untyped)
}

pub fn apply_command(w: &mut World, cmd: &Command) -> Result<(), CommandError> {
    crate::sim::world_commands::apply_command(w, cmd)
}

pub fn eval_tech_allow(w: &World, allow: &crate::pdx::Script, root: u16, country: CountryId) -> Option<bool> {
    crate::script::conditions_extra::eval_tech_allow(w, allow, root, country)
}

pub fn cancel_license(w: &mut World, licensor: u16, licensee: u16, equipment: &str) -> bool {
    crate::sim::licenses::cancel_license(w, licensor, licensee, equipment)
}

pub fn matching_research_bonus(w: &World, c: usize, tech: u16) -> Option<(usize, &ResearchBonus)> {
    crate::sim::research_eligibility::matching_research_bonus(w, c, tech)
}

pub fn research_eligibility_in_scope(w: &World, root: u16, country: CountryId, tech: u16) -> ResearchEligibility {
    crate::sim::research_eligibility::research_eligibility_in_scope(w, root, country, tech)
}

pub fn pick_research(w: &World, c: usize, current_year: i32) -> Option<u16> {
    crate::sim::world_technology::pick_research(w, c, current_year)
}

pub fn research(w: &mut World) {
    crate::sim::world_technology::research(w)
}

pub fn clear_dynamic_country_state(world: &mut World, c: u16) {
    crate::sim::civil_war::reset::clear_dynamic_country_state(world, c)
}

pub fn grant_special_project_tech(w: &mut World, c: u16, t: u16) {
    crate::sim::special_projects::grant_special_project_tech(w, c, t)
}

pub fn apply_research_bonus_days(days: u32, bonus: f64) -> u32 {
    crate::sim::research_eligibility::apply_research_bonus_days(days, bonus)
}

pub fn in_tech_sharing_group(w: &World, c: u16, id: &str) -> bool {
    crate::sim::tech_sharing::in_tech_sharing_group(w, c, id)
}

pub fn join_tech_sharing_group(w: &mut World, c: u16, id: &str) -> bool {
    crate::sim::tech_sharing::join_tech_sharing_group(w, c, id)
}

pub fn tech_sharing_bonus(w: &World, c: u16, tech: u16) -> f64 {
    crate::sim::tech_sharing::tech_sharing_bonus(w, c, tech)
}

pub fn finish_justifications(w: &mut World) {
    crate::country_ai::diplomacy_war::finish_justifications(w)
}

pub fn try_country_ai(w: &mut World) -> Result<(), String> {
    crate::country_ai::try_country_ai(w)
}

pub fn consume_wargoal_target(w: &mut World, country: CountryId, target: u16) -> bool {
    crate::sim::wargoals::consume_wargoal_target(w, country, target)
}

pub fn expire_wargoals(w: &mut World) -> Vec<(u16, u16, String)> {
    crate::sim::wargoals::expire_wargoals(w)
}

pub fn grant_wargoal(w: &mut World, country: CountryId, target: u16, kind: Option<&str>) -> Result<(), String> {
    crate::sim::wargoals::grant_wargoal(w, country, target, kind)
}

pub fn remove_wargoal_kind(w: &mut World, country: CountryId, target: u16, kind: Option<&str>) -> bool {
    crate::sim::wargoals::remove_wargoal_kind(w, country, target, kind)
}

pub fn player_declare(w: &mut World, owner: CountryId, target: u16) {
    crate::country_ai::diplomacy_war::player_declare(w, owner, target)
}

pub fn has_war_with_wargoal_origin(w: &World, owner: CountryId, target: u16, kind: Option<&str>) -> Option<bool> {
    crate::sim::war_goal_origins::has_war_with_wargoal_origin(w, owner, target, kind)
}

pub fn grant_wargoal_with_generator_duration(
    w: &mut World,
    country: CountryId,
    target: u16,
    kind: Option<&str>,
    days: u32,
    generator: Option<Vec<u32>>,
) -> Result<(), String> {
    crate::sim::wargoals::grant_wargoal_with_generator_duration(w, country, target, kind, days, generator)
}

pub fn usable_wargoal_kind_answer(w: &World, country: CountryId, target: u16, kind: Option<&str>) -> Option<bool> {
    crate::sim::wargoals::usable_wargoal_kind_answer(w, country, target, kind)
}

pub fn country_ai(w: &mut World) {
    crate::country_ai::country_ai(w)
}

pub fn declare_war_using_wargoal(w: &mut World, attacker: CountryId, defender: CountryId) {
    crate::country_ai::diplomacy_war::declare_war_using_wargoal(w, attacker, defender)
}

pub fn recall_attache(w: &mut World, sender: CountryId, receiver: CountryId) -> bool {
    crate::sim::attache::recall_attache(w, sender, receiver)
}

pub fn share_attache_experience(w: &mut World, earned: &[i32]) {
    crate::sim::attache::share_attache_experience(w, earned)
}

pub fn tick_attaches(w: &mut World) {
    crate::sim::attache::tick_attaches(w)
}

pub fn state_arg(w: &World, v: &ScriptValue) -> Option<usize> {
    crate::script::state_arg(w, v)
}

pub fn state_scope_trigger(w: &World, s: &Script, root: u16, state: usize) -> Option<bool> {
    crate::script::state_scope_trigger(w, s, root, state)
}

pub fn fire_state_control_changed(w: &mut World) {
    crate::sim::world_map_state::fire_state_control_changed(w)
}

pub fn reset_state_control_watch(w: &mut World) {
    crate::sim::world_map_state::reset_state_control_watch(w)
}

pub fn live_weekly_manpower(w: &World, owner: CountryId) -> Result<f64, String> {
    crate::sim::world_country::live_weekly_manpower(w, owner)
}

pub fn refresh_country_mods_of(w: &mut World, c: u16) {
    crate::sim::world_country::refresh_country_mods_of(w, c)
}

pub fn tick_weekly_manpower(w: &mut World) -> Result<(), String> {
    crate::sim::world_country::tick_weekly_manpower(w)
}

pub fn current_domestic_supply_plan(w: &World) -> aoww_sim_economy::supply::GroundSupplyPlan {
    crate::sim::supply::domestic_plan::current_domestic_supply_plan(w)
}
pub fn sailing_route(w: &World, sailing: &crate::sim::Sailing) -> Option<crate::sea_route::SeaRoute> {
    crate::sim::naval_invasion::sailing_route(w, sailing)
}
pub fn tick_naval_invasions(w: &mut World) {
    crate::sim::naval_invasion::tick_naval_invasions(w)
}
pub fn apply_army(w: &mut World, cmd: &crate::sim::ArmyCommand) -> Result<(), CommandError> {
    crate::sim::cmd_army::apply_army(w, cmd)
}
pub fn cancel_training_at(w: &mut World, country: usize, index: usize) {
    crate::sim::world_commands::cancel_training_at(w, country, index)
}

pub fn refresh_hourly_supply_demand(w: &mut World, hour: u64) {
    super::supply::hourly::refresh_hourly_supply_demand(w, hour)
}
