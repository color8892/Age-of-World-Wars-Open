//! Native initial manifest allocation, no duplicate land projection, and real lifecycle regressions.
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWing;
use aoww_core::sim::AirWingType;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::air_fuel_available_micro;
use aoww_core::testkit::scenarios::air_mission_base_assessment;
use aoww_core::testkit::scenarios::aircraft_base_available;
use aoww_core::testkit::scenarios::aircraft_base_crowding;
use aoww_core::testkit::scenarios::aircraft_design_profile;
use aoww_core::testkit::scenarios::aircraft_design_profiles_valid;
use aoww_core::testkit::scenarios::aircraft_ground_support_daylight;
use aoww_core::testkit::scenarios::aircraft_wing_batches;
use aoww_core::testkit::scenarios::carrier_model_capable;
use aoww_core::testkit::scenarios::initialize_historical_carrier_aircraft;
use aoww_core::testkit::scenarios::is_air_base_of;
use aoww_core::testkit::scenarios::prepare_air_flights_day;
use aoww_core::testkit::scenarios::reconcile_carrier_air_wings;
use aoww_core::testkit::scenarios::reinforce_carrier_air_wings;
use aoww_core::testkit::script;
use aoww_core::testkit::steps::assign_aircraft_models;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_core::testkit::steps::new_wing;
use aoww_data::history_oob::carriers::OobCarrierAircraft;
use std::collections::BTreeMap;
use std::sync::Arc;
fn fixture() -> (World, aoww_core::game_data::GameData, u64) {
    let (mut w, _, _, ship) = aoww_core::testkit::carrier::fixture();
    let (_, mut data) = aoww_core::testkit::coastal_world(WarMode::None);
    let base = w.air.wings[0].base_state;
    w.air.air_service.aircraft_service = Default::default();
    w.air.wings.clear();
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.naval.carrier_air_wings.clear();
    w.pools.fighters.fill(0);
    w.pools.cas.fill(0);
    w.pools.bombers.fill(0);
    w.pools.transports.fill(0);
    w.pools.scouts.fill(0);
    w.pools.fighters[0] = 8;
    let a = new_wing(&mut w, CountryId(0), base, AirWingType::Fighter, 8);
    w.air.wings.push(a);
    let tag = w.st.tags[0].clone();
    data.history[0].initial_equipment_variants =
        vec![script("create_equipment_variant={name=Historic type=test_plane modules={fixed_main_weapon_slot=gun}}")];
    data.oob.carrier_air.insert(
        tag.clone(),
        vec![OobCarrierAircraft {
            source_stem: "fixture".into(),
            ship: "Test carrier".into(),
            equipment: "test_plane".into(),
            owner: tag.clone(),
            creator: tag,
            version_name: Some("Historic".into()),
            count: 8,
            legacy_counts: [8, 0, 0, 0, 0],
            ..Default::default()
        }],
    );
    (w, data, ship)
}
#[test]
fn initial_mega_manifest_accepts_declared_land_aircraft_without_cv_flag() {
    let (mut w, data, ship) = fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).aircraft_catalog)
        .as_mut()
        .unwrap()
        .airframes
        .get_mut("test_plane")
        .unwrap()
        .stats
        .insert("carrier_capable".into(), "no".into());
    let catalog = Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog);
    catalog.modules.insert(
        "fixture_mega_deck".into(),
        aoww_core::naval_ship_catalog::ModuleDef {
            name: "fixture_mega_deck".into(),
            mega_carrier: Some("yes".into()),
            ..Default::default()
        },
    );
    catalog.hulls.get_mut("test_carrier").unwrap().default_modules.insert("deck".into(), "fixture_mega_deck".into());
    let b = aoww_core::pdx::parse("type=fighter need={test_plane=1} land_air_wing_size=100 mega_carrier_air_wing_size=3").0;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).unit_data).air_wings.record("fixture_mega_fighter", &b);
    let before = (w.pools.fuel.clone(), w.air.experience.clone());
    let report = initialize_historical_carrier_aircraft(&mut w, &data);
    assert!(report.pending.is_empty(), "{:?}", report.pending);
    assert_eq!(report.planes, 8);
    assert_eq!(w.air.wings.iter().map(|a| a.count).collect::<Vec<_>>(), vec![3, 3, 2]);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, ship), 8);
    assert!(
        w.naval.carrier_air_wings.iter().all(|r| r.mega_carrier && r.models[0].count == 3 && !carrier_model_capable(&w, r.models[0].model))
    );
    assert_eq!((w.pools.fuel.clone(), w.air.experience.clone()), before);
}
#[test]
fn initial_native_wing_sizes_split_physical_carrier_rows_and_preserve_stock() {
    let (mut w, data, ship) = fixture();
    let b=aoww_core::pdx::parse("type=fighter need={test_plane=1} land_air_wing_size=100 carrier_air_wing_size=3 submarine_carrier_air_wing_size=1 mega_carrier_air_wing_size=2").0;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).unit_data).air_wings.record("fixture_cv", &b);
    let before = (w.pools.fuel.clone(), w.air.experience.clone());
    let report = initialize_historical_carrier_aircraft(&mut w, &data);
    assert!(report.pending.is_empty(), "{:?}", report.pending);
    assert_eq!((report.planes, aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, ship)), (8, 8));
    assert_eq!(w.air.wings.iter().map(|a| a.count).collect::<Vec<_>>(), vec![3, 3, 2]);
    assert_eq!(w.naval.carrier_air_wings.len(), 3);
    assert_eq!(w.naval.carrier_air_wings.iter().map(|r| r.models[0].count).collect::<Vec<_>>(), vec![3, 3, 3]);
    let model = w.naval.carrier_air_wings[0].models[0].model;
    change_named_aircraft_stock(&mut w, CountryId(0), model, EquipmentType::Fighter, 1).unwrap();
    reinforce_carrier_air_wings(&mut w);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, ship), 9);
    assert_eq!(w.pools.fighters[0], 9);
    assert_eq!((w.pools.fuel.clone(), w.air.experience.clone()), before);
    assert!(w.air.wings.iter().all(|a| aircraft_wing_batches(&w, a).iter().map(|b| b.1).sum::<u32>() == a.count));
    let path = aoww_core::testkit::TempSave::new("native-wing-size");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let hash = aoww_core::sim::world_day::checksum(&w);
    let mut restored = w.clone();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), hash);
}
#[test]
fn initial_carrier_manifests_replace_only_their_old_land_projection_and_preserve_fresh_full_save() {
    let (mut w, data, ship) = fixture();
    let mut fresh = w.clone();
    let (fuel, xp) = (w.pools.fuel.clone(), w.air.experience.clone());
    let report = initialize_historical_carrier_aircraft(&mut w, &data);
    assert!(report.pending.is_empty(), "{:?}", report.pending);
    assert_eq!((report.carriers, report.planes), (1, 8));
    assert_eq!(w.pools.fighters[0], 8);
    assert_eq!(w.air.wings.iter().filter(|a| a.owner == 0).map(|a| a.count).sum::<u32>(), 8);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, ship), 8);
    let a = w.air.wings.iter().find(|a| aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, a.id) == Some(ship)).unwrap();
    assert_eq!(a.mission, AirMission::None);
    assert_eq!(w.naval.carrier_air_wings[0].reinforce_after, 0);
    let id = w.naval.carrier_air_wings[0].models[0].model;
    let d = aoww_core::sim::equipment_inventory::equipment_design_any(&w, id).unwrap();
    assert_eq!(d.name, "Historic");
    assert!(!d.retired && !d.obsolete);
    assert_eq!(
        aoww_core::sim::equipment_designs::design_production_kind(&w, aoww_types::CountryId(0), id).unwrap(),
        EquipmentType::Fighter
    );
    assert!(aircraft_design_profile(&w, id).is_some());
    assert_eq!((w.pools.fuel.clone(), w.air.experience.clone()), (fuel, xp));
    assert!(w.air.air_service.aircraft_service.snapshot().origins.is_empty());
    let hash = aoww_core::sim::world_day::checksum(&w);
    initialize_historical_carrier_aircraft(&mut w, &data);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), hash);
    let file = aoww_core::testkit::TempSave::new("initial-carrier");
    aoww_core::sim::save_state::save_to(&w, &file).unwrap();
    aoww_core::sim::save_state::load_from(&mut fresh, &file).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&fresh), hash);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&fresh, ship), 8);
    for s in [&mut w, &mut fresh] {
        s.naval.runtime.apply_combat_outcomes(&[(aoww_core::naval_ship_runtime::ShipId(ship), 0.0)], s.day).unwrap();
        reconcile_carrier_air_wings(s);
        assert_eq!(s.pools.fighters[0], 0);
        assert!(s.naval.carrier_air_wings.is_empty());
        assert_eq!(s.air.air_service.aircraft_service.named_stock(0, id), 0);
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&fresh), aoww_core::sim::world_day::checksum(&w));
}
#[test]
fn initial_carrier_duplicate_rows_merge_one_model_without_duplicate_planes_or_designs() {
    let (mut w, mut data, ship) = fixture();
    let rows = data.oob.carrier_air.get_mut(&w.st.tags[0]).unwrap();
    rows[0].count = 3;
    rows[0].legacy_counts = [3, 0, 0, 0, 0];
    let mut second = rows[0].clone();
    second.count = 5;
    second.legacy_counts = [5, 0, 0, 0, 0];
    rows.push(second);
    let next = w.equipment.next_design_id;
    let report = initialize_historical_carrier_aircraft(&mut w, &data);
    assert!(report.pending.is_empty(), "{:?}", report.pending);
    assert_eq!(report.planes, 8);
    assert_eq!(w.equipment.next_design_id, next + 1);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, ship), 8);
    assert_eq!(w.naval.carrier_air_wings.len(), 2);
    assert_eq!(w.air.wings.iter().map(|a| a.count).collect::<Vec<_>>(), vec![3, 5]);
}
#[test]
fn initial_carrier_unknown_or_mismatched_sources_leave_the_old_projection_atomic() {
    for mode in 0..5 {
        let (mut w, mut data, _) = fixture();
        let row = &mut data.oob.carrier_air.get_mut(&w.st.tags[0]).unwrap()[0];
        match mode {
            0 => row.ship = "Missing carrier".into(),
            1 => row.version_name = Some("Missing model".into()),
            2 => row.creator = "UNKNOWN_CREATOR".into(),
            3 => row.owner = w.st.tags[1].clone(),
            _ => row.unresolved.push("unknown_experience".into()),
        };
        let hash = aoww_core::sim::world_day::checksum(&w);
        let report = initialize_historical_carrier_aircraft(&mut w, &data);
        assert_eq!(report.carriers, 0);
        assert_eq!(report.planes, 0);
        assert_eq!(report.pending.len(), 1);
        assert_eq!(aoww_core::sim::world_day::checksum(&w), hash, "mode={mode}: {:?}", report.pending);
    }
}
#[test]
fn initial_carrier_placement_refuses_to_reinterpret_an_existing_physical_aircraft_ledger() {
    let (mut w, data, _) = fixture();
    let id = w.air.wings[0].id;
    assign_aircraft_models(&mut w, CountryId(0), id, &[(None, 8)]).unwrap();
    assert!(!w.air.air_service.aircraft_service.snapshot().wings.is_empty());
    let hash = aoww_core::sim::world_day::checksum(&w);
    let report = initialize_historical_carrier_aircraft(&mut w, &data);
    assert_eq!(report.carriers, 0);
    assert!(!report.pending.is_empty());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), hash);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native carrier manifests and aircraft history")]
