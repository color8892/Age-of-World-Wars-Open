//! Existing scheduler observation only: no forced-1 reference or guard relaxation.
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::sim::army_hq::army_hq_hourly_work;
use aoww_core::sim::{AirMission, Command, CountryId, NavalMission, World};
use aoww_sim_politics::civil_war::civil_war_between;
use std::cell::RefCell;
use std::sync::Arc;

const RECOVERY: u16 = 1 << 11;
const AIR: u16 = 1 << 10;
// Append v218 transport work without renumbering the historical trace bits.
const SEA_REFUEL: u16 = 1 << 13;
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub(super) struct HourObservation {
    clock: u64,
    next: u64,
    post_guard_mask: u16,
    pre_head_naval: bool,
    script_hour: Option<u64>,
    unit_fuel: Option<u64>,
    air_hour: Option<u64>,
    air_last: [Option<u64>; 4],
    naval_org: Option<u64>,
    naval_mines: Option<u64>,
    naval_search: Option<u64>,
    naval_recon: Option<u64>,
    navigation: Vec<(u64, u16, u64)>,
    recoveries: Vec<(u32, u16, u64, u64, u64)>,
}
thread_local! {
    // Owned test receipt only. No production TLS, World borrow or callback escapes.
    static OBSERVATIONS:RefCell<Option<Vec<HourObservation>>>=const {RefCell::new(None)};
}
fn mask(w: &World, clock: u64, landing: bool, ability: bool) -> u16 {
    let flags = [
        naval_hourly_work(w),
        !w.naval.condition_runtime.chases.is_empty(),
        naval_shore_hourly_work(w),
        landing,
        ability,
        !w.air.airborne_runtime.flights.is_empty(),
        w.logistics.supply_fairness_runtime.needs_hourly_settlement(),
        !w.naval.sea_supply_shipments.is_empty(),
        !w.war.conflicts.border_wars.is_empty(),
        army_hq_hourly_work(w),
        air_hourly_work(w),
        !w.naval.carrier_recoveries.is_empty(),
        aoww_core::sim::test_runtime::unit_fuel_hour_required(w),
        sea_refuel_hourly_work(w),
    ];
    let _ = clock;
    flags.into_iter().enumerate().fold(0, |m, (i, on)| m | ((on as u16) << i))
}
fn mask_now(w: &World, clock: u64) -> u16 {
    mask(
        w,
        clock,
        w.logistics.transit.landings.iter().any(|l| l.progress(l.clock.last_hour, &w.st.defines) < 1.0),
        w.army_command.army_ability_activations.iter().any(|r| r.started_hour <= clock && r.expires_hour > clock),
    )
}
pub(super) fn observe(w: &World, clock: u64, next: u64, naval: bool, landing: bool, ability: bool) {
    OBSERVATIONS.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(rows) = slot.as_mut() else {
            return;
        };
        // Test-only extra pure queries, after original next was already chosen.
        // Record pre-head composite separately: post-head naval data can differ.
        rows.push(HourObservation {
            clock,
            next,
            post_guard_mask: mask(w, clock, landing, ability),
            pre_head_naval: naval,
            script_hour: w.event_queue.script_military_hour,
            unit_fuel: w.logistics.unit_fuel_last_hour,
            air_hour: w.air.hour_runtime.hour,
            air_last: [
                w.air.hour_runtime.last_search_hour,
                w.air.hour_runtime.last_combat_hour,
                w.air.hour_runtime.last_strike_hour,
                w.air.hour_runtime.last_navy_hour,
            ],
            naval_org: w.naval.condition_runtime.last_hour,
            naval_mines: w.naval.mine_runtime.last_hour,
            naval_search: w.naval.search_runtime.last_hour,
            naval_recon: w.naval.air_recon_last_hour,
            navigation: w.naval.navigation_runtime.fleets.iter().map(|r| (r.fleet, r.owner, r.last_hour)).collect(),
            recoveries: w.naval.carrier_recoveries.iter().map(|r| (r.wing, r.owner, r.carrier, r.launched_hour, r.recover_hour)).collect(),
        });
    });
}
fn observed_hours(w: &mut World) -> Vec<HourObservation> {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            OBSERVATIONS.with(|slot| {
                slot.borrow_mut().take();
            });
        }
    }
    OBSERVATIONS.with(|slot| {
        assert!(slot.borrow().is_none());
        *slot.borrow_mut() = Some(Vec::new());
    });
    let _reset = Reset;
    super::observe_hours(w);
    OBSERVATIONS.with(|slot| slot.borrow_mut().take().unwrap())
}
use aoww_core::sim::carrier_recovery::tick_carrier_sortie_phases;
use aoww_core::sim::naval_ships::named_counts;
use aoww_core::sim::sea_refuel::sea_refuel_hourly_work;
use aoww_core::testkit::scenarios::reconcile_naval_search;
use aoww_core::testkit::scenarios::synchronize_naval_counts;
use aoww_core::testkit::scenarios::tick_carrier_recoveries;
use aoww_core::testkit::script;
use aoww_sim_naval_air::air_hour_runtime::air_hourly_work;
use aoww_sim_naval_air::naval_air_recon::naval_hourly_work;
use aoww_sim_naval_air::naval_mines::reconcile_naval_mine_runtime;
use aoww_sim_naval_air::naval_shore::naval_shore_hourly_work;
fn launched() -> (World, u32, u64, u64) {
    // Existing complete carrier battle fixture owns catalog/designer/stock,
    // live named hulls, navigation and real side membership. No new model stats.
    let (mut w, wing, _model, carrier, enemy) = aoww_core::testkit::deck::fixture();
    // Remove irrelevant land fixture actors at construction, then use the
    // existing reconciliation APIs. No aircraft/hull IDs or counts invented.
    w.divisions.clear();
    w.army_command.armies.clear();
    w.army_command.army_groups.clear();
    w.army_command.battle_plans.clear();
    aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut w);
    aoww_core::sim::equipment_readiness::reconcile_equipment_deficits(&mut w);
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::SetAirMission {
            owner: CountryId(0),
            wing_id: wing,
            mission: AirMission::None,
            target_zone: None,
        }),
    );
    assert_eq!(w.air.wings.iter().find(|a| a.id == wing).unwrap().mission, AirMission::None);
    // Calls the actual carrier cycle, not cfg(test) legacy recovery or hand rows.
    aoww_core::testkit::deck::cycle(&mut w, carrier, enemy, 0, false);
    let r = aoww_core::sim::carrier_recovery::carrier_recovery(&w, wing).expect("actual cycle must produce a future physical recovery");
    assert_eq!((r.launched_hour, r.recover_hour), (24, 26));
    assert!(!r.models.is_empty());
    let sortie = w.air.hour_runtime.sorties.iter().find(|r| r.wing == wing).expect("production paired sortie");
    assert_eq!(sortie.phase, aoww_sim_naval_air::air_hour_runtime::CarrierSortie::RETURNING);
    assert!(sortie.attacked);
    (w, wing, carrier, enemy)
}
/// One folder per test, so that a test can remove its own saves when it passes.
fn temporary_saves() -> std::path::PathBuf {
    let test = std::thread::current().name().unwrap_or("test").replace(':', "-");
    std::env::temp_dir().join(format!("aoww-hour-batch-fixture-{}-{test}", std::process::id()))
}
fn remove_temporary_saves() {
    let _ = std::fs::remove_dir_all(temporary_saves());
}
fn full_save(w: &World, label: &str) -> Vec<u8> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let root = std::env::var_os("AOWW_HOUR_BATCH_FIXTURE_OUTPUT").map(std::path::PathBuf::from).unwrap_or_else(temporary_saves);
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join(format!("{label}-{}-{n}.aoww", std::process::id()));
    aoww_core::sim::save_state::save_to(w, &path).expect("official complete Header writer");
    // Retain raw complete files, including on a later reader/assertion failure.
    aoww_core::save::read(&path).unwrap()
}
fn actual_reload(w: &World, label: &str) -> World {
    let bytes = full_save(w, label);
    let mut back = w.clone();
    aoww_core::testkit::load_complete(&mut back, bytes.clone()).expect("actual complete Header reader must accept fixture");
    assert_eq!(full_save(&back, "reader-reencoded"), bytes);
    assert_eq!(aoww_core::sim::world_day::checksum(&back), aoww_core::sim::world_day::checksum(w));
    back
}
fn assert_world(a: &World, b: &World, label: &str) {
    assert_eq!(aoww_core::sim::world_day::checksum(a), aoww_core::sim::world_day::checksum(b));
    assert_eq!(aoww_core::testkit::world_bytes(a), aoww_core::testkit::world_bytes(b));
    assert_eq!(full_save(a, label), full_save(b, label));
    assert_eq!(a.event_queue.script_military_hour, b.event_queue.script_military_hour);
    assert_eq!(a.logistics.unit_fuel_last_hour, b.logistics.unit_fuel_last_hour);
}
#[test]
fn naval_hour_batch_fixture_actual_producer_keeps_returning_air_guard_through_reader() {
    let (w, wing, _, _) = launched();
    let mut back = actual_reload(&w, "live-paired");
    assert_eq!(mask_now(&back, 24) & SEA_REFUEL, 0, "paired carrier fixture has no refuel transport");
    // Positive observation witness uses the same legal transport producer as
    // the sea-refuel suite, not a hand-filled active voyage or a fake clock.
    #[cfg(feature = "real-data-tests")]
    {
        let (mut fuel, fleet, _, port, _) = aoww_core::testkit::sea_refuel_world();
        let hour = fuel.day as u64 * 24;
        assert!(!sea_refuel_hourly_work(&fuel));
        assert_eq!(mask_now(&fuel, hour) & SEA_REFUEL, 0);
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut fuel,
            &[Command::SeaRefuel(aoww_core::sim::SeaRefuelCommand::LaunchSeaRefuel {
                owner: CountryId(0),
                fleet,
                source_port: port,
                fuel: 10,
                expected: None,
            })],
        );
        assert_eq!(fuel.naval.sea_refuel_runtime.voyages.len(), 1, "real launch must be accepted");
        assert!(sea_refuel_hourly_work(&fuel));
        let fuel = actual_reload(&fuel, "trace-v218-active-refuel");
        assert!(sea_refuel_hourly_work(&fuel), "complete reader keeps the physical voyage");
        assert_eq!(mask_now(&fuel, hour) & SEA_REFUEL, SEA_REFUEL, "test trace must expose the actual v218 scheduler force");
    }
    assert_ne!(mask_now(&back, 24) & (RECOVERY | AIR), 0);
    assert_eq!(mask_now(&back, 24) & (RECOVERY | AIR), RECOVERY | AIR);
    tick_carrier_recoveries(&mut back, 25);
    tick_carrier_sortie_phases(&mut back, 25);
    assert!(aoww_core::sim::carrier_recovery::carrier_recovery(&back, wing).is_some());
    assert_eq!(mask_now(&back, 25) & (RECOVERY | AIR), RECOVERY | AIR);
    let _ = actual_reload(&back, "live-paired-before-due");
    remove_temporary_saves();
}
#[test]
fn naval_hour_batch_fixture_non_civil_annex_old_scheduler_full_header_oracle() {
    let (mut w, wing, carrier, enemy) = launched();
    // Both task-force missions are changed through their actual command route,
    // before the loser retires. Hold alone does not clear returning aircraft.
    let fleets: Vec<_> = w.naval.fleet_registry.fleets.iter().map(|f| (f.owner, f.id)).collect();
    for (owner, fleet_id) in fleets {
        aoww_core::testkit::scenarios::apply(
            &mut w,
            &Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetMission {
                owner: CountryId(owner),
                fleet_id,
                mission: NavalMission::Hold,
                target_zone: None,
            }),
        );
    }
    // A real physical enemy hull loss prevents unrelated live shore/movement
    // work. Same actual-outcome API used by existing recovery sinking tests.
    let counts = named_counts(&w);
    w.naval.runtime.apply_combat_outcomes(&[(ShipId(enemy), 0.0)], w.day).unwrap();
    synchronize_naval_counts(&mut w, &counts);
    let loser = w.naval.runtime.ship(ShipId(carrier)).unwrap().owner;
    let winner = w.naval.runtime.ship(ShipId(enemy)).unwrap().owner;
    assert_ne!(winner, loser);
    assert!(civil_war_between(&w, winner, loser).is_none());
    let tag = w.st.tags[loser as usize].clone();
    // Register a normal triggered hidden event in this test's Static catalog.
    // The complete initial Header includes the new event count; no bytes patch.
    let event_id = "test.hour_batch_annex".to_string();
    let defs = Arc::make_mut(&mut Arc::make_mut(&mut w.st).events);
    let event = defs.events.len() as u32;
    defs.insert(event_id.clone(), event);
    defs.events.push(aoww_core::events::EventDef {
        id: event_id.clone(),
        news: false,
        state: false,
        leader: false,
        once_marker: "hour_batch_annex_once".into(),
        random_tag: None,
        trigger: None,
        mtth: None,
        triggered_only: true,
        fire_only_once: false,
        title: String::new(),
        desc: String::new(),
        picture: None,
        hidden: true,
        immediate: Some(script(&format!("annex_country={{target={tag}}}"))),
        after: None,
        options: Vec::new(),
    });
    let sequence = w.event_queue.event_schedule_sequence;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("country_event={{id={event_id} hours=0}}")), winner);
    assert_eq!(w.event_queue.pending_hourly_events.first().copied(), Some((24, event, winner, winner)));
    assert_eq!(w.event_queue.event_schedule_sequence, sequence, "fixed native event delay does not sample RNG");
    assert!(w.alive[loser as usize]);
    assert_eq!(aoww_core::sim::carrier_recovery::carrier_recovery(&w, wing).unwrap().recover_hour, 26);
    assert!(w.air.hour_runtime.sorties.iter().any(|s| s.wing == wing));
    // The initial public boundary is valid BEFORE the callback. Any transient
    // after annex is observed in the unmodified scheduler, never hand-normalized
    // or forced through a mid-hour reader to make it look legal.
    reconcile_naval_mine_runtime(&mut w);
    reconcile_naval_search(&mut w);
    let initial = actual_reload(&w, "scheduled-annex-initial");
    // The public reader clears the non-persistent in-progress day clock
    // (state_nuclear_strikes); actual_reload already checks every saved byte.
    // Compare transient clocks only after both copies enter the same hours phase.
    assert_eq!(initial.event_queue.script_military_hour, None, "reader clears the transient execution clock");
    let mut plain = initial.clone();
    let mut one = initial.clone();
    let mut eight = initial.clone();
    let p1 = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let p8 = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    // The plain source scheduler is the disabled observer oracle, not forced-1.
    p1.install(|| aoww_core::testkit::steps::hours(&mut plain));
    let trace1 = p1.install(|| observed_hours(&mut one));
    let trace8 = p8.install(|| observed_hours(&mut eight));
    assert!(!one.alive[loser as usize]);
    assert!(one.event_queue.pending_hourly_events.is_empty());
    assert_eq!(trace1, trace8);
    assert_world(&plain, &one, "old-scheduler-probe-equality");
    assert_world(&one, &eight, "old-scheduler-1-8");
    let expected = vec![(24, 25, RECOVERY), (25, 26, RECOVERY), (26, 48, 0)];
    assert_eq!(
        trace1.iter().map(|r| (r.clock, r.next, r.post_guard_mask)).collect::<Vec<_>>(),
        expected,
        "hard premise: exactly the actual old scheduler recovery-only trace"
    );
    assert!(trace1.iter().all(|r| !r.pre_head_naval));
    assert!(trace1.iter().all(|r| r.post_guard_mask & SEA_REFUEL == 0), "recovery-only oracle must independently exclude v218 refuel work");
    assert_eq!(one.logistics.unit_fuel_last_hour, Some(26));
    assert!(aoww_core::sim::carrier_recovery::carrier_recovery(&one, wing).is_none());
    let _ = actual_reload(&one, "old-scheduler-day-end");
    let mut resumed = actual_reload(&one, "old-scheduler-resume");
    one.day += 1;
    resumed.day += 1;
    p1.install(|| aoww_core::testkit::steps::hours(&mut one));
    p8.install(|| aoww_core::testkit::steps::hours(&mut resumed));
    assert_world(&one, &resumed, "old-scheduler-save-continuation");
    let _ = actual_reload(&resumed, "old-scheduler-next-day");
    let json = serde_json::json!({"state":"OLD_SCHEDULER_FIXTURE_PASS","trace":trace1,
        "day_end_checksum":aoww_core::sim::world_day::checksum(&plain),"after_continuation_checksum":aoww_core::sim::world_day::checksum(&resumed),
        "observation_only":true,"no_candidate_speed_claim":true});
    if let Some(root) = std::env::var_os("AOWW_HOUR_BATCH_FIXTURE_OUTPUT") {
        std::fs::write(
            std::path::PathBuf::from(root).join("annex-old-scheduler-observation.json"),
            serde_json::to_vec_pretty(&json).unwrap(),
        )
        .unwrap();
    }
    eprintln!("{}", serde_json::to_string(&json).unwrap());
    remove_temporary_saves();
}
