//! Deferred v158 real origin, physical return and conservation witnesses.
use aoww_core::naval_ship_catalog::HullDef;
use aoww_core::naval_ship_catalog::ShipRole;
use aoww_core::naval_ship_runtime::ShipDraft;
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::save::Bin;
use aoww_core::save::Header;
use aoww_core::sim::CountryId;
use aoww_core::sim::World;
use aoww_core::sim::raid_origins::raid_ship_busy;
use aoww_core::sim::raids::RaidUnit;
use aoww_core::testkit::raid::coastal_raid;
use aoww_core::testkit::raid::complete_return;
use aoww_core::testkit::raid::prepare_raid;
use aoww_core::testkit::raid::world;
use aoww_core::testkit::scenarios::aircraft_base_location;
use aoww_core::testkit::scenarios::is_air_base_of;
use aoww_core::testkit::scenarios::reconcile_carrier_air_wings;
use aoww_core::testkit::scenarios::sink_convoys;
use aoww_sim_intel::raid_origins::carrier_raid_airborne_count;
use aoww_sim_intel::raid_returns::has_due_raid;
use std::collections::BTreeMap;
use std::sync::Arc;

pub(super) fn carrier_world() -> (World, RaidUnit, u32, u64) {
    aoww_core::testkit::carrier_raid_world()
}
fn at_hour(w: &mut World, hour: u64) {
    w.day = hour.div_ceil(24) as u32;
    w.event_queue.script_military_hour = Some(hour);
    aoww_core::testkit::scenarios::tick_raid_travel(w, hour);
}
fn arrive(w: &mut World, id: u32) -> u64 {
    let r = w.war.conflicts.active_raids.iter().find(|r| r.id == id).unwrap();
    let due = r.travel_hour + r.remaining_hours as u64;
    at_hour(w, due);
    due
}
fn encode(w: &mut World) -> Result<Vec<u8>, String> {
    let mut b = Bin::writer();
    b.header(&mut Header::default());
    aoww_core::testkit::scenarios::state_raids(w, &mut b);
    b.written().map_err(String::from)
}
fn restore(w: &World, bytes: Vec<u8>) -> World {
    let mut back = w.clone();
    back.war.conflicts.active_raids.clear();
    back.war.conflicts.raid_history.clear();
    let mut b = Bin::reader(bytes);
    b.header(&mut Header::default());
    aoww_core::testkit::scenarios::state_raids(&mut back, &mut b);
    b.done().unwrap();
    back
}

