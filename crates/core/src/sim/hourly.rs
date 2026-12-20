//! Serial military deadlines between parallel land-combat batches. Daily awards are
//! accumulated across batches, so arrivals/explosions do not restart daily XP caps/rounding.
use super::{BTreeMap, HOURS_PER_DAY, KINDS, World, air_support_cache, hot_profile, peace, unit_fuel};
use crate::script::event_timing::fire_hourly_events;
use crate::script::event_timing::has_due_script_event;
use crate::script::event_timing::next_script_event_deadline;
use crate::sim::air_hour_runtime::air_hourly_work;
use crate::sim::air_hour_runtime::reconcile_air_hour_identities;
use crate::sim::air_volunteers::tick_air_volunteers;
use crate::sim::airport_fuel::reconcile_airport_fuel_buffers;
use crate::sim::army_abilities::charge_toggle_army_abilities;
use crate::sim::army_abilities::has_due_army_ability_charge;
use crate::sim::army_abilities::next_army_ability_change;
use crate::sim::army_abilities::reconcile_army_abilities;
use crate::sim::army_hq::advance_army_hq;
use crate::sim::army_hq::army_hq_hourly_work;
use crate::sim::battle_capture::settle_battle_capture;
use crate::sim::border_war::tick_border_wars_hour;
use crate::sim::captured_army_leaders::reconcile_captured_army_leaders;
use crate::sim::carrier_recovery::tick_carrier_recoveries;
use crate::sim::carrier_recovery::tick_carrier_sortie_phases;
use crate::sim::combat::battle::settle_combat_fort_damage;
use crate::sim::faction_theaters::reconcile_faction_theaters;
use crate::sim::intelligence_coordination::reconcile_intelligence_coordination;
use crate::sim::leader_role_expiry::has_due_leader_role_expiry;
use crate::sim::leader_role_expiry::next_leader_role_expiry;
use crate::sim::leader_role_expiry::tick_leader_role_expiries;
use crate::sim::lend_lease_experience::award_lend_lease_land_combat;
use crate::sim::lend_lease_experience::award_named_lend_lease_land_combat;
use crate::sim::lend_lease_experience::reconcile_lend_lease_origins;
use crate::sim::missiles::reconcile_missile_launchers;
use crate::sim::missiles_strikes::has_due_missile;
use crate::sim::missiles_strikes::next_missile_arrival;
use crate::sim::missiles_strikes::tick_missile_strikes;
use crate::sim::naval_air_host::CORE_NAVAL_AIR_HOST;
use crate::sim::naval_air_recon::naval_hourly_work;
use crate::sim::naval_construction::settle_naval_refit_port_captures;
use crate::sim::naval_shore::naval_shore_hourly_work;
use crate::sim::naval_spotting::CoreSpottingHost;
use crate::sim::naval_support::advance_naval_support_wear;
use crate::sim::naval_support::naval_support_hourly_work;
use crate::sim::naval_support::prepare_naval_support_wear_interval;
use crate::sim::nuclear_strikes::tick_nuclear_strikes;
use crate::sim::operative_events::has_due_operative_event;
use crate::sim::operative_events::next_operative_event_deadline;
use crate::sim::operative_events::tick_operative_event_deadlines;
use crate::sim::paradrop::advance_air_invasion_preparation;
use crate::sim::peace::record_peace_capture;
use crate::sim::peace_contribution::settle_peace_combat_credit;
use crate::sim::province_attrition::apply_province_attrition;
use crate::sim::raid_returns::has_due_raid;
use crate::sim::sea_refuel::sea_refuel_hourly_work;
use crate::sim::sea_refuel::settle_sea_refuel_deliveries;
use crate::sim::supply::hourly::refresh_hourly_supply_demand;
use crate::sim::supply::seeds::supply_seeds;
use crate::sim::timed_leader_traits::has_due_timed_unit_leader_trait;
use crate::sim::timed_leader_traits::next_timed_unit_leader_trait_expiry;
use crate::sim::timed_leader_traits::tick_timed_unit_leader_traits;
use crate::sim::unit_doctrine_mastery::gain_land_unit_mastery;
use crate::sim::volunteers::has_due_volunteer;
use crate::sim::volunteers::next_volunteer_deadline;
use crate::sim::volunteers::tick_volunteers;
use crate::sim::world_army::apply_combat_army_experience;
use crate::sim::world_hourly::hours_batch;

