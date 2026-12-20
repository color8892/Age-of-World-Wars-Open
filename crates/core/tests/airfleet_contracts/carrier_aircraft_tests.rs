use aoww_core::testkit::carrier::*;
// Deferred physical carrier, conservation and save witnesses for the combined test run.
use aoww_core::map::ProvKind;
use aoww_core::naval_ship_catalog::ShipRole;
use aoww_core::naval_ship_runtime::ShipDraft;
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::naval_ship_runtime::ShipRuntime;
use aoww_core::save::Bin;
use aoww_core::save::Header;
use aoww_core::sim::AirWingType;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::NONE;
use aoww_core::sim::NavalMission;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::carrier_aircraft;
use aoww_core::sim::carrier_aircraft::carrier_reinforcement_blocked;
use aoww_core::sim::carrier_aircraft::land_carrier_air_wing;
use aoww_core::testkit::scenarios::advance_naval_navigation;
use aoww_core::testkit::scenarios::aircraft_base_available;
use aoww_core::testkit::scenarios::aircraft_base_location;
use aoww_core::testkit::scenarios::prepare_air_flights_day;
use aoww_core::testkit::scenarios::reconcile_carrier_air_wings;
use aoww_core::testkit::scenarios::reinforce_wings_and_fleets;
use aoww_core::testkit::scenarios::schedule_nuclear_strike;
use aoww_core::testkit::scenarios::start_civil_war;
use aoww_core::testkit::scenarios::state_carrier_air_wings;
use aoww_core::testkit::scenarios::tick_nuclear_strikes;
use aoww_core::testkit::steps::assign_aircraft_models;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_core::testkit::steps::new_wing;
use aoww_core::testkit::steps::synchronize_aircraft_service;
use aoww_sim_naval_air::naval_navigation::naval_order_zone;
use std::collections::BTreeMap;
use std::sync::Arc;

fn encode(w: &mut World) -> Result<Vec<u8>, String> {
    let mut b = Bin::writer();
    b.header(&mut Header::default());
    state_carrier_air_wings(w, &mut b);
    b.written().map_err(String::from)
}

