use super::{
    AirWing, BTreeMap, BTreeSet, Bin, BorderWarSide, CORE_ECONOMY_HOST, CORE_INTEL_HOST, CORE_LAND_HOST, CORE_NAVAL_AIR_HOST,
    CORE_POLITICS_HOST, CommandError, CountryId, KINDS, SeaRoute, Static, World,
};
use crate::sim::{
    ArmyAbilityScope, Division, DivisionTemplate, LandAirSuperiorityModifiers, MoveInputs, MoveUnit, PeaceCommand, PeacePending,
    PeaceRules, WeatherCondition, army_hq, combat, exercise_attrition,
};
use crate::sim::{acclimatization::DivisionAcclimatizationInfo, initial_carrier_aircraft::InitialCarrierAirReport};
use aoww_navy::naval_ship_catalog::ResolvedDesign;
use aoww_sim_land::army_abilities::AbilityCombatModifiers;
use aoww_sim_land::army_hq::DeployedHqIndex;
use aoww_sim_land::exercise_attrition::PlannedLoss;
use aoww_sim_naval_air::sea_access::SeaBalanceMemo;
pub use aoww_sim_politics::elections::{initial_election_anchor, next_election_day, reschedule_election};
use aoww_sim_politics::targeted_economy::TargetedEconomy;

pub use crate::sim::border_war::load_border_war_traits;
pub use crate::sim::combat::move_test_support::{move_one_with_belligerent, move_one_with_combat};
pub const POPULATION_GROWTH_PER_MONTH: f64 = crate::sim::world_country::POPULATION_GROWTH_PER_MONTH;
pub struct BatchLosses {
    pub manpower: Vec<i64>,
    pub carry: BTreeMap<u32, (i32, i32)>,
    pub fort_siege: BTreeMap<u32, (u32, f32)>,
}
pub fn land_batch(w: &mut World, start: u32, count: u32) -> BatchLosses {
    let mut ledger = crate::sim::hourly::LandDayLedger {
        manpower: vec![0; w.st.n_countries],
        equipment: vec![[0.0; KINDS]; w.st.n_countries],
        ..Default::default()
    };
    crate::sim::world_hourly::hours_batch(w, start, count, &mut ledger, &mut Default::default()).expect("test hourly simulation failed");
    BatchLosses { manpower: ledger.manpower, carry: ledger.carry.by_id(), fort_siege: ledger.fort_siege }
}

pub fn fuel_capacity(w: &World, c: usize) -> i64 {
    aoww_sim_economy::production::fuel_capacity(w, c)
}

pub fn division_acclimatization_info(w: &World, id: u32) -> Option<DivisionAcclimatizationInfo> {
    crate::sim::acclimatization::division_acclimatization_info(w, id)
}

pub fn needs_tick(d: &Division, weather: WeatherCondition) -> bool {
    crate::sim::acclimatization::needs_tick(d, weather)
}

pub fn recover_org(regen: i32, d: &Division, weather: WeatherCondition, defines: &crate::defines::Defines, heat_ability: f32) -> i32 {
    crate::sim::acclimatization::recover_org(regen, d, weather, defines, heat_ability)
}

pub fn tick(st: &Static, template: Option<&DivisionTemplate>, d: &mut Division, weather: WeatherCondition, in_battle: bool) {
    crate::sim::acclimatization::tick(st, template, d, weather, in_battle)
}

pub fn winter_attrition_millionths(
    weather: WeatherCondition,
    at_war: bool,
    acclimatization: f32,
    reliability_scale: f32,
    country_factor: f32,
    equipment_loss_chance: f32,
    base_level: f32,
) -> u64 {
    crate::sim::acclimatization::winter_attrition_millionths(
        weather,
        at_war,
        acclimatization,
        reliability_scale,
        country_factor,
        equipment_loss_chance,
        base_level,
    )
}

