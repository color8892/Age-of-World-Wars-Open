use aoww_core::aircraft_service_runtime::{ServicePropertyEntry, ServiceRole};
use aoww_core::sim::AirWingType;
use aoww_core::sim::World;
use aoww_core::sim::equipment_conversion::equipment_conversion;
use aoww_core::sim::equipment_conversion::equipment_conversions_valid;
use aoww_core::sim::equipment_conversion::set_equipment_conversion;
use aoww_core::sim::{CountryId, EquipmentType};
use aoww_core::testkit::steps::assign_aircraft_models;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_core::testkit::steps::new_wing;
use aoww_core::testkit::steps::service_source;
use aoww_core::testkit::steps::synchronize_aircraft_service;
use std::collections::BTreeMap;

fn line(w: &mut World, target: u32, source: u32, factories: u32) -> u32 {
    let id = w.production.next_line_id;
    aoww_core::sim::equipment_designs::add_design_production(w, CountryId(0), target, factories, 0.0, None, true).unwrap();
    set_equipment_conversion(w, CountryId(0), id, Some(source)).unwrap();
    w.production.production_lines[0].iter_mut().find(|l| l.id == id).unwrap().efficiency = 1000;
    id
}

#[test]
fn gameplay_four_aircraft_conversion_consumes_real_reserves_and_preserves_properties() {
    let (mut w, source, target, _) = aoww_core::testkit::aircraft_conversion_world();
    w.air
        .air_service
        .aircraft_service
        .receive_stock_physical_batches(&[ServicePropertyEntry {
            owner: 0,
            role: ServiceRole::Fighter,
            wing: None,
            model: Some(source),
            sender: Some(1),
            reliability_delta_ppm: 120_000,
            count: 10,
        }])
        .unwrap();
    let id = line(&mut w, target, source, 10);
    aoww_core::testkit::steps::production(&mut w);
    let converted = equipment_conversion(&w, CountryId(0), id).unwrap().converted as u32;
    assert!(converted > 0);
    assert_eq!(w.pools.fighters[0], 10);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, source), 10 - converted);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, target), converted);
    let rows = w.air.air_service.aircraft_service.snapshot().properties;
    assert_eq!(
        rows.iter()
            .filter(|p| p.model == Some(target) && p.sender == Some(1) && p.reliability_delta_ppm == 120_000)
            .map(|p| p.count)
            .sum::<u32>(),
        converted
    );
    w.air.air_service.aircraft_service.check_invariants(&service_source(&w)).unwrap();
    assert!(equipment_conversions_valid(&w));
}

#[test]
fn gameplay_four_aircraft_conversion_changes_roles_without_duplicating_aircraft() {
    let (mut w, source, _, cas) = aoww_core::testkit::aircraft_conversion_world();
    let id = line(&mut w, cas, source, 10);
    w.production.production_lines[0].iter_mut().find(|l| l.id == id).unwrap().remaining = Some(1);
    aoww_core::testkit::steps::production(&mut w);
    assert_eq!(equipment_conversion(&w, CountryId(0), id).unwrap().converted, 1);
    assert_eq!((w.pools.fighters[0], w.pools.cas[0]), (9, 1));
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, cas), 1);
    let l = w.production.production_lines[0].iter().find(|l| l.id == id).unwrap();
    assert_eq!((l.factories, l.remaining, l.progress), (0, Some(0), 0));
    w.air.air_service.aircraft_service.check_invariants(&service_source(&w)).unwrap();
}

#[test]
fn gameplay_four_aircraft_conversion_shared_source_is_bounded_and_waits_for_stock() {
    let (mut w, source, target, cas) = aoww_core::testkit::aircraft_conversion_world();
    let a = line(&mut w, target, source, 5);
    let b = line(&mut w, cas, source, 5);
    for _ in 0..20 {
        aoww_core::testkit::steps::production(&mut w);
    }
    let made = equipment_conversion(&w, CountryId(0), a).unwrap().converted + equipment_conversion(&w, CountryId(0), b).unwrap().converted;
    assert_eq!(made, 10);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, source), 0);
    assert_eq!(w.pools.fighters[0] + w.pools.cas[0], 10);
    let before = w.equipment.equipment_conversions.iter().map(|c| (c.line, c.converted)).collect::<Vec<_>>();
    aoww_core::testkit::steps::production(&mut w);
    assert_eq!(w.equipment.equipment_conversions.iter().map(|c| (c.line, c.converted)).collect::<Vec<_>>(), before);
    assert!(equipment_conversions_valid(&w));
}

#[test]
fn gameplay_four_aircraft_conversion_never_withdraws_deployed_source_planes() {
    let (mut w, source, target, _) = aoww_core::testkit::aircraft_conversion_world();
    let base = w.state_owner.iter().position(|&c| c == 0).unwrap() as u16;
    let wing = new_wing(&mut w, CountryId(0), base, AirWingType::Fighter, 4);
    let wing_id = wing.id;
    w.air.wings.push(wing);
    assign_aircraft_models(&mut w, CountryId(0), wing_id, &[(Some(source), 4)]).unwrap();
    let id = line(&mut w, target, source, 10);
    for _ in 0..20 {
        aoww_core::testkit::steps::production(&mut w);
    }
    assert_eq!(equipment_conversion(&w, CountryId(0), id).unwrap().converted, 6);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing_id).unwrap().batch_of(Some(source)), Some(4));
    assert_eq!(w.pools.fighters[0], 10);
}

