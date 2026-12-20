//! Actual coalition admission preserves the original battle's physical clocks.
use aoww_core::map::ProvKind;
use aoww_core::naval_ship_catalog::HullDef;
use aoww_core::naval_ship_catalog::ShipCatalog;
use aoww_core::naval_ship_catalog::ShipRole;
use aoww_core::naval_ship_runtime::ShipDraft;
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::naval_ship_runtime::ShipRuntime;
use aoww_core::naval_ship_runtime::ShipStatus;
use aoww_core::sim::AirWingType;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::NONE;
use aoww_core::sim::NavalMission;
use aoww_core::sim::WarMode;
use aoww_core::sim::WeatherCondition;
use aoww_core::sim::World;
use aoww_core::sim::naval_repair_return::prune_naval_repair_returns;
use aoww_core::sim::naval_ships::named_counts;
use aoww_core::sim::raids;
use aoww_core::testkit::scenarios::advance_naval_navigation;
use aoww_core::testkit::scenarios::air_strikes_hour;
use aoww_core::testkit::scenarios::named_naval_combat_hour;
use aoww_core::testkit::scenarios::prune_naval_condition;
use aoww_core::testkit::scenarios::set_carrier_offensive_stance;
use aoww_core::testkit::scenarios::synchronize_naval_counts;
use aoww_core::testkit::scenarios::tick_naval_search;
use aoww_core::testkit::steps::assign_aircraft_models;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_core::testkit::steps::new_wing;
use aoww_sim_naval_air::naval_mines::reconcile_naval_mine_runtime;
use aoww_sim_naval_air::naval_navigation::naval_order_zone;
use std::collections::BTreeMap;
use std::sync::Arc;