pub fn air_zone_is_home(w: &World, zone: u16, owner: CountryId) -> bool {
    aoww_sim_naval_air::air_navy::air_ops::air_zone_is_home(w, &CORE_NAVAL_AIR_HOST, zone, owner)
}

pub fn deliver_persistent_air_supply(w: &mut World) {
    crate::sim::air_transport::deliver_persistent_air_supply(w)
}

pub fn lose_ship_crew(w: &mut World, owner: CountryId, people: f64, sunk: bool) {
    aoww_sim_naval_air::air_war_score::lose_ship_crew(w, owner, people, sunk);
}

pub fn air_fuel_available_micro(w: &World, wing: &AirWing) -> u64 {
    crate::sim::airport_fuel::air_fuel_available_micro(w, wing)
}

pub fn consume_air_fuel_micro(w: &mut World, wing: &AirWing, wanted: u64) -> u64 {
    crate::sim::airport_fuel::consume_air_fuel_micro(w, wing, wanted)
}

pub fn prepare_airport_fuel_buffers(w: &mut World, hour: u64) {
    crate::sim::airport_fuel::prepare_airport_fuel_buffers(w, hour)
}

pub fn prepare_airport_fuel_buffers_with_reach(world: &mut World, hour: u64, reach: impl FnMut(&World) -> Vec<bool>) {
    aoww_sim_naval_air::airport_fuel::prepare_airport_fuel_buffers_with_reach(world, &CORE_NAVAL_AIR_HOST, hour, reach);
}

pub fn reconcile_airport_fuel_buffers(w: &mut World) {
    crate::sim::airport_fuel::reconcile_airport_fuel_buffers(w)
}

pub fn state_airport_fuel(w: &mut World, b: &mut Bin) {
    crate::sim::airport_fuel::state_airport_fuel(w, b)
}

pub fn ability_combat_snapshot(w: &World, hour: u64) -> Vec<(u32, AbilityCombatModifiers)> {
    crate::sim::army_abilities::ability_combat_snapshot(w, hour)
}

pub fn ability_march_snapshot(w: &World, hour: u64) -> Vec<(u32, crate::sim::combat::AbilityMarch)> {
    crate::sim::army_abilities::ability_march_snapshot(w, hour)
}

pub fn ability_values_by_division(w: &World, keys: &[&str], hour: u64) -> BTreeMap<u32, Vec<f32>> {
    crate::sim::army_abilities::ability_values_by_division(w, keys, hour)
}

pub fn activate_army_ability(w: &mut World, owner: CountryId, scope: ArmyAbilityScope, ability: &str) -> Result<(), CommandError> {
    crate::sim::army_abilities::activate_army_ability(w, owner, scope, ability)
}

pub fn army_abilities_valid(w: &World) -> bool {
    crate::sim::army_abilities::army_abilities_valid(w)
}

pub fn army_ability_has_ready_hq(w: &World, owner: CountryId, scope: ArmyAbilityScope, hour: u64) -> bool {
    aoww_sim_land::army_abilities::army_ability_has_ready_hq(w, &CORE_LAND_HOST, owner, scope, hour)
}

pub fn army_ability_planning_speed_for_day(w: &World, d: &Division, day: u32) -> f32 {
    crate::sim::army_abilities::army_ability_planning_speed_for_day(w, d, day)
}

pub fn army_hq_enables_ability(w: &World, owner: CountryId, scope: ArmyAbilityScope, commander: u32, ability: &str, hour: u64) -> bool {
    aoww_sim_land::army_abilities::army_hq_enables_ability(w, &CORE_LAND_HOST, owner, scope, commander, ability, hour)
}

pub fn cancel_army_ability(w: &mut World, owner: CountryId, scope: ArmyAbilityScope, ability: &str) -> Result<(), CommandError> {
    crate::sim::army_abilities::cancel_army_ability(w, owner, scope, ability)
}

pub fn charge_toggle_army_abilities(w: &mut World, hour: u64) {
    crate::sim::army_abilities::charge_toggle_army_abilities(w, hour)
}

