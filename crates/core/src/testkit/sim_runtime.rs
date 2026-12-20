//! Private operations exercised by the standalone sim tests.
use super::{
    ArmyAbilityScope, BTreeSet, Bin, CommandError, CountryCommand, CountryId, Division, DivisionTemplate, Fleet, HashMap,
    LandCombatIntelReceipt, Static, TemplateCombat, TensionCause, Wars, WeatherCondition, World,
};

use super::naval_ships::NavalLiveStatsIndex;
pub struct NavalFuelRatioMemo(super::repair_ship_fuel::NavalFuelRatioMemo);
use crate::country_ai::BuildingKind;
use aoww_world::state::naval_assessment::NavalStrengthShip;

pub use super::leader_traits::add_leader_role;

pub fn add_tension(w: &mut World, delta: i32, cause: TensionCause, a: u16, b: u16) {
    super::air_navy::add_tension(w, delta, cause, a, b)
}

pub fn ai_allied_theatre_shortfall(w: &World, c: u16, holder: crate::sim::CountryId, port: u32, at_sea: &BTreeSet<u32>) -> usize {
    super::ai_wrappers::ai_naval::ai_allied_theatre_shortfall(w, c, holder, port, at_sea)
}

pub use super::ai_wrappers::ai_build::ai_fort_heap;

pub use super::ai_wrappers::ai_build::ai_fort_project;

pub use super::ai_wrappers::ai_build::ai_infrastructure_project;

pub use super::ai_wrappers::ai_build::ai_infrastructure_project_in;

pub fn ai_naval_division_free(w: &World, c: u16, d: &crate::sim::Division, home: &[bool]) -> bool {
    super::ai_wrappers::ai_naval::ai_naval_division_free(w, c, d, home)
}

pub use super::ai_wrappers::ai_naval::ai_naval_fixture_port;

pub fn ai_naval_objective_with_funding(
    w: &World,
    c: u16,
    home: &[bool],
    cap: usize,
    funded: &BTreeSet<(u16, u32)>,
) -> Option<aoww_sim_ai::ai_naval::Objective> {
    super::ai_wrappers::ai_naval::ai_naval_objective_with_funding(w, c, home, cap, funded)
}

pub use super::cmd_air_navy::air_range_px;

pub use super::air_operations::air_strike_reaches_state;

pub use super::air_wing_sizes::air_wing_capacity;

pub use super::aircraft_service::aircraft_active_service_stats;

pub use super::aircraft_designs::anonymous_aircraft_stat;

pub fn apply_combat_army_experience(w: &mut World, damage_by_country: &[i64]) {
    super::world_army::apply_combat_army_experience(w, damage_by_country)
}

pub fn apply_scorched_earth(w: &mut World) {
    super::air_navy::apply_scorched_earth(w)
}

pub fn army_hq_communications_snapshot(w: &World, hour: u64) -> HashMap<u32, u32> {
    super::army_hq::army_hq_communications_snapshot(w, hour)
}

pub fn bank_doctrine_mastery(w: &mut World, owner: CountryId, track: &str, milli: u32) {
    super::branch_doctrine_mastery::bank_doctrine_mastery(w, owner, track, milli)
}

pub fn border_forces(w: &World, a: u16, b: u16) -> (i64, i64, bool) {
    super::non_aggression::border_forces(w, a, b)
}

pub use super::carrier_aircraft::carrier_test_world;

pub fn change_leader_trait(w: &mut World, c: u16, name: &str, add: bool) -> bool {
    super::leader_traits::change_leader_trait(w, c, name, add)
}

pub fn clear_volunteers_country(w: &mut World, c: u16) {
    super::volunteers::clear_volunteers_country(w, c)
}

pub use super::energy::coal_need;

pub fn convoy_raid(subs: i32, convoys: i32, escorts: i32) -> (i32, i32) {
    aoww_sim_naval_air::air_navy::navy_ops::convoy_raid(subs, convoys, escorts)
}

pub fn country_sub_unit_modifiers(w: &World, c: u16) -> HashMap<String, crate::units_data::SubUnitModifier> {
    super::world_country::country_sub_unit_modifiers(w, c)
}