#[test]
fn carrier_embarkation_preserves_every_plane_and_uses_physical_deck_capacity() {
    let (mut w, id, model, ship) = fixture();
    aoww_core::assert_world_unchanged!(w, {
        assert!(aoww_core::sim::carrier_aircraft::carrier_embark_check(&w, CountryId(0), id, ship).is_ok());
    });
    aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), id, ship).unwrap();
    assert_eq!(
        (
            w.pools.fighters[0],
            aoww_core::sim::carrier_aircraft::carrier_deck_capacity(&w, ship),
            aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, ship)
        ),
        (10, 20, 10)
    );
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(id).unwrap().batch_of(Some(model)), Some(10));
    aoww_core::testkit::assert_world_unchanged!(
        w,
        aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), id, ship).unwrap()
    );
}
#[test]
fn carrier_orders_reject_anonymous_wrong_owner_capacity_and_unreachable_transfers_atomically() {
    let (mut w, id, model, ship) = fixture();
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(1), id, ship).is_err());
    assert!(aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), id, u64::MAX).is_err());
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).carrier_size_increment = 1;
    assert!(
        aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), id, ship).unwrap_err().to_string().contains("capacity")
    );
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).carrier_size_increment = 10;
    w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == model).unwrap().plan.stats.insert("air_range".into(), 0.0);
    assert!(aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), id, ship).unwrap_err().to_string().contains("range"));
    let (mut anonymous, id, _, ship) = fixture();
    let count = anonymous.air.wings[0].count;
    anonymous.air.air_service.aircraft_service = aoww_core::aircraft_service_runtime::AircraftServiceLedger::default();
    assert!(
        aoww_core::sim::carrier_aircraft::embark_air_wing(&mut anonymous, CountryId(0), id, ship)
            .unwrap_err()
            .to_string()
            .contains("identified")
    );
    assert_eq!(anonymous.air.wings[0].count, count);
}
#[test]
fn carrier_base_follows_fleet_and_grounded_home_state_does_not_disable_it() {
    let (mut w, id, _, ship) = fixture();
    aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), id, ship).unwrap();
    let port = w.naval.runtime.ship(ShipId(ship)).unwrap().home_port.unwrap();
    let fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[ship]).unwrap();
    let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap();
    f.mission = NavalMission::Patrol;
    f.target_zone = Some(0);
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 0);
    advance_naval_navigation(&mut w, 0);
    advance_naval_navigation(&mut w, 24);
    assert_eq!(naval_order_zone(&w, w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap()), Some(0));
    // Embarking is a region change; this witness checks a settled deck wing.
    w.air.wings.iter_mut().find(|w| w.id == id).unwrap().days_in_zone = 90;
    let wing = *w.air.wings.iter().find(|w| w.id == id).unwrap();
    w.buildings.state_air_base[wing.base_state as usize] = 0;
    let base = aircraft_base_location(&w, &wing).unwrap();
    assert_eq!(w.st.map.defs[base.province as usize].kind, ProvKind::Sea);
    assert!(aircraft_base_available(&w, &wing));
    assert!(aoww_core::sim::air_operations::air_mission_assessment(&w, &wing).sorties > 0);
    let fuel = w.pools.fuel[0];
    prepare_air_flights_day(&mut w);
    assert!(w.pools.fuel[0] < fuel);
    let hash = aoww_core::sim::world_day::checksum(&w);
    prepare_air_flights_day(&mut w);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), hash);
}
#[test]
fn carrier_losses_refill_only_matching_named_stock_after_original_transfer_embargo() {
    let (mut w, id, model, ship) = fixture();
    aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), id, ship).unwrap();
    w.air.air_service.aircraft_service.apply_losses(0, id, &[(Some(model), 3)]).unwrap();
    w.air.wings[0].count -= 3;
    w.pools.fighters[0] -= 3;
    change_named_aircraft_stock(&mut w, CountryId(0), model, EquipmentType::Fighter, 5).unwrap();
    reinforce_wings_and_fleets(&mut w);
    assert_eq!(w.air.wings[0].count, 7);
    w.day = 1;
    reinforce_wings_and_fleets(&mut w);
    assert_eq!(w.air.wings[0].count, 7);
    w.day = 2;
    reinforce_wings_and_fleets(&mut w);
    assert_eq!(w.air.wings[0].count, 10);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, model), 2);
    assert_eq!(w.pools.fighters[0], 12);
    aoww_core::testkit::assert_world_unchanged!(w, reinforce_wings_and_fleets(&mut w));
}
#[test]
fn land_and_carrier_reinforcement_cannot_spend_the_same_named_reserve_twice() {
    let (mut w, id, model, ship) = fixture();
    aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), id, ship).unwrap();
    change_named_aircraft_stock(&mut w, CountryId(0), model, EquipmentType::Fighter, 40).unwrap();
    let base = w.air.wings[0].base_state;
    let land = new_wing(&mut w, CountryId(0), base, AirWingType::Fighter, 40);
    let land_id = land.id;
    w.air.wings.push(land);
    assign_aircraft_models(&mut w, CountryId(0), land_id, &[(Some(model), 40)]).unwrap();
    w.air.air_service.aircraft_service.apply_losses(0, id, &[(Some(model), 3)]).unwrap();
    w.air.wings.iter_mut().find(|w| w.id == id).unwrap().count -= 3;
    w.pools.fighters[0] -= 3;
    change_named_aircraft_stock(&mut w, CountryId(0), model, EquipmentType::Fighter, 5).unwrap();
    w.day = 2;
    reinforce_wings_and_fleets(&mut w);
    assert_eq!(w.air.wings.iter().find(|w| w.id == land_id).unwrap().count, 45);
    assert_eq!(w.air.wings.iter().find(|w| w.id == id).unwrap().count, 7);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, model), 0);
    assert_eq!(w.air.wings.iter().map(|w| w.count).sum::<u32>(), w.pools.fighters[0] as u32);
    assert!(synchronize_aircraft_service(&mut w).is_ok());
}