fn fixture() -> (World, [u64; 3], u32) {
    let data = aoww_core::testkit::grid_data(18, 6, &["GER", "POL", "FRA"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 7, 1)), &data, WarMode::None, 1.0);
    let air = aoww_core::testkit::aircraft::fixture();
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    w.air.wings.clear();
    w.air.air_service.aircraft_service = Default::default();
    w.pools.fighters.fill(0);
    w.pools.cas.fill(0);
    w.pools.bombers.fill(0);
    w.pools.scouts.fill(0);
    w.equipment.equipment_designs.iter_mut().for_each(Vec::clear);
    w.air.air_service.aircraft_design_profiles.clear();
    w.equipment.next_design_id = 1;
    w.pools.fuel.fill(1_000_000);
    w.air.experience.fill(50_000);
    w.state_grid.weather.fill(WeatherCondition::Clear);
    let mut catalog = ShipCatalog::default();
    for (name, kind) in [("coalition_screen", "screen_ship"), ("coalition_carrier", "carrier")] {
        catalog.hulls.insert(
            name.into(),
            HullDef {
                name: name.into(),
                ship_kind: Some(kind.into()),
                stats: BTreeMap::from([
                    ("max_strength".into(), 10_000.0),
                    ("naval_speed".into(), 30.0),
                    ("surface_visibility".into(), 10.0),
                    ("surface_detection".into(), 100.0),
                    ("lg_attack".into(), 0.25),
                    ("carrier_size".into(), if kind == "carrier" { 2.0 } else { 0.0 }),
                ]),
                ..Default::default()
            },
        );
    }
    let mut planes = aoww_core::sim::aircraft_designs::aircraft_catalog(&air).unwrap().clone();
    planes.airframes.get_mut("test_frame").unwrap().stats.insert("carrier_capable".into(), "yes".into());
    planes.airframes.get_mut("test_plane").unwrap().stats.insert("air_range".into(), "10000".into());
    let st = Arc::make_mut(&mut w.st);
    st.naval_catalog = Arc::new(catalog);
    st.aircraft_catalog = Arc::new(Some(planes));
    st.tech = air.st.tech.clone();
    st.num_sea_zones = 1;
    st.prov_air_zone.fill(0);
    st.state_air_zone.fill(0);
    st.sea_zone_air_zone = vec![0];
    for (p, z) in st.prov_sea_zone.iter_mut().enumerate() {
        *z = if st.map.defs[p].kind == ProvKind::Sea { 0 } else { NONE };
    }
    let d = Arc::make_mut(&mut st.defines);
    d.naval_search.base = 10_000.0;
    d.naval_all_activate_hours = 0;
    d.naval_carrier_activate_hours = 0;
    d.naval_gun_cooldowns = [48.0; 3];
    d.air_accident_chance_base = 0.0;
    d.carrier_sortie_efficiency = 1.0;
    w.research.researched.iter_mut().for_each(|r| *r = vec![true; w.st.tech.techs.len()]);
    let mut ids = [0; 3];
    for owner in 0..3 {
        let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == owner).unwrap();
        Arc::make_mut(&mut w.st).naval_bases[port as usize] = 1;
        assert!(aoww_core::sim::air_navy::is_port_of(&w, port as usize, CountryId(owner)));
        let carrier = owner == 2;
        let hull = if carrier { "coalition_carrier" } else { "coalition_screen" };
        let ship = w
            .naval
            .runtime
            .register(ShipDraft {
                owner,
                class: hull.into(),
                role: if carrier { ShipRole::Capital } else { ShipRole::Screen },
                hull: hull.into(),
                variant: None,
                name: format!("Coalition {owner}"),
                fleet: None,
                home_port: Some(port),
                hp: 10_000.0,
                hp_max: 10_000.0,
                experience: 0.3,
                pride: false,
            })
            .unwrap();
        ids[owner as usize] = ship.0;
        w.pools.ships[owner as usize] += 1;
        let fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(owner), port, &[ship.0]).unwrap();
        let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap();
        // Before the navigation producer creates a physical route, a named
        // carrier has a dock location only on Hold at its operational base.
        // Embark there first; an unstarted Patrol order is not a location.
        f.mission = NavalMission::Hold;
        f.target_zone = None;
        f.mission_efficiency = 100;
    }
    let (model, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(
        &mut w,
        CountryId(2),
        "test_plane",
        "Coalition deck fighter",
        &BTreeMap::from([("fixed_main_weapon_slot".into(), "gun".into())]),
    )
    .unwrap();
    change_named_aircraft_stock(&mut w, CountryId(2), model, EquipmentType::Fighter, 10).unwrap();
    let base = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 2).unwrap();
    w.buildings.state_air_base[base] = 10;
    let mut wing = new_wing(&mut w, CountryId(2), base as u16, AirWingType::Fighter, 10);
    wing.target_zone = Some(0);
    let wing_id = wing.id;
    w.air.wings.push(wing);
    assign_aircraft_models(&mut w, CountryId(2), wing_id, &[(Some(model), 10)]).unwrap();
    assert_eq!(
        aoww_core::sim::carrier_aircraft::carrier_location(&w, ids[2]).unwrap().province,
        w.naval.runtime.ship(ShipId(ids[2])).unwrap().home_port.unwrap()
    );
    aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(2), wing_id, ids[2]).unwrap();
    assert_eq!(aoww_core::sim::carrier_aircraft::carrier_air_wing_ship(&w, wing_id), Some(ids[2]));
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing_id).unwrap().named.get(&model), Some(&10));
    let wing = w.air.wings.iter_mut().find(|a| a.id == wing_id).unwrap();
    wing.days_in_zone = 90;
    wing.mission_efficiency = 100;
    let xp = (w.st.defines.air_wing_xp_levels[1] as f64 / w.st.defines.air_wing_xp_max as f64 * 10_000.0).ceil() as u16;
    w.air.wing_experience.retain(|r| r.wing != wing_id);
    w.air.wing_experience.push(raids::WingExperience { wing: wing_id, xp });
    w.air.wing_experience.sort_by_key(|r| r.wing);
    set_carrier_offensive_stance(&mut w, CountryId(2), ids[2], 0).unwrap();
    for f in &mut w.naval.fleet_registry.fleets {
        f.mission = NavalMission::Patrol;
        f.target_zone = Some(0);
    }
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 0);
    advance_naval_navigation(&mut w, 0);
    advance_naval_navigation(&mut w, 24);
    w.day = 1;
    assert!(w.naval.fleet_registry.fleets.iter().all(|f| naval_order_zone(&w, f) == Some(0)));
    assert_eq!(
        w.st.map.defs[aoww_core::sim::carrier_aircraft::carrier_location(&w, ids[2]).unwrap().province as usize].kind,
        ProvKind::Sea
    );
    // Owner zero is physically present but initially neutral. It will join
    // owner two's old second side, replacing the greedy grouping seed.
    w.wars.declare(1, 2);
    tick_naval_search(&mut w, 24);
    (w, ids, wing_id)
}
fn settle(w: &mut World, hour: u32) {
    w.day = hour / 24;
    w.event_queue.script_military_hour = Some(hour as u64);
    tick_naval_search(w, hour as u64);
    named_naval_combat_hour(w, hour);
    for event in &w.air.hour_runtime.carrier_attacks {
        assert_eq!(event.start, 24, "the actual carrier event must inherit the original battle start");
    }
    air_strikes_hour(w, hour as u64);
    reconcile_naval_mine_runtime(w);
    aoww_core::testkit::scenarios::reconcile_unit_fuel_buffers(w);
}
fn prepare_join() -> (World, [u64; 3]) {
    let (mut w, ids, _) = fixture();
    // A neutral named force must not make a third incomplete-war coalition.
    let zero = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.owner == 0).unwrap();
    zero.mission = NavalMission::Hold;
    settle(&mut w, 24);
    assert_eq!(w.naval.engagements[&0].started_hour, 24);
    assert_eq!(w.naval.engagements[&0].participants, [vec![ids[1]], vec![ids[2]]]);
    assert_eq!(
        aoww_core::sim::carrier_battle::carrier_battle_deck(&w, ids[2]).unwrap().battle_start_hour,
        Some(24),
        "a real first carrier cycle owns the battle clock"
    );
    let clock = w.naval.engagements.get_mut(&0).unwrap();
    clock.positioning_join_work = [120_000, 200_000];
    for s in &mut clock.ships {
        s.next_fire_hour = [60; 4];
        s.shot_work = [1, 2, 3, 4];
    }
    w.wars.declare(0, 1);
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.owner == 0).unwrap().mission = NavalMission::Patrol;
    (w, ids)
}