pub fn reconcile_army_abilities(w: &mut World) {
    crate::sim::army_abilities::reconcile_army_abilities(w)
}

pub fn settle_ability_war_support(w: &mut World, lost: &[i32], hour: u64) {
    crate::sim::army_abilities::settle_ability_war_support(w, lost, hour)
}

pub fn state_army_abilities(w: &mut World, b: &mut Bin) {
    crate::sim::army_abilities::state_army_abilities(w, b)
}

pub fn unit_leader_has_ability(w: &World, commander: u32, ability: &str) -> bool {
    crate::sim::army_abilities::unit_leader_has_ability(w, commander, ability)
}

pub fn unit_leader_has_scoped_ability(w: &World, owner: CountryId, scope: ArmyAbilityScope, commander: u32, ability: &str) -> bool {
    aoww_sim_land::army_abilities::unit_leader_has_scoped_ability(w, &CORE_LAND_HOST, owner, scope, commander, ability)
}

pub fn army_hq_movement_modifiers(w: &World, hour: u64) -> Vec<(u32, f32)> {
    aoww_sim_land::army_hq::army_hq_movement_modifiers(w, &CORE_LAND_HOST, hour)
}

pub fn deploy_army_hq(w: &mut World, owner: CountryId, scope: ArmyAbilityScope, template: u8, province: u32) -> Result<u32, CommandError> {
    crate::sim::army_hq::deploy_army_hq(w, owner, scope, template, province)
}

pub fn deployed_hq_index(w: &World, hour: u64) -> DeployedHqIndex {
    crate::sim::army_hq::deployed_hq_index(w, hour)
}

pub fn division_supply_need(w: &World, d: &Division, province: &[(u32, f32)], hour: u64) -> i32 {
    crate::sim::army_hq::division_supply_need(w, d, province, hour)
}

pub fn redeploy_army_hq(w: &mut World, owner: CountryId, scope: ArmyAbilityScope, division: u32) -> Result<(), CommandError> {
    crate::sim::army_hq::redeploy_army_hq(w, owner, scope, division)
}

pub fn withdraw_army_hq(w: &mut World, owner: CountryId, scope: ArmyAbilityScope) -> Result<(), CommandError> {
    crate::sim::army_hq::withdraw_army_hq(w, owner, scope)
}

pub fn border_war_power_in(
    world: &World,
    side: &BorderWarSide,
    width: u32,
    attacking: bool,
    enemy_provinces: &[u32],
    tactic_damage: f64,
    enemy_fighting: &[usize],
) -> (f64, Vec<usize>) {
    aoww_sim_land::border_war::border_war_power_in(
        world,
        &CORE_LAND_HOST,
        side,
        width,
        attacking,
        enemy_provinces,
        tactic_damage,
        enemy_fighting,
    )
}

pub fn border_war_traits(w: &World, side: &BorderWarSide) -> Vec<String> {
    aoww_sim_land::border_war::border_war_traits(w, &CORE_LAND_HOST, side)
}

pub fn capture_army_leader(w: &mut World, character: u32, captor: u16, province: Option<u32>) -> Result<u64, String> {
    crate::sim::captured_army_leaders::capture_army_leader(w, character, captor, province)
}

pub fn carrier_model_allowed_on(world: &World, ship: u64, model: u32) -> bool {
    crate::sim::carrier_platforms::carrier_model_allowed_on(world, ship, model)
}

pub fn mega_carrier_refit_check(world: &World, ship: u64, target: &ResolvedDesign) -> Result<(), String> {
    aoww_sim_naval_air::carrier_platforms::mega_carrier_refit_check(world, &CORE_NAVAL_AIR_HOST, ship, target)
}

pub fn geographic_state_modifier(w: &World, state: usize, key: &str) -> f64 {
    crate::sim::catalog_buildings::geographic_state_modifier(w, state, key)
}

