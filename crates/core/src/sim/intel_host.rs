//! `CoreIntelHost` bridges `aoww-sim-intel` to `aoww-core`'s script, modifier, air, naval, and economy systems.

use crate::pdx::{Script, ScriptValue};
use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
use crate::sim::{AirMission, AirWing, AirWingType, CountryId, World};
use aoww_logistics::lots::EquipmentLots;
use aoww_sim_intel::operative_events::OperativeHookFrame;
use aoww_sim_intel::{IntelCommandError, IntelHost};
use aoww_world::types::CovertSourcePhase;

pub(crate) struct CoreIntelHost;

pub(crate) const CORE_INTEL_HOST: CoreIntelHost = CoreIntelHost;

impl IntelHost for CoreIntelHost {
    fn cache_bypassed(&self) -> bool {
        crate::cache_mode::bypassed()
    }

    fn script_trigger(&self, w: &World, script: &Script, country: CountryId) -> Option<bool> {
        crate::script::conditions::trigger(w, script, country.raw())
    }

    fn trigger_with_country_from(&self, w: &World, script: &Script, country: CountryId, from: u16) -> Option<bool> {
        crate::script::trigger_with_country_from(w, script, country.raw(), from)
    }

    fn state_scope_trigger(&self, w: &World, script: &Script, from_country: CountryId, state: usize) -> Option<bool> {
        crate::script::state_scope_trigger(w, script, from_country.raw(), state)
    }

    fn run_effects(&self, w: &mut World, script: &Script, country: CountryId) {
        crate::script::effect_dispatch::run_effects(w, script, country.raw())
    }

    fn country_script_number(&self, w: &World, value: &ScriptValue, country: CountryId) -> Option<f64> {
        crate::script::country_script_number(w, value, country)
    }

    fn note_reward_failure(&self, w: &mut World, country: CountryId, reason: &str) {
        crate::script::note_reward_failure(w, country, reason)
    }

    fn enqueue_operative_hook_event(&self, w: &mut World, event: &ScriptValue, frame: &OperativeHookFrame) -> bool {
        crate::script::operatives::enqueue_operative_hook_event(w, event, frame)
    }

    fn operative_script_trigger(&self, w: &World, script: &Script, frame: &OperativeHookFrame) -> Option<bool> {
        crate::script::operatives::operative_script_trigger(w, script, frame)
    }

    fn run_operative_script_with_negative_status(&self, w: &mut World, script: &Script, frame: OperativeHookFrame, factor: f64) {
        crate::script::operatives::run_operative_script_with_negative_status(w, script, frame, factor)
    }

    fn state_local_intel_modifier(&self, w: &World, holder: CountryId, state: usize) -> Option<f64> {
        crate::script::variables::world::state_local_intel_modifier(w, holder, state)
    }

    fn state_local_intel_remove_trigger(&self, w: &World, holder: CountryId, state: usize, id: &str) -> Option<bool> {
        crate::script::variables::world::state_local_intel_remove_trigger(w, holder, state, id)
    }

    fn free_civs_without_intel(&self, w: &World, owner: CountryId) -> i64 {
        let free_civs = crate::sim::trade::economy(w).get(owner.index()).map_or(0, |e| e.1);
        crate::sim::trade::free_civs_without_intel(w, owner.raw(), free_civs)
    }

    fn occupation_threshold_modifier(&self, w: &World, state: usize, key: &str) -> f32 {
        crate::sim::occupation_threshold_schedule::occupation_threshold_modifier(w, state, key)
    }

    fn direct_state_occupied_modifier(&self, w: &World, state: usize, key: &str) -> f64 {
        crate::sim::direct_state_modifiers::direct_state_occupied_modifier(w, state, key)
    }

    fn geographic_state_modifier(&self, w: &World, state: usize, key: &str) -> f64 {
        crate::sim::catalog_buildings::geographic_state_modifier(w, state, key)
    }

    fn free_dynamic_country(&self, w: &World) -> Option<u16> {
        crate::sim::civil_war::free_dynamic_country(w)
    }

    fn start_civil_war(&self, w: &mut World, parent: u16, block: &Script) -> Option<u16> {
        crate::sim::civil_war::start_civil_war(w, parent, block)
    }

    fn radar_state_center(&self, w: &World, s: usize) -> Option<(f64, f64)> {
        crate::sim::air_defense::radar_state_center(w, s)
    }