fn native_initial_carrier_aircraft_exact_usa_models_counts_fuel_and_fresh_restore() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("native source required");
    let owner = data.tag("USA").unwrap();
    for name in ["USS Ranger", "USS Lexington", "USS Saratoga"] {
        let ship = w.naval.runtime.active_ships().find(|s| s.owner == owner && s.name == name).unwrap().id.0;
        assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, ship), 30, "{name}");
        let mut models = BTreeMap::new();
        for a in w.air.wings.iter().filter(|a| aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, a.id) == Some(ship)) {
            for (id, n) in aircraft_wing_batches(&w, a) {
                let id = id.expect("known native model");
                let d = aoww_core::sim::equipment_inventory::equipment_design_any(&w, id).unwrap();
                assert!(carrier_model_capable(&w, id));
                assert!(aircraft_design_profile(&w, id).is_some());
                *models.entry(d.name.clone()).or_insert(0u32) += n;
            }
        }
        assert_eq!(models, BTreeMap::from([("F4B".into(), 8), ("SBU Corsair".into(), 14), ("BM-2".into(), 8)]));
    }
    let initial = aoww_core::sim::world_day::checksum(&w);
    let mut fresh = aoww_core::sim::new_world(w.st.map.clone(), data, WarMode::None, 1.0);
    assert_eq!(aoww_core::sim::world_day::checksum(&fresh), initial);
    // The port's broad air region can round eight short-range planes to zero.
    // Select an actually reachable regional sortie with unchanged native planes/stats.
    let fighters: Vec<_> = w
        .air
        .wings
        .iter()
        .filter(|a| a.wing_type == AirWingType::Fighter && aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, a.id).is_some())
        .copied()
        .collect();
    let mut best: Option<(AirWing, u8, u32)> = None;
    let mut diagnostics = Vec::new();
    for mut order in fighters {
        order.mission = AirMission::AirSuperiority;
        let mut max_eff = 0;
        let mut block = None;
        for zone in 0..w.st.num_air_zones {
            order.target_zone = Some(zone as u16);
            let a = air_mission_base_assessment(&w, &order);
            max_eff = max_eff.max(a.efficiency);
            block = a.blocked;
            if a.sorties > 0
                && a.blocked.is_none()
                && air_fuel_available_micro(&w, &order) > 0
                && aoww_core::sim::air_training::air_mission_fuel(&w, &order, a.sorties).is_some_and(|f| f > 0.0)
                && best.as_ref().is_none_or(|(old, e, n)| {
                    (a.sorties, a.efficiency, std::cmp::Reverse(order.id), std::cmp::Reverse(zone as u16))
                        > (*n, *e, std::cmp::Reverse(old.id), std::cmp::Reverse(old.target_zone.unwrap()))
                })
            {
                best = Some((order, a.efficiency, a.sorties));
            }
        }
        diagnostics.push((
            order.id,
            max_eff,
            block,
            aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, order.id)
                .and_then(|s| aoww_core::sim::carrier_aircraft::carrier_location(&w, s)),
        ));
    }
    let (order, _, expected_sorties) = best.unwrap_or_else(|| panic!("no feasible native initial carrier fighter sortie: {diagnostics:?}"));
    let (wing, owner) = (order.id, order.owner);
    let ship = aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, wing).unwrap();
    for a in &mut w.air.wings {
        a.mission = AirMission::None;
        a.target_zone = None;
    }
    *w.air.wings.iter_mut().find(|a| a.id == wing).unwrap() = order;
    let fuel = w.pools.fuel[owner as usize];
    let available = air_fuel_available_micro(&w, &order);
    prepare_air_flights_day(&mut w);
    let paid = w.air.wing_flights.iter().find(|r| r.wing == wing && r.last_day == Some(w.day)).unwrap().clone();
    assert!(paid.sorties > 0 && paid.sorties <= expected_sorties, "{paid:?}");
    assert!(available > air_fuel_available_micro(&w, &order));
    assert_eq!(fuel - w.pools.fuel[owner as usize], paid.fuel_used);
    let file = aoww_core::testkit::TempSave::new("native-initial-carrier");
    aoww_core::sim::save_state::save_to(&w, &file).unwrap();
    aoww_core::sim::save_state::load_from(&mut fresh, &file).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&fresh), aoww_core::sim::world_day::checksum(&w));
    if let Ok(path) = std::env::var("AOWW_INITIAL_CARRIER_EVIDENCE") {
        let path = std::path::PathBuf::from(path).with_file_name("native-flight-receipt.json");
        std::fs::write(path,serde_json::to_vec_pretty(&serde_json::json!({"state":"PASS","owner":w.st.tags[owner as usize],"ship":ship,"wing":wing,"region":order.target_zone,"sorties":paid.sorties,"efficiency":paid.efficiency,"fuel_used":paid.fuel_used,"fuel_micro":available-air_fuel_available_micro(&w, &order),"full_restore_checksum":format!("{:016x}",aoww_core::sim::world_day::checksum(&w))})).unwrap()).unwrap();
    }
}