#[test]
fn gameplay_four_aircraft_conversion_and_ordinary_output_share_role_capacity() {
    let (mut w, source, target, _) = aoww_core::testkit::aircraft_conversion_world();
    w.pools.fighters[0] = i32::MAX - 1;
    synchronize_aircraft_service(&mut w).unwrap();
    let a = w.production.next_line_id;
    aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(0), target, 5, 0.0, None, true).unwrap();
    let b = w.production.next_line_id;
    aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(0), target, 5, 0.0, None, true).unwrap();
    set_equipment_conversion(&mut w, CountryId(0), b, Some(source)).unwrap();
    for l in &mut w.production.production_lines[0] {
        l.efficiency = 1000;
    }
    aoww_core::testkit::steps::production(&mut w);
    assert_eq!(w.pools.fighters[0], i32::MAX);
    assert!(w.production.production_lines[0].iter().find(|l| l.id == a).is_some());
    let converted = equipment_conversion(&w, CountryId(0), b).unwrap().converted as u32;
    assert!(converted > 0);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, target), converted + 1);
    w.air.air_service.aircraft_service.check_invariants(&service_source(&w)).unwrap();
}

#[test]
fn gameplay_four_aircraft_conversion_refusals_are_atomic_and_anonymous_planes_cannot_pay() {
    let (mut w, source, target, _) = aoww_core::testkit::aircraft_conversion_world();
    let id = line(&mut w, target, source, 0);
    set_equipment_conversion(&mut w, CountryId(0), id, None).unwrap();
    w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == source).unwrap().obsolete = false;
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(set_equipment_conversion(&mut w, CountryId(0), id, Some(source)).unwrap_err().to_string().contains("obsolete"));
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == source).unwrap().obsolete = true;
    let config =
        BTreeMap::from([("fixed_main_weapon_slot".into(), "refit_gun".into()), ("engine_type_slot".into(), "refit_engine_2".into())]);
    let (new_chassis, _) =
        aoww_core::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(0), "refit_plane_2", "Different chassis", &config)
            .unwrap();
    let next = w.production.next_line_id;
    aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(0), new_chassis, 0, 0.0, None, true).unwrap();
    aoww_core::assert_world_unchanged!(w, {
        assert!(
            set_equipment_conversion(&mut w, CountryId(0), next, Some(source))
                .unwrap_err()
                .to_string()
                .contains("same numbered physical chassis")
        );
    });
    change_named_aircraft_stock(&mut w, CountryId(0), source, EquipmentType::Fighter, -10).unwrap();
    w.pools.fighters[0] = 100;
    synchronize_aircraft_service(&mut w).unwrap();
    set_equipment_conversion(&mut w, CountryId(0), id, Some(source)).unwrap();
    w.production.production_lines[0].iter_mut().find(|l| l.id == id).unwrap().factories = 10;
    aoww_core::testkit::steps::production(&mut w);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, target), 0);
    assert_eq!(w.pools.fighters[0], 100);
}

#[test]
fn gameplay_four_aircraft_conversion_same_role_at_capacity_and_checkpoint_continuation() {
    let (mut w, source, target, _) = aoww_core::testkit::aircraft_conversion_world();
    w.pools.fighters[0] = i32::MAX;
    synchronize_aircraft_service(&mut w).unwrap();
    let id = line(&mut w, target, source, 10);
    aoww_core::testkit::steps::production(&mut w);
    assert!(equipment_conversion(&w, CountryId(0), id).unwrap().converted > 0);
    assert_eq!(w.pools.fighters[0], i32::MAX);
    let path = aoww_core::testkit::TempSave::new("aircraft-conversion-capacity");
    aoww_core::assert_world_unchanged!(w, {
        aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    });
    let mut restored = w.clone();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    aoww_core::testkit::steps::production(&mut w);
    aoww_core::testkit::steps::production(&mut restored);
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&restored));
}

#[test]
fn gameplay_four_aircraft_conversion_batch_cannot_reuse_new_target_provenance() {
    let (mut w, source, target, cas) = aoww_core::testkit::aircraft_conversion_world();
    change_named_aircraft_stock(&mut w, CountryId(0), target, EquipmentType::Fighter, 3).unwrap();
    w.air
        .air_service
        .aircraft_service
        .receive_stock_physical_batches(&[
            ServicePropertyEntry {
                owner: 0,
                role: ServiceRole::Fighter,
                wing: None,
                model: Some(source),
                sender: Some(1),
                reliability_delta_ppm: 100_000,
                count: 10,
            },
            ServicePropertyEntry {
                owner: 0,
                role: ServiceRole::Fighter,
                wing: None,
                model: Some(target),
                sender: None,
                reliability_delta_ppm: 200_000,
                count: 3,
            },
        ])
        .unwrap();
    let src = service_source(&w);
    w.air.air_service.aircraft_service.convert_reserve_models(&src, &[(0, source, target, 5), (0, target, cas, 3)]).unwrap();
    let props = w.air.air_service.aircraft_service.snapshot().properties;
    assert_eq!(
        props
            .iter()
            .filter(|p| p.model == Some(cas) && p.sender.is_none() && p.reliability_delta_ppm == 200_000)
            .map(|p| p.count)
            .sum::<u32>(),
        3
    );
    assert!(props.iter().all(|p| p.model != Some(cas) || p.sender != Some(1)));
    let before = w.air.air_service.aircraft_service.clone();
    assert!(w.air.air_service.aircraft_service.convert_reserve_models(&src, &[(0, source, target, 6)]).is_err());
    assert_eq!(w.air.air_service.aircraft_service, before);
}
