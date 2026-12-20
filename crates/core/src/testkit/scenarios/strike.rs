use super::AirMission;
use super::AirWing;
use super::Bin;
use super::CORE_NAVAL_AIR_HOST;
use super::CommandError;
use super::CountryId;
use super::World;
use aoww_sim_naval_air::sam_defence::SamReservation;
use aoww_world::state::raids::RaidTravel;

pub fn aa_strike_losses(w: &mut World, owner: CountryId, zone: u16, mission: AirMission, province: usize, salt: u64, power: f64) -> u32 {
    aoww_sim_naval_air::air_defense::aa_strike_losses(w, &CORE_NAVAL_AIR_HOST, owner, zone, mission, province, salt, power)
}

pub fn aircraft_batch_sortie_planes(w: &World, wing: &AirWing, count: u32) -> u32 {
    crate::sim::aircraft_designs::aircraft_batch_sortie_planes(w, wing, count)
}

pub fn aircraft_completed_sorties_at(w: &World, wing: &AirWing, province: usize) -> f64 {
    crate::sim::aircraft_designs::aircraft_completed_sorties_at(w, wing, province)
}

pub fn aircraft_ground_support_night(world: &World, owner: CountryId, province: usize) -> (f32, f32) {
    crate::sim::aircraft_designs::aircraft_ground_support_night(world, owner, province)
}

pub fn aircraft_sortie_stat_factor(w: &World, wing: &AirWing) -> f64 {
    crate::sim::aircraft_designs::aircraft_sortie_stat_factor(w, wing)
}

pub fn state_aircraft_service(world: &mut World, b: &mut Bin) {
    crate::sim::aircraft_service::transfers::state_aircraft_service(world, b)
}

pub fn settle_current_military_deadlines(w: &mut World) {
    crate::sim::hourly::settle_current_military_deadlines(w).expect("test hourly simulation failed")
}

pub fn add_produced_missiles(w: &mut World, owner: CountryId, design: u32, made: u32) {
    crate::sim::missiles::add_produced_missiles(w, owner, design, made)
}

pub fn missile_launch_distance(w: &World, launcher: u32, target: u32) -> Option<f64> {
    crate::sim::missiles::missile_launch_distance(w, launcher, target)
}

pub fn reconcile_missile_launchers(w: &mut World) {
    crate::sim::missiles::reconcile_missile_launchers(w)
}

pub fn has_due_missile(w: &World, hour: u64) -> bool {
    crate::sim::missiles_strikes::has_due_missile(w, hour)
}

pub fn missile_launch_assessment(
    w: &World,
    owner: CountryId,
    launcher: u32,
    target: u32,
    amount: u32,
) -> Result<(RaidTravel, u8, u64), CommandError> {
    crate::sim::missiles_strikes::missile_launch_assessment(w, owner, launcher, target, amount)
}

pub fn missile_strikes_valid(w: &World) -> bool {
    aoww_sim_naval_air::missiles_strikes::missile_strikes_valid(w, &CORE_NAVAL_AIR_HOST)
}

pub fn next_missile_arrival(w: &World, hour: u64) -> Option<u64> {
    crate::sim::missiles_strikes::next_missile_arrival(w, hour)
}

pub fn tick_missile_strikes(w: &mut World, hour: u64) {
    crate::sim::missiles_strikes::tick_missile_strikes(w, hour)
}

pub fn raidable_convoys(w: &World, owner: CountryId, zone: Option<u16>) -> i32 {
    aoww_sim_naval_air::naval_invasion::raidable_convoys(w, &CORE_NAVAL_AIR_HOST, owner, zone)
}

pub fn settle_air_ship_damage(w: &mut World, actor: u16, ship: u64, damage: f32) -> Result<(), String> {
    aoww_sim_naval_air::port_strike::settle_air_ship_damage(w, &CORE_NAVAL_AIR_HOST, actor, ship, damage)
}

pub fn settle_strike_hull(
    w: &mut World,
    actor: CountryId,
    ship: u64,
    damage: f32,
    sync: &mut crate::sim::naval_construction::work_orders::NavalStrikeSync,
) -> Result<(), String> {
    aoww_sim_naval_air::port_strike::settle_strike_hull(w, &CORE_NAVAL_AIR_HOST, actor, ship, damage, sync)
}

pub fn ship_air_damage_reduction(w: &World, own: f64, fleet: f64) -> f64 {
    crate::sim::port_strike::ship_air_damage_reduction(w, own, fleet)
}

pub fn strike_stats(world: &World, owner: CountryId, zone: u16, mission: crate::sim::AirMission, province: usize) -> (f64, f64, f64, f64) {
    aoww_sim_naval_air::port_strike::strike_stats(world, &CORE_NAVAL_AIR_HOST, owner, zone, mission, province)
}

pub fn cancel_raid(w: &mut World, actor: u16, id: u32) -> Result<(), CommandError> {
    crate::sim::raids::execution::cancel_raid(w, actor, id)
}

pub fn state_raids(world: &mut World, b: &mut Bin) {
    crate::sim::save_state::sections::state_raids(world, b)
}

pub fn tick_raids(world: &mut World) {
    crate::sim::raids::execution::tick_raids(world)
}

pub fn commit_sam_interception(w: &mut World, reservation: SamReservation) -> Result<bool, String> {
    aoww_sim_naval_air::sam_defence::commit_sam_interception(w, &CORE_NAVAL_AIR_HOST, reservation)
}

pub fn sam_committed_hits(w: &World, family: u8, strike: u64) -> u32 {
    crate::sim::sam_defence::sam_committed_hits(w, family, strike)
}

pub fn sam_defence_valid(world: &World) -> bool {
    aoww_sim_naval_air::sam_defence::sam_defence_valid(world, &CORE_NAVAL_AIR_HOST)
}

pub fn sam_intercept_volley(
    w: &mut World,
    family: u8,
    strike: u64,
    attacker: CountryId,
    target: u32,
    model: u32,
    amount: u32,
    hour: u64,
) -> Result<u32, String> {
    crate::sim::sam_defence::sam_intercept_volley(w, family, strike, attacker, target, model, amount, hour)
}

pub fn sam_interception_reservation(
    w: &World,
    family: u8,
    strike: u64,
    ordinal: u32,
    attacker: CountryId,
    target: u32,
    incoming_model: u32,
    incoming_amount: u32,
    hour: u64,
) -> Result<Option<SamReservation>, String> {
    aoww_sim_naval_air::sam_defence::sam_interception_reservation(
        w,
        &CORE_NAVAL_AIR_HOST,
        family,
        strike,
        ordinal,
        attacker,
        target,
        incoming_model,
        incoming_amount,
        hour,
    )
}

pub fn state_sam_defence(w: &mut World, b: &mut Bin) {
    crate::sim::sam_defence::state_sam_defence(w, b)
}

pub fn refresh_country_mods(w: &mut World) {
    crate::sim::world_country::refresh_country_mods(w)
}