#[test]
fn initial_carrier_source_overcrowding_preserves_all_planes_and_uses_existing_physical_launch_limit() {
    let (mut w, mut data, ship) = fixture();
    w.pools.fighters[0] = 21;
    w.air.wings[0].count = 21;
    let row = &mut data.oob.carrier_air.get_mut(&w.st.tags[0]).unwrap()[0];
    row.count = 21;
    row.legacy_counts = [21, 0, 0, 0, 0];
    let report = initialize_historical_carrier_aircraft(&mut w, &data);
    assert!(report.pending.is_empty(), "{:?}", report.pending);
    assert_eq!(report.planes, 21);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_capacity(&w, ship), 20);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, ship), 21);
    assert_eq!(w.pools.fighters[0], 21);
    let a = w.air.wings.iter().find(|a| aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, a.id) == Some(ship)).unwrap();
    assert!((aircraft_base_crowding(&w, a) - 20.0 / 21.0).abs() < 1e-9);
}

#[test]
fn initial_carrier_foreign_creator_preserves_model_ownership_without_inventing_a_lease_origin() {
    use aoww_core::naval_ship_catalog::ShipRole;
    use aoww_core::naval_ship_runtime::ShipDraft;
    use aoww_core::naval_ship_runtime::ShipId;
    let (mut w, mut data, _) = fixture();
    let maker = w.st.tags[0].clone();
    let owner = w.st.tags[1].clone();
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 1).unwrap();
    Arc::make_mut(&mut w.st).naval_bases[port as usize] = 1;
    let ship = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 1,
            class: "carrier".into(),
            role: ShipRole::Capital,
            hull: "test_carrier".into(),
            variant: None,
            name: "Imported aircraft deck".into(),
            fleet: None,
            home_port: Some(port),
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.3,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.ships[1] += 1;
    let base = w.st.states.iter().position(|s| s.provinces.contains(&port)).unwrap() as u16;
    w.air.wings.clear();
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.pools.fighters[0] = 0;
    w.pools.fighters[1] = 8;
    let a = new_wing(&mut w, CountryId(1), base, AirWingType::Fighter, 8);
    w.air.wings.push(a);
    data.oob.carrier_air.clear();
    data.oob.carrier_air.insert(
        owner.clone(),
        vec![OobCarrierAircraft {
            ship: "Imported aircraft deck".into(),
            owner,
            creator: maker,
            equipment: "test_plane".into(),
            version_name: Some("Historic".into()),
            count: 8,
            legacy_counts: [8, 0, 0, 0, 0],
            ..Default::default()
        }],
    );
    let report = initialize_historical_carrier_aircraft(&mut w, &data);
    assert!(report.pending.is_empty(), "{:?}", report.pending);
    assert_eq!(report.planes, 8);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, ship), 8);
    let model = w.naval.carrier_air_wings.iter().find(|r| r.ship == Some(ship)).unwrap().models[0].model;
    assert!(w.equipment.equipment_designs[0].iter().any(|d| d.id == model));
    assert!(!w.equipment.equipment_designs[1].iter().any(|d| d.id == model));
    assert_eq!(w.pools.fighters[1], 8);
    assert!(w.air.air_service.aircraft_service.snapshot().origins.is_empty());
    assert!(w.commerce.equipment_market.production_licensing.imports.is_empty());
    assert!(aoww_core::sim::equipment_designs::design_production_kind(&w, aoww_types::CountryId(1), model).is_err());
    assert_eq!(w.naval.runtime.ship(ShipId(ship)).unwrap().owner, 1);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires all mounted native initial carrier manifests")]