pub fn settle_combat_fort_damage(w: &mut crate::sim::World, siege: &std::collections::BTreeMap<u32, (u32, f32)>) {
    crate::sim::combat::battle::settle_combat_fort_damage(w, siege)
}

pub fn land_air_superiority_modifiers(w: &crate::sim::World) -> Vec<LandAirSuperiorityModifiers> {
    crate::sim::combat::cas::land_air_superiority_modifiers(w)
}

pub fn move_division(v: &MoveInputs<'_>, d: &mut crate::sim::Division, u: MoveUnit) {
    crate::sim::combat::move_division(v, d, u)
}

pub fn targeted_legitimacy_daily(w: &World, exile: u16) -> f64 {
    aoww_sim_politics::decision_lifecycle::targeted_legitimacy_daily(w, &CORE_POLITICS_HOST, exile)
}

pub fn direct_enemy_supply_grant(w: &World, d: &Division) -> i64 {
    crate::sim::direct_state_modifiers::direct_enemy_supply_grant(w, d)
}

pub fn direct_state_capture_share(w: &World, province: u32, captor: u16, base: f64) -> f64 {
    crate::sim::direct_state_modifiers::direct_state_capture_share(w, province, captor, base)
}

pub fn direct_state_fort_effectiveness(w: &World) -> Vec<(u32, f32, f32)> {
    crate::sim::direct_state_modifiers::direct_state_fort_effectiveness(w)
}

pub fn direct_state_modifier(w: &World, state: usize, key: &str) -> f64 {
    crate::sim::direct_state_modifiers::direct_state_modifier(w, state, key)
}

pub fn initialize_elections(w: &mut World) {
    crate::sim::elections::initialize_elections(w)
}

pub fn tick_elections(w: &mut World) {
    crate::sim::elections::tick_elections(w)
}

pub fn plan_exercise_attrition(w: &World, eligible: &[u32]) -> Vec<PlannedLoss> {
    aoww_sim_land::exercise_attrition::plan_exercise_attrition(w, &CORE_LAND_HOST, eligible)
}

pub fn gie_host_dockyards(w: &World) -> Vec<i32> {
    crate::sim::exile::gie_host_dockyards(w)
}

pub fn initialize_historical_carrier_aircraft(world: &mut World, data: &crate::game_data::GameData) -> InitialCarrierAirReport {
    crate::sim::initial_carrier_aircraft::initialize_historical_carrier_aircraft(world, data)
}

pub fn cas_damage_reduction_for_division_at(w: &World, division: &crate::sim::Division, hour: u64) -> Option<f64> {
    crate::sim::intel_visibility::cas_damage_reduction_for_division_at(w, division, hour)
}

pub fn land_cas_protection_snapshot(w: &mut World, hour: u64) -> Vec<(u32, Option<f64>)> {
    crate::sim::intel_visibility::land_cas_protection_snapshot(w, hour)
}

pub fn land_reinforcement_modifiers(w: &World, hour: u64) -> Vec<(u32, Option<f32>)> {
    crate::sim::land_reinforcement::land_reinforcement_modifiers(w, hour)
}

pub fn change_province_modifier(w: &mut World, p: u32, id: &str, add: bool) -> bool {
    crate::sim::leaders::change_province_modifier(w, p, id, add)
}

pub fn leader_stats(w: &World, character: u32) -> Option<[u8; 4]> {
    crate::sim::leaders::leader_stats(w, character)
}

pub fn province_modifier_values(w: &World, key: &str) -> Vec<(u32, f32)> {
    crate::sim::leaders::province_modifier_values(w, key)
}

pub fn reactor_state_modifier(w: &World, state: usize, key: &str) -> f64 {
    crate::sim::nuclear::reactor_state_modifier(w, state, key)
}

pub fn nuclear_war_support_loss(w: &World, target: u32, kind: u8) -> i32 {
    aoww_sim_naval_air::nuclear_strikes::nuclear_war_support_loss(w, target, kind)
}

pub fn state_nuclear_strikes(w: &mut World, b: &mut Bin) {
    crate::sim::nuclear_strikes::state_nuclear_strikes(w, b)
}

