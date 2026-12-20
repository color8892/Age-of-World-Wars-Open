use super::{
    AirMission, CORE_INTEL_HOST, Command, CommandError, CountryId, CovertSourcePhase, EquipmentLots, OperationDef, OperativeActorId,
    OperativeHookFrame, RunningOperation, Script, World,
};

pub fn cipher_extra(def: &OperationDef, day: u32, owner: CountryId, target: u16) -> Option<(f32, [f64; 4])> {
    crate::sim::intel_operation_effects::cipher_extra(def, day, owner, target)
}

pub fn ai_coordinated_strike_command(world: &World, owner: CountryId) -> Option<Command> {
    crate::sim::intel_operation_effects::ai_coordinated_strike_command(world, owner)
}

pub fn coordinated_strikes_hour(world: &mut World, hour: u64) {
    crate::sim::intel_operation_effects::coordinated_strikes_hour(world, hour)
}

pub fn covert_source_error(
    world: &World,
    owner: CountryId,
    target: u16,
    region: u16,
    wing: u32,
    order: AirMission,
    phase: CovertSourcePhase,
) -> Result<(), String> {
    aoww_sim_intel::intel_operation_effects::covert_source_error(&CORE_INTEL_HOST, world, owner, target, region, wing, order, phase)
}

pub fn covert_target_provinces(w: &World, target: u16, region: u16, order: AirMission) -> Vec<usize> {
    aoww_sim_naval_air::covert_strike::covert_target_provinces(w, target, region, order)
}

pub fn ships_at_sea_in(w: &World, owner: CountryId, zone: usize) -> (Vec<(u64, f32)>, Option<usize>) {
    crate::sim::port_strike::ships_at_sea_in(w, owner, zone)
}

pub fn intel_operation_naval_fixture() -> (World, u32, u64, u16) {
    crate::sim::intel_operation_fixture::intel_operation_naval_fixture()
}

pub fn random_event_roll(day: u32, event: u32, country: CountryId) -> f64 {
    crate::script::random_event_roll(day, event, country)
}

pub fn full_aircraft_batch_properties_valid(w: &World) -> bool {
    crate::sim::aircraft_service::operations::full_aircraft_batch_properties_valid(w)
}

pub fn inherit_civil_war_loser(w: &mut World, winner: u16, loser: u16) -> bool {
    crate::sim::civil_war::inherit_civil_war_loser(w, winner, loser)
}

pub fn intel_cost_equipment_lots_valid(w: &World, id: &str, lots: &EquipmentLots, amount: u32) -> bool {
    crate::sim::intel_preparation::intel_cost_equipment_lots_valid(w, id, lots, amount)
}

pub fn intel_preparation_factory_use(w: &World, owner: CountryId) -> i64 {
    crate::sim::intel_preparation::intel_preparation_factory_use(w, owner)
}

pub fn state_intel_preparation(w: &mut World, b: &mut aoww_save::Bin) {
    crate::sim::intel_preparation::state_intel_preparation(w, b)
}

pub fn tick_intel_preparation(w: &mut World, owner: CountryId) {
    crate::sim::intel_preparation::tick_intel_preparation(w, owner)
}

pub fn execute_intelligence_coup(w: &mut World, owner: CountryId, op: &RunningOperation) -> Option<u16> {
    crate::sim::intelligence_coup::execute_intelligence_coup(w, owner, op)
}

pub fn intelligence_coup_parameters(w: &World, owner: CountryId, target: u16) -> Result<(String, u16), String> {
    aoww_sim_intel::intelligence_coup::intelligence_coup_parameters(&CORE_INTEL_HOST, w, owner, target)
}

pub fn assign_operative_mission(
    w: &mut World,
    owner: CountryId,
    slot: u8,
    mission: u8,
    target: u16,
    state: Option<u16>,
) -> Result<(), CommandError> {
    crate::sim::operative_missions::assign_operative_mission(w, owner, slot, mission, target, state)
}

pub fn agency_factory_use(w: &World, c: u16) -> i64 {
    crate::country_ai::agency_factory_use(w, c)
}

pub fn operative_script_trigger(w: &World, script: &Script, frame: &OperativeHookFrame) -> Option<bool> {
    crate::script::operatives::operative_script_trigger(w, script, frame)
}