#[derive(Default)]
pub struct LandDayLedger {
    pub carry: aoww_sim_land::batch_damage::BatchDamageCarry,
    pub issues: aoww_sim_economy::issued_ledger::DailyIssues,
    pub manpower: Vec<i64>,
    pub attrition: Vec<(u32, f64)>,
    pub mastery: BTreeMap<u32, u32>,
    pub equipment: Vec<[f64; KINDS]>,
    pub named_origin_exposure: BTreeMap<(u16, u8), f64>,
    pub credit: Vec<peace::PeaceCombatCredit>,
    pub captures: Vec<(u32, u16, u16, u32)>,
    pub losses: BTreeMap<u32, i32>,
    pub fought: BTreeMap<u32, u32>,
    /// Fortified provinces attacked today: hours and strongest multiplier.
    pub fort_siege: BTreeMap<u32, (u32, f32)>,
    /// Derived, rebuildable fuel tables for the day's hourly fuel passes (never saved).
    pub unit_fuel: unit_fuel::UnitFuelDayCache,
}

#[derive(Default)]
pub struct FuelReachCache(aoww_sim_economy::fuel_reach::FuelReachCache);
impl FuelReachCache {
    #[cfg(feature = "test-support")]
    pub fn inputs_match(&self, w: &World) -> bool {
        self.0.inputs_match(w)
    }
    pub fn reach<'a>(&'a mut self, world: &World) -> &'a [bool] {
        self.0.reach(world, supply_seeds)
    }
}

pub(super) fn settle_air_naval_losses(world: &mut World) {
    use aoww_sim_naval_air::naval_mines::settle_mine_receipts;
    use aoww_sim_politics::exile_air::settle_air_crews;

    let (air, navy) = aoww_world::split_air_naval_settlement(world);
    // Do not wake another worker for the common empty or tiny ledger case.
    let mine_rows = navy.mines.carries.len().saturating_add(navy.mines.voyages.len());
    let crew_work = air.crews.len().saturating_mul(air.air.wings.len());
    if aoww_types::parallel::SETTLE_MINE_ROWS.open(mine_rows)
        && aoww_types::parallel::SETTLE_CREW_WORK.open(crew_work)
        && rayon::current_thread_index().is_some()
        && (2..=8).contains(&rayon::current_num_threads())
    {
        rayon::join(|| settle_air_crews(air), || settle_mine_receipts(navy));
    } else {
        settle_air_crews(air);
        settle_mine_receipts(navy);
    }
}