pub fn decay_bombing_war_score(w: &mut World) {
    super::air_war_score::decay_bombing_war_score(w)
}

pub fn declare_script_civil_war(w: &mut World, a: u16, b: u16) -> bool {
    super::civil_war::declare_script_civil_war(w, a, b)
}

pub fn direct_state_key_supported(w: &World, key: &str) -> bool {
    super::direct_state_modifiers::direct_state_key_supported(w, key)
}

pub use super::unit_fuel::base_fuel::division_base_fuel_hour_with_models;

pub use super::equipment_combat::division_combat;

pub use super::unit_fuel::ratios::division_fuel_ratio_batch;

pub fn division_fuel_request_batch(
    w: &World,
    divisions: &[aoww_world::types::Division],
    reachable: &[bool],
    at_sea: &std::collections::BTreeSet<u32>,
) -> Vec<super::unit_fuel::types::Request> {
    super::unit_fuel::requests::division_fuel_request_batch(w, divisions, reachable, at_sea)
}

pub use super::unit_fuel::requests::division_fuel_requests;

pub use super::armor_allocation::draw_training_armor;

pub fn effective_local_supply(w: &World) -> std::borrow::Cow<'_, [i32]> {
    super::occupation_threshold_schedule::effective_local_supply(w)
}

pub fn faction_reinvite_allowed(w: &World, leader: u16, member: u16) -> bool {
    super::faction_membership::faction_reinvite_allowed(w, leader, member)
}

pub fn faction_theater_unit_mastery_recipient(w: &World, owner: CountryId, province: u32) -> Option<(u16, f64)> {
    super::faction_theaters::faction_theater_unit_mastery_recipient(w, owner, province)
}

pub fn fire_on_action_with_state(w: &mut World, name: &str, root: u16, from: u16, state: Option<usize>) {
    super::world_decisions::fire_on_action_with_state(w, name, root, from, state)
}

pub use super::peace::lifecycle::fire_peace_conference_action;

pub fn has_due_leader_role_expiry(w: &World, hour: u64) -> bool {
    super::leader_role_expiry::has_due_leader_role_expiry(w, hour)
}

pub fn has_due_timed_unit_leader_trait(w: &World, hour: u64) -> bool {
    super::timed_leader_traits::has_due_timed_unit_leader_trait(w, hour)
}

pub fn initialize_focus_selection(w: &mut World) {
    super::national_politics::initialize_focus_selection(w)
}

pub fn leader_group(w: &World, c: u16) -> &'static str {
    super::leader_traits::leader_group(w, c)
}

pub use super::leader_role_expiry::leader_role_expiries_valid;

pub fn logistics_train_disruption_factor(disruption: u32, defines: &crate::defines::Defines) -> f32 {
    super::types::logistics_train_disruption_factor(disruption, defines)
}

pub use super::rules::may_create_factions;

pub fn may_generate_wargoals(w: &World, c: u16) -> bool {
    super::rules::may_generate_wargoals(w, c)
}

pub fn may_join_factions(w: &World, c: u16) -> bool {
    super::rules::may_join_factions(w, c)
}

pub use super::air_combat::mission_disruption;

pub use super::combat::move_test_support::move_one;

pub use super::combat::move_test_support::move_one_with_belligerent;

pub use super::combat::move_test_support::move_one_with_combat;

pub use super::combat::move_test_support::move_one_with_passage;

pub fn move_one_with_province_modifiers(
    st: &Static,
    infra: &[i32],
    controller: &[aoww_types::CountryId],
    supply: &[i32],
    incoming: &[i32],
    supply_ratio: &[u16],
    field: &[u16],
    orders: &[Vec<u16>],
    rail: &[u8],
    wars: &Wars,
    fighters: &[i32],
    fuel: &[i64],
    weather: &[WeatherCondition],
    templates: &[Vec<DivisionTemplate>],
    passage: &[bool],
    dmg: (i32, i32),
    in_battle: bool,
    d: &mut Division,
    tc: Option<TemplateCombat>,
    province_speed: &[(u32, f32)],
) {
    super::combat::move_test_support::move_one_with_province_modifiers(
        st,
        infra,
        controller,
        supply,
        incoming,
        supply_ratio,
        field,
        orders,
        rail,
        wars,
        fighters,
        fuel,
        weather,
        templates,
        passage,
        dmg,
        in_battle,
        d,
        tc,
        province_speed,
    )
}

