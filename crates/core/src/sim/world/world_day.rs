//! Calendar and deterministic daily phase sequencing.
use super::{Duration, Instant, PhaseTimes, World, hot_profile};
use crate::script::variables::world::expire_state_recruitment_modifiers;
use crate::sim::air_navy::air_ops::step_air;
use crate::sim::air_navy::apply_scorched_earth;
use crate::sim::air_navy::navy_ops::naval_raiding;
use crate::sim::air_navy::navy_ops::step_navy;
use crate::sim::air_navy::reconcile_forces;
use crate::sim::border_war::border_war_participant_ids;
use crate::sim::captured_army_leaders::reconcile_captured_army_leaders;
use crate::sim::energy::energy_inputs_checked;
use crate::sim::hourly::settle_current_military_deadlines;
use crate::sim::intel_visibility::expire_local_intel_state_modifiers;
use crate::sim::leader_sickness::tick_leader_sickness;
use crate::sim::national_politics::focus_selection_inputs_checked;
use crate::sim::naval_ships::tick_naval_accidents;
use crate::sim::nuclear::tick_nuclear_production;
use crate::sim::production::division_upkeep_with_border_skip;
use crate::sim::resistance_rules::resistance_inputs_checked;
use crate::sim::resource_effects::tick_resource_changes;
use crate::sim::save_state::simulation_digest;
use crate::sim::sea_supply::prepare_sea_supply;
use crate::sim::state_recruitment::state_recruitment_inputs_checked;
use crate::sim::supply::railway::tick_railway_conversion_cooldowns;
use crate::sim::supply::railway::tick_supply_disruption;
use crate::sim::truck_wear::truck_wear_live_inputs_checked;
use crate::sim::world_ai::ai;
use crate::sim::world_army::refresh_armies;
use crate::sim::world_autonomy::tick_daily_autonomy;
use crate::sim::world_country::rebalance_production;
use crate::sim::world_country::tick_free_repair;
use crate::sim::world_country::tick_monthly_ideology_drift;
use crate::sim::world_country::tick_monthly_population;
use crate::sim::world_country::tick_weekly_manpower;
use crate::sim::world_country::tick_weekly_stability;
use crate::sim::world_map_state::update_weather;
use crate::sim::world_recruitment::cleanup_and_recruit;

#[path = "world_day/country.rs"]
mod country;
use country::{run_country_phase, settle_day_boundary};

/// Calendar date for the current day (365-day calendar, no leap years).
pub fn date(w: &World) -> (u32, u32, u32) {
    crate::sim::world_day::date_of(w.day)
}

/// Front ends that let the human player negotiate set this before play;
/// off keeps the immediate annexation of a defeated country.
pub fn set_peace_conference(w: &mut World, enabled: bool) {
    w.war.peace_conference = enabled;
}

pub use aoww_world::{date_of, day_of};

/// Legacy fixture helper. Production callers must handle try_step_day's Result.
#[cfg(feature = "test-support")]
pub fn step_day(w: &mut World) -> PhaseTimes {
    try_step_day(w).unwrap_or_else(|error| panic!("day {} did not complete: {error}", w.day))
}

/// Commit exactly one complete day. A returned error leaves the caller's world unchanged.
pub fn try_step_day(w: &mut World) -> Result<PhaseTimes, String> {
    checked_inputs(w)?;
    commit_day(w, step_day_inner)
}

pub(super) fn commit_day(w: &mut World, run: impl FnOnce(&mut World) -> Result<PhaseTimes, String>) -> Result<PhaseTimes, String> {
    let mut staged = w.clone();
    let times = run(&mut staged)?;
    *w = staged;
    Ok(times)
}

/// Only for an enclosing transaction or a disposable simulation. On error
/// the caller must discard or restore the entire world before using it again.
pub fn try_step_day_in_transaction(w: &mut World) -> Result<PhaseTimes, String> {
    checked_inputs(w)?;
    step_day_inner(w)
}

fn checked_inputs(w: &World) -> Result<(), String> {
    super::world_hourly::check_province_buffers(w)?;
    crate::ai_runtime::try_runtime()?;
    focus_selection_inputs_checked(w)?;
    energy_inputs_checked(w)?;
    resistance_inputs_checked(w)?;
    state_recruitment_inputs_checked(w)?;
    truck_wear_live_inputs_checked(w)
}

