//! Deferred actual movement, prepaid fuel conservation and atomic reroute checks.
use aoww_core::save::Bin;
use aoww_core::sim::AirWingType;
use aoww_core::sim::CountryId;
use aoww_core::sim::World;
use aoww_core::sim::{AirWing, NONE, WarMode};
use aoww_core::testkit::steps::airborne_ordered_path;
use aoww_core::testkit::steps::clear_airborne_country;
use aoww_core::testkit::steps::next_airborne_flight_event;
use aoww_core::testkit::steps::reroute_airborne_wing;
use aoww_sim_naval_air::airborne_flight::cancel_airborne_flight;
use aoww_sim_naval_air::airborne_flight::division_in_airborne_transit;
use aoww_sim_naval_air::airborne_flight::refund_airborne_fuel;
use aoww_sim_naval_air::airborne_flight::{
    AirborneAaEncounter, AirborneBatch, AirborneEvent, AirborneFlight, AirbornePath, AirborneWing, FLIGHT_MICRO,
};
use std::sync::Arc;
fn flight(outbound: u64, returning: u64) -> (World, u64, u32) {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    let division = *w.divisions.iter().find(|d| d.owner == 0).unwrap();
    let source = division.loc;
    let target = w.st.states.iter().flat_map(|s| &s.provinces).copied().find(|&p| p != source && w.controller[p as usize] == 0).unwrap();
    Arc::make_mut(&mut w.st).prov_air_zone.fill(0);
    Arc::make_mut(&mut w.st).num_air_zones = 1;
    w.air.wings.clear();
    w.air.air_service.aircraft_service = Default::default();
    w.pools.fuel[0] = 100;
    w.air.fuel_carry[0] = 0;
    let state = w.st.states[0].id;
    let position = w.st.map.centroid[source as usize];
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).map)
        .air_bases
        .insert(state, aoww_core::map::AirBaseLocation { province: source, position });
    w.buildings.state_air_base[0] = 10;
    w.pools.transports[0] = 10;
    w.air.wings.push(AirWing { id: 7, owner: 0, base_state: 0, wing_type: AirWingType::Transport, count: 10, ..Default::default() });
    let actor = AirborneWing {
        wing: 7,
        base: 0,
        batches: vec![AirborneBatch { model: None, departed: 10, survived: 10, speed_mm_per_hour: 100, fuel_micro_per_hour: FLIGHT_MICRO }],
        outbound: AirbornePath { provinces: vec![source, target], length_mm: vec![outbound] },
        return_path: AirbornePath { provinces: vec![target, source], length_mm: vec![returning] },
        fuel_budget_micro: (outbound + returning) * FLIGHT_MICRO / 10,
        ..Default::default()
    };
    let paid = (outbound + returning) / 10;
    w.pools.fuel[0] -= paid as i64;
    w.air.airborne_runtime = AirborneRuntime {
        next_id: 1,
        flights: vec![AirborneFlight {
            id: 0,
            owner: 0,
            division: division.id,
            source,
            target,
            wings: vec![actor],
            fuel_paid: paid as i64,
            route: vec![source, target],
            arrival_hour: 10,
            return_hour: 20,
            ..Default::default()
        }],
        history: vec![],
    };
    (w, 0, division.id)
}
fn hour(w: &mut World, tick: u64) -> Vec<AirborneEvent> {
    let mut events = Vec::new();
    while let Some(event) = next_airborne_flight_event(w, tick) {
        if event.kind == 1 {
            let f = w.air.airborne_runtime.flights.iter_mut().find(|f| f.id == event.flight).unwrap();
            f.delivered = 10;
            w.divisions.iter_mut().find(|d| d.id == f.division).unwrap().loc = f.target;
        }
        events.push(event);
    }
    events
}
#[test]
fn airborne_only_transit_excludes_division_from_hourly_land_index() {
    let (mut w, _, division) = flight(300, 100);
    let source = w.air.airborne_runtime.flights[0].source;
    assert!(w.logistics.transit.sailings.is_empty());
    assert!(division_in_airborne_transit(&w, division));
    // Trigger the real front index rebuild without advancing the flight clock.
    w.combat.in_front[source as usize] = true;
    w.combat.front[0] = source;
    w.combat.front_len = 1;
    let indexed = |mut world: World| {
        aoww_core::testkit::steps::hours_batch(&mut world, 0, 1);
        let p = source as usize;
        let range = world.combat.div_start[p] as usize..world.combat.div_start[p + 1] as usize;
        world.combat.div_list[range].iter().any(|&i| world.divisions[i as usize].id == division)
    };
    assert!(!indexed(w.clone()));
    w.air.airborne_runtime.flights.clear();
    assert!(indexed(w), "the same ground unit must otherwise be indexed at its source");
}