pub fn controlled_resource_bonus(w: &World, state: usize) -> f32 {
    crate::sim::occupation_threshold_schedule::controlled_resource_bonus(w, state)
}

pub fn controller_occupation_penalties(w: &World) -> Vec<combat::ControllerPenalty> {
    crate::sim::occupation_threshold_schedule::controller_occupation_penalties(w)
}

pub fn operative_mission_spotted_in_state(w: &mut World, owner: CountryId, slot: u8, target: u16, state: usize, mission: &str) {
    aoww_sim_intel::operative_events::operative_mission_spotted_in_state(&CORE_INTEL_HOST, w, owner, slot, target, state, mission);
}

pub fn apply_peace(w: &mut World, cmd: &PeaceCommand) -> Result<(), CommandError> {
    crate::sim::peace::apply_peace(w, cmd)
}

pub fn grant_turn(p: &mut PeacePending, r: &PeaceRules) {
    aoww_sim_politics::peace::grant_turn(p, r);
}

pub fn peace_clear_faction(w: &mut World, country: CountryId) {
    aoww_sim_politics::peace::peace_clear_faction(w, &CORE_POLITICS_HOST, country);
}

pub fn division_upkeep(w: &mut World) {
    aoww_sim_economy::production::division_upkeep(w, &CORE_ECONOMY_HOST);
}

pub fn division_upkeep_with_border_skip(w: &mut World, border: &BTreeSet<u32>) {
    crate::sim::production::division_upkeep_with_border_skip(w, border)
}

pub fn apply_province_attrition(w: &mut World, exposure: Vec<(u32, f64)>) {
    crate::sim::province_attrition::apply_province_attrition(w, exposure)
}

pub fn plan_province_attrition(w: &World, exposure: &[(u32, f64)]) -> Vec<exercise_attrition::PlannedLoss> {
    crate::sim::province_attrition::plan_province_attrition(w, exposure)
}

pub fn raid_building_level(world: &World, province: u32, building: &str) -> u32 {
    crate::sim::raids::setup::raid_building_level(world, province, building)
}

pub fn ai_railway_guns(w: &mut World) {
    crate::sim::railway_guns::ai_railway_guns(w)
}

pub fn naval_balance(w: &World, owner: CountryId, z: u16) -> (u64, u64) {
    aoww_sim_naval_air::sea_access::naval_balance(w, &CORE_NAVAL_AIR_HOST, owner, z)
}

pub fn route_blockaded(w: &World, owner: CountryId, route: &SeaRoute) -> bool {
    aoww_sim_naval_air::sea_access::route_blockaded(w, &CORE_NAVAL_AIR_HOST, owner, route)
}

pub fn route_blockaded_memo(w: &World, owner: CountryId, route: &SeaRoute, memo: &mut SeaBalanceMemo) -> bool {
    aoww_sim_naval_air::sea_access::route_blockaded_memo(w, &CORE_NAVAL_AIR_HOST, owner, route, memo)
}

pub fn settle_battle_capture(w: &mut World, lost: &[i32], fought: &[u32]) {
    crate::sim::battle_capture::settle_battle_capture(w, lost, fought)
}

pub fn initialize_state_recruitment(w: &mut World) {
    crate::sim::state_recruitment::initialize_state_recruitment(w)
}

pub fn reconcile_state_recruitment(w: &mut World) -> Result<(), String> {
    crate::sim::state_recruitment::reconcile_state_recruitment(w)
}

pub fn connect_railways(w: &mut World) {
    crate::sim::supply::seeds::connect_railways(w)
}

pub fn targeted_economy_pairs(w: &World) -> Vec<TargetedEconomy> {
    aoww_sim_politics::targeted_economy::targeted_economy_pairs(w, &CORE_POLITICS_HOST)
}