fn native_initial_carrier_all_mounted_manifests_match_exact_creator_models_and_plane_counts() {
    let (w, data) = aoww_core::testkit::real_world(WarMode::None).expect("native sources required");
    let mut checked = 0;
    let mut evidence = Vec::new();
    for (owner, country) in data.countries.iter().enumerate() {
        let Some(rows) = data.oob.carrier_air.get(&country.tag) else {
            continue;
        };
        let mut expected = BTreeMap::<String, BTreeMap<(String, String, String), u64>>::new();
        for row in rows {
            assert_eq!(row.owner, country.tag, "explicit receiver for {}", row.ship);
            let name = row.version_name.clone().unwrap_or_else(|| format!("{} (historical base)", row.equipment));
            *expected.entry(row.ship.clone()).or_default().entry((row.creator.clone(), row.equipment.clone(), name)).or_default() +=
                row.count as u64;
        }
        for (name, expected) in expected {
            let ships: Vec<_> = w.naval.runtime.active_ships().filter(|s| s.owner == owner as u16 && s.name == name).collect();
            assert_eq!(ships.len(), 1, "{}/{} native carrier identity", country.tag, name);
            let ship = ships[0].id.0;
            let mut actual = BTreeMap::new();
            for a in w.air.wings.iter().filter(|a| aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, a.id) == Some(ship)) {
                for (id, n) in aircraft_wing_batches(&w, a) {
                    let id = id.expect("native initial model must be known");
                    let (creator, d) = w
                        .equipment
                        .equipment_designs
                        .iter()
                        .enumerate()
                        .find_map(|(c, ds)| ds.iter().find(|d| d.id == id).map(|d| (c, d)))
                        .unwrap();
                    *actual.entry((w.st.tags[creator].clone(), d.plan.equipment.clone(), d.name.clone())).or_insert(0u64) += n as u64;
                }
            }
            assert_eq!(actual, expected, "{}/{} full mounted initial manifest", country.tag, name);
            evidence.push(serde_json::json!({"owner":country.tag,"ship":name,"physical_ship":ship,"capacity":aoww_core::sim::carrier_aircraft::carrier_deck_capacity(&w, ship),"planes":actual.values().sum::<u64>(),"models":actual.iter().map(|((creator,equipment,name),n)|serde_json::json!({"creator":creator,"equipment":equipment,"name":name,"planes":n})).collect::<Vec<_>>()}));
            checked += 1;
        }
    }
    assert!(checked >= 3, "all native manifests must be checked, got {checked}");
    if let Ok(path) = std::env::var("AOWW_INITIAL_CARRIER_EVIDENCE") {
        let mut dlcs: Vec<_> = data.installed_dlcs.iter().cloned().collect();
        dlcs.sort();
        std::fs::write(path,serde_json::to_vec_pretty(&serde_json::json!({"state":"PASS","carriers":checked,"planes":evidence.iter().map(|r|r["planes"].as_u64().unwrap()).sum::<u64>(),"installed_dlcs":dlcs,"records":evidence})).unwrap()).unwrap();
    }
}