pub(super) fn hours(w: &mut World) -> Result<(), String> {
    let start = w.day as u64 * 24;
    let end = start + HOURS_PER_DAY as u64;
    let mut clock = start;
    let mut fuel_reach = FuelReachCache::default();
    let mut air_support = air_support_cache::AirSupportCache::default();
    let mut ledger =
        LandDayLedger { manpower: vec![0; w.st.n_countries], equipment: vec![[0.0; KINDS]; w.st.n_countries], ..Default::default() };
    w.event_queue.script_military_hour = Some(clock);
    advance_air_invasion_preparation(w, clock);
    reconcile_lend_lease_origins(w);
    settle_military_deadlines(w, clock, &mut ledger)?;
    refresh_hourly_supply_demand(w, clock);
    let mut last_supply_demand_hour = Some(clock);
    while clock < end {
        if w.logistics.truck_wear.source_error.is_some() {
            break;
        }
        let reach = fuel_reach.reach(w);
        crate::sim::unit_fuel::prepare::prepare_unit_fuel_hour_with_reach_cached(w, clock, reach, &mut ledger.unit_fuel);
        let section = hot_profile::timed(hot_profile::Hot::HourNaval);
        let runtime = hot_profile::runtime_timed(hot_profile::RuntimeKey::NavalNavigation);
        // Sampled before this hour's navigation; the hourly decision below keeps this value.
        let naval = naval_hourly_work(w) || !w.naval.condition_runtime.chases.is_empty();
        if naval || !w.air.airborne_runtime.flights.is_empty() {
            last_supply_demand_hour = None;
        }
        aoww_sim_naval_air::hourly::navigation(w, &CORE_NAVAL_AIR_HOST, clock);
        drop(runtime);
        let runtime = hot_profile::runtime_timed(hot_profile::RuntimeKey::NavalSearchOperations);
        aoww_sim_naval_air::hourly::search_and_operations(w, &CORE_NAVAL_AIR_HOST, &mut CoreSpottingHost::new(), clock);
        drop(runtime);
        drop(section);
        let section = hot_profile::timed(hot_profile::Hot::HourAir);
        if air_hourly_work(w) {
            last_supply_demand_hour = None;
        }
        aoww_sim_naval_air::hourly::air_and_carriers(w, &CORE_NAVAL_AIR_HOST, clock);
        settle_air_naval_losses(w);
        drop(section);
        let section = hot_profile::timed(hot_profile::Hot::HourTail);
        // Ace and operative callbacks may create strikes or raids due now.
        // Drain those deadlines before the land team advances this hour.
        if has_due_military_deadline(w, clock) {
            let _runtime = hot_profile::runtime_timed(hot_profile::RuntimeKey::TailDeadlines);
            settle_military_deadlines(w, clock, &mut ledger)?;
            last_supply_demand_hour = None;
        }
        settle_sea_refuel_deliveries(w, clock);
        if last_supply_demand_hour != Some(clock) {
            let _runtime = hot_profile::runtime_timed(hot_profile::RuntimeKey::TailSupply);
            refresh_hourly_supply_demand(w, clock);
        } else {
            #[cfg(feature = "test-support")]
            if super::test_runtime::HOUR_OBSERVER.get().is_some() {
                supply_skip_oracle_tests::assert_refresh_is_noop(w, clock);
            }
        }
        if w.logistics.truck_wear.source_error.is_some() {
            break;
        }
        let runtime = hot_profile::runtime_timed(hot_profile::RuntimeKey::TailNextBatch);
        prepare_naval_support_wear_interval(w, clock);
        let hourly_work = naval || needs_every_hour(w, clock);
        let next = if hourly_work { clock + 1 } else { next_boundary(w, clock, end) };
        #[cfg(feature = "test-support")]
        let next = if super::test_runtime::FORCE_HOURLY.get() { clock + 1 } else { next };
        drop(runtime);
        #[cfg(feature = "test-support")]
        if let Some(observe) = super::test_runtime::HOUR_OBSERVER.get() {
            observe(w, clock, end, next, hourly_work, naval, landing_work(w, clock), ability_active(w, clock));
        }
        drop(section);
        {
            let _hot = hot_profile::timed(hot_profile::Hot::HourBatch);
            hours_batch(w, aoww_types::cast::to_u32(clock - start), aoww_types::cast::to_u32(next - clock), &mut ledger, &mut air_support)?;
        }
        let _section = hot_profile::timed(hot_profile::Hot::HourTail);
        advance_naval_support_wear(w, next);
        settle_naval_refit_port_captures(w);
        advance_air_invasion_preparation(w, next);
        tick_border_wars_hour(w, next);
        clock = next;
        w.event_queue.script_military_hour = Some(clock);
        {
            let _runtime = hot_profile::runtime_timed(hot_profile::RuntimeKey::TailDeadlines);
            settle_military_deadlines(w, clock, &mut ledger)?;
        }
        {
            let _runtime = hot_profile::runtime_timed(hot_profile::RuntimeKey::TailSupply);
            refresh_hourly_supply_demand(w, clock);
            last_supply_demand_hour = Some(clock);
        }
    }
    apply_combat_army_experience(w, &ledger.manpower);
    let exposure: Vec<_> = ledger.equipment.into_iter().enumerate().map(|(c, row)| (aoww_types::cast::to_u16(c), row)).collect();
    award_lend_lease_land_combat(w, &exposure);
    let named_exposure = ledger.named_origin_exposure.into_iter().map(|((sender, kind), hours)| (sender, kind, hours)).collect::<Vec<_>>();
    award_named_lend_lease_land_combat(w, &named_exposure);
    gain_land_unit_mastery(w, &ledger.mastery.into_iter().collect::<Vec<_>>(), false);
    apply_province_attrition(w, ledger.attrition);
    settle_combat_fort_damage(w, &ledger.fort_siege);
    let lost: Vec<_> = w.divisions.iter().map(|d| ledger.losses.get(&d.id).copied().unwrap_or(0)).collect();
    let fought: Vec<_> = w.divisions.iter().map(|d| ledger.fought.get(&d.id).copied().unwrap_or(u32::MAX)).collect();
    // The first division with an id, as a linear search finds it; looked up once per credit.
    let mut division_at = std::collections::HashMap::with_capacity(w.divisions.len());
    for (at, d) in w.divisions.iter().enumerate() {
        division_at.entry(d.id).or_insert(at);
    }
    let credit = ledger
        .credit
        .into_iter()
        .filter_map(|mut credit| {
            credit.victim = aoww_types::cast::to_u32(*division_at.get(&credit.victim)?);
            Some(credit)
        })
        .collect();
    settle_peace_combat_credit(w, credit, &lost);
    ledger.captures.sort_unstable();
    for (_, actor, enemy, province) in ledger.captures {
        record_peace_capture(w, actor, enemy, province);
    }
    settle_battle_capture(w, &lost, &fought);
    Ok(())
}

