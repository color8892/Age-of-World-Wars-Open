//! Four source-declared filters, actual stock spending and physical reorganization.
use aoww_air_service::wing_policy::AirReinforcement;
use aoww_core::aircraft_service_runtime::ServicePropertyEntry;
use aoww_core::aircraft_service_runtime::ServiceRole;
use aoww_core::save::Bin;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::air_reinforcement_accepts;
use aoww_core::testkit::scenarios::apply_carrier_cycle_losses;
use aoww_core::testkit::scenarios::reinforce_wings_and_fleets;
use aoww_core::testkit::scenarios::split_air_wing_batches;
use aoww_core::testkit::scenarios::state_air_reinforcement;
use aoww_core::testkit::steps::assign_aircraft_models;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_core::testkit::steps::service_source;
use std::collections::BTreeMap;
use std::sync::Arc;
fn fixture() -> (World, u32, u32, u32, u64) {
    let (mut w, wing, first, ship) = aoww_core::testkit::carrier::fixture();
    let b = aoww_core::pdx::parse("type=fighter need={test_plane=1} land_air_wing_size=10 carrier_air_wing_size=10").0;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).unit_data).air_wings.record("fixture_reinforcement_fighter", &b);
    let (second, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(
        &mut w,
        CountryId(0),
        "test_plane",
        "Second deck fighter",
        &BTreeMap::from([("fixed_main_weapon_slot".into(), "gun".into())]),
    )
    .unwrap();
    aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), wing, ship).unwrap();
    w.day = 3;
    (w, wing, first, second, ship)
}
fn lose(w: &mut World, wing: u32, model: u32, n: u32) {
    assert!(apply_carrier_cycle_losses(w, &BTreeMap::from([((0, wing, model), n)])));
}
#[test]
fn four_filters_spend_only_eligible_physical_stock_on_land_and_deck() {
    let (base, wing, old, new, _) = fixture();
    for land in [false, true] {
        for rule in 0..4 {
            let mut w = base.clone();
            w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == old).unwrap().obsolete = true;
            if land {
                let state = w.air.wings.iter().find(|a| a.id == wing).unwrap().base_state;
                let _ = aoww_core::sim::world_commands::apply_commands(
                    &mut w,
                    &[Command::AirNavy(aoww_core::sim::AirNavyCommand::RebaseAirWing {
                        owner: CountryId(0),
                        wing_id: wing,
                        new_base_state: state,
                    })],
                );
                w.day = 6;
            }
            aoww_core::sim::air_reinforcement::set_air_reinforcement(&mut w, CountryId(0), wing, rule).unwrap();
            lose(&mut w, wing, old, 3);
            change_named_aircraft_stock(&mut w, CountryId(0), old, EquipmentType::Fighter, 2).unwrap();
            change_named_aircraft_stock(&mut w, CountryId(0), new, EquipmentType::Fighter, 2).unwrap();
            let fuel = w.pools.fuel.clone();
            let total = w.pools.fighters[0];
            reinforce_wings_and_fleets(&mut w);
            let expected = match rule {
                0 | 3 => (2, 0),
                1 => (2, 1),
                2 => (0, 2),
                _ => unreachable!(),
            };
            assert_eq!(w.air.air_service.aircraft_service.named_stock(0, old), 2 - expected.0, "land={land} rule={rule}");
            assert_eq!(w.air.air_service.aircraft_service.named_stock(0, new), 2 - expected.1, "land={land} rule={rule}");
            assert_eq!(w.air.wings.iter().find(|a| a.id == wing).unwrap().count, 7 + expected.0 + expected.1);
            assert_eq!(w.pools.fighters[0], total);
            assert_eq!(w.pools.fuel, fuel);
            let before = aoww_core::sim::world_day::checksum(&w);
            assign_aircraft_models(&mut w, CountryId(1), wing, &[(Some(old), 10)]).unwrap_err();
            assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
        }
    }
}
#[test]
fn specialized_selection_survives_a_complete_model_loss_and_player_split() {
    let (mut w, wing, old, new, _) = fixture();
    change_named_aircraft_stock(&mut w, CountryId(0), new, EquipmentType::Fighter, 5).unwrap();
    assign_aircraft_models(&mut w, CountryId(0), wing, &[(Some(old), 5), (Some(new), 5)]).unwrap();
    aoww_core::sim::air_reinforcement::set_air_reinforcement(&mut w, CountryId(0), wing, 3).unwrap();
    let selected = w.air.reinforcement[0].models.clone();
    lose(&mut w, wing, old, 5);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing).unwrap().batch_of(Some(old)), None);
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::sim::air_reinforcement::set_air_reinforcement(&mut w, CountryId(0), wing, 3).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "retry must not shrink the selected model set after combat");
    reinforce_wings_and_fleets(&mut w);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing).unwrap().batch_of(Some(old)), Some(5));
    let child = split_air_wing_batches(&mut w, CountryId(0), wing, &[(Some(old), 2)], None).unwrap();
    assert_eq!(aoww_core::sim::air_reinforcement::air_reinforcement_rule(&w, child), 3);
    assert_eq!(w.air.reinforcement.iter().find(|r| r.wing == child).unwrap().models, selected);
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(aoww_core::sim::air_reinforcement::set_air_reinforcement(&mut w, CountryId(1), wing, 0).is_err());
    assert!(aoww_core::sim::air_reinforcement::set_air_reinforcement(&mut w, CountryId(0), wing, 4).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::DisbandAirWing { owner: CountryId(0), wing_id: child })],
    );
    assert!(!w.air.reinforcement.iter().any(|r| r.wing == child));
}
#[test]
fn foreign_snapshot_status_remains_unknown_instead_of_borrowing_its_creators_flag() {
    let (mut w, wing, model, _, _) = fixture();
    let at = w.equipment.equipment_designs[0].iter().position(|d| d.id == model).unwrap();
    let d = w.equipment.equipment_designs[0].remove(at);
    w.equipment.equipment_designs[1].push(d);
    assert_eq!(aoww_core::testkit::scenarios::air_model_obsolete_for(&w, CountryId(0), model), None);
    assert_eq!(aoww_core::testkit::scenarios::air_model_obsolete_for(&w, CountryId(1), model), Some(false));
    for (rule, allowed) in [(0, false), (1, true), (2, false), (3, true)] {
        aoww_core::sim::air_reinforcement::set_air_reinforcement(&mut w, CountryId(0), wing, rule).unwrap();
        assert_eq!(air_reinforcement_accepts(&w, wing, CountryId(0), Some(model)), allowed);
    }
}
#[test]
fn same_composition_is_physically_idempotent_and_net_edits_keep_unmoved_properties() {
    let (mut w, wing, old, new, _) = fixture();
    w.air.air_service.aircraft_service.withdraw(0, wing, Some(old), 10).unwrap();
    w.air
        .air_service
        .aircraft_service
        .receive_stock_physical_batches(&[ServicePropertyEntry {
            owner: 0,
            role: ServiceRole::Fighter,
            wing: None,
            model: Some(old),
            sender: Some(2),
            reliability_delta_ppm: 100_000,
            count: 10,
        }])
        .unwrap();
    let src = service_source(&w);
    w.air.air_service.aircraft_service.assign(&src, 0, wing, ServiceRole::Fighter, &[(Some(old), 10)]).unwrap();
    change_named_aircraft_stock(&mut w, CountryId(0), old, EquipmentType::Fighter, 10).unwrap();
    w.air
        .air_service
        .aircraft_service
        .receive_stock_physical_batches(&[ServicePropertyEntry {
            owner: 0,
            role: ServiceRole::Fighter,
            wing: None,
            model: Some(old),
            sender: Some(1),
            reliability_delta_ppm: -100_000,
            count: 10,
        }])
        .unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    let ledger = w.air.air_service.aircraft_service.snapshot();
    assign_aircraft_models(&mut w, CountryId(0), wing, &[(Some(old), 10)]).unwrap();
    assert_eq!(w.air.air_service.aircraft_service.snapshot(), ledger);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    change_named_aircraft_stock(&mut w, CountryId(0), new, EquipmentType::Fighter, 2).unwrap();
    assign_aircraft_models(&mut w, CountryId(0), wing, &[(Some(old), 8), (Some(new), 2)]).unwrap();
    let kept =
        w.air.air_service.aircraft_service.wing_physical_batches(wing).into_iter().filter(|r| r.model == Some(old)).collect::<Vec<_>>();
    assert_eq!(kept.len(), 1);
    assert_eq!((kept[0].sender, kept[0].reliability_delta_ppm, kept[0].count), (Some(2), 100_000, 8));
    let before = aoww_core::sim::world_day::checksum(&w);
    for request in [vec![(Some(old), 5), (Some(new), 5)], vec![(Some(old), 5), (Some(old), 5)], vec![(Some(u32::MAX), 10)]] {
        assert!(assign_aircraft_models(&mut w, CountryId(0), wing, &request).is_err());
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    }
}
#[test]
fn malformed_rule_rows_are_rejected_without_committing_partial_settings() {
    let (mut w, wing, model, _, _) = fixture();
    aoww_core::sim::air_reinforcement::set_air_reinforcement(&mut w, CountryId(0), wing, 2).unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    for rows in [
        vec![AirReinforcement { wing, rule: 1, models: vec![] }],
        vec![AirReinforcement { wing, rule: 4, models: vec![] }],
        vec![AirReinforcement { wing, rule: 3, models: vec![] }],
        vec![AirReinforcement { wing, rule: 2, models: vec![Some(model)] }],
        vec![AirReinforcement { wing, rule: 3, models: vec![Some(u32::MAX)] }],
        vec![AirReinforcement { wing: 0, rule: 0, models: vec![] }],
        vec![AirReinforcement { wing, rule: 0, models: vec![] }, AirReinforcement { wing, rule: 2, models: vec![] }],
    ] {
        let mut rows = rows;
        let mut b = Bin::writer();
        b.header(&mut aoww_core::save::Header::default());
        b.vec(&mut rows);
        let mut reader = Bin::reader(b.written().unwrap());
        reader.header(&mut aoww_core::save::Header::default());
        state_air_reinforcement(&mut w, &mut reader);
        assert!(reader.done().is_err());
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    }
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires original air reinforcement tooltips")]
fn native_four_reinforcement_filters_have_current_game_text_sources() {
    let dir = aoww_core::testkit::game_dir().expect("native data required");
    let s = std::fs::read_to_string(dir.join("localisation/english/air_l_english.yml")).unwrap();
    for key in [
        "AIR_REINFORCE_OBSOLETE_ONLY:",
        "AIR_REINFORCE_ANY:",
        "AIR_REINFORCE_ONLY_NEW:",
        "AIR_REINFORCE_ONLY_SAME:",
        "AIR_REINFORCE_OBSOLETE_ONLY_SHORT:",
        "AIR_REINFORCE_ONLY_SAME_SHORT:",
    ] {
        assert!(s.contains(key), "{key}");
    }
}