#[test]
fn naval_lower_owner_ally_keeps_battle_identity_weapons_and_both_joining_sides() {
    let (mut w, ids) = prepare_join();
    let old = w.naval.engagements[&0].clone();
    let hulls = w.naval.runtime.active_ships().map(|s| (s.id, s.owner, s.hp)).collect::<Vec<_>>();
    settle(&mut w, 25);
    let clock = &w.naval.engagements[&0];
    assert_eq!(clock.started_hour, 24);
    assert_eq!(clock.last_hour, Some(25));
    assert_eq!(clock.participants, [vec![ids[1]], vec![ids[0], ids[2]]]);
    let r = &w.st.defines.naval_position;
    assert_eq!(clock.positioning_join_work, [r.joining_work(120_000, 1, 0), r.joining_work(200_000, 1, 1)]);
    assert_eq!(clock.positioning_join_work, [70_000, 160_000]);
    for previous in old.ships {
        let current = clock.ships.iter().find(|s| s.ship == previous.ship).unwrap();
        assert_eq!(current.next_fire_hour, previous.next_fire_hour);
        assert_eq!(current.shot_work, previous.shot_work);
    }
    assert_eq!(
        w.naval.runtime.active_ships().map(|s| (s.id, s.owner)).collect::<Vec<_>>(),
        hulls.iter().map(|(id, owner, _)| (*id, *owner)).collect::<Vec<_>>()
    );
    for (id, _, hp) in hulls {
        assert!(w.naval.runtime.ship(id).unwrap().hp <= hp);
    }
    assert_eq!(w.naval.battles.last().unwrap().sides[0].ships[0].owner, 1);
    let bytes = aoww_core::testkit::world_bytes(&w);
    let reports = w.naval.battles.len();
    let checksum = aoww_core::sim::world_day::checksum(&w);
    settle(&mut w, 25);
    assert_eq!(w.naval.battles.len(), reports);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    assert_eq!(aoww_core::testkit::world_bytes(&w), bytes);
}