#[test]
fn initial_carrier_native_empty_markers_use_only_assembled_modules_and_include_inherited_engine_resources() {
    let (mut w, mut data, ship) = fixture();
    data.history[0].initial_equipment_variants = vec![script(
        "create_equipment_variant={name=Historic type=test_plane modules={fixed_main_weapon_slot=gun special_type_slot_1=empty}}",
    )];
    let report = initialize_historical_carrier_aircraft(&mut w, &data);
    assert!(report.pending.is_empty(), "{:?}", report.pending);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, ship), 8);
    let model = w.naval.carrier_air_wings[0].models[0].model;
    let d = aoww_core::sim::equipment_inventory::equipment_design_any(&w, model).unwrap();
    assert_eq!(d.plan.modules["engine_type_slot"], "engine_1");
    assert!(!d.plan.modules.values().any(|m| m == "empty"));
    assert!(aircraft_design_profiles_valid(&w));
}

#[test]
fn initial_carrier_historical_blueprint_flags_remain_source_owned_without_invented_retirement_or_technology() {
    let (mut w, mut data, ship) = fixture();
    data.history[0].initial_equipment_variants = vec![script(
        "create_equipment_variant={name=Historic type=test_plane obsolete=yes allow_without_tech=yes modules={fixed_main_weapon_slot=gun}}",
    )];
    w.research.researched[0].fill(false);
    let report = initialize_historical_carrier_aircraft(&mut w, &data);
    assert!(report.pending.is_empty(), "{:?}", report.pending);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, ship), 8);
    let id = w.naval.carrier_air_wings[0].models[0].model;
    let d = aoww_core::sim::equipment_inventory::equipment_design_any(&w, id).unwrap();
    assert!(d.obsolete && d.allow_without_tech && d.ready);
    assert!(!d.retired);
    assert!(w.research.researched[0].iter().all(|v| !*v));
}