pub fn run_operative_script(w: &mut World, script: &Script, frame: OperativeHookFrame) {
    crate::script::operatives::run_operative_script(w, script, frame)
}

pub fn assign_network_at(w: &mut World, owner: CountryId, target: u16, state: u16, slots: &[u8]) -> Result<(), CommandError> {
    crate::sim::intel_networks::assign_network_at(w, owner, target, state, slots)
}

pub fn capture_operative_actor(w: &mut World, actor: OperativeActorId, captor: u16) -> bool {
    aoww_sim_intel::operative_events::capture_operative_actor(&CORE_INTEL_HOST, w, actor, captor)
}

pub fn disable_operative_actor(w: &mut World, actor: OperativeActorId, days: f64, harmed: bool) -> bool {
    crate::sim::operative_events::disable_operative_actor(w, actor, days, harmed)
}

pub fn dispatch_operative_on_action(w: &mut World, name: &str, frame: OperativeHookFrame) {
    aoww_sim_intel::operative_events::dispatch_operative_on_action(&CORE_INTEL_HOST, w, name, frame);
}

pub fn kill_operative_actor(w: &mut World, actor: OperativeActorId, killer: Option<u16>, cause: u8) -> bool {
    crate::sim::operative_events::kill_operative_actor(w, actor, killer, cause)
}

pub fn operative_events_valid(w: &World) -> bool {
    aoww_sim_intel::operative_events::operative_events_valid(w)
}

pub fn tick_operative_event_deadlines(w: &mut World, hour: u64) {
    crate::sim::operative_events::tick_operative_event_deadlines(w, hour)
}

pub fn turn_operative_actor(w: &mut World, actor: OperativeActorId, target: u16) -> bool {
    crate::sim::operative_events::turn_operative_actor(w, actor, target)
}

pub fn tick_operative_captivity(w: &mut World, owner: CountryId) {
    crate::sim::operative_lifecycle::tick_operative_captivity(w, owner)
}

pub fn tick_operative_missions(w: &mut World) {
    crate::sim::operative_missions::tick_operative_missions(w)
}

pub fn operative_operation_completed(w: &mut World, owner: CountryId, op: &RunningOperation, selection_state: Option<u32>) {
    crate::sim::operative_events::operative_operation_completed(w, owner, op, selection_state)
}

pub fn accrue_operative_experience(
    w: &mut World,
    owner: CountryId,
    slot: u8,
    target: u16,
    mission: &str,
    operation: Option<&str>,
    amount: u64,
) {
    aoww_sim_intel::operative_lifecycle::accrue_operative_experience(&CORE_INTEL_HOST, w, owner, slot, target, mission, operation, amount);
}

pub fn complete_operative_experience(w: &mut World, owner: CountryId, op: &RunningOperation) {
    crate::sim::operative_lifecycle::complete_operative_experience(w, owner, op)
}

pub fn generated_operative_traits(world: &World, owner: CountryId, seed: u32) -> Vec<String> {
    aoww_sim_intel::operative_lifecycle::generated_operative_traits(&CORE_INTEL_HOST, world, owner, seed)
}

pub fn operative_trait_condition(
    w: &World,
    s: &crate::pdx::Script,
    owner: CountryId,
    target: u16,
    mission: &str,
    operation: Option<&str>,
    nationalities: &[String],
    quiet: bool,
) -> Option<bool> {
    aoww_sim_intel::operative_lifecycle::operative_trait_condition(
        &CORE_INTEL_HOST,
        w,
        s,
        owner,
        target,
        mission,
        operation,
        nationalities,
        quiet,
    )
}

pub fn tick_operative_candidates(w: &mut World, owner: CountryId) {
    crate::sim::operative_lifecycle::tick_operative_candidates(w, owner)
}

pub fn operative_counter_intelligence_rating(w: &World, target: u16) -> f64 {
    aoww_sim_intel::operative_missions::operative_counter_intelligence_rating(&CORE_INTEL_HOST, w, target)
}

pub fn trade_opinion_milli(w: &World, from: u16, to: u16) -> Option<i64> {
    crate::sim::opinion_modifiers::trade_opinion_milli(w, from, to)
}