/// Daily callbacks run after hours() and can enqueue work at the same boundary.
/// Their deadlines must settle before returning control to the player.
pub(super) fn settle_current_military_deadlines(w: &mut World) -> Result<(), String> {
    let hour = crate::sim::nuclear_strikes::military_hour(w);
    if has_due_military_deadline(w, hour) {
        settle_military_deadlines(w, hour, &mut LandDayLedger::default())?;
    }
    Ok(())
}

fn has_due_military_deadline(w: &World, hour: u64) -> bool {
    due_military_deadline(w, hour).is_some()
}

// Only these stages run inside the same-hour drain. Re-evaluate each
// predicate against live state because earlier callbacks can enqueue later work.
macro_rules! stages {
    ($($stage:ident),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum Stage {
            $($stage),*
        }

        /// Every stage, so a test can check that each one has a SYSTEMS row.
        #[cfg(feature = "test-support")]
        const ALL_STAGES: &[Stage] = &[$(Stage::$stage),*];
    };
}

stages![Ability, Coordination, Headquarters, Volunteer, AirVolunteers, Role, Trait, Airports, Strike, Missile, Raid, Operative, Script];

/// One row per hourly system: the scheduler, the skip-ahead boundary and the
/// same-hour deadline drain all read this table, so a system left out of it
/// cannot be silently skipped by one of them.
struct HourlySystem {
    name: &'static str,
    /// Work run inside the same-hour deadline drain, in table order.
    stage: Option<Stage>,
    /// A deadline of this system is due at the hour, so the drain runs again.
    due: Option<fn(&World, u64) -> bool>,
    /// The system's next deadline after the hour, where idle hours stop being skipped.
    next: Option<fn(&World, u64) -> Option<u64>>,
    /// While true, the scheduler advances one hour at a time instead of skipping ahead.
    every_hour: Option<fn(&World, u64) -> bool>,
}

const NO_SYSTEM: HourlySystem = HourlySystem { name: "", stage: None, due: None, next: None, every_hour: None };

