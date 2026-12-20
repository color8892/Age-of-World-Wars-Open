//! Reorganization keeps physical ownership, paid budgets and current-format saves.
use aoww_core::aircraft_service_runtime::ServicePropertyEntry;
use aoww_core::aircraft_service_runtime::ServiceRole;
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWingType;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::aircraft_wing_batches;
use aoww_core::testkit::scenarios::deploy_aircraft_batches;
use aoww_core::testkit::scenarios::split_air_wing_batches;
use aoww_core::testkit::scenarios::store_air_wing_xp;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use std::sync::Arc;
fn fixture() -> (World, u16, u32, u32) {
    let (mut w, unit, _, _) = aoww_core::testkit::carrier_raid_world();
    let model = aircraft_wing_batches(&w, w.air.wings.iter().find(|a| a.id == unit.id).unwrap())[0].0.unwrap();
    let base = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 0).unwrap();
    w.buildings.state_air_base[base] = 10;
    let block = aoww_core::pdx::parse("type=fighter need={test_plane=1} land_air_wing_size=100 carrier_air_wing_size=10").0;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).unit_data).air_wings.record("fixture_fighter", &block);
    (w, base as u16, model, unit.id)
}
#[test]
fn explicit_air_deployment_is_atomic_and_spends_only_selected_owned_batches() {
    let (mut w, base, model, _) = fixture();
    change_named_aircraft_stock(&mut w, CountryId(0), model, EquipmentType::Fighter, 6).unwrap();
    w.air
        .air_service
        .aircraft_service
        .receive_stock_physical_batches(&[ServicePropertyEntry {
            owner: 0,
            role: ServiceRole::Fighter,
            wing: None,
            model: Some(model),
            sender: Some(1),
            reliability_delta_ppm: -120_000,
            count: 6,
        }])
        .unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    let ledger = w.air.air_service.aircraft_service.snapshot();
    for batches in [vec![(Some(model), 7)], vec![(Some(model), 2), (Some(model), 1)], vec![(Some(model), 1), (None, 1)], vec![]] {
        assert!(deploy_aircraft_batches(&mut w, CountryId(0), base, AirWingType::Fighter, &batches, None).is_err());
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
        assert_eq!(w.air.air_service.aircraft_service.snapshot(), ledger);
    }
    let id =
        deploy_aircraft_batches(&mut w, CountryId(0), base, AirWingType::Fighter, &[(Some(model), 5)], Some("Küstenfliegergruppe 分遣"))
            .unwrap();
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, model), 1);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(id).unwrap().batch_of(Some(model)), Some(5));
    let rows = w.air.air_service.aircraft_service.wing_physical_batches(id);
    assert_eq!((rows[0].sender, rows[0].reliability_delta_ppm, rows[0].count), (Some(1), -120_000, 5));
    assert_eq!(aoww_core::sim::air_wing_names::air_wing_name(&w, id), Some("Küstenfliegergruppe 分遣"));
    assert_eq!(
        aoww_core::sim::air_wing_sizes::air_wing_native_spec(&w, w.air.wings.iter().find(|a| a.id == id).unwrap()).unwrap().unwrap().unit,
        "fixture_fighter"
    );
}
#[test]
fn split_preserves_paid_fuel_sorties_clocks_names_and_full_save() {
    let (mut w, base, model, _) = fixture();
    change_named_aircraft_stock(&mut w, CountryId(0), model, EquipmentType::Fighter, 5).unwrap();
    let id = deploy_aircraft_batches(&mut w, CountryId(0), base, AirWingType::Fighter, &[(Some(model), 5)], Some("Original")).unwrap();
    let initial = w.clone();
    store_air_wing_xp(&mut w, id, 30.0);
    let at = w.air.wing_flights.iter().position(|r| r.wing == id).unwrap();
    let r = &mut w.air.wing_flights[at];
    r.last_day = Some(w.day);
    r.combat_day = Some(w.day);
    r.mission = AirMission::AirSuperiority;
    r.flight_count = 5;
    r.sorties = 3;
    r.fuel_used = 7;
    r.efficiency = 60;
    let wing = *w.air.wings.iter().find(|a| a.id == id).unwrap();
    w.air.hour_runtime.wings.push(aoww_world::state::air_hour_runtime::AirWingClock {
        wing: id,
        owner: 0,
        zone: wing.target_zone,
        mission: wing.mission,
        region_hours: wing.days_in_zone as u64 * 24,
        next_strike: 12,
        combat_ready: 8,
        active: true,
    });
    w.air.hour_runtime.wings.sort_by_key(|r| r.wing);
    w.air.hour_runtime.combat_receipts.push(aoww_air_service::hour_records::AirCombatReceipt {
        wing: id,
        owner: 0,
        day: w.day,
        lease_planes: 3,
        ..Default::default()
    });
    let fuel = w.pools.fuel.clone();
    let planes = w.pools.fighters.clone();
    let stock = w.air.air_service.aircraft_service.snapshot().stock;
    let xp = aoww_core::sim::air_training::air_wing_xp(&w, id);
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(split_air_wing_batches(&mut w, CountryId(1), id, &[(Some(model), 2)], None).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    let child = split_air_wing_batches(&mut w, CountryId(0), id, &[(Some(model), 2)], Some("分遣")).unwrap();
    assert_eq!(w.pools.fuel, fuel);
    assert_eq!(w.pools.fighters, planes);
    assert_eq!(w.air.air_service.aircraft_service.snapshot().stock, stock);
    let records: Vec<_> = w.air.wing_flights.iter().filter(|r| r.wing == id || r.wing == child).collect();
    assert_eq!(records.iter().map(|r| r.sorties).sum::<u32>(), 3);
    assert_eq!(records.iter().map(|r| r.fuel_used).sum::<i64>(), 7);
    assert!(records.iter().all(|r| r.last_day == Some(w.day) && r.combat_day == Some(w.day)));
    assert_eq!(aoww_core::sim::air_training::air_wing_xp(&w, id), xp);
    assert_eq!(aoww_core::sim::air_training::air_wing_xp(&w, child), xp);
    assert_eq!(w.air.hour_runtime.wings.iter().find(|r| r.wing == child).unwrap().next_strike, 12);
    assert_eq!(w.air.hour_runtime.combat_receipts.iter().map(|r| r.lease_planes).sum::<u32>(), 3);
    assert_eq!(aoww_core::sim::air_wing_names::air_wing_name(&w, id), Some("Original"));
    assert_eq!(aoww_core::sim::air_wing_names::air_wing_name(&w, child), Some("分遣"));
    assert!(w.air.air_service.aces.iter().all(|a| a.wing != child));
    let file = aoww_core::testkit::TempSave::new("air-reorg-paid");
    aoww_core::sim::save_state::save_to(&w, &file).unwrap();
    let mut loaded = initial;
    aoww_core::sim::save_state::load_from(&mut loaded, &file).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
}
#[test]
fn anonymous_split_does_not_invent_model_identity_or_transport_flight_receipts() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let base = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 0).unwrap();
    w.buildings.state_air_base[base] = 10;
    w.pools.transports[0] += 6;
    let total = w.pools.transports[0];
    let id = deploy_aircraft_batches(&mut w, CountryId(0), base as u16, AirWingType::Transport, &[(None, 6)], None).unwrap();
    let child = split_air_wing_batches(&mut w, CountryId(0), id, &[(None, 2)], None).unwrap();
    assert_eq!(w.pools.transports[0], total);
    assert!(
        aoww_core::sim::air_wing_sizes::air_wing_native_spec(&w, w.air.wings.iter().find(|a| a.id == child).unwrap()).unwrap().is_none()
    );
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(child).unwrap().anonymous, 2);
    assert!(w.air.wing_flights.iter().all(|r| r.wing != id && r.wing != child));
    assert_eq!(aoww_core::sim::air_wing_names::air_wing_name(&w, child), None);
    let mut b = aoww_core::save::Bin::writer();
    b.header(&mut aoww_core::save::Header::default());
    aoww_core::testkit::steps::state_all(&mut w, &mut b);
    b.written().unwrap();
}
#[test]
fn carrier_split_preserves_deck_total_and_original_transfer_deadline() {
    let (mut w, _, model, id) = fixture();
    let ship = aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, id).unwrap();
    let before = aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, ship);
    let deadline = w.naval.carrier_air_wings.iter().find(|r| r.wing == id).unwrap().reinforce_after;
    let child = split_air_wing_batches(&mut w, CountryId(0), id, &[(Some(model), 2)], None).unwrap();
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, ship), before);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, child), Some(ship));
    assert_eq!(w.naval.carrier_air_wings.iter().find(|r| r.wing == child).unwrap().reinforce_after, deadline);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires actual native aircraft source and full current save")]