pub use super::naval_assessment::naval_strength_ship;

pub fn naval_strength_ship_indexed<'a>(
    w: &'a World,
    index: &mut NavalLiveStatsIndex<'a>,
    fuel: &mut NavalFuelRatioMemo,
    id: u64,
) -> Option<NavalStrengthShip> {
    super::naval_assessment::naval_strength_ship_indexed(w, index, &mut fuel.0, id)
}

pub fn next_leader_role_expiry(w: &World, after: u64) -> Option<u64> {
    super::leader_role_expiry::next_leader_role_expiry(w, after)
}

pub fn next_timed_unit_leader_trait_expiry(w: &World, after: u64) -> Option<u64> {
    super::timed_leader_traits::next_timed_unit_leader_trait_expiry(w, after)
}

pub fn normalize_timed_unit_leader_traits(w: &mut World) {
    super::timed_leader_traits::normalize_timed_unit_leader_traits(w)
}

pub fn note_faction_join(w: &mut World, member: u16) {
    super::faction_membership::note_faction_join(w, member)
}

pub fn occupation_threshold_modifier(w: &World, state: usize, key: &str) -> f32 {
    super::occupation_threshold_schedule::occupation_threshold_modifier(w, state, key)
}

pub use super::unit_fuel::prepare::prepare_unit_fuel_hour_with_reach_mode;

pub fn queueable_air_defense_level(w: &World, c: u16, s: usize, kind: BuildingKind) -> i32 {
    super::air_defense::queueable_air_defense_level(w, c, s, kind)
}

pub use super::air_operations::reaches_with;

pub use super::army_hq::reconcile_army_hq;

pub fn record_air_kill_score(world: &mut World, victim: u16, ic: f64, shooters: &[(u16, f64)]) {
    super::air_war_score::record_air_kill_score(world, victim, ic, shooters)
}

pub use super::air_war_score::record_bombing_score;

pub use super::air_war_score::record_sunk_convoy_score;

pub fn refresh_air_wing_efficiency(world: &mut World, id: u32) {
    super::air_operations::refresh_air_wing_efficiency(world, id)
}

pub fn refresh_technology_aggregates(w: &mut World, country: CountryId) {
    super::research_eligibility::refresh_technology_aggregates(w, country)
}

pub fn refresh_template_combat_of(w: &mut World, c: u16) {
    super::world_country::refresh_template_combat_of(w, c)
}

pub fn remove_timed_unit_leader_trait(w: &mut World, character: u32, name: &str) -> bool {
    super::timed_leader_traits::remove_timed_unit_leader_trait(w, character, name)
}

pub fn repair_ship_fuel_requests(w: &mut World, reachable: &[bool]) -> Vec<(usize, u64)> {
    super::repair_ship_fuel::repair_ship_fuel_requests(w, reachable)
}

pub use super::faction_membership::reset_faction_rule_fixture;

pub fn restricted_subject(w: &World, c: u16) -> bool {
    super::rules::restricted_subject(w, c)
}

pub use super::occupation_threshold_schedule::schedule_occupation_thresholds;

pub fn scripted_catalog_construction(
    w: &mut World,
    owner: CountryId,
    state: usize,
    province: u32,
    id: &str,
    amount: i32,
    instant: bool,
) -> Result<(), String> {
    super::catalog_buildings::scripted_catalog_construction(w, owner, state, province, id, amount, instant)
}

pub use super::set_ai_legacy;

pub fn set_air_wing_name(w: &mut World, wing: u32, name: &str) -> Result<(), String> {
    super::air_wing_names::set_air_wing_name(w, wing, name)
}