// An HQ transition wakes the batch once, but never requests another drain.
// Coordination and AirVolunteers are unconditional maintenance barriers with no clock.
// Rows without a stage only keep the scheduler stepping hour by hour.
const SYSTEMS: &[HourlySystem] = &[
    HourlySystem {
        name: "army ability charge",
        stage: Some(Stage::Ability),
        due: Some(has_due_army_ability_charge),
        next: Some(next_army_ability_change),
        every_hour: Some(ability_active),
    },
    HourlySystem { name: "coordination", stage: Some(Stage::Coordination), ..NO_SYSTEM },
    HourlySystem {
        name: "headquarters",
        stage: Some(Stage::Headquarters),
        next: Some(next_headquarters),
        every_hour: Some(|w, _| army_hq_hourly_work(w)),
        ..NO_SYSTEM
    },
    HourlySystem {
        name: "volunteer",
        stage: Some(Stage::Volunteer),
        due: Some(has_due_volunteer),
        next: Some(next_volunteer_deadline),
        ..NO_SYSTEM
    },
    HourlySystem { name: "air volunteers", stage: Some(Stage::AirVolunteers), ..NO_SYSTEM },
    HourlySystem {
        name: "leader role expiry",
        stage: Some(Stage::Role),
        due: Some(has_due_leader_role_expiry),
        next: Some(next_leader_role_expiry),
        ..NO_SYSTEM
    },
    HourlySystem {
        name: "timed leader trait",
        stage: Some(Stage::Trait),
        due: Some(has_due_timed_unit_leader_trait),
        next: Some(next_timed_unit_leader_trait_expiry),
        ..NO_SYSTEM
    },
    HourlySystem {
        name: "airports and carrier recovery",
        stage: Some(Stage::Airports),
        every_hour: Some(|w, _| !w.naval.carrier_recoveries.is_empty()),
        ..NO_SYSTEM
    },
    HourlySystem {
        name: "nuclear strike",
        stage: Some(Stage::Strike),
        due: Some(|w, h| w.strategic.nuclear_strikes.iter().any(|s| s.due_hour <= h)),
        next: Some(|w, h| w.strategic.nuclear_strikes.iter().map(|s| s.due_hour).filter(|&due| due > h).min()),
        ..NO_SYSTEM
    },
    HourlySystem {
        name: "missile",
        stage: Some(Stage::Missile),
        due: Some(has_due_missile),
        next: Some(next_missile_arrival),
        ..NO_SYSTEM
    },
    HourlySystem {
        name: "raid",
        stage: Some(Stage::Raid),
        due: Some(has_due_raid),
        next: Some(crate::sim::raids::execution::next_raid_arrival),
        ..NO_SYSTEM
    },
    HourlySystem {
        name: "operative event",
        stage: Some(Stage::Operative),
        due: Some(has_due_operative_event),
        next: Some(next_operative_event_deadline),
        ..NO_SYSTEM
    },
    HourlySystem {
        name: "script event",
        stage: Some(Stage::Script),
        due: Some(has_due_script_event),
        next: Some(next_script_event_deadline),
        ..NO_SYSTEM
    },
    HourlySystem { name: "airborne flights", every_hour: Some(|w, _| !w.air.airborne_runtime.flights.is_empty()), ..NO_SYSTEM },
    HourlySystem { name: "air hour", every_hour: Some(|w, _| air_hourly_work(w)), ..NO_SYSTEM },
    HourlySystem {
        name: "supply fairness",
        every_hour: Some(|w, _| w.logistics.supply_fairness_runtime.needs_hourly_settlement()),
        ..NO_SYSTEM
    },
    HourlySystem { name: "sea supply shipments", every_hour: Some(|w, _| !w.naval.sea_supply_shipments.is_empty()), ..NO_SYSTEM },
    HourlySystem { name: "border wars", every_hour: Some(|w, _| !w.war.conflicts.border_wars.is_empty()), ..NO_SYSTEM },
    HourlySystem { name: "truck wear", every_hour: Some(|w, _| w.logistics.truck_wear_active()), ..NO_SYSTEM },
    HourlySystem { name: "sea refuel", every_hour: Some(|w, _| sea_refuel_hourly_work(w)), ..NO_SYSTEM },
    HourlySystem { name: "landings", every_hour: Some(landing_work), ..NO_SYSTEM },
    HourlySystem { name: "naval support", every_hour: Some(|w, _| naval_support_hourly_work(w)), ..NO_SYSTEM },
    HourlySystem { name: "naval shore", every_hour: Some(|w, _| naval_shore_hourly_work(w)), ..NO_SYSTEM },
    HourlySystem { name: "unit fuel", every_hour: Some(|w, _| crate::sim::unit_fuel::prepare::unit_fuel_hour_required(w)), ..NO_SYSTEM },
];

