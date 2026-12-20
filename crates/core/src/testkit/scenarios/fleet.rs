use super::Bin;
use super::CORE_NAVAL_AIR_HOST;
use super::CombatShip;
use super::CommandError;
use super::CountryId;
use super::World;
use crate::sim::Fleet;
use aoww_navy::naval_search::ContactQuality;
use aoww_navy::naval_search::SearchHourInput;
use aoww_navy::naval_search::SearchRules;
use aoww_navy::naval_ship_catalog::ResolvedDesign;
use aoww_navy::naval_ship_combat::BattleReport;
use aoww_navy::naval_ship_combat::NavalEngagement;
use aoww_navy::naval_ship_runtime::CombatApplyError;
use aoww_navy::naval_ship_runtime::ShipId;
use aoww_navy::naval_ship_runtime::ShipInstance;

pub use crate::sim::naval_search_stats_cache::NavalSearchStatsCacheExt;

pub fn radar_state_center(w: &World, s: usize) -> Option<(f64, f64)> {
    crate::sim::air_defense::radar_state_center(w, s)
}

pub fn recon_hostile(w: &World, observer: u16, target: u16) -> bool {
    aoww_sim_naval_air::air_recon::recon_hostile(w, observer, target)
}

pub fn naval_range_px(w: &World, fleet: &Fleet) -> f32 {
    crate::sim::cmd_air_navy::naval_range_px(w, fleet)
}

pub fn seed_for_test(w: &mut World, observer: u16, zone: u16, hour: u64, quality: ContactQuality, ships: &[CombatShip]) {
    aoww_sim_naval_air::naval_assessment::seed_for_test(w, observer, zone, hour, quality, ships);
}

pub fn advance_naval_chase_target(w: &mut World, hour: u32, voyage: &crate::sim::naval_repair_return::NavalRepairReturn, work: u64) {
    aoww_sim_naval_air::naval_condition::advance_naval_chase_target(w, &CORE_NAVAL_AIR_HOST, hour, voyage, work);
}

pub fn advance_naval_chases(w: &mut World, hour: u64) {
    aoww_sim_naval_air::naval_condition::advance_naval_chases(w, crate::sim::naval_air_rules(), hour);
}

pub fn advance_naval_organisation(w: &mut World, hour: u64) {
    aoww_sim_naval_air::naval_condition::advance_naval_organisation(w, crate::sim::naval_air_rules(), hour);
}

pub fn apply_naval_organisation_damage(w: &mut World, damage: &[(u64, f32)], hour: u64, air: bool) {
    aoww_sim_naval_air::naval_condition::apply_naval_organisation_damage(w, &CORE_NAVAL_AIR_HOST, damage, hour, air);
}

pub fn begin_naval_chases(
    w: &mut World,
    hour: u32,
    escaped: &std::collections::BTreeSet<aoww_navy::naval_ship_runtime::ShipId>,
    sides: &[Vec<CombatShip>],
    clock: &mut NavalEngagement,
) -> std::collections::BTreeSet<aoww_navy::naval_ship_runtime::ShipId> {
    aoww_sim_naval_air::naval_condition::begin_naval_chases(w, &CORE_NAVAL_AIR_HOST, hour, escaped, sides, clock)
}

pub fn finish_chase_combat_hour(w: &mut World, hour: u64) {
    aoww_sim_naval_air::naval_condition::finish_chase_combat_hour(w, crate::sim::naval_air_rules(), hour);
}

pub fn naval_engagement_will(w: &World, sides: &[Vec<CombatShip>]) -> [(bool, bool); 2] {
    crate::sim::naval_condition::naval_engagement_will(w, sides)
}

pub fn naval_retreat_hour(
    w: &mut World,
    hour: u32,
    zone: u16,
    start: u32,
    sides: &[Vec<CombatShip>],
    detected: [&std::collections::BTreeSet<aoww_navy::naval_ship_runtime::ShipId>; 2],
) -> std::collections::BTreeSet<aoww_navy::naval_ship_runtime::ShipId> {
    aoww_sim_naval_air::naval_condition::naval_retreat_hour(w, &CORE_NAVAL_AIR_HOST, hour, zone, start, sides, detected)
}

pub fn naval_ship_escaped_battle(w: &World, ship: u64, zone: u16, start: u32) -> bool {
    aoww_sim_naval_air::naval_condition::naval_ship_escaped_battle(w, ship, zone, start)
}

pub fn state_naval_condition(world: &mut World, b: &mut Bin) {
    crate::sim::naval_condition::state_naval_condition(world, b)
}

pub fn settle_naval_refit_port_captures(world: &mut World) {
    crate::sim::naval_construction::settle_naval_refit_port_captures(world)
}