#[test]
fn carrier_sinking_destroys_deck_aircraft_and_cannot_refund_them() {
    let (mut w, id, model, ship) = fixture();
    aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), id, ship).unwrap();
    w.naval.runtime.apply_combat_outcomes(&[(ShipId(ship), 0.0)], w.day).unwrap();
    reconcile_carrier_air_wings(&mut w);
    assert_eq!(w.pools.fighters[0], 0);
    assert!(!w.air.wings.iter().any(|w| w.id == id));
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, model), 0);
    assert!(w.naval.carrier_air_wings.is_empty());
    let hash = aoww_core::sim::world_day::checksum(&w);
    reconcile_carrier_air_wings(&mut w);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), hash);
}
#[test]
fn civil_war_never_splits_deck_planes_into_phantom_rebel_stock() {
    for navy in [0, 1] {
        let (mut w, id, model, ship) = fixture();
        aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), id, ship).unwrap();
        Arc::make_mut(&mut w.st).tags[1] = "D01".into();
        w.controller.iter_mut().filter(|p| **p == 1).for_each(|p| *p = aoww_types::CountryId(0));
        w.state_owner.iter_mut().filter(|p| **p == 1).for_each(|p| *p = aoww_types::CountryId(0));
        w.occupation.state_compliance_owner.iter_mut().filter(|p| **p == 1).for_each(|p| *p = 0);
        w.divisions.retain(|d| d.owner == 0);
        w.army_command.armies.retain(|a| a.owner == 0);
        w.alive[1] = false;
        w.capital[1] = aoww_types::ProvinceId(u32::MAX);
        w.countries.dynamic_original[1] = NONE;
        let port = w.naval.runtime.ship(ShipId(ship)).unwrap().home_port.unwrap();
        let state = w.st.states.iter().find(|s| !s.provinces.contains(&port)).unwrap().id;
        let text = format!("ideology = communism size = 0.5 air_ratio = 0.5 navy_ratio = {navy} states = {{ {state} }}");
        let params = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(&text).0, &Default::default());
        let rebel = start_civil_war(&mut w, 0, &params).unwrap();
        assert_eq!(rebel, 1);
        assert!(w.pools.fighters.iter().all(|n| *n >= 0));
        if navy == 1 {
            // Engine rule docs/air.md#carrier-transfer: the deck wing follows its
            // carrier to the rebels; no plane is duplicated into rebel stock.
            assert_eq!((w.pools.fighters[0], w.pools.fighters[1]), (0, 10));
            assert_eq!(w.air.wings.iter().find(|w| w.id == id).map(|w| (w.owner, w.count)), Some((1, 10)));
            assert_eq!(w.air.air_service.aircraft_service.named_stock(1, model), 0);
            assert!(synchronize_aircraft_service(&mut w).is_ok());
        } else {
            assert_eq!(w.pools.fighters[1], 0);
            assert_eq!(w.pools.fighters[0], 10);
            assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, ship), 10);
            assert!(synchronize_aircraft_service(&mut w).is_ok());
        }
    }
}

#[test]
fn land_airport_nuclear_blast_does_not_destroy_aircraft_embarked_on_a_carrier() {
    let (mut w, id, model, ship) = fixture();
    aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), id, ship).unwrap();
    let base = w.air.wings[0].base_state;
    let airport = aoww_core::sim::raids::setup::air_base_location(&w, base as usize).unwrap().province;
    schedule_nuclear_strike(&mut w, 0, airport, 1, false).unwrap();
    let _ = tick_nuclear_strikes(&mut w, 2);
    assert_eq!(w.air.wings.iter().find(|w| w.id == id).unwrap().count, 10);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(id).unwrap().batch_of(Some(model)), Some(10));
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, ship), 10);
}
#[test]
fn landing_at_the_retained_home_base_releases_the_deck_and_keeps_reinforcement_embargo() {
    let (mut w, id, _, ship) = fixture();
    let base = w.air.wings[0].base_state;
    aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), id, ship).unwrap();
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::RebaseAirWing { owner: CountryId(0), wing_id: id, new_base_state: base }),
    );
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, id), None);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_deck_planes(&w, ship), 0);
    assert!(carrier_reinforcement_blocked(&w, id));
    w.day = 2;
    reconcile_carrier_air_wings(&mut w);
    assert!(!carrier_reinforcement_blocked(&w, id));
}

