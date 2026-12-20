use aoww_air_service::hour_records::AirCombatReceipt;
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWing;
use aoww_core::sim::AirWingType;
use aoww_core::sim::WarMode;
use aoww_core::sim::air_training::AirWingFlight;
use aoww_core::sim::raids::WingExperience;
use aoww_core::testkit::scenarios::aircraft_wing_batches;
use aoww_core::testkit::scenarios::split_air_reorganization_progress;
use aoww_core::testkit::steps::service_source;
use aoww_world::state::air_hour_runtime::AirWingClock;
use std::collections::BTreeSet;

#[test]
fn split_proportioned_wing_flights_and_clears_zero_completion_day() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.air.wing_flights.push(AirWingFlight {
        wing: 101,
        owner: 0,
        mission: AirMission::AirSuperiority,
        flight_count: 10,
        sorties: 10,
        fuel_used: 100,
        completion_day: Some(5),
        completion_sorties_micro: 1_000,
        naval_sorties_micro: 2_000,
        ..Default::default()
    });

    split_air_reorganization_progress(&mut w, 101, 202, 4, 10, 0.0);

    let old = w.air.wing_flights.iter().find(|r| r.wing == 101).unwrap();
    let child = w.air.wing_flights.iter().find(|r| r.wing == 202).unwrap();
    assert_eq!((old.flight_count, old.sorties, old.fuel_used), (6, 6, 60));
    assert_eq!((old.completion_sorties_micro, old.naval_sorties_micro, old.completion_day), (600, 1_200, Some(5)));
    assert_eq!((child.flight_count, child.sorties, child.fuel_used), (4, 4, 40));
    assert_eq!((child.completion_sorties_micro, child.naval_sorties_micro, child.completion_day), (400, 800, Some(5)));

    // When child receives 0 sorties, its completion_day must be cleared while source keeps its own.
    w.air.wing_flights.push(AirWingFlight {
        wing: 103,
        owner: 0,
        mission: AirMission::AirSuperiority,
        flight_count: 10,
        sorties: 1,
        fuel_used: 10,
        completion_day: Some(7),
        completion_sorties_micro: 500,
        naval_sorties_micro: 0,
        ..Default::default()
    });
    split_air_reorganization_progress(&mut w, 103, 204, 1, 10, 0.0);
    let old_single = w.air.wing_flights.iter().find(|r| r.wing == 103).unwrap();
    let child_zero = w.air.wing_flights.iter().find(|r| r.wing == 204).unwrap();
    assert_eq!((old_single.sorties, old_single.completion_sorties_micro, old_single.completion_day), (1, 500, Some(7)));
    assert_eq!((child_zero.sorties, child_zero.completion_sorties_micro, child_zero.completion_day), (0, 0, None));
}

#[test]
fn split_copies_transport_experience_and_stores_combat_wing_xp() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.air.wings.push(AirWing { id: 301, owner: 0, wing_type: AirWingType::Transport, count: 10, ..Default::default() });
    w.air.wing_experience.push(WingExperience { wing: 301, xp: 4_200 });
    w.air.wing_experience.push(WingExperience { wing: 302, xp: 999 });

    split_air_reorganization_progress(&mut w, 301, 302, 1, 2, 12.0);
    assert_eq!(w.air.wing_experience.iter().find(|r| r.wing == 302).unwrap().xp, 4_200);
    assert_eq!(w.air.wing_experience.iter().filter(|r| r.wing == 302).count(), 1);

    // Non-transport wing uses store_air_wing_xp for both source and child.
    w.air.wings.push(AirWing { id: 401, owner: 0, wing_type: AirWingType::Fighter, count: 10, ..Default::default() });
    w.air.wings.push(AirWing { id: 402, owner: 0, wing_type: AirWingType::Fighter, count: 5, ..Default::default() });
    split_air_reorganization_progress(&mut w, 401, 402, 1, 2, 25.0);
    assert!((aoww_core::sim::air_training::air_wing_xp(&w, 401) - 25.0).abs() < 0.05);
    assert!((aoww_core::sim::air_training::air_wing_xp(&w, 402) - 25.0).abs() < 0.05);
}

#[test]
fn split_clones_hour_clock_and_filters_empty_combat_receipts() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.air.hour_runtime.wings.push(AirWingClock {
        wing: 501,
        owner: 0,
        zone: Some(2),
        mission: AirMission::AirSuperiority,
        region_hours: 48,
        next_strike: 12,
        combat_ready: 8,
        active: true,
    });
    w.air.hour_runtime.combat_receipts.push(AirCombatReceipt {
        wing: 501,
        owner: 0,
        day: 3,
        lease_planes: 10,
        carrier_combat_micro: 0,
        carrier_ground_micro: 0,
    });

    split_air_reorganization_progress(&mut w, 501, 502, 4, 10, 0.0);

    let child_clock = w.air.hour_runtime.wings.iter().find(|c| c.wing == 502).unwrap();
    assert_eq!((child_clock.zone, child_clock.region_hours, child_clock.next_strike, child_clock.active), (Some(2), 48, 12, true));
    let old_rcpt = w.air.hour_runtime.combat_receipts.iter().find(|r| r.wing == 501).unwrap();
    let child_rcpt = w.air.hour_runtime.combat_receipts.iter().find(|r| r.wing == 502).unwrap();
    assert_eq!(old_rcpt.lease_planes, 6);
    assert_eq!(child_rcpt.lease_planes, 4);

    // A child with 0 lease_planes and 0 carrier micros is pruned from combat_receipts.
    w.air.hour_runtime.combat_receipts.push(AirCombatReceipt {
        wing: 601,
        owner: 0,
        day: 3,
        lease_planes: 1,
        carrier_combat_micro: 0,
        carrier_ground_micro: 0,
    });
    split_air_reorganization_progress(&mut w, 601, 602, 1, 10, 0.0);
    assert_eq!(w.air.hour_runtime.combat_receipts.iter().find(|r| r.wing == 601).unwrap().lease_planes, 1);
    assert!(w.air.hour_runtime.combat_receipts.iter().all(|r| r.wing != 602));
}

#[test]
fn split_propagates_mission_completion_present_batches_and_strike_filter() {
    let (mut w, unit, _, _) = aoww_core::testkit::carrier_raid_world();
    let source = unit.id;
    let present_model = aircraft_wing_batches(&w, w.air.wings.iter().find(|a| a.id == source).unwrap())[0].0;
    let absent_model = Some(999_999);
    let child = source + 5_000;

    let src = service_source(&w);
    let mut ledger = w.air.air_service.aircraft_service.clone();
    ledger.split_assignment(&src, 0, source, child, &[(present_model, 1)]).unwrap();
    w.air.air_service.aircraft_service = ledger;
    w.air.hour_runtime.mission_completion.insert(source, 0.75);
    w.air.hour_runtime.batch_mission_completion.insert((source, present_model), 0.6);
    w.air.hour_runtime.batch_mission_completion.insert((source, absent_model), 0.9);
    w.air.hour_runtime.strike_filter = Some(BTreeSet::from([source]));

    split_air_reorganization_progress(&mut w, source, child, 1, 1, 0.0);

    assert_eq!(w.air.hour_runtime.mission_completion.get(&child), Some(&0.75));
    assert_eq!(w.air.hour_runtime.batch_mission_completion.get(&(child, present_model)), Some(&0.6));
    assert!(!w.air.hour_runtime.batch_mission_completion.contains_key(&(child, absent_model)));
    assert!(w.air.hour_runtime.strike_filter.as_ref().unwrap().contains(&child));
}