pub fn set_army_hq_root(w: &mut World, owner: CountryId, scope: ArmyAbilityScope, root: u32) -> Result<(), CommandError> {
    super::army_hq::set_army_hq_root(w, owner, scope, root)
}

pub fn set_country_rule(w: &mut World, c: u16, rule: &str, value: bool) -> bool {
    super::rules::set_country_rule(w, c, rule, value)
}

pub use super::air_combat::settle_groups_one_with_completion;

pub fn settle_land_combat_intel(w: &mut World, receipts: Vec<LandCombatIntelReceipt>) {
    super::combat_intel::settle_land_combat_intel(w, receipts)
}

pub fn settle_naval_fuel_hour(w: &mut World, f: &Fleet, hour: u64, moved: bool) {
    super::unit_fuel::activity::settle_naval_fuel_hour(w, f, hour, moved)
}

pub fn settle_navigation_fuel(w: &mut World, hour: u64, moved: &std::collections::BTreeSet<u32>) {
    super::unit_fuel::activity::settle_navigation_fuel(w, hour, moved)
}

pub use super::air_navy::navy_ops::sink_search_visible_submarines;

pub use super::occupation::spread_resistance;

pub fn state_player_journal(w: &mut World, b: &mut Bin) {
    super::player_journal::state_player_journal(w, b)
}

pub use super::occupation::state_static_vp_cache;

pub fn state_supply_fairness(w: &mut World, b: &mut Bin) {
    super::supply_fairness::state_supply_fairness(w, b)
}

pub use super::supply::seeds::supply_seeds;

pub use super::targeted_decisions::targeted_category_allowed_at_ro;

pub use super::targeted_decision_frontend::targeted_offer_index;

pub use super::targeted_decisions::targeted_record_allowed_at_ro;

pub fn tick_army_experience(w: &mut World) {
    super::world_army::tick_army_experience(w)
}

pub fn tick_doctrine_ai(w: &mut World) {
    super::doctrine_progress::tick_doctrine_ai(w)
}

pub fn tick_leader_role_expiries(w: &mut World, hour: u64) {
    super::leader_role_expiry::tick_leader_role_expiries(w, hour)
}

pub fn timed_unit_leader_traits_valid(world: &World) -> bool {
    super::timed_leader_traits::timed_unit_leader_traits_valid(world)
}

pub use super::naval_transfer_voyages::transfer_route_to;

pub use super::transport_planes::transport_cruise_speed;

pub use super::transport_planes::transport_cruise_speed_to;

pub use super::unit_fuel::requests::unit_fuel_requests_mode;

pub fn update_army_training_divisions(w: &mut World) {
    super::world_army::update_army_training_divisions(w)
}

pub use super::air_support_cache::{AirSupportCache, DaySupport, LandReinforceCache, NamedDivisionCombatCache, NightSupport};
pub use super::combat::side::{battle_one, battle_one_with_sea};
pub use super::equipment_combat::named_division_combat;
pub use super::hourly::{FuelReachCache, LandDayLedger};
pub use super::land_host::{CORE_LAND_HOST, CoreNavalShorePenalty};
pub use super::leader_traits::{add_leader_role_timed, sync_leader};
pub use super::leaders::{add_leader_level, grant_leader_xp};
pub use super::naval_search_stats_cache::NavalSearchStatsCacheExt;
pub use super::occupation_threshold_refresh::{OccupationRefreshError, RefreshGuard};
pub use super::supply::distribution::CoreProfiler;
pub use super::unit_fuel::prepare::prepare_unit_fuel_hour_with_reach_cached;
pub use super::unit_fuel_ratios::land_division_fuel_ratios_cached;
pub use crate::id_hash::{IdBuild, IdHasher, IdMap, IdSet};
pub const POLITICAL_POWER_CAP: i32 = super::world_technology::POLITICAL_POWER_CAP;
pub fn apply_country(w: &mut World, cmd: &CountryCommand) -> Result<(), CommandError> {
    super::cmd_country::apply_country(w, cmd)
}
pub mod air_operations {
    pub use super::super::air_operations::{air_mission_assessment, air_mission_order_error, reaches_with};
    pub use aoww_sim_naval_air::air_operations::{AIR_MIN_OVERLAP_SHARE, air_mission_allowed, is_night, reaches};
}