// Reassess live modifiers each hour only while a landing still has work.
// Use its settled clock so elapsed time cannot extrapolate old modifiers.
fn landing_work(w: &World, _clock: u64) -> bool {
    w.logistics.transit.landings.iter().any(|l| l.progress(l.clock.last_hour, &w.st.defines) < 1.0)
}

fn ability_active(w: &World, clock: u64) -> bool {
    w.army_command.army_ability_activations.iter().any(|r| r.started_hour <= clock && r.expires_hour > clock)
}

/// Any system that must run every hour; the head-of-hour naval sample is added by the caller.
fn needs_every_hour(w: &World, clock: u64) -> bool {
    SYSTEMS.iter().any(|system| system.every_hour.is_some_and(|every_hour| every_hour(w, clock)))
}

fn next_headquarters(w: &World, clock: u64) -> Option<u64> {
    w.army_command.army_hq_deployments.iter().flat_map(|r| [Some(r.ready_hour), r.withdraw_hour]).flatten().filter(|&h| h > clock).min()
}

fn next_boundary(w: &World, clock: u64, end: u64) -> u64 {
    SYSTEMS.iter().filter_map(|system| system.next.and_then(|next| next(w, clock))).filter(|&h| h > clock && h < end).min().unwrap_or(end)
}

fn due_military_deadline(w: &World, hour: u64) -> Option<&'static str> {
    SYSTEMS.iter().find(|system| system.due.is_some_and(|due| due(w, hour))).map(|system| system.name)
}

// Bound callback generations, not the number of events in a single wave.
// The initial pass also performs maintenance when no deadlines are pending.
pub(super) fn drain_deadlines(hour: u64, mut pass: impl FnMut() -> Result<Option<&'static str>, String>) -> Result<(), String> {
    const MAX_PASSES: usize = 1024;
    let mut rounds = 0;
    while let Some(pending) = pass()? {
        rounds += 1;
        if rounds >= MAX_PASSES {
            return Err(format!("military hour {hour}: {pending} still due after {rounds} deadline passes"));
        }
    }
    Ok(())
}