fn assert_assignment_codec_boundary(w: &World, valid: bool, label: &str) {
    let mut candidate = w.clone();
    let written = encode(&mut candidate);
    assert_eq!(written.is_ok(), valid, "writer: {label}");
    // Encode only the public record layout, so malformed records reach the reader's validator.
    let mut raw = Bin::writer();
    raw.header(&mut Header::default());
    raw.vec(&mut w.naval.carrier_air_wings.clone());
    let bytes = raw.written().unwrap();
    if valid {
        assert_eq!(written.unwrap(), bytes, "accepted layout: {label}");
    } else {
        assert!(written.unwrap_err().contains("invalid carrier aircraft assignments"), "writer error: {label}");
    }
    let mut restored = w.clone();
    restored.naval.carrier_air_wings.clear();
    let mut reader = Bin::reader(bytes);
    reader.header(&mut Header::default());
    state_carrier_air_wings(&mut restored, &mut reader);
    let read = reader.done();
    assert_eq!(read.is_ok(), valid, "reader: {label}");
    if !valid {
        assert!(read.unwrap_err().to_string().contains("invalid carrier aircraft assignments"), "reader error: {label}");
    }
    if valid {
        assert_eq!(restored.naval.carrier_air_wings, w.naval.carrier_air_wings, "records: {label}");
    }
}

#[test]
fn carrier_landed_manifest_codec_validates_models_without_requiring_a_live_deck() {
    let (mut w, id, model, ship) = fixture();
    aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), id, ship).unwrap();
    let (second, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(
        &mut w,
        CountryId(0),
        "test_plane",
        "Second deck fighter",
        &BTreeMap::from([("fixed_main_weapon_slot".into(), "gun".into())]),
    )
    .unwrap();
    assert!(model < second);
    w.naval.carrier_air_wings[0].ship = None;
    w.naval.runtime = ShipRuntime::default();
    w.air.air_service.aircraft_service = Default::default();
    // A landed transfer record retains its target manifest even without named held aircraft or a ship.
    assert_assignment_codec_boundary(&w, true, "landed target manifest");
    let mut missing_wing = w.clone();
    missing_wing.naval.carrier_air_wings[0].wing = u32::MAX;
    assert_assignment_codec_boundary(&missing_wing, false, "missing wing");
    let mut duplicate_assignment = w.clone();
    duplicate_assignment.naval.carrier_air_wings.push(w.naval.carrier_air_wings[0].clone());
    assert_assignment_codec_boundary(&duplicate_assignment, false, "duplicate wing assignment");
    let batch = |model, count| carrier_aircraft::CarrierTargetBatch { model, count };
    for (label, models) in [
        ("empty", vec![]),
        ("zero count", vec![batch(model, 0)]),
        ("duplicate", vec![batch(model, 1), batch(model, 1)]),
        ("descending", vec![batch(second, 1), batch(model, 1)]),
        ("total overflow", vec![batch(model, u32::MAX), batch(second, 1)]),
        ("unknown model", vec![batch(u32::MAX, 1)]),
    ] {
        let mut bad = w.clone();
        bad.naval.carrier_air_wings[0].models = models;
        assert_assignment_codec_boundary(&bad, false, label);
    }
    let mut wrong_role = w.clone();
    wrong_role.equipment.equipment_designs[0].iter_mut().find(|d| d.id == model).unwrap().kind = Some(EquipmentType::Cas);
    assert_assignment_codec_boundary(&wrong_role, false, "wrong wing equipment role");
    let mut land_only = w.clone();
    Arc::make_mut(&mut Arc::make_mut(&mut land_only.st).aircraft_catalog)
        .as_mut()
        .unwrap()
        .airframes
        .get_mut("test_frame")
        .unwrap()
        .stats
        .insert("carrier_capable".into(), "no".into());
    assert_assignment_codec_boundary(&land_only, false, "non-carrier model");
}