#[test]
fn naval_allied_orientation_requires_survivors_from_both_original_sides() {
    let (mut w, ids) = prepare_join();
    let original = w.naval.runtime.ship(ShipId(ids[1])).unwrap().clone();
    let before = named_counts(&w);
    let replacement = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 1,
            class: original.class,
            role: original.role,
            hull: original.hull,
            variant: original.variant,
            name: "New force without old lineage".into(),
            fleet: original.fleet,
            home_port: None,
            hp: 10_000.0,
            hp_max: 10_000.0,
            experience: 0.3,
            pride: false,
        })
        .unwrap();
    synchronize_naval_counts(&mut w, &before);
    let before = named_counts(&w);
    w.naval.runtime.apply_combat_outcomes(&[(ShipId(ids[1]), 0.0)], w.day).unwrap();
    prune_naval_condition(&mut w);
    prune_naval_repair_returns(&mut w);
    synchronize_naval_counts(&mut w, &before);
    reconcile_naval_mine_runtime(&mut w);
    aoww_core::testkit::scenarios::reconcile_unit_fuel_buffers(&mut w);
    tick_naval_search(&mut w, 25);
    named_naval_combat_hour(&mut w, 25);
    assert_eq!(
        w.naval.engagements[&0].started_hour, 25,
        "a replacement coalition cannot inherit a battle with no surviving old first side"
    );
    assert_eq!(w.naval.engagements[&0].positioning_join_work, [0; 2]);
    assert!(w.naval.engagements[&0].participants.iter().flatten().any(|&id| id == replacement.0));
    assert!(!w.naval.engagements[&0].participants.iter().flatten().any(|&id| id == ids[1]));
    assert!(w.air.hour_runtime.carrier_attacks.iter().all(|p| p.start == 25));
    air_strikes_hour(&mut w, 25);
    assert_eq!(w.naval.runtime.active_ships().count(), 3);
    assert_eq!(w.naval.runtime.ship(ShipId(ids[1])).unwrap().status, ShipStatus::Sunk);
}

#[test]
fn naval_allied_join_full_save_threads_and_carrier_stance_use_original_start() {
    let (mut w, ids) = prepare_join();
    settle(&mut w, 25);
    let path = aoww_core::testkit::TempSave::new("allied-join");
    let bytes = aoww_core::testkit::world_bytes(&w);
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.naval.engagements.clear();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), bytes);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    let run = |mut world: World, threads| {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            for hour in 26..50 {
                settle(&mut world, hour);
            }
            world
        })
    };
    let one = run(w, 1);
    let eight = run(loaded, 8);
    assert_eq!(aoww_core::testkit::world_bytes(&one), aoww_core::testkit::world_bytes(&eight));
    assert_eq!(aoww_core::sim::world_day::checksum(&one), aoww_core::sim::world_day::checksum(&eight));
    assert_eq!(one.naval.engagements[&0].started_hour, 24);
    // The real carrier caller queues the original battle start even beyond
    // the selected stance's first 24h; it must not restart for the new ally.
    assert_eq!(
        aoww_core::sim::carrier_battle::carrier_offensive_ratio(&one, ids[2], 49, one.naval.engagements[&0].started_hour as u64),
        one.st.defines.carrier_battle.offensive_ratios[one.st.defines.carrier_battle.default_stance as usize]
    );
    assert_ne!(
        aoww_core::sim::carrier_battle::carrier_offensive_ratio(&one, ids[2], 49, 49),
        aoww_core::sim::carrier_battle::carrier_offensive_ratio(&one, ids[2], 49, 24)
    );
    assert_eq!(aoww_core::sim::carrier_battle::carrier_battle_deck(&one, ids[2]).unwrap().battle_start_hour, Some(24));
    assert_eq!(one.naval.runtime.active_ships().count(), 3);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed native positioning and carrier clocks")]
fn native_naval_allied_join_preserves_positioning_clock_and_physical_membership() {
    let dir = aoww_core::testkit::game_dir().expect("installed native rules required");
    let native = aoww_core::defines::load(&dir.join("common/defines")).unwrap();
    let (mut w, ids) = prepare_join();
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.naval_position = native.naval_position;
    d.carrier_battle = native.carrier_battle;
    settle(&mut w, 25);
    assert_eq!(w.naval.engagements[&0].started_hour, 24);
    assert_eq!(w.naval.engagements[&0].positioning_join_work, [70_000, 160_000]);
    assert_eq!(w.naval.engagements[&0].participants, [vec![ids[1]], vec![ids[0], ids[2]]]);
    aoww_core::testkit::assert_world_unchanged!(w, settle(&mut w, 25));
    assert_eq!(w.naval.runtime.active_ships().count(), 3);
}