/// Fingerprint of the full simulation state: a hash of this world's current-format
/// save bytes after the data configuration, so every saved simulation field
/// participates and cosmetic data does not. Save validation is skipped, so a
/// world that would fail it still has a fingerprint.
pub fn checksum(w: &World) -> u64 {
    simulation_digest(w)
}

pub use aoww_sim_economy::trade::MarketAccount;

/// Diagnostic form for disposable batch worlds. On failure discard the world
/// and any records observed before the failure, just as for the normal batch path.
pub fn try_step_day_observed_in_transaction(
    w: &mut World,
    observe: &mut dyn FnMut(&str, &World),
    market: &mut dyn FnMut(&World, &[MarketAccount]),
) -> Result<PhaseTimes, String> {
    checked_inputs(w)?;
    run_day(w, observe, market)
}

pub(super) fn step_day_inner(w: &mut World) -> Result<PhaseTimes, String> {
    run_day(w, &mut |_, _| {}, &mut |_, _| {})
}

fn run_day(
    w: &mut World,
    observe: &mut dyn FnMut(&str, &World),
    market: &mut dyn FnMut(&World, &[MarketAccount]),
) -> Result<PhaseTimes, String> {
    observe("start", w);
    tick_weekly_manpower(w)?;
    tick_weekly_stability(w);
    tick_monthly_population(w);
    tick_monthly_ideology_drift(w);
    tick_free_repair(w);
    tick_naval_accidents(w);
    tick_daily_autonomy(w);
    #[cfg(any(test, feature = "test-support"))]
    let _profile = crate::testkit::profile_phase("call.step_day");
    w.event_queue.script_military_hour = Some(w.day as u64 * 24);
    reconcile_captured_army_leaders(w);
    tick_leader_sickness(w);
    if w.naval.sea_supply_day != w.day {
        w.naval.sea_supply_shipments.clear();
        w.naval.sea_supply_day = u32::MAX;
    }
    tick_resource_changes(w);
    let mut t = PhaseTimes::default();
    let mut clock = Instant::now();
    let mut lap = |slot: &mut Duration| {
        let now = Instant::now();
        *slot += now - clock;
        clock = now;
    };
    update_weather(w);
    observe("calendar", w);
    if w.day.is_multiple_of(30) && w.day > 0 {
        rebalance_production(w);
    }
    // The market first: it settles what the lines may consume today.
    observe("planning", w);
    energy_inputs_checked(w)?;
    crate::sim::production::try_daily_production(w, &mut |settled, accounts| {
        market(settled, accounts);
        observe("market", settled);
    })?;
    tick_nuclear_production(w);
    lap(&mut t.production);
    observe("production", w);
    tick_railway_conversion_cooldowns(w);
    tick_supply_disruption(w);
    prepare_sea_supply(w);
    observe("sea_supply", w);
    lap(&mut t.supply);
    step_air(w);
    step_navy(w);
    naval_raiding(w);
    observe("military", w);
    lap(&mut t.military);
    crate::sim::supply::supply(w);
    observe("supply", w);
    w.logistics.truck_wear_source_ready()?;
    lap(&mut t.supply);
    crate::sim::world_army::rebuild_front(w);
    // A plan's orders land before the AI phase and the front assignment,
    // so a plan the player set today takes effect today.
    refresh_armies(w);
    let border_participants = border_war_participant_ids(w);
    crate::sim::hourly::hours(w)?;
    w.logistics.truck_wear_source_ready()?;
    lap(&mut t.hourly);
    observe("hourly", w);
    ai(w);
    lap(&mut t.ai);
    observe("orders", w);
    run_country_phase(w, observe)?;
    lap(&mut t.country);
    observe("country", w);
    expire_local_intel_state_modifiers(w);
    expire_state_recruitment_modifiers(w)?;
    cleanup_and_recruit(w);
    lap(&mut t.cleanup);
    observe("cleanup", w);
    settle_day_boundary(w)?;
    division_upkeep_with_border_skip(w, &border_participants);
    apply_scorched_earth(w);
    settle_current_military_deadlines(w)?;
    // Resistance and scorched earth can remove the last working level
    // after recruitment cleanup. A fraction belongs only to a live level.
    crate::sim::bombing_budget::reconcile_bombing_damage(w);
    crate::sim::world_country::reconcile_catalog_control(w);
    reconcile_forces(w);
    // Again after the day: dead members drop out and the bonuses follow
    // the army the division ended the day in.
    refresh_armies(w);
    lap(&mut t.military);
    #[cfg(any(test, feature = "test-support"))]
    crate::testkit::profile_day(&t);
    observe("boundary", w);
    Ok(t)
}