pub fn naval_ship_fleet(w: &World, ship: ShipId) -> Option<&crate::sim::Fleet> {
    aoww_sim_naval_air::naval_engagement_policy::naval_ship_fleet(w, ship)
}

pub fn naval_submarine_escape_trigger(
    w: &World,
    ship: ShipId,
    own: &[crate::naval_ship_combat::CombatShip],
    _enemy: &[crate::naval_ship_combat::CombatShip],
) -> bool {
    crate::sim::naval_engagement_policy::naval_submarine_escape_trigger(w, ship, own, _enemy)
}

pub fn set_fleet_aggression(w: &mut World, owner: CountryId, fleet: u32, level: u8) -> Result<(), CommandError> {
    crate::sim::naval_engagement_policy::set_fleet_aggression(w, owner, fleet, level)
}

pub fn advance_naval_mines(world: &mut World, hour: u64) {
    aoww_sim_naval_air::naval_mines::advance_naval_mines(world, crate::sim::naval_air_rules(), hour);
}

pub fn naval_country_modifiers_with_ratio(w: &World, ship: &mut CombatShip, ratio: impl FnOnce(u64) -> Option<u16>) {
    aoww_sim_naval_air::naval_ships::naval_country_modifiers_with_ratio(w, &CORE_NAVAL_AIR_HOST, ship, ratio);
}

pub fn advance_naval_search(
    w: &mut World,
    hour: u64,
    rules: &aoww_navy::naval_search::SearchRules,
    inputs: &[SearchHourInput],
) -> Result<bool, &'static str> {
    crate::sim::naval_spotting::advance_naval_search(w, hour, rules, inputs)
}

pub fn naval_search_air_sources(w: &World, observer: u16, zone: u16, sub: bool, hour: u64) -> Vec<(u32, f64, f64)> {
    aoww_sim_naval_air::naval_spotting::naval_search_air_sources(w, &CORE_NAVAL_AIR_HOST, observer, zone, sub, hour)
}

pub fn naval_search_radar(w: &World, observer: u16, zone: u16) -> f64 {
    aoww_sim_naval_air::naval_spotting::naval_search_radar(w, &CORE_NAVAL_AIR_HOST, observer, zone)
}

pub fn naval_search_submarine_visible(w: &World, observer: u16, ship: u64, hour: u64, rules: &SearchRules) -> bool {
    aoww_sim_naval_air::naval_spotting::naval_search_submarine_visible(w, &CORE_NAVAL_AIR_HOST, observer, ship, hour, rules)
}

pub fn reconcile_naval_search(w: &mut World) {
    crate::sim::naval_spotting::reconcile_naval_search(w)
}

pub fn search_rules_from_defines(d: &crate::defines::Defines) -> SearchRules {
    aoww_sim_naval_air::naval_search_runtime::search_rules_from_defines(d)
}

pub fn advance_naval_support_wear(w: &mut World, end: u64) {
    crate::sim::naval_support::advance_naval_support_wear(w, end)
}

pub fn naval_support_active_leg(w: &World, id: u64, hour: u64, speed: &mut impl FnMut(u64, u32) -> f64) -> bool {
    aoww_sim_naval_air::naval_support::naval_support_active_leg(w, &CORE_NAVAL_AIR_HOST, id, hour, speed)
}

pub fn naval_support_crew_ratio(w: &World, id: u64) -> f64 {
    aoww_sim_naval_air::naval_support::naval_support_crew_ratio(w, id)
}

pub fn prepare_naval_support_wear_interval(w: &mut World, start: u64) {
    crate::sim::naval_support::prepare_naval_support_wear_interval(w, start)
}

pub fn prepare_naval_support_wear_interval_with_speed(w: &mut World, start: u64, read_speed: impl FnMut(&World, u64, u32) -> f64) {
    aoww_sim_naval_air::naval_support::prepare_naval_support_wear_interval_with_speed(w, &CORE_NAVAL_AIR_HOST, start, read_speed);
}

pub fn reconcile_naval_support_crews(w: &mut World) {
    aoww_sim_naval_air::naval_support::reconcile_naval_support_crews(w, crate::sim::naval_air_rules());
}

pub fn resolve_naval_support_fit(w: &World, ship: &ShipInstance) -> Result<ResolvedDesign, String> {
    crate::sim::naval_support::resolve_naval_support_fit(w, ship)
}

pub fn settle_naval_supported_report(
    w: &mut World,
    report: &mut BattleReport,
    hour: u64,
) -> Result<Vec<aoww_navy::naval_ship_runtime::ShipId>, CombatApplyError> {
    aoww_sim_naval_air::naval_support::settle_naval_supported_report(w, &crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST, report, hour)
}

pub fn refresh_airport_ground_supply(w: &mut World) {
    crate::sim::supply::ground_refresh::refresh_airport_ground_supply(w)
}