pub use super::world_hourly::hours_batch;

pub fn state_digest(bytes: &[u8]) -> u64 {
    super::save_state::digest(bytes)
}

pub fn drain_deadlines(hour: u64, pass: impl FnMut() -> Result<Option<&'static str>, String>) -> Result<(), String> {
    super::hourly::drain_deadlines(hour, pass)
}

pub use super::ai_naval::player_managed;
pub use super::air_combat::rules;
pub use super::equipment_movement::division_movement_inputs;
pub use super::faction_membership::can_kick_faction;

pub fn naval_fuel_memo() -> NavalFuelRatioMemo {
    NavalFuelRatioMemo(super::repair_ship_fuel::NavalFuelRatioMemo::new())
}

pub fn apply_command(w: &mut World, cmd: &super::Command) -> Result<(), CommandError> {
    super::world_commands::apply_command(w, cmd)
}

pub fn commit_day(w: &mut World, run: impl FnOnce(&mut World) -> Result<super::PhaseTimes, String>) -> Result<super::PhaseTimes, String> {
    super::world_day::commit_day(w, run)
}
pub fn live_weekly_manpower(w: &World, owner: CountryId) -> Result<f64, String> {
    super::world_country::live_weekly_manpower(w, owner)
}

thread_local! {
    static NAVAL_RECIPES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}
pub(super) fn record_naval_recipe() {
    NAVAL_RECIPES.with(|count| count.set(count.get() + 1));
}
pub fn take_naval_recipe_count() -> u64 {
    NAVAL_RECIPES.with(|count| count.replace(0))
}

#[cfg(feature = "real-data-tests")]
pub use super::leader_sickness::{sickness_ability_modifier, sickness_divisions, sickness_exposure};
#[cfg(feature = "real-data-tests")]
pub use super::raids::execution::release_raid;
pub fn unit_fuel_hour_required(w: &World) -> bool {
    super::unit_fuel::prepare::unit_fuel_hour_required(w)
}
pub fn national_mobilization_rates(w: &World, reuse: bool) -> impl Fn(u16) -> Option<f64> + '_ {
    super::intel_visibility::national_mobilization_rates(w, reuse)
}
pub fn aircraft_origins_valid(w: &World) -> bool {
    super::aircraft_service::operations::aircraft_origins_valid(w)
}
pub fn deployed_hq_modifier(w: &World, d: &Division, key: &str, hour: u64) -> f64 {
    super::army_hq::deployed_hq_modifier(w, d, key, hour)
}

// Observe actual decisions only on the fixture thread. Restore the hook on unwind.
type HourObserver = fn(&World, u64, u64, u64, bool, bool, bool, bool);
thread_local! {
    pub(super) static HOUR_OBSERVER: std::cell::Cell<Option<HourObserver>> = const { std::cell::Cell::new(None) };
}
pub fn observe_hours(w: &mut World, observe: HourObserver) {
    struct Restore(Option<HourObserver>);
    impl Drop for Restore {
        fn drop(&mut self) {
            HOUR_OBSERVER.set(self.0);
        }
    }
    let _restore = Restore(HOUR_OBSERVER.replace(Some(observe)));
    super::hourly::hours(w).expect("test hourly simulation failed");
}

pub use super::hourly::RegistryRow;
/// The hourly SYSTEMS table, row by row.
pub fn hourly_registry() -> Vec<RegistryRow> {
    super::hourly::registry_rows()
}
/// Every stage of the same-hour deadline drain.
pub fn hourly_stages() -> Vec<String> {
    super::hourly::stage_names()
}

thread_local! {
    pub(super) static FORCE_HOURLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn force_hourly<R>(run: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            FORCE_HOURLY.set(self.0);
        }
    }
    let _restore = Restore(FORCE_HOURLY.replace(true));
    run()
}

pub fn settle_air_naval_losses(w: &mut World) {
    super::hourly::settle_air_naval_losses(w);
}