    fn covert_strike_wing_error(
        &self,
        w: &World,
        owner: CountryId,
        target: u16,
        region: u16,
        wing: u32,
        order: AirMission,
        phase: CovertSourcePhase,
    ) -> Result<(), String> {
        aoww_sim_naval_air::covert_strike::covert_strike_wing_error(w, &CORE_NAVAL_AIR_HOST, owner, target, region, wing, order, phase)
    }
    fn covert_strike_sorties_and_fuel(&self, w: &World, wing: &AirWing) -> (u32, Option<f64>) {
        let a = crate::sim::air_training::air_flight_assessment(w, wing);
        (a.sorties, crate::sim::air_training::air_mission_fuel(w, wing, a.sorties))
    }

    fn consume_air_fuel_micro(&self, w: &mut World, wing: &AirWing, wanted: u64) -> u64 {
        crate::sim::airport_fuel::consume_air_fuel_micro(w, wing, wanted)
    }

    fn checked_operation_preparation(
        &self,
        w: &World,
        owner: CountryId,
        operation: usize,
        target: u16,
        slots: &[u8],
    ) -> Result<(), IntelCommandError> {
        crate::sim::cmd_intelligence::checked_operation_preparation(w, owner, operation, target, slots)
            .map(|_| ())
            .map_err(|e| IntelCommandError::refusal(e.to_string()))
    }

    fn draw_equipment_named(&self, w: &mut World, c: usize, kind: usize, want: i64, foreign_ok: bool) -> (i64, EquipmentLots) {
        crate::sim::equipment_inventory::draw_equipment_named(w, c, kind, want, foreign_ok)
    }

    fn cargo_aircraft_batch_properties_valid(&self, w: &World, lots: &EquipmentLots, counts: &[i64; 5]) -> bool {
        crate::sim::lend_lease_aircraft::cargo_aircraft_batch_properties_valid(w, lots, counts)
    }

    fn draw_cargo_aircraft(&self, w: &mut World, owner: CountryId, p: usize, want: i64, selected: &EquipmentLots) -> (i64, EquipmentLots) {
        crate::sim::lend_lease_aircraft::draw_cargo_aircraft(w, owner, p, want, selected)
    }

    fn receive_cargo_aircraft(
        &self,
        w: &mut World,
        owner: CountryId,
        counts: &[i64; 5],
        models: &EquipmentLots,
    ) -> ([i64; 5], EquipmentLots) {
        crate::sim::lend_lease_aircraft::receive_cargo_aircraft(w, owner, counts, models)
    }

    fn covert_air_strike(&self, w: &mut World, port: bool, zone: u16, owner: CountryId, attackers: i32) {
        if port {
            let states = (0..w.st.states.len()).filter(|&s| w.st.state_air_zone.get(s) == Some(&zone)).collect::<Vec<_>>();
            crate::sim::port_strike::port_strike(w, zone as usize, owner, attackers, &states)
        } else {
            crate::sim::port_strike::naval_strike(w, zone as usize, owner, attackers)
        }
    }

    fn diag(&self, msg: &str) {
        diag!("{msg}");
    }

    fn is_air_base_of(&self, w: &World, state: usize, owner: CountryId) -> bool {
        crate::sim::air_navy::is_air_base_of(w, state, owner)
    }

    fn sea_edge_allowed(&self, w: &World, owner: CountryId, from: u32, to: u32, check_canals: bool) -> bool {
        crate::sim::sea_access::sea_edge_allowed(w, owner, from, to, check_canals)
    }

    fn convoys_for_lend_lease(&self, w: &World, country: CountryId) -> f64 {
        crate::sim::lend_lease::convoys_for_lend_lease(w, country)
    }

    fn division_equipment_required(&self, w: &World, d: &crate::sim::Division) -> [i64; aoww_world::KINDS] {
        crate::sim::equipment_readiness::division_equipment_required(w, d)
    }

    fn reconcile_land_reserves(&self, w: &mut World) {
        crate::sim::land_reserves::reconcile_land_reserves(w);
    }

    fn reconcile_aircraft_service_and_named_divisions(&self, w: &mut World) {
        let _ = crate::sim::aircraft_service::transfers::synchronize_aircraft_service(w);
        crate::sim::equipment_inventory::reconcile_named_divisions(w);
    }

    fn new_wing(&self, w: &mut World, owner: CountryId, state: u16, kind: AirWingType, count: u32) -> AirWing {
        crate::sim::air_navy::new_wing(w, owner, state, kind, count)
    }

    fn reconcile_air_wing_pilots(&self, w: &mut World) {
        crate::sim::air_training::reconcile_air_wing_pilots(w);
    }

    fn reconcile_air_wing_names(&self, w: &mut World) {
        crate::sim::air_wing_names::reconcile_air_wing_names(w);
    }

    fn synchronize_aircraft_service(&self, w: &mut World) -> Result<(), String> {
        crate::sim::aircraft_service::transfers::synchronize_aircraft_service(w)
    }