fn settle_military_deadlines(w: &mut World, hour: u64, ledger: &mut LandDayLedger) -> Result<(), String> {
    drain_deadlines(hour, || {
        let identity_callbacks = has_due_military_deadline(w, hour);
        let check_equipment = (identity_callbacks || !w.war.conflicts.active_raids.is_empty())
            .then(|| aoww_sim_economy::issued_ledger::DailyIssues::watch_event(w));
        let physical_identities = (w.air.wings.len(), w.naval.carrier_recoveries.len());
        if !w.people.captured_army_leaders.is_empty() {
            reconcile_captured_army_leaders(w);
        }
        if !w.strategic.missile_launchers.is_empty() {
            reconcile_missile_launchers(w);
        }
        for stage in SYSTEMS.iter().filter_map(|system| system.stage) {
            match stage {
                Stage::Ability => {
                    if !w.army_command.army_ability_activations.is_empty() {
                        charge_toggle_army_abilities(w, hour);
                        reconcile_army_abilities(w);
                    }
                }
                Stage::Coordination => {
                    if !w.diplomacy.factions.doctrine_sharing.is_empty() || !w.diplomacy.factions.theaters.is_empty() {
                        reconcile_faction_theaters(w);
                    }
                    if !w.intel.coordination.appointments.is_empty()
                        || w.intel.coordination.countries.iter().any(|s| s.shared_with.is_some())
                    {
                        reconcile_intelligence_coordination(w);
                    }
                }
                Stage::Headquarters => {
                    if !w.army_command.army_hq_deployments.is_empty() {
                        advance_army_hq(w, hour);
                    }
                }
                Stage::Volunteer => {
                    if !w.army_command.volunteer_deployments.is_empty() {
                        tick_volunteers(w, hour);
                    }
                }
                Stage::AirVolunteers => {
                    if hour.is_multiple_of(24) && !w.air.air_volunteers.is_empty() {
                        tick_air_volunteers(w);
                    }
                }
                Stage::Role => {
                    if !w.people.leader_role_expiries.is_empty() {
                        tick_leader_role_expiries(w, hour);
                    }
                }
                Stage::Trait => {
                    if !w.people.timed_unit_leader_traits.is_empty() || !w.naval.navy_role_grant_timers.is_empty() {
                        tick_timed_unit_leader_traits(w, hour);
                    }
                }
                Stage::Airports => {
                    if !w.logistics.airport_fuel_buffers.is_empty() {
                        reconcile_airport_fuel_buffers(w);
                    }
                    if !w.naval.carrier_recoveries.is_empty() {
                        tick_carrier_recoveries(w, hour);
                    }
                    if !w.air.hour_runtime.sorties.is_empty() {
                        tick_carrier_sortie_phases(w, hour);
                    }
                }
                Stage::Strike => {
                    if w.strategic.nuclear_strikes.iter().any(|s| s.due_hour <= hour) {
                        for id in tick_nuclear_strikes(w, hour) {
                            ledger.issues.invalidate(id);
                        }
                    }
                }
                Stage::Missile => {
                    if has_due_missile(w, hour) {
                        tick_missile_strikes(w, hour);
                    }
                }
                Stage::Raid => {
                    if !w.war.conflicts.active_raids.is_empty() {
                        crate::sim::raids::execution::tick_raid_travel(w, hour);
                    }
                }
                Stage::Operative => {
                    // The tick also delivers due pending envelopes; do not rely on actors being non-empty.
                    if !w.intel.operative_event_state.slot_locks.is_empty()
                        || !w.intel.operative_event_state.actors.is_empty()
                        || has_due_operative_event(w, hour)
                    {
                        tick_operative_event_deadlines(w, hour);
                    }
                }
                Stage::Script => {
                    if has_due_script_event(w, hour) {
                        fire_hourly_events(w, hour);
                        // This dispatcher drains all due envelopes unless it cannot enter evaluation.
                        if has_due_script_event(w, hour) {
                            return Err(format!("military hour {hour}: script event dispatch made no progress"));
                        }
                    }
                }
            }
        }
        // Travel can become due only when tick_raid_travel advances its route.
        // A physical deletion at the final boundary still needs reconciliation.
        if identity_callbacks || physical_identities != (w.air.wings.len(), w.naval.carrier_recoveries.len()) {
            reconcile_air_hour_identities(w);
        }
        if let Some(check) = check_equipment {
            check(w, &mut ledger.issues);
        }
        // A raid outcome or nuclear callback can schedule a zero-delay strike.
        // Process new same-hour work before letting the land team advance.
        Ok(due_military_deadline(w, hour))
    })
}

#[cfg(feature = "test-support")]
#[path = "hourly_supply_skip_oracle_tests.rs"]
mod supply_skip_oracle_tests;

/// One SYSTEMS row as tests see it: its name, drain stage and the checks it declares.
#[cfg(feature = "test-support")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistryRow {
    pub name: &'static str,
    pub stage: Option<String>,
    pub due: bool,
    pub next: bool,
    pub every_hour: bool,
}

#[cfg(feature = "test-support")]
pub(crate) fn registry_rows() -> Vec<RegistryRow> {
    SYSTEMS
        .iter()
        .map(|system| RegistryRow {
            name: system.name,
            stage: system.stage.map(|stage| format!("{stage:?}")),
            due: system.due.is_some(),
            next: system.next.is_some(),
            every_hour: system.every_hour.is_some(),
        })
        .collect()
}

#[cfg(feature = "test-support")]
pub(crate) fn stage_names() -> Vec<String> {
    ALL_STAGES.iter().map(|stage| format!("{stage:?}")).collect()
}