#[test]
fn carrier_candidates_bind_real_hull_and_query_reservation_is_read_only() {
    let (mut w, unit, target, ship) = carrier_world();
    let before = aoww_core::testkit::world_bytes(&w);
    for id in [w.naval.runtime.next_ship_id(), u64::MAX] {
        assert!(aoww_core::sim::raid_origins::create_ship_raid(&mut w, 0, 0, target, id, unit, 0).is_err());
    }
    assert!(aoww_core::sim::raid_origins::create_ship_raid(&mut w, 1, 0, target, ship, unit, 0).is_err());
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    aoww_core::sim::raid_origins::create_ship_raid(&mut w, 0, 0, target, ship, unit, 0).unwrap();
    assert_eq!(w.war.conflicts.active_raids[0].origin_ship, Some(ship));
    assert!(raid_ship_busy(&w, ship));
    assert_eq!(carrier_raid_airborne_count(&w, unit.id), 0);
}
#[test]
fn carrier_extra_planes_require_a_real_embarked_cargo_path() {
    let (mut w, unit, target, ship) = carrier_world();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).raids).types[0].additional_equipment.insert("fighter_equipment".into(), 1);
    aoww_core::assert_world_unchanged!(w, {
        assert!(
            aoww_core::sim::raid_origins::create_ship_raid(&mut w, 0, 0, target, ship, unit, 0)
                .unwrap_err()
                .contains("actual embarked source")
        );
    });
}
#[test]
fn carrier_loss_before_takeoff_rejects_launch_atomically() {
    let (mut w, unit, target, ship) = carrier_world();
    let id = aoww_core::sim::raid_origins::create_ship_raid(&mut w, 0, 0, target, ship, unit, 0).unwrap();
    prepare_raid(&mut w, id);
    w.naval.runtime.set_dockyard_unavailable(0, ShipId(ship), true).unwrap();
    aoww_core::assert_world_unchanged!(w, {
        assert!(aoww_core::sim::raids::execution::launch_raid(&mut w, 0, id).unwrap_err().contains("unavailable"));
    });
    assert_eq!(carrier_raid_airborne_count(&w, unit.id), 0);
}
#[test]
fn carrier_raid_settles_once_and_keeps_named_planes_and_cargo_busy_until_landing() {
    let (mut w, unit, target, ship) = carrier_world();
    let pp = w.politics.political_power[0];
    let planes = w.air.air_service.aircraft_service.wing_assignment(unit.id).unwrap().clone();
    let original_deadline = w.naval.carrier_air_wings.iter().find(|b| b.wing == unit.id).unwrap().reinforce_after;
    let id = aoww_core::sim::raid_origins::create_ship_raid(&mut w, 0, 0, target, ship, unit, 0).unwrap();
    prepare_raid(&mut w, id);
    aoww_core::sim::raids::execution::launch_raid(&mut w, 0, id).unwrap();
    assert_eq!(carrier_raid_airborne_count(&w, unit.id), 10);
    let due = arrive(&mut w, id);
    assert!(w.war.conflicts.active_raids[0].returning);
    assert!(aoww_core::sim::raids::setup::raid_unit_busy(&w, unit));
    assert!(raid_ship_busy(&w, ship));
    assert_eq!((w.equipment.stockpiles[0][1], w.politics.political_power[0] - pp), (18, 100));
    assert_eq!(w.war.conflicts.raid_history.len(), 1);
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::testkit::scenarios::tick_raid_travel(&mut w, due);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    let bytes = encode(&mut w).unwrap();
    let mut back = restore(&w, bytes);
    assert_eq!(aoww_core::sim::world_day::checksum(&back), aoww_core::sim::world_day::checksum(&w));
    complete_return(&mut back, id);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&back, unit.id), Some(ship));
    assert!(!aoww_core::sim::raids::setup::raid_unit_busy(&back, unit));
    assert!(!raid_ship_busy(&back, ship));
    assert_eq!(back.naval.carrier_air_wings.iter().find(|b| b.wing == unit.id).unwrap().reinforce_after, original_deadline);
    assert_eq!(back.equipment.stockpiles[0][1], 20);
    assert_eq!(back.air.air_service.aircraft_service.wing_assignment(unit.id), Some(&planes));
    assert_eq!((back.war.conflicts.raid_history.len(), back.politics.political_power[0] - pp), (1, 100));
}
#[test]
fn sunk_mother_carrier_preserves_airborne_models_and_returns_to_a_real_owned_airport() {
    let (mut w, unit, target, ship) = carrier_world();
    let models = w.air.air_service.aircraft_service.wing_assignment(unit.id).unwrap().clone();
    let id = aoww_core::sim::raid_origins::create_ship_raid(&mut w, 0, 0, target, ship, unit, 0).unwrap();
    prepare_raid(&mut w, id);
    aoww_core::sim::raids::execution::launch_raid(&mut w, 0, id).unwrap();
    w.naval.runtime.apply_combat_outcomes(&[(ShipId(ship), 0.0)], w.day).unwrap();
    reconcile_carrier_air_wings(&mut w);
    assert_eq!(w.pools.fighters[0], 10);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(unit.id), Some(&models));
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, unit.id), None);
    arrive(&mut w, id);
    let destination = w.war.conflicts.active_raids[0].return_destination.unwrap();
    assert_eq!(w.controller[destination as usize], 0);
    assert!((0..w.st.states.len()).any(|s| is_air_base_of(&w, s, CountryId(0))
        && aoww_core::sim::raids::setup::air_base_location(&w, s).is_some_and(|b| b.province == destination)));
    complete_return(&mut w, id);
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, unit.id), None);
    assert_eq!(aircraft_base_location(&w, w.air.wings.iter().find(|x| x.id == unit.id).unwrap()).unwrap().province, destination);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(unit.id), Some(&models));
    assert_eq!(w.pools.fighters[0], 10);
    assert_eq!(
        w.naval.carrier_air_wings.iter().find(|b| b.wing == unit.id).unwrap().reinforce_after,
        w.event_queue.script_military_hour.unwrap() + w.st.defines.carrier_transfer_reinforce_hours as u64
    );
}
#[test]
fn airborne_raid_waits_for_a_real_airport_without_expiring_into_free_stock() {
    let (mut w, unit, target, ship) = carrier_world();
    let base = w.air.wings.iter().find(|a| a.id == unit.id).unwrap().base_state as usize;
    let id = aoww_core::sim::raid_origins::create_ship_raid(&mut w, 0, 0, target, ship, unit, 0).unwrap();
    prepare_raid(&mut w, id);
    aoww_core::sim::raids::execution::launch_raid(&mut w, 0, id).unwrap();
    w.naval.runtime.apply_combat_outcomes(&[(ShipId(ship), 0.0)], w.day).unwrap();
    reconcile_carrier_air_wings(&mut w);
    w.buildings.state_air_base.fill(0);
    let due = arrive(&mut w, id);
    assert!(w.war.conflicts.active_raids[0].return_blocked);
    assert_eq!(w.war.conflicts.active_raids[0].return_destination, None);
    assert!(!has_due_raid(&w, due));
    at_hour(&mut w, due + 72);
    reconcile_carrier_air_wings(&mut w);
    assert_eq!(w.pools.fighters[0], 10);
    assert_eq!(w.air.wings.iter().find(|a| a.id == unit.id).unwrap().count, 10);
    assert_eq!(w.equipment.stockpiles[0][1], 18);
    assert_eq!(w.war.conflicts.raid_history.len(), 1);
    let bytes = encode(&mut w).unwrap();
    let mut back = restore(&w, bytes);
    back.buildings.state_air_base[base] = 10;
    at_hour(&mut back, due + 73);
    assert!(!back.war.conflicts.active_raids[0].return_blocked);
    assert!(back.war.conflicts.active_raids[0].remaining_hours > 0);
    complete_return(&mut back, id);
    assert_eq!((back.pools.fighters[0], back.equipment.stockpiles[0][1], back.war.conflicts.raid_history.len()), (10, 20, 1));
}

