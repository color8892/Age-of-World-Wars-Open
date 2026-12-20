use super::AirWing;
use super::AirWingType;
use super::Bin;
use super::CORE_NAVAL_AIR_HOST;
use super::CombatShip;
use super::CommandError;
use super::CountryId;
use super::Script;
use super::World;
use crate::sim::AirNavyCommand;
use crate::sim::Division;
use crate::units_data::AirWingBase;
use aoww_world::state::carrier_recovery::CarrierRecovery;

pub fn air_model_obsolete_for(world: &World, owner: CountryId, model: u32) -> Option<bool> {
    aoww_sim_naval_air::air_reinforcement::air_model_obsolete_for(world, owner, model)
}

pub fn air_reinforcement_accepts(w: &World, wing: u32, owner: CountryId, model: Option<u32>) -> bool {
    aoww_sim_naval_air::air_reinforcement::air_reinforcement_accepts(w, wing, owner, model)
}

pub fn state_air_reinforcement(world: &mut World, b: &mut Bin) {
    crate::sim::air_reinforcement::state_air_reinforcement(world, b)
}

pub fn store_air_wing_xp(world: &mut World, id: u32, xp: f64) {
    aoww_sim_naval_air::air_training::store_air_wing_xp(world, id, xp);
}

pub fn transport_fuel_cost_for(w: &World, owner: CountryId, planes: u32, mission: usize) -> i64 {
    aoww_sim_naval_air::air_transport::transport_fuel_cost_for(w, &CORE_NAVAL_AIR_HOST, owner, planes, mission)
}

pub fn air_volunteer_limits(w: &World, sender: CountryId) -> (usize, u64) {
    aoww_sim_naval_air::air_volunteers::air_volunteer_limits(w, sender)
}

pub fn recall_air_volunteers(world: &mut World, sender: CountryId, wing: u32) -> Result<(), CommandError> {
    crate::sim::air_volunteers::recall_air_volunteers(world, sender, wing)
}

pub fn send_air_volunteers(w: &mut World, sender: CountryId, receiver: CountryId, wing: u32) -> Result<(), CommandError> {
    crate::sim::air_volunteers::send_air_volunteers(w, sender, receiver, wing)
}

pub fn tick_air_volunteers(world: &mut World) {
    crate::sim::air_volunteers::tick_air_volunteers(world)
}

pub fn deploy_aircraft_batches(
    w: &mut World,
    owner: CountryId,
    base_state: u16,
    kind: AirWingType,
    batches: &[(Option<u32>, u32)],
    name: Option<&str>,
) -> Result<u32, CommandError> {
    crate::sim::air_wing_reorganization::deploy_aircraft_batches(w, owner, base_state, kind, batches, name)
}

pub fn split_air_wing_batches(
    world: &mut World,
    owner: CountryId,
    source: u32,
    batches: &[(Option<u32>, u32)],
    name: Option<&str>,
) -> Result<u32, CommandError> {
    crate::sim::air_wing_reorganization::split_air_wing_batches(world, owner, source, batches, name)
}

pub fn aircraft_wing_base(w: &World, ship: Option<u64>) -> Result<AirWingBase, String> {
    crate::sim::air_wing_sizes::aircraft_wing_base(w, ship)
}

pub fn native_aircraft_wing_size(w: &World, model: u32, base: AirWingBase) -> Result<Option<u32>, String> {
    crate::sim::air_wing_sizes::native_aircraft_wing_size(w, model, base)
}

pub fn aircraft_base_available(w: &World, wing: &AirWing) -> bool {
    crate::sim::carrier_aircraft::aircraft_base_available(w, wing)
}

pub fn aircraft_base_crowding(w: &World, wing: &AirWing) -> f64 {
    aoww_sim_naval_air::carrier_aircraft::aircraft_base_crowding(w, &CORE_NAVAL_AIR_HOST, wing)
}

pub fn carrier_model_capable(w: &World, model: u32) -> bool {
    aoww_sim_naval_air::carrier_aircraft::carrier_model_capable(w, &CORE_NAVAL_AIR_HOST, model)
}

pub fn carrier_return_batches_fit(w: &World, ship: u64, batches: &[(u32, u32)]) -> bool {
    aoww_sim_naval_air::carrier_aircraft::carrier_return_batches_fit(w, &CORE_NAVAL_AIR_HOST, ship, batches)
}

pub fn reinforce_carrier_air_wings(world: &mut World) {
    aoww_sim_naval_air::carrier_aircraft::reinforce_carrier_air_wings(world, &CORE_NAVAL_AIR_HOST);
}

pub fn state_carrier_air_wings(w: &mut World, b: &mut Bin) {
    crate::sim::carrier_aircraft::state_carrier_air_wings(w, b)
}

pub fn carrier_internal_daily_fuel_request(w: &World, wing: &AirWing) -> Option<f64> {
    crate::sim::carrier_battle::carrier_internal_daily_fuel_request(w, wing)
}