fn native_air_deployment_and_split_use_real_models_and_preserve_physical_stock() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("native source required");
    let ger = data.tag("GER").unwrap();
    let source = *w
        .air
        .wings
        .iter()
        .find(|a| {
            a.owner == ger
                && a.wing_type == AirWingType::Fighter
                && !aoww_core::sim::carrier_aircraft::is_carrier_air_wing(&w, a.id)
                && a.count >= 10
        })
        .unwrap();
    let model = aircraft_wing_batches(&w, &source)[0].0.unwrap();
    let next = w.air.air_service.next_wing_id;
    if let Ok(path) = std::env::var("AOWW_AIR_REORG_CLI_PLAN") {
        std::fs::write(
            path,
            format!(
                "{{\"source\":{},\"base\":{},\"model\":{},\"created\":{},\"child\":{},\"stock_after\":{}}}",
                source.id,
                source.base_state,
                model,
                next,
                next + 1,
                source.count - 10
            ),
        )
        .unwrap();
    }
    let total = w.pools.fighters[ger as usize];
    let initial = w.clone();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::DisbandAirWing { owner: CountryId(ger), wing_id: source.id })],
    );
    let stock = w.air.air_service.aircraft_service.named_stock(ger, model);
    let id = deploy_aircraft_batches(
        &mut w,
        CountryId(ger),
        source.base_state,
        AirWingType::Fighter,
        &[(Some(model), 10)],
        Some("Native source deployment"),
    )
    .unwrap();
    assert_eq!(id, next);
    let child = split_air_wing_batches(&mut w, CountryId(ger), id, &[(Some(model), 2)], None).unwrap();
    assert_eq!(child, next + 1);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(ger, model), stock - 10);
    assert_eq!(w.pools.fighters[ger as usize], total);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(id).unwrap().total(), 8);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(child).unwrap().total(), 2);
    let file = aoww_core::testkit::TempSave::new("native-air-reorg");
    aoww_core::sim::save_state::save_to(&w, &file).unwrap();
    let mut loaded = initial;
    aoww_core::sim::save_state::load_from(&mut loaded, &file).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
}