#[test]
fn airborne_zero_length_departure_is_permanent_once_before_delivery() {
    let (mut w, _, _) = flight(100, 100);
    w.pools.fuel[0] = 100;
    let f = &mut w.air.airborne_runtime.flights[0];
    f.target = f.source;
    f.route = vec![f.source];
    f.fuel_paid = 0;
    let actor = &mut f.wings[0];
    actor.outbound = AirbornePath { provinces: vec![f.source], length_mm: vec![] };
    actor.return_path = actor.outbound.clone();
    actor.fuel_budget_micro = 0;
    let departure = next_airborne_flight_event(&mut w, 1).unwrap();
    assert_eq!(departure.kind, 5);
    assert_eq!(departure.departed, 10);
    assert_eq!(w.air.airborne_runtime.flights[0].next_event, 1);
    let mut writer = Bin::writer();
    writer.header(&mut aoww_core::save::Header::default());
    writer.item(&mut w.air.airborne_runtime);
    let bytes = writer.written().unwrap();
    let mut reader = Bin::reader(bytes);
    reader.header(&mut aoww_core::save::Header::default());
    reader.item(&mut w.air.airborne_runtime);
    reader.done().unwrap();
    let events = hour(&mut w, 1);
    assert_eq!(events.iter().filter(|e| e.kind == 1).count(), 1);
    assert!(!events.iter().any(|e| e.kind == 5));
    assert!(hour(&mut w, 1).is_empty());
    assert!(!hour(&mut w, 2).iter().any(|e| e.kind == 5));
    assert_eq!(w.pools.fuel[0], 100);
}
#[test]
fn airborne_country_retirement_refunds_unburned_once_archives_and_preserves_landing() {
    let (mut w, _, _) = flight(200, 100);
    let cp = w.experience.command_power[0];
    w.air.airborne_runtime.flights[0].command_power_paid = 7;
    clear_airborne_country(&mut w, CountryId(0));
    assert_eq!(w.pools.fuel[0], 100);
    assert_eq!(w.experience.command_power[0], cp + 7);
    assert!(w.air.airborne_runtime.flights.is_empty());
    assert_eq!(w.air.airborne_runtime.history[0].result, 3);
    let history = w.air.airborne_runtime.history.clone();
    clear_airborne_country(&mut w, CountryId(0));
    assert_eq!(w.pools.fuel[0], 100);
    assert_eq!(w.experience.command_power[0], cp + 7);
    assert_eq!(w.air.airborne_runtime.history, history);
    let (mut w, _, _) = flight(200, 100);
    hour(&mut w, 1);
    let cp = w.experience.command_power[0];
    w.air.airborne_runtime.flights[0].command_power_paid = 7;
    clear_airborne_country(&mut w, CountryId(0));
    assert_eq!(w.pools.fuel[0], 90);
    assert_eq!(w.experience.command_power[0], cp);
    assert_eq!(w.air.airborne_runtime.history[0].result, 3);
    assert_eq!(w.air.airborne_runtime.next_id, 1);
    let (mut w, _, _) = flight(100, 100);
    hour(&mut w, 1);
    clear_airborne_country(&mut w, CountryId(0));
    assert_eq!(w.pools.fuel[0], 90);
    assert_eq!(w.air.airborne_runtime.history[0].result, 0);
    assert_eq!(w.air.airborne_runtime.history[0].delivered, 10);
}
#[test]
fn airborne_aa_ledger_codec_and_duplicate_rejection() {
    let (mut w, _, _) = flight(200, 100);
    w.air.airborne_runtime.flights[0].wings[0].aa_encounters =
        vec![AirborneAaEncounter { state: 0, window: 0 }, AirborneAaEncounter { state: 0, window: 1 }];
    assert!(w.air.airborne_runtime.validate(w.controller.len(), w.st.n_countries, 0));
    let before = w.air.airborne_runtime.clone();
    let mut writer = Bin::writer();
    writer.header(&mut aoww_core::save::Header::default());
    writer.item(&mut w.air.airborne_runtime);
    let mut reader = Bin::reader(writer.written().unwrap());
    reader.header(&mut aoww_core::save::Header::default());
    reader.item(&mut w.air.airborne_runtime);
    reader.done().unwrap();
    assert_eq!(w.air.airborne_runtime, before);
    w.air.airborne_runtime.flights[0].wings[0].aa_encounters.push(AirborneAaEncounter { state: 0, window: 1 });
    assert!(!w.air.airborne_runtime.validate(w.controller.len(), w.st.n_countries, 0));
}
#[test]
fn airborne_distinct_return_length_prepaid_once_actual_progress_and_read_continuation() {
    let (mut w, id, division) = flight(200, 100);
    let events = hour(&mut w, 1);
    assert_eq!(events.iter().filter(|e| e.kind == 0).count(), 1);
    assert_eq!(w.air.airborne_runtime.flights[0].wings[0].progress_mm, 100);
    assert_eq!(w.air.airborne_runtime.flights[0].wings[0].fuel_burned_micro, 10 * FLIGHT_MICRO);
    assert_eq!(w.pools.fuel[0], 70, "physical segments burn prepaid fuel, not national fuel again");
    assert!(division_in_airborne_transit(&w, division));
    assert!(hour(&mut w, 1).is_empty());
    let mut writer = Bin::writer();
    writer.header(&mut aoww_core::save::Header::default());
    writer.item(&mut w.air.airborne_runtime);
    let bytes = writer.written().unwrap();
    let mut loaded = w.clone();
    loaded.air.airborne_runtime = Default::default();
    let mut reader = Bin::reader(bytes);
    reader.header(&mut aoww_core::save::Header::default());
    reader.item(&mut loaded.air.airborne_runtime);
    reader.done().unwrap();
    assert_eq!(hour(&mut w, 2), hour(&mut loaded, 2));
    assert!(!division_in_airborne_transit(&w, division));
    assert_eq!(hour(&mut w, 3), hour(&mut loaded, 3));
    assert!(w.air.airborne_runtime.flights.is_empty());
    assert_eq!(w.air.airborne_runtime, loaded.air.airborne_runtime);
    assert_eq!(w.pools.fuel, loaded.pools.fuel);
    assert_eq!(w.air.airborne_runtime.history[0].id, id);
    assert_eq!(w.air.airborne_runtime.history[0].delivered, 10);
    assert_eq!(w.pools.fuel[0], 70);
}
#[test]
fn airborne_cancel_pre_takeoff_full_refund_inflight_reverse_keeps_burned_and_landing_result() {
    let (mut w, id, _) = flight(200, 100);
    assert!(cancel_airborne_flight(&mut w, id, 0).unwrap());
    assert_eq!(w.pools.fuel[0], 100);
    assert_eq!(w.air.airborne_runtime.history[0].result, 2);
    let (mut w, id, _) = flight(200, 100);
    hour(&mut w, 1);
    assert!(!cancel_airborne_flight(&mut w, id, 1).unwrap());
    let wing = &w.air.airborne_runtime.flights[0].wings[0];
    assert_eq!(wing.phase, 2);
    assert_eq!(wing.progress_mm, 100);
    hour(&mut w, 2);
    assert!(w.air.airborne_runtime.flights.is_empty());
    assert_eq!(w.pools.fuel[0], 80, "only unburned reservation is refunded");
    let (mut w, id, _) = flight(100, 100);
    hour(&mut w, 1);
    assert!(w.air.airborne_runtime.flights[0].arrived);
    cancel_airborne_flight(&mut w, id, 1).unwrap();
    hour(&mut w, 2);
    assert_eq!(w.air.airborne_runtime.history[0].result, 0);
    assert_eq!(w.air.airborne_runtime.history[0].delivered, 10);
}
#[test]
fn airborne_reroute_topup_is_atomic_and_partial_leg_cannot_teleport() {
    let (mut w, id, _) = flight(200, 100);
    assert_eq!(next_airborne_flight_event(&mut w, 1).unwrap().kind, 5);
    let entry = next_airborne_flight_event(&mut w, 1).unwrap();
    assert_eq!(entry.kind, 0);
    w.pools.fuel[0] = 0;
    let before = w.air.airborne_runtime.clone();
    let from = before.flights[0].source;
    let to = before.flights[0].target;
    let longer = AirbornePath { provinces: vec![from, to], length_mm: vec![2000] };
    assert!(reroute_airborne_wing(&mut w, id, 7, longer, false).unwrap_err().contains("insufficient"));
    assert_eq!(w.air.airborne_runtime, before);
    assert_eq!(w.pools.fuel[0], 0);
    hour(&mut w, 1);
    let before = w.air.airborne_runtime.clone();
    let teleport = AirbornePath { provinces: vec![from, to], length_mm: vec![1] };
    assert!(reroute_airborne_wing(&mut w, id, 7, teleport, false).unwrap_err().contains("partial leg"));
    assert_eq!(w.air.airborne_runtime, before);
}
#[test]
fn airborne_surviving_batches_determine_speed_future_fuel_and_encounter_identity() {
    let (mut w, _, _) = flight(200, 200);
    let slow = &mut w.air.airborne_runtime.flights[0].wings[0].batches[0];
    slow.departed = 5;
    slow.survived = 5;
    w.air.airborne_runtime.flights[0].wings[0].batches.push(AirborneBatch {
        model: Some(4),
        departed: 5,
        survived: 5,
        speed_mm_per_hour: 200,
        fuel_micro_per_hour: FLIGHT_MICRO,
    });
    assert_eq!(next_airborne_flight_event(&mut w, 1).unwrap().kind, 5);
    let first = next_airborne_flight_event(&mut w, 1).unwrap();
    assert_eq!(first.kind, 0);
    assert_eq!(first.sequence, 0);
    w.air.airborne_runtime.flights[0].wings[0].batches[0].survived = 0;
    let events = hour(&mut w, 1);
    assert!(events.iter().any(|e| e.kind == 1), "actual surviving fast batch reaches target within this hour");
    let events = hour(&mut w, 2);
    let returning = events.iter().find(|e| e.kind == 0).unwrap();
    assert_eq!(returning.sequence, 1);
    assert_eq!(w.pools.fuel[0], 90, "lost planes burn no future outbound or return fuel");
}
#[test]
fn airborne_stranded_preserves_physical_survivors_refunds_once_and_requires_new_budget() {
    let (mut w, id, division) = flight(200, 100);
    hour(&mut w, 1);
    let target = w.air.airborne_runtime.flights[0].target;
    Arc::make_mut(&mut w.st).prov_air_zone[target as usize] = NONE;
    w.buildings.state_air_base.fill(0);
    let event = next_airborne_flight_event(&mut w, 2).unwrap();
    assert_eq!(event.kind, 3);
    let actor = &w.air.airborne_runtime.flights[0].wings[0];
    assert_eq!(actor.phase, 5);
    assert_eq!(actor.progress_mm, 100);
    assert_eq!(actor.batches[0].survived, 10);
    assert_eq!(actor.refunded_micro, 20 * FLIGHT_MICRO);
    assert_eq!(w.pools.fuel[0], 90);
    assert!(division_in_airborne_transit(&w, division));
    assert!(next_airborne_flight_event(&mut w, 2).is_none());
    assert_eq!(w.pools.fuel[0], 90);
    assert!(w.air.airborne_runtime.validate(w.controller.len(), w.st.n_countries, 2));
    let mut writer = Bin::writer();
    writer.header(&mut aoww_core::save::Header::default());
    writer.item(&mut w.air.airborne_runtime);
    let bytes = writer.written().unwrap();
    let mut restored = w.clone();
    restored.air.airborne_runtime = Default::default();
    let mut reader = Bin::reader(bytes);
    reader.header(&mut aoww_core::save::Header::default());
    reader.item(&mut restored.air.airborne_runtime);
    reader.done().unwrap();
    assert_eq!(restored.air.airborne_runtime, w.air.airborne_runtime);
    assert!(next_airborne_flight_event(&mut restored, 3).is_none());
    assert_eq!(restored.pools.fuel[0], 90);
    Arc::make_mut(&mut w.st).prov_air_zone[target as usize] = 0;
    w.pools.fuel[0] = 0;
    let actor = &w.air.airborne_runtime.flights[0].wings[0];
    let source = w.air.airborne_runtime.flights[0].source;
    let before = w.air.airborne_runtime.clone();
    // A remaining route must first return to its actual airport; even a legal
    // path cannot reuse the reservation that was already refunded.
    let candidate = AirbornePath { provinces: vec![source, target, source], length_mm: vec![actor.return_path.length_mm[0], 100] };
    assert!(reroute_airborne_wing(&mut w, id, 7, candidate, true).unwrap_err().contains("insufficient"));
    assert_eq!(w.air.airborne_runtime, before);
}
#[test]
fn airborne_ordered_pixel_route_is_travel_order_and_budget_overflow_is_rejected() {
    let (mut w, _, _) = flight(100, 100);
    let map = Arc::make_mut(&mut Arc::make_mut(&mut w.st).map);
    map.width = 4;
    map.height = 1;
    map.pixels = vec![3, 1, 2, 2];
    map.centroid[3] = (0.5, 0.5);
    map.centroid[2] = (2.5, 0.5);
    let route = airborne_ordered_path(&w, CountryId(0), 3, 2).unwrap();
    assert_eq!(route.provinces, vec![3, 1, 2]);
    assert_eq!(route.length_mm.iter().sum::<u64>(), (2.0 * aoww_core::map::KM_PER_PIXEL * FLIGHT_MICRO as f64).round() as u64);
    let actor = AirborneWing {
        batches: vec![AirborneBatch {
            departed: 1,
            survived: 1,
            speed_mm_per_hour: 1,
            fuel_micro_per_hour: u64::MAX,
            ..Default::default()
        }],
        ..Default::default()
    };
    assert!(actor.required(&AirbornePath { provinces: vec![0, 1], length_mm: vec![u64::MAX] }, 0, 0).is_none());
    w.pools.fuel[0] = 10;
    w.air.fuel_carry[0] = 500_000;
    refund_airborne_fuel(&mut w, CountryId(0), 250_000);
    assert_eq!((w.pools.fuel[0], w.air.fuel_carry[0]), (10, 250_000));
    refund_airborne_fuel(&mut w, CountryId(0), 500_000);
    assert_eq!((w.pools.fuel[0], w.air.fuel_carry[0]), (11, 750_000));
}

use aoww_world::state::airborne_flight::AirborneRuntime;