fn land_fixture() -> (World, aoww_core::game_data::GameData, u32) {
    let (w, mut data, _) = fixture();
    data.oob.carrier_air.clear();
    let state = w.st.states[w.air.wings[0].base_state as usize].id;
    let tag = w.st.tags[0].clone();
    data.oob.land_air.insert(
        tag.clone(),
        vec![aoww_core::history_oob::carriers::OobLandAircraft {
            state,
            aircraft: OobCarrierAircraft {
                source_stem: "land-fixture".into(),
                equipment: "test_plane".into(),
                owner: tag.clone(),
                creator: tag,
                version_name: Some("Historic".into()),
                count: 8,
                legacy_counts: [8, 0, 0, 0, 0],
                ..Default::default()
            },
        }],
    );
    (w, data, state)
}
#[test]
fn initial_land_exact_state_model_duplicate_rows_conserve_inventory_and_fresh_save() {
    let (mut w, mut data, state) = land_fixture();
    let tag = w.st.tags[0].clone();
    let rows = data.oob.land_air.get_mut(&tag).unwrap();
    rows[0].aircraft.count = 3;
    rows[0].aircraft.legacy_counts = [3, 0, 0, 0, 0];
    let mut r = rows[0].clone();
    r.aircraft.count = 5;
    r.aircraft.legacy_counts = [5, 0, 0, 0, 0];
    rows.push(r);
    let mut fresh = w.clone();
    let (fuel, xp) = (w.pools.fuel.clone(), w.air.experience.clone());
    let report = initialize_historical_carrier_aircraft(&mut w, &data);
    assert!(report.pending.is_empty(), "{:?}", report.pending);
    assert_eq!((report.carriers, report.planes, report.land_bases, report.land_planes), (0, 0, 1, 8));
    assert_eq!(w.pools.fighters[0], 8);
    assert_eq!(w.air.wings.len(), 2);
    assert_eq!(w.air.wings.iter().map(|a| a.count).collect::<Vec<_>>(), vec![3, 5]);
    let wing = w.air.wings[0];
    assert_eq!(w.st.states[wing.base_state as usize].id, state);
    assert_eq!(wing.mission, AirMission::None);
    let batches = aircraft_wing_batches(&w, &wing);
    assert_eq!(batches.len(), 1);
    let model = batches[0].0.unwrap();
    assert_eq!(batches[0].1, 3);
    assert_eq!(aircraft_wing_batches(&w, &w.air.wings[1]), vec![(Some(model), 5)]);
    assert_eq!(aoww_core::sim::equipment_inventory::equipment_design_any(&w, model).unwrap().name, "Historic");
    assert!(w.naval.carrier_air_wings.is_empty());
    assert_eq!((w.pools.fuel.clone(), w.air.experience.clone()), (fuel, xp));
    let file = aoww_core::testkit::TempSave::new("land-air");
    aoww_core::sim::save_state::save_to(&w, &file).unwrap();
    aoww_core::sim::save_state::load_from(&mut fresh, &file).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&fresh), aoww_core::sim::world_day::checksum(&w));
    let hash = aoww_core::sim::world_day::checksum(&w);
    initialize_historical_carrier_aircraft(&mut w, &data);
    assert_eq!(hash, aoww_core::sim::world_day::checksum(&w));
}
#[test]
fn initial_land_bad_state_owner_model_or_unknown_fields_keep_whole_source_group_atomic() {
    for mode in 0..4 {
        let (mut w, mut data, _) = land_fixture();
        let tag = w.st.tags[0].clone();
        let row = &mut data.oob.land_air.get_mut(&tag).unwrap()[0];
        match mode {
            0 => row.state = u32::MAX,
            1 => row.aircraft.owner = w.st.tags[1].clone(),
            2 => row.aircraft.version_name = Some("Missing".into()),
            _ => row.aircraft.unresolved.push("unknown".into()),
        };
        let hash = aoww_core::sim::world_day::checksum(&w);
        let report = initialize_historical_carrier_aircraft(&mut w, &data);
        assert_eq!(report.land_planes, 0);
        assert!(!report.pending.is_empty());
        assert_eq!(aoww_core::sim::world_day::checksum(&w), hash);
    }
}
#[test]
fn initial_land_and_carrier_sources_share_one_physical_intake_without_double_counting() {
    let (mut w, mut data, state) = land_fixture();
    let tag = w.st.tags[0].clone();
    let row = data.oob.land_air[&tag][0].aircraft.clone();
    let mut deck = row.clone();
    deck.ship = "Test carrier".into();
    data.oob.carrier_air.insert(tag, vec![deck]);
    w.pools.fighters[0] = 16;
    w.air.wings[0].count = 16;
    let report = initialize_historical_carrier_aircraft(&mut w, &data);
    assert!(report.pending.is_empty(), "{:?}", report.pending);
    assert_eq!((report.carriers, report.planes, report.land_bases, report.land_planes), (1, 8, 1, 8));
    assert_eq!(w.pools.fighters[0], 16);
    assert_eq!(w.air.wings.iter().map(|a| a.count).sum::<u32>(), 16);
    assert_eq!(
        w.air
            .wings
            .iter()
            .filter(|a| aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, a.id).is_none())
            .map(|a| a.count)
            .sum::<u32>(),
        8
    );
    assert!(
        w.air
            .wings
            .iter()
            .filter(|a| aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, a.id).is_none())
            .all(|a| w.st.states[a.base_state as usize].id == state)
    );
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native land OOB and exact aircraft variant sources")]
fn native_initial_land_aircraft_all_state_model_creator_counts_match_source_and_full_restore() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("native sources required");
    let mut expected = BTreeMap::<(u16, u32, u16, String, String), u32>::new();
    for c in &data.countries {
        let owner = data.tag(&c.tag).unwrap();
        if w.alive[owner as usize]
            && let Some(rows) = data.oob.land_air.get(&c.tag)
        {
            for r in rows {
                let creator = data.tag(&r.aircraft.creator).unwrap();
                let name = r.aircraft.version_name.clone().unwrap_or_else(|| format!("{} (historical base)", r.aircraft.equipment));
                *expected.entry((owner, r.state, creator, r.aircraft.equipment.clone(), name)).or_default() += r.aircraft.count;
            }
        }
    }
    let mut actual = BTreeMap::new();
    for wing in w.air.wings.iter().filter(|a| aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, a.id).is_none()) {
        for (id, n) in aircraft_wing_batches(&w, wing) {
            if let Some(id) = id {
                let d = aoww_core::sim::equipment_inventory::equipment_design_any(&w, id).unwrap();
                *actual
                    .entry((
                        wing.owner,
                        w.st.states[wing.base_state as usize].id,
                        w.equipment.equipment_designs.iter().position(|ds| ds.iter().any(|model| model.id == id)).unwrap() as u16,
                        d.plan.equipment.clone(),
                        d.name.clone(),
                    ))
                    .or_insert(0u32) += n;
            }
        }
    }
    let missing: Vec<_> = expected.iter().filter(|(k, n)| actual.get(*k) != Some(*n)).collect();
    assert!(missing.is_empty(), "native state/model/count mismatches: {missing:?}");
    assert_eq!(actual, expected);
    let mut fresh = aoww_core::sim::new_world(w.st.map.clone(), data, WarMode::None, 1.0);
    assert_eq!(aoww_core::sim::world_day::checksum(&fresh), aoww_core::sim::world_day::checksum(&w));
    let file = aoww_core::testkit::TempSave::new("land-air");
    aoww_core::sim::save_state::save_to(&w, &file).unwrap();
    aoww_core::sim::save_state::load_from(&mut fresh, &file).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&fresh), aoww_core::sim::world_day::checksum(&w));
    // A tactical bomber is ground-support (CAS) inventory and flies its
    // source-declared CAS mission through model-aware support.
    let owner = data.tag("USA").unwrap();
    let index = w
        .air
        .wings
        .iter()
        .position(|a| {
            a.owner == owner
                && aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, a.id).is_none()
                && aircraft_wing_batches(&w, a).iter().any(|(id, _)| {
                    id.is_some_and(|id| aoww_core::sim::equipment_inventory::equipment_design_any(&w, id).is_some_and(|d| d.name == "B-6A"))
                })
        })
        .unwrap();
    assert_eq!(w.air.wings[index].wing_type, AirWingType::CAS);
    let province = w.st.states[w.air.wings[index].base_state as usize].capital as usize;
    w.air.wings[index].mission = AirMission::CloseAirSupport;
    w.air.wings[index].target_zone = Some(w.st.prov_air_zone[province]);
    w.air.wings[index].mission_efficiency = 100;
    assert_eq!(aoww_core::sim::aircraft_designs::aircraft_wing_mission_supported(&w, &w.air.wings[index]), Some(true));
    let support = aircraft_ground_support_daylight(&w, CountryId(owner), province);
    assert!(support.0 > 0.0 && support.1 > 0.0, "{support:?}");
    w = fresh;
    if let Ok(path) = std::env::var("AOWW_INITIAL_LAND_AIR_EVIDENCE") {
        std::fs::write(path,serde_json::to_vec_pretty(&serde_json::json!({"state":"PASS","groups":expected.len(),"planes":expected.values().map(|&n|n as u64).sum::<u64>(),"full_restore_checksum":format!("{:016x}",aoww_core::sim::world_day::checksum(&w))})).unwrap()).unwrap();
    }
}