pub fn air_supply_transport_sorties(world: &World, w: &AirWing) -> f64 {
    aoww_sim_naval_air::transport_planes::air_supply_transport_sorties(world, &CORE_NAVAL_AIR_HOST, w)
}

pub fn add_victory_points(w: &mut World, province: u32, value: i32) {
    crate::sim::value_flags::add_victory_points(w, province, value)
}

pub fn set_flag_info(w: &mut World, kind: u8, index: u32, name: &str, value: Option<f64>, days: Option<f64>) {
    crate::sim::value_flags::set_flag_info(w, kind, index, name, value, days)
}

pub fn state_value_flags(world: &mut World, b: &mut Bin) {
    crate::sim::value_flags::state_value_flags(world, b)
}

pub fn plan_orders(w: &mut World) {
    crate::sim::world_army::plan_orders(w)
}

pub fn tick_daily_autonomy(w: &mut World) {
    crate::sim::world_autonomy::tick_daily_autonomy(w)
}

pub fn annex_subject_cost(w: &World, owner: CountryId) -> i32 {
    crate::sim::world_country::annex_subject_cost(w, owner)
}

pub fn army_leader_cost(w: &World, owner: CountryId, base_cost: i32) -> i32 {
    crate::sim::world_country::army_leader_cost(w, owner, base_cost)
}

pub fn promote_leader_cost(w: &World, owner: CountryId) -> i32 {
    crate::sim::world_country::promote_leader_cost(w, owner)
}

pub fn rebalance_production(w: &mut World) {
    crate::sim::world_country::rebalance_production(w)
}

pub fn stability_eff(w: &World, c: u16) -> i32 {
    crate::sim::world_country::stability_eff(w, c)
}

pub fn tick_free_repair(w: &mut World) {
    crate::sim::world_country::tick_free_repair(w)
}

pub fn tick_monthly_ideology_drift(w: &mut World) {
    crate::sim::world_country::tick_monthly_ideology_drift(w)
}

pub fn tick_monthly_population(w: &mut World) {
    crate::sim::world_country::tick_monthly_population(w)
}

pub fn tick_weekly_stability(w: &mut World) {
    crate::sim::world_country::tick_weekly_stability(w)
}

pub fn fire_state_on_action(w: &mut World, name: &str, root: u16, state: usize) {
    crate::sim::world_decisions::fire_state_on_action(w, name, root, state)
}

pub fn land_cas_damage_reduction(w: &mut World, hq: &army_hq::DeployedHqIndex) -> Vec<(u32, Option<f64>)> {
    crate::sim::world_hourly_prep::land_cas_damage_reduction(w, hq)
}

pub fn refresh_infra(w: &mut World) {
    crate::sim::world_map_state::refresh_infra(w)
}

pub fn update_weather(world: &mut World) {
    crate::sim::world_map_state::update_weather(world)
}

pub fn capture_from_fallen(w: &mut World, st: &Static) {
    crate::sim::world_recruitment::capture_from_fallen(w, st)
}

pub fn event_choices(w: &mut World, e: u32, c: u16, from: u16) -> Vec<u16> {
    crate::script::event_dispatch::event_choices(w, e, c, from)
}

pub fn event_from_valid(w: &World, from: u16) -> bool {
    crate::script::event_dispatch::event_from_valid(w, from)
}

pub fn fire_events(w: &mut World) {
    crate::script::event_dispatch::fire_events(w)
}

pub fn choose_option(w: &mut World, e: u32, c: u16, from: u16, option: usize) {
    crate::script::event_dispatch::choose_option(w, e, c, from, option)
}

pub fn trade_between(w: &World, a: u16, b: u16) -> f64 {
    crate::diplomacy::trade_between(w, a, b)
}

pub fn ai_wants_alliance(w: &World, inviter: u16, joiner: u16, friendly: bool) -> bool {
    crate::diplomacy::ai_wants_alliance(w, inviter, joiner, friendly)
}

pub fn state_used_slots(w: &World, s: usize) -> i32 {
    crate::country_ai::state_used_slots(w, s)
}