#[test]
fn a_real_submarine_origin_cannot_fake_an_infantry_or_aircraft_missile_launcher() {
    let (mut w, unit, target, carrier) = carrier_world();
    let port = w.naval.runtime.ship(ShipId(carrier)).unwrap().home_port;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).hulls.insert(
        "test_sub".into(),
        HullDef {
            name: "test_sub".into(),
            ship_kind: Some("submarine".into()),
            stats: BTreeMap::from([("max_strength".into(), 100.0)]),
            ..Default::default()
        },
    );
    let ship = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "submarine".into(),
            role: ShipRole::Submarine,
            hull: "test_sub".into(),
            variant: None,
            name: "Actual sub".into(),
            fleet: None,
            home_port: port,
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.submarines[0] += 1;
    let def = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).raids).types[0];
    def.starting_types = vec!["submarine".into()];
    def.arrow = "ballistic".into();
    assert_eq!(aoww_core::sim::raid_origins::raid_ship_origin(&w, CountryId(0), 0, ship).unwrap(), port.unwrap());
    aoww_core::testkit::assert_world_unchanged!(
        w,
        assert!(
            aoww_core::sim::raid_origins::create_ship_raid(&mut w, 0, 0, target, ship, unit, 0)
                .unwrap_err()
                .contains("actual submarine missile launcher required")
        )
    );
}
#[test]
fn a_returning_convoy_waits_at_a_closed_canal_and_save_does_not_replay_results() {
    let (mut w, unit, source, target) = coastal_raid();
    let id = aoww_core::sim::raids::setup::create_raid(&mut w, 0, 0, target, source, unit, 0).unwrap();
    prepare_raid(&mut w, id);
    aoww_core::sim::raids::execution::launch_raid(&mut w, 0, id).unwrap();
    let due = arrive(&mut w, id);
    let edge = {
        let r = w.war.conflicts.active_raids[0].route.as_ref().unwrap();
        (r.provinces[0], r.provinces[1])
    };
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).map)
        .sea_passages
        .insert(edge, aoww_core::sea_passage::Passage { name: "return canal".into(), rule: None });
    let gear = w.equipment.stockpiles[0];
    let history = w.war.conflicts.raid_history.clone();
    let remaining = w.war.conflicts.active_raids[0].remaining_hours;
    at_hour(&mut w, due + 48);
    assert!(w.war.conflicts.active_raids[0].return_blocked);
    assert_eq!(w.war.conflicts.active_raids[0].remaining_hours, remaining);
    assert_eq!(w.equipment.stockpiles[0], gear);
    assert!(!has_due_raid(&w, due + 48));
    let bytes = encode(&mut w).unwrap();
    let mut back = restore(&w, bytes);
    assert_eq!(aoww_core::sim::world_day::checksum(&back), aoww_core::sim::world_day::checksum(&w));
    Arc::make_mut(&mut Arc::make_mut(&mut back.st).map).sea_passages.remove(&edge);
    at_hour(&mut back, due + 49);
    assert_eq!(back.war.conflicts.active_raids[0].remaining_hours, remaining, "blocked time is discarded, not charged after reopening");
    complete_return(&mut back, id);
    assert_eq!(back.war.conflicts.raid_history, history);
    assert!(back.divisions.iter().any(|d| d.id == unit.id && d.loc == source));
}
#[test]
fn a_blocked_partial_return_edge_keeps_its_progress_and_only_moves_after_reopening() {
    let (mut w, unit, source, target) = coastal_raid();
    let id = aoww_core::sim::raids::setup::create_raid(&mut w, 0, 0, target, source, unit, 0).unwrap();
    prepare_raid(&mut w, id);
    aoww_core::sim::raids::execution::launch_raid(&mut w, 0, id).unwrap();
    let due = arrive(&mut w, id);
    at_hour(&mut w, due + 1);
    let route = w.war.conflicts.active_raids[0].route.clone().unwrap();
    assert!(route.progress_mm > 0);
    let edge = (route.provinces[route.leg as usize], route.provinces[route.leg as usize + 1]);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).map)
        .sea_passages
        .insert(edge, aoww_core::sea_passage::Passage { name: "partial return canal".into(), rule: None });
    at_hour(&mut w, due + 100);
    assert_eq!(w.war.conflicts.active_raids[0].route, Some(route.clone()));
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).map).sea_passages.remove(&edge);
    at_hour(&mut w, due + 101);
    let after = w.war.conflicts.active_raids[0].route.as_ref().unwrap();
    assert_ne!(after, &route);
    assert!(after.leg >= route.leg);
    assert_eq!(w.war.conflicts.raid_history.len(), 1);
}
#[test]
fn losing_a_land_origin_selects_a_reachable_owned_destination_without_teleporting() {
    let (mut w, unit, source, target) = world();
    let id = aoww_core::sim::raids::setup::create_raid(&mut w, 0, 0, target, source, unit, 0).unwrap();
    prepare_raid(&mut w, id);
    aoww_core::sim::raids::execution::launch_raid(&mut w, 0, id).unwrap();
    w.controller[source as usize] = aoww_types::CountryId(1);
    arrive(&mut w, id);
    let r = &w.war.conflicts.active_raids[0];
    let destination = r.return_destination.unwrap();
    assert_ne!(destination, source);
    assert_eq!(w.controller[destination as usize], 0);
    assert!(r.remaining_hours > 0);
    assert!(!w.divisions.iter().any(|d| d.id == unit.id));
    assert_eq!(r.route.as_ref().unwrap().provinces.last(), Some(&destination));
    complete_return(&mut w, id);
    assert_eq!(w.divisions.iter().find(|d| d.id == unit.id).unwrap().loc, destination);
}
#[test]
fn sinking_returning_transports_does_not_repeat_outcome_or_refund_destroyed_cargo() {
    let (mut w, unit, source, target) = coastal_raid();
    let id = aoww_core::sim::raids::setup::create_raid(&mut w, 0, 0, target, source, unit, 0).unwrap();
    prepare_raid(&mut w, id);
    aoww_core::sim::raids::execution::launch_raid(&mut w, 0, id).unwrap();
    let due = arrive(&mut w, id);
    let history = w.war.conflicts.raid_history.clone();
    let stocks = w.equipment.stockpiles[0];
    let pp = w.politics.political_power[1];
    at_hour(&mut w, due + 4);
    let n = i32::try_from(aoww_sim_intel::raids::setup::raid_reserved_convoys(&w, CountryId(0))).unwrap();
    assert!(n > 0);
    assert_eq!(sink_convoys(&mut w, CountryId(0), n, Some(0)), n);
    assert!(w.war.conflicts.active_raids.is_empty());
    assert!(!w.divisions.iter().any(|d| d.id == unit.id));
    assert_eq!(w.equipment.stockpiles[0], stocks);
    assert_eq!(w.politics.political_power[1], pp);
    assert_eq!(w.war.conflicts.raid_history, history);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires original carrier/submarine raid rules")]
fn original_carrier_and_submarine_origins_have_distinct_real_unit_requirements() {
    let Some(dir) = aoww_core::testkit::game_dir() else {
        return;
    };
    let data = aoww_core::raids::RaidData::load(&dir).unwrap();
    let carrier = &data.types[data.type_index["JAP_pearl_harbor_strike"] as usize];
    assert_eq!(carrier.starting_types, vec!["carrier"]);
    assert_eq!(carrier.days_to_prepare, 35);
    assert_eq!(carrier.range_factor, 14.0);
    assert_eq!(carrier.command_power, 15.0);
    assert_eq!(carrier.arrow, "air");
    for id in ["nuclear_missile_strike_submarine", "thermonuclear_missile_strike_submarine"] {
        let def = &data.types[data.type_index[id] as usize];
        assert_eq!(def.starting_types, vec!["submarine"]);
        assert_eq!(def.arrow, "ballistic");
        assert!(def.unit_requirements.iter().any(|r| r.equipment_types.iter().any(|s| s == "nuclear_missile_equipment")));
    }
}