pub fn carrier_internal_reserved(w: &World, wing: u32) -> bool {
    crate::sim::carrier_battle::carrier_internal_reserved(w, wing)
}

pub fn tick_carrier_battle_air(
    w: &mut World,
    zone: u16,
    hour: u64,
    start: u64,
    sides: [&[CombatShip]; 2],
    detected_submarines: [&std::collections::BTreeSet<crate::naval_ship_runtime::ShipId>; 2],
) {
    crate::sim::carrier_battle::tick_carrier_battle_air(w, zone, hour, start, sides, detected_submarines)
}

pub fn land_raid_wing(w: &mut World, owner: CountryId, wing: u32, province: u32, ship: Option<u64>) -> Result<(), String> {
    crate::sim::carrier_recovery::land_raid_wing(w, owner, wing, province, ship)
}

pub fn land_raid_wing_from(
    world: &mut World,
    owner: CountryId,
    wing: u32,
    province: u32,
    ship: Option<u64>,
    origin_ship: Option<u64>,
) -> Result<(), String> {
    crate::sim::carrier_recovery::land_raid_wing_from(world, owner, wing, province, ship, origin_ship)
}

pub fn land_recovery(world: &mut World, r: &CarrierRecovery, ship: Option<u64>, base: u16, hour: u64) -> Result<u32, String> {
    aoww_sim_naval_air::carrier_recovery::land_recovery(world, &CORE_NAVAL_AIR_HOST, r, ship, base, hour)
}

pub fn record_carrier_recovery(w: &mut World, wing: u32, carrier: u64, hour: u64, models: Vec<(u32, u32)>) {
    aoww_sim_naval_air::carrier_recovery::record_carrier_recovery(w, &CORE_NAVAL_AIR_HOST, wing, carrier, hour, models);
}

pub fn recovery_destination(world: &World, r: &CarrierRecovery) -> Option<(Option<u64>, u16)> {
    aoww_sim_naval_air::carrier_recovery::recovery_destination(world, &CORE_NAVAL_AIR_HOST, r)
}

pub fn state_carrier_recoveries(world: &mut World, b: &mut Bin) {
    crate::sim::carrier_recovery::state_carrier_recoveries(world, b)
}

pub fn unit_leader_has_trait(w: &World, ch: u32, name: &str) -> bool {
    crate::sim::character_traits::unit_leader_has_trait(w, ch, name)
}

pub fn start_civil_war(w: &mut World, parent: u16, block: &Script) -> Option<u16> {
    crate::sim::civil_war::start_civil_war(w, parent, block)
}

pub fn apply_air_navy(w: &mut World, cmd: &AirNavyCommand) -> Result<(), CommandError> {
    crate::sim::cmd_air_navy::apply_air_navy(w, cmd)
}

pub fn kamikaze_strikes(world: &mut World) {
    crate::sim::kamikaze::kamikaze_strikes(world)
}

pub fn settle_kamikaze_hull_outcomes(w: &mut World, outcomes: &[(u16, u64, f32)]) -> Result<(), String> {
    aoww_sim_naval_air::kamikaze::settle_kamikaze_hull_outcomes(w, &CORE_NAVAL_AIR_HOST, outcomes)
}

pub fn tick_nuclear_strikes(w: &mut World, hour: u64) -> Vec<u32> {
    crate::sim::nuclear_strikes::tick_nuclear_strikes(w, hour)
}

pub fn advance_air_invasion_preparation(w: &mut World, hour: u64) {
    crate::sim::paradrop::advance_air_invasion_preparation(w, hour)
}

pub fn apply_paradrop_cargo_damage(w: &mut World, division: u32, target: u32, lost: f64, disrupted: f64) {
    aoww_sim_naval_air::paradrop::apply_paradrop_cargo_damage(w, &CORE_NAVAL_AIR_HOST, division, target, lost, disrupted);
}

pub fn designate_airborne_transports(world: &mut World, owner: CountryId, plan: u32, wings: &[u32]) -> Result<(), CommandError> {
    crate::sim::paradrop::designate_airborne_transports(world, owner, plan, wings)
}

pub fn paradrop_modifiers(w: &World, division: &Division) -> crate::modifiers::CountryMods {
    crate::sim::paradrop::paradrop_modifiers(w, division)
}

pub fn state_paradrops(world: &mut World, b: &mut crate::sim::Bin) {
    crate::sim::paradrop::state_paradrops(world, b)
}

pub fn tick_paradrops(world: &mut World) {
    crate::sim::paradrop::tick_paradrops(world)
}

pub fn split_air_reorganization_progress(world: &mut World, source: u32, child: u32, count: u32, total: u32, xp: f64) {
    aoww_sim_naval_air::air_wing_reorg_progress::split_air_reorganization_progress(
        world,
        &CORE_NAVAL_AIR_HOST,
        source,
        child,
        count,
        total,
        xp,
    );
}