#[test]
fn carrier_live_deck_codec_rejects_physical_manifest_and_ship_identity_mismatches() {
    let (mut w, id, _, ship) = fixture();
    aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), id, ship).unwrap();
    assert_assignment_codec_boundary(&w, true, "physical deck");
    for label in
        ["manifest below held count", "anonymous physical aircraft", "missing ship", "foreign ship", "sunk ship", "non-carrier hull"]
    {
        let mut bad = w.clone();
        match label {
            "manifest below held count" => bad.naval.carrier_air_wings[0].models[0].count = 9,
            "anonymous physical aircraft" => bad.air.air_service.aircraft_service = Default::default(),
            "missing ship" => bad.naval.carrier_air_wings[0].ship = Some(u64::MAX),
            "foreign ship" => {
                let port = bad.naval.runtime.ship(ShipId(ship)).unwrap().home_port;
                let foreign = bad
                    .naval
                    .runtime
                    .register(ShipDraft {
                        owner: 1,
                        class: "carrier".into(),
                        role: ShipRole::Capital,
                        hull: "test_carrier".into(),
                        variant: None,
                        name: "Foreign carrier".into(),
                        fleet: None,
                        home_port: port,
                        hp: 100.0,
                        hp_max: 100.0,
                        experience: 0.3,
                        pride: false,
                    })
                    .unwrap();
                bad.naval.carrier_air_wings[0].ship = Some(foreign.0);
            }
            "sunk ship" => {
                bad.naval.runtime.apply_combat_outcomes(&[(ShipId(ship), 0.0)], bad.day).unwrap();
            }
            "non-carrier hull" => {
                Arc::make_mut(&mut Arc::make_mut(&mut bad.st).naval_catalog).hulls.get_mut("test_carrier").unwrap().ship_kind =
                    Some("destroyer".into())
            }
            _ => unreachable!(),
        }
        assert_assignment_codec_boundary(&bad, false, label);
    }
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires original carrier aircraft and deck rules")]
fn native_carrier_flags_deck_transfer_accidents_and_naval_bomber_roles_are_loaded() {
    let Some((w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    assert_eq!(
        (
            w.st.defines.carrier_size_increment,
            w.st.defines.carrier_sortie_efficiency,
            w.st.defines.carrier_accident_mult,
            w.st.defines.carrier_transfer_reinforce_hours
        ),
        (10, 0.5, 1.5, 48)
    );
    let cat = aoww_core::sim::aircraft_designs::aircraft_catalog(&w).unwrap();
    for frame in ["cv_fighter_equipment_0", "cv_nav_bomber_equipment_1", "cv_small_plane_airframe_1"] {
        assert_eq!(cat.resolve_airframe(frame).unwrap().stats.get("carrier_capable").map(String::as_str), Some("yes"));
    }
    assert_eq!(data.equipment.kind_of("cv_nav_bomber_equipment_1"), Some(EquipmentType::Cas));
    assert!(cat.mission_capabilities("cv_nav_bomber_equipment_1", &Default::default()).unwrap().iter().any(|m| m == "naval_bomber"));
}

#[test]
fn carrier_deck_to_deck_embark_preserves_original_land_transfer_deadline() {
    let (mut w, wing, _, mother) = fixture();
    aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), wing, mother).unwrap();
    let hull = w.naval.runtime.ship(ShipId(mother)).unwrap().clone();
    let alternate = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: hull.class,
            role: hull.role,
            hull: hull.hull,
            variant: hull.variant,
            name: "Transfer deck".into(),
            fleet: None,
            home_port: hull.home_port,
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.ships[0] += 1;
    w.event_queue.script_military_hour = Some(60);
    w.day = 2;
    let deadline = w.naval.carrier_air_wings.iter().find(|b| b.wing == wing).unwrap().reinforce_after;
    aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), wing, alternate).unwrap();
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, wing), Some(alternate));
    assert_eq!(w.naval.carrier_air_wings.iter().find(|b| b.wing == wing).unwrap().reinforce_after, deadline);
    aoww_core::testkit::assert_world_unchanged!(
        w,
        aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), wing, alternate).unwrap()
    );
    land_carrier_air_wing(&mut w, wing);
    assert_eq!(
        w.naval.carrier_air_wings.iter().find(|b| b.wing == wing).unwrap().reinforce_after,
        60 + w.st.defines.carrier_transfer_reinforce_hours as u64
    );
    w.event_queue.script_military_hour = Some(61);
    aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), wing, mother).unwrap();
    assert_eq!(
        w.naval.carrier_air_wings.iter().find(|b| b.wing == wing).unwrap().reinforce_after,
        61 + w.st.defines.carrier_transfer_reinforce_hours as u64
    );
}