    fn aircraft_batch_property(&self, w: &World, wing: &AirWing, model: Option<u32>, key: &str) -> Option<f64> {
        crate::sim::aircraft_designs::aircraft_batch_property(w, wing, model, key)
    }

    fn raid_ship_origin(&self, w: &World, owner: CountryId, starting_types: &[String], ship: u64) -> Result<u32, String> {
        aoww_sim_naval_air::raid_carriers::raid_ship_origin(w, &CORE_NAVAL_AIR_HOST, owner, starting_types, ship)
    }
    fn carrier_raid_wing_ready(&self, w: &World, owner: CountryId, wing: u32, ship: u64) -> bool {
        aoww_sim_naval_air::raid_carriers::carrier_raid_wing_ready(w, &CORE_NAVAL_AIR_HOST, owner, wing, ship)
    }
    fn takeoff_raid_wing(&self, w: &mut World, owner: CountryId, wing: u32, origin: Option<u64>) -> Result<(), String> {
        crate::sim::carrier_recovery::takeoff_raid_wing(w, owner, wing, origin)
    }

    fn land_raid_wing_from(
        &self,
        w: &mut World,
        owner: CountryId,
        wing: u32,
        province: u32,
        ship: Option<u64>,
        origin_ship: Option<u64>,
    ) -> Result<(), String> {
        crate::sim::carrier_recovery::land_raid_wing_from(w, owner, wing, province, ship, origin_ship)
    }

    fn missile_launch_distance(&self, w: &World, launcher: u32, target: u32) -> Option<f64> {
        crate::sim::missiles::missile_launch_distance(w, launcher, target)
    }

    fn missile_raid_unit_matches(
        &self,
        w: &World,
        actor: CountryId,
        def: &aoww_data::raids::RaidType,
        source: u32,
        unit: aoww_sim_intel::raids::RaidUnit,
        ship: Option<u64>,
    ) -> bool {
        crate::sim::missiles::missile_raid_unit_matches(w, actor, def, source, unit, ship)
    }

    fn missile_raid_profile(&self, w: &World, actor: CountryId, launcher: u32) -> Result<(f64, f64), String> {
        crate::sim::missiles::missile_raid_profile(w, actor, launcher)
    }

    fn launch_raid_missiles(
        &self,
        w: &mut World,
        actor: CountryId,
        launcher: u32,
        def: &aoww_data::raids::RaidType,
    ) -> Result<aoww_world::state::missiles::MissileFlight, String> {
        crate::sim::missiles::launch_raid_missiles(w, actor, launcher, def)
    }

    fn reconcile_missile_launchers(&self, w: &mut World) {
        crate::sim::missiles::reconcile_missile_launchers(w);
    }

    fn missile_flight_valid(&self, w: &World, raid: &aoww_sim_intel::raids::ActiveRaid) -> bool {
        crate::sim::missiles::missile_flight_valid(w, raid)
    }

    fn sam_intercept_volley(
        &self,
        w: &mut World,
        kind: u8,
        id: u64,
        actor: CountryId,
        target: u32,
        model: u32,
        amount: u32,
        hour: u64,
    ) -> Result<u32, String> {
        crate::sim::sam_defence::sam_intercept_volley(w, kind, id, actor, target, model, amount, hour)
    }

    fn army_leader_visible(&self, w: &World, actor: CountryId, character: u32) -> Option<bool> {
        crate::script::captured_army_leaders::army_leader_visible(w, actor, character)
    }

    fn raid_state_trigger(&self, w: &World, script: &Script, ctx: aoww_sim_intel::raids::RaidContext, state: usize) -> Option<bool> {
        crate::script::raids::raid_state_trigger(w, script, ctx, state)
    }

    fn raid_trigger(&self, w: &World, script: &Script, ctx: aoww_sim_intel::raids::RaidContext) -> Option<bool> {
        crate::script::raids::raid_trigger(w, script, ctx)
    }

    fn raid_source_trigger(&self, w: &World, script: &Script, ctx: aoww_sim_intel::raids::RaidContext) -> Option<bool> {
        crate::script::raids::raid_source_trigger(w, script, ctx)
    }

    fn raid_chances(&self, w: &World, raid: &aoww_sim_intel::raids::ActiveRaid) -> Option<[f64; 3]> {
        crate::script::raids::raid_chances(w, raid)
    }

    fn apply_raid_outcome(&self, w: &mut World, output: &aoww_data::raids::RaidOutcome, ctx: aoww_sim_intel::raids::RaidContext) {
        crate::script::raids::apply_raid_outcome(w, output, ctx);
    }
}