#[test]
fn initial_land_explicit_foreign_base_preserves_location_without_inventing_access() {
    let (mut w, data, state) = land_fixture();
    let base = w.air.wings[0].base_state as usize;
    let capital = w.st.states[base].capital as usize;
    w.controller[capital] = aoww_types::CountryId(1);
    w.state_owner[base] = aoww_types::CountryId(1);
    assert!(!is_air_base_of(&w, base, CountryId(0)));
    let report = initialize_historical_carrier_aircraft(&mut w, &data);
    assert!(report.pending.is_empty(), "{:?}", report.pending);
    assert_eq!(report.land_planes, 8);
    let wing = w.air.wings.iter().find(|a| a.owner == 0).unwrap();
    assert_eq!(w.st.states[wing.base_state as usize].id, state);
    assert!(!aircraft_base_available(&w, wing));
    assert!(w.diplomacy.military_access.is_empty());
}
#[test]
fn initial_land_inactive_country_does_not_spawn_its_future_oob() {
    let (mut w, data, _) = land_fixture();
    w.alive[0] = false;
    let before = aoww_core::sim::world_day::checksum(&w);
    let report = initialize_historical_carrier_aircraft(&mut w, &data);
    assert_eq!(report.land_planes, 0);
    assert!(w.air.air_service.aircraft_service.snapshot().wings.is_empty());
    assert_eq!(before, aoww_core::sim::world_day::checksum(&w));
}

#[test]
fn initial_named_oversized_source_preserves_planes_and_reports_unverified_name_grouping() {
    let (mut w, mut data, _) = fixture();
    let count = w.st.defines.wing_size.max(1) as u32 + 1;
    w.pools.fighters[0] = count as i32;
    w.air.wings[0].count = count;
    let row = &mut data.oob.carrier_air.get_mut(&w.st.tags[0]).unwrap()[0];
    row.count = count;
    row.legacy_counts = [count, 0, 0, 0, 0];
    row.wing_name = Some("Oversized source name".into());
    let report = initialize_historical_carrier_aircraft(&mut w, &data);
    assert_eq!(report.planes, count as u64);
    assert_eq!(report.carriers, 1);
    assert_eq!(w.air.wings.iter().map(|a| a.count).sum::<u32>(), count);
    assert_eq!(w.air.wings.len(), 2);
    assert!(w.air.wing_names.is_empty());
    assert!(report.pending.iter().any(|s| s.contains("oversized")));
}
