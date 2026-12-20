use crate::sim::mio::add_mio_size;
use crate::sim::non_aggression::dissolve_non_aggression;
use aoww_air_service::AircraftServiceLedger;
use aoww_air_service::ServiceModelSource;
use aoww_air_service::ServiceRole;
use aoww_core::aircraft_service_runtime::ServiceOriginEntry;
use aoww_core::aircraft_service_runtime::ServicePropertyEntry;
use aoww_core::aircraft_service_runtime::ServiceSnapshot;
use aoww_core::aircraft_service_runtime::StockEntry;
use aoww_core::aircraft_service_runtime::WingEntry;
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWing;
use aoww_core::sim::AirWingType;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::aircraft_service::aircraft_origin_flight;
use aoww_core::sim::equipment_designs;
use aoww_core::sim::test_runtime::aircraft_active_service_stats;
use aoww_core::sim::test_runtime::queueable_air_defense_level;
use aoww_core::sim::test_runtime::refresh_air_wing_efficiency;
use aoww_core::testkit::scenarios::air_accidents;
use aoww_core::testkit::scenarios::air_owner_contacts;
use aoww_core::testkit::scenarios::aircraft_batch_reaches;
#[cfg(test)]
use aoww_core::testkit::scenarios::aircraft_preview;
use aoww_core::testkit::scenarios::attach_mio_policy;
use aoww_core::testkit::scenarios::complete_project;
use aoww_core::testkit::scenarios::full_aircraft_batch_properties_valid;
use aoww_core::testkit::scenarios::is_air_base_of;
use aoww_core::testkit::scenarios::prepare_air_flights_day;
use aoww_core::testkit::scenarios::state_aircraft_service;
use aoww_core::testkit::scenarios::unlock_mio_trait;
use aoww_core::testkit::steps::assign_aircraft_models;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_core::testkit::steps::declare_war;
use aoww_core::testkit::steps::new_wing;
use aoww_core::testkit::steps::service_source;
use aoww_core::testkit::steps::synchronize_aircraft_service;
use aoww_data::map::ProvKind;
use aoww_save::Bin;
use aoww_types::WeatherCondition;
use std::collections::BTreeMap;
use std::sync::Arc;

#[test]
pub(in crate::sim) fn aircraft_batch_properties_training_accidents_only_destroy_accepted_old_subbatch() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    w.air.wings.clear();
    crate::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.pools.fighters.fill(0);
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w.pools.fuel.fill(100_000);
    let base = (0..w.st.states.len()).find(|&s| crate::sim::world_map_state::state_holder(&w, s) == 0).unwrap();
    w.buildings.state_air_base[base] = 10;
    let mut wing = new_wing(&mut w, CountryId(0), base as u16, AirWingType::Fighter, 100);
    wing.mission = AirMission::Training;
    let id = wing.id;
    w.air.wings.push(wing);
    w.pools.fighters[0] = 100;
    let model = w.equipment.next_design_id;
    w.equipment.next_design_id += 1;
    let mut design = equipment_designs::EquipmentDesign {
        id: model,
        version: 1,
        name: "Frozen reliability fixture".into(),
        kind: Some(EquipmentType::Fighter),
        ready: true,
        ..Default::default()
    };
    design.plan.equipment = "training_equipment".into();
    design.plan.complete = true;
    design.plan.ic_cost = 1000;
    design.plan.stats = BTreeMap::from([
        ("air_attack".into(), 20.0),
        ("air_defence".into(), 15.0),
        ("air_agility".into(), 50.0),
        ("maximum_speed".into(), 300.0),
        ("air_range".into(), 10_000.0),
        ("fuel_consumption".into(), 1.0),
        ("reliability".into(), 0.8),
    ]);
    w.equipment.equipment_designs[0].push(design);
    w.air.air_service.aircraft_service = AircraftServiceLedger::restore(ServiceSnapshot {
        wings: vec![WingEntry { wing: id, owner: 0, role: ServiceRole::Fighter, batches: vec![(Some(model), 100)] }],
        properties: vec![ServicePropertyEntry {
            owner: 0,
            role: ServiceRole::Fighter,
            wing: Some(id),
            model: Some(model),
            sender: None,
            reliability_delta_ppm: 200_000,
            count: 50,
        }],
        ..Default::default()
    })
    .unwrap();
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.air_accident_chance_base = 100.0;
    d.air_accident_balance = 1.0;
    d.air_accident_effect = 1.0;
    crate::testkit::fuel_fixture_airports(&mut w);
    prepare_air_flights_day(&mut w);
    air_accidents(&mut w);
    assert_eq!(w.pools.fighters[0], 50);
    assert_eq!(w.air.wings.iter().find(|a| a.id == id).unwrap().count, 50);
    assert_eq!(w.air.air_service.aircraft_service.wing_reliability_batches(id), vec![(Some(model), 200_000, 50)]);
    assert_eq!(crate::sim::equipment_inventory::equipment_design_any(&w, model).unwrap().plan.stats["reliability"], 0.8);
}

#[test]
pub(in crate::sim) fn aircraft_batch_properties_v165_codec_checksum_and_old_projection_keep_physical_count() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    w.pools.fighters[0] = 100;
    w.air.air_service.aircraft_service = AircraftServiceLedger::restore(ServiceSnapshot {
        stock: vec![StockEntry { owner: 0, role: ServiceRole::Fighter, model: None, count: 100 }],
        properties: vec![
            ServicePropertyEntry {
                owner: 0,
                role: ServiceRole::Fighter,
                wing: None,
                model: None,
                sender: None,
                reliability_delta_ppm: 200_000,
                count: 20,
            },
            ServicePropertyEntry {
                owner: 0,
                role: ServiceRole::Fighter,
                wing: None,
                model: None,
                sender: Some(1),
                reliability_delta_ppm: 0,
                count: 5,
            },
        ],
        ..Default::default()
    })
    .unwrap();
    assert!(full_aircraft_batch_properties_valid(&w));
    let expected = w.air.air_service.aircraft_service.clone();
    let hash = crate::sim::world_day::checksum(&w);
    let mut b = Bin::writer();
    b.header(&mut crate::save::Header::default());
    state_aircraft_service(&mut w, &mut b);
    let mut reader = Bin::reader(b.written().unwrap());
    reader.header(&mut crate::save::Header::default());
    let mut resumed = w.clone();
    resumed.air.air_service.aircraft_service = Default::default();
    state_aircraft_service(&mut resumed, &mut reader);
    assert!(!reader.is_err());
    assert_eq!(resumed.air.air_service.aircraft_service, expected);
    assert_eq!(crate::sim::world_day::checksum(&resumed), hash);
}

#[test]
pub(in crate::sim) fn actual_takeoff_provenance_excludes_named_non_donors_from_anonymous_credit() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    w.air.air_service.aircraft_service = AircraftServiceLedger::restore(ServiceSnapshot {
        properties: Default::default(),
        stock: Vec::new(),
        wings: vec![WingEntry { wing: 7, owner: 0, role: ServiceRole::Fighter, batches: vec![(None, 40), (Some(8), 60)] }],
        origins: vec![ServiceOriginEntry { owner: 0, wing: Some(7), model: 8, sender: 1, count: 30 }],
    })
    .unwrap();
    let frozen = aircraft_origin_flight(&w, 7, &[(None, 20), (Some(8), 30)]);
    assert_eq!(frozen, (20.0, vec![(1, 15.0)]));
    // The remaining 15 named planes are domestic/captured rather than an
    // anonymous donation. Later losses cannot retroactively change takeoff.
    w.air.air_service.aircraft_service = AircraftServiceLedger::default();
    assert_eq!(frozen, (20.0, vec![(1, 15.0)]));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
pub(in crate::sim) fn mio_aircraft_player_creation_cost_snapshot_and_actual_service() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let c = data.tag("GER").unwrap();
    w.research.researched[c as usize].fill(true);
    w.air.experience[c as usize] = 50_000;
    let m = crate::sim::mio::mio_of(&w, aoww_types::CountryId(c), "GER_messerschmitt_organization").unwrap();
    add_mio_size(&mut w, m, 6);
    let p = w.st.mio.policy_by_token["mio_policy_air_perfect_finish"];
    w.politics.political_power[c as usize] = 50_000;
    assert!(attach_mio_policy(&mut w, CountryId(c), m, Some(p)));
    let t = crate::sim::mio::mio_def(&w, m).unwrap().trait_index("GER_mio_trait_maintenance_first_design").unwrap();
    assert!(unlock_mio_trait(&mut w, m, t, true));
    w.production.mio.mios[m as usize].design_change_base = Some(5000);
    let modules = BTreeMap::from([("fixed_main_weapon_slot".into(), "light_mg_2x".into())]);
    w.countries.country_mods[c as usize].equipment_upgrade_xp_cost = 0.0;
    w.countries.country_mods[c as usize].air_equipment_upgrade_xp_cost = 0.0;
    let undiscounted = aircraft_preview(&w, CountryId(c), "small_plane_airframe_1", &modules).unwrap();
    w.countries.country_mods[c as usize].equipment_upgrade_xp_cost = -0.2;
    w.countries.country_mods[c as usize].air_equipment_upgrade_xp_cost = -0.2;
    let plain = aircraft_preview(&w, CountryId(c), "small_plane_airframe_1", &modules).unwrap();
    assert_eq!(plain.xp_cost_hundredths, undiscounted.xp_cost_hundredths.map(|n| (n as f64 * 0.6).round() as i64));
    let before = crate::sim::world_day::checksum(&w);
    let preview =
        crate::sim::aircraft_designs::aircraft_preview_with_mio(&w, CountryId(c), "small_plane_airframe_1", &modules, Some(m)).unwrap();
    assert_eq!(crate::sim::world_day::checksum(&w), before);
    assert_eq!(preview.xp_cost_hundredths, plain.xp_cost_hundredths.map(|n| n + 500));
    w.air.experience[c as usize] = preview.xp_cost_hundredths.unwrap() as i32;
    let xp = w.air.experience[c as usize];
    let (id, paid) = crate::sim::aircraft_designs::create_aircraft_design_with_mio(
        &mut w,
        CountryId(c),
        "small_plane_airframe_1",
        "MIO service fighter",
        &modules,
        Some(m),
    )
    .unwrap();
    assert_eq!(paid as i64, preview.xp_cost_hundredths.unwrap());
    assert_eq!(w.air.experience[c as usize], xp - paid);
    let design = crate::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), id).unwrap().clone();
    assert_eq!(design.design_team, Some(w.production.mio.mios[m as usize].org));
    let source = service_source(&w);
    let model = source.resolve_model(id).unwrap().unwrap();
    assert!((model.stats.speed as f64 - design.equipment_stat("maximum_speed").unwrap()).abs() < 0.0001);
    assert!(design.equipment_stat("maximum_speed").unwrap() > design.plan.stats["maximum_speed"]);
    assert!(design.equipment_stat("reliability").unwrap() > design.plan.stats["reliability"]);
    assert_eq!(preview.production_cost_ic_hundredths, Some(design.effective_ic_cost()));
    change_named_aircraft_stock(&mut w, CountryId(c), id, EquipmentType::Fighter, 100).unwrap();
    let base = w.air.wings.iter().find(|w| w.owner == c && w.wing_type == AirWingType::Fighter).unwrap().base_state;
    let wing = new_wing(&mut w, CountryId(c), base, AirWingType::Fighter, 100);
    let wid = wing.id;
    w.air.wings.push(wing);
    assign_aircraft_models(&mut w, CountryId(c), wid, &[(Some(id), 100)]).unwrap();
    let src = service_source(&w);
    let batches = w.air.air_service.aircraft_service.wing_sortie_batches(&src, c, wid, 100, 100).unwrap();
    assert_eq!(batches[0].stats, model.stats);
    w.day = 180;
    assert!(attach_mio_policy(&mut w, CountryId(c), m, None));
    assert_eq!(
        crate::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), id).unwrap().mio_equipment_bonus,
        design.mio_equipment_bonus
    );
    assert_eq!(service_source(&w).resolve_model(id).unwrap().unwrap().stats, model.stats);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
pub(in crate::sim) fn mio_aircraft_invalid_team_xp_and_overflow_are_atomic() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let c = data.tag("GER").unwrap();
    w.research.researched[c as usize].fill(true);
    let m = crate::sim::mio::mio_of(&w, aoww_types::CountryId(c), "GER_messerschmitt_organization").unwrap();
    let tank = crate::sim::mio::mio_of(&w, aoww_types::CountryId(c), "GER_porsche_organization").unwrap();
    let foreign = w.production.mio.mios.iter().position(|i| i.country != c).unwrap() as u32;
    let modules = BTreeMap::from([("fixed_main_weapon_slot".into(), "light_mg_2x".into())]);
    w.air.experience[c as usize] = 50_000;
    for team in [tank, foreign, u32::MAX] {
        let before = crate::sim::world_day::checksum(&w);
        assert!(
            crate::sim::aircraft_designs::create_aircraft_design_with_mio(
                &mut w,
                CountryId(c),
                "small_plane_airframe_1",
                "Refused",
                &modules,
                Some(team)
            )
            .is_err()
        );
        assert_eq!(crate::sim::world_day::checksum(&w), before);
    }
    w.production.mio.mios[m as usize].design_change_base = Some(5000);
    w.air.experience[c as usize] = 500;
    let before = crate::sim::world_day::checksum(&w);
    assert!(
        !crate::sim::aircraft_designs::aircraft_preview_with_mio(&w, CountryId(c), "small_plane_airframe_1", &modules, Some(m))
            .unwrap()
            .committable
    );
    assert!(
        crate::sim::aircraft_designs::create_aircraft_design_with_mio(
            &mut w,
            CountryId(c),
            "small_plane_airframe_1",
            "No extra XP",
            &modules,
            Some(m)
        )
        .is_err()
    );
    assert_eq!(crate::sim::world_day::checksum(&w), before);
    w.air.experience[c as usize] = 50_000;
    w.equipment.next_design_id = u32::MAX;
    let before = crate::sim::world_day::checksum(&w);
    assert!(
        crate::sim::aircraft_designs::create_aircraft_design_with_mio(
            &mut w,
            CountryId(c),
            "small_plane_airframe_1",
            "Overflow",
            &modules,
            Some(m)
        )
        .is_err()
    );
    assert_eq!(crate::sim::world_day::checksum(&w), before);
}
pub(in crate::sim) fn fighter_world() -> (World, u16, u32, u32) {
    let (mut w, data) = crate::testkit::real_world(WarMode::None).expect("real data required");
    let c = data.tag("GER").unwrap();
    w.research.researched[c as usize].fill(true);
    w.air.experience[c as usize] = 10_000;
    let modules = BTreeMap::from([("fixed_main_weapon_slot".into(), "light_mg_2x".into())]);
    let (id, _) =
        crate::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(c), "small_plane_airframe_1", "Service fighter", &modules)
            .unwrap();
    let base = w.air.wings.iter().find(|w| w.owner == c && w.wing_type == AirWingType::Fighter).unwrap().base_state;
    change_named_aircraft_stock(&mut w, CountryId(c), id, EquipmentType::Fighter, 100).unwrap();
    let wing = new_wing(&mut w, CountryId(c), base, AirWingType::Fighter, 100);
    let wid = wing.id;
    w.air.wings.push(wing);
    synchronize_aircraft_service(&mut w).unwrap();
    (w, c, id, wid)
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
pub(in crate::sim) fn military_air_service_stock_assignment_rejections_are_atomic_and_disband_returns_the_same_model() {
    let (mut w, c, id, wing) = fighter_world();
    let before = crate::sim::world_day::checksum(&w);
    for (owner, batches) in [(c, vec![(Some(id), 101)]), (c, vec![(Some(u32::MAX), 100)]), (c + 1, vec![(Some(id), 100)])] {
        assert!(assign_aircraft_models(&mut w, CountryId(owner), wing, &batches).is_err());
        assert_eq!(crate::sim::world_day::checksum(&w), before);
    }
    assign_aircraft_models(&mut w, CountryId(c), wing, &[(Some(id), 100)]).unwrap();
    assert_eq!(w.air.air_service.aircraft_service.named_stock(c, id), 0);
    let total = w.pools.fighters[c as usize];
    let once = crate::sim::world_day::checksum(&w);
    assign_aircraft_models(&mut w, CountryId(c), wing, &[(Some(id), 100)]).unwrap();
    assert_eq!(once, crate::sim::world_day::checksum(&w));
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(crate::sim::AirNavyCommand::DisbandAirWing { owner: CountryId(c), wing_id: wing })],
    );
    assert_eq!(w.pools.fighters[c as usize], total);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(c, id), 100);
    assert!(w.air.air_service.aircraft_service.wing_assignment(wing).is_none());
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
pub(in crate::sim) fn military_air_service_actual_combat_removes_only_flying_batches_and_round_trips() {
    let (mut w, c, id, wing) = fighter_world();
    assign_aircraft_models(&mut w, CountryId(c), wing, &[(Some(id), 100)]).unwrap();
    let pol = w.st.tags.iter().position(|t| t == "POL").unwrap() as u16;
    let anonymous_enemy = service_source(&w).anonymous_stats(pol, ServiceRole::Fighter).unwrap();
    // Give the opposing fleet an explicit armed identity instead of relying
    // on an anonymous representative and its current research/default fit.
    // Original data: three 2x cannon II modules give 72 attack and weight
    // 18; the advanced frame weighs 6 and engine III supplies 25 thrust.
    w.research.researched[pol as usize].fill(true);
    w.air.experience[pol as usize] = 50_000;
    let enemy_modules = BTreeMap::from([
        ("fixed_main_weapon_slot".into(), "aircraft_cannon_2_2x".into()),
        ("fixed_auxiliary_weapon_slot_1".into(), "aircraft_cannon_2_2x".into()),
        ("fixed_auxiliary_weapon_slot_2".into(), "aircraft_cannon_2_2x".into()),
        ("engine_type_slot".into(), "engine_3_1x".into()),
    ]);
    let (enemy_model, _) = crate::sim::aircraft_designs::create_aircraft_design(
        &mut w,
        CountryId(pol),
        "small_plane_airframe_3",
        "Armed service opponent",
        &enemy_modules,
    )
    .unwrap();
    assert_eq!(
        aircraft_active_service_stats(&w, enemy_model, AirMission::AirSuperiority).unwrap().attack,
        72.0 * aoww_data::defines::AIR_ATTACK_FACTOR as f32
    );
    change_named_aircraft_stock(&mut w, CountryId(pol), enemy_model, EquipmentType::Fighter, 1000).unwrap();
    let base = (0..w.st.states.len())
        .filter(|&s| is_air_base_of(&w, s, CountryId(pol)))
        .max_by_key(|&s| w.buildings.state_air_base[s])
        .expect("operational Polish air base") as u16;
    // One native-size wing (the native unit refuses more than 100 planes).
    let mut enemy = new_wing(&mut w, CountryId(pol), base, AirWingType::Fighter, 100);
    let own = *w.air.wings.iter().find(|a| a.id == wing).unwrap();
    // Region zero is Southern England, outside these original fighter
    // ranges. Select a real controlled base and a shared reachable Polish
    // land province without changing either model or the range defines.
    let (_, own_base, zone, province) = (0..w.st.states.len())
        .filter(|&s| is_air_base_of(&w, s, CountryId(c)))
        .filter_map(|s| {
            let probe = AirWing { base_state: s as u16, mission: AirMission::AirSuperiority, ..own };
            w.st.prov_air_zone
                .iter()
                .enumerate()
                .find(|&(p, &z)| {
                    z != u16::MAX
                        && w.controller[p] == pol
                        && w.st.map.defs[p].kind == ProvKind::Land
                        && aircraft_batch_reaches(&w, &probe, Some(id), p)
                        && aircraft_batch_reaches(&w, &enemy, Some(enemy_model), p)
                })
                .map(|(p, &z)| {
                    let a = crate::sim::air_operations::air_mission_assessment(&w, &AirWing { target_zone: Some(z), ..probe });
                    (a.sorties, s as u16, z, p)
                })
        })
        .max_by_key(|&(sorties, _, _, _)| sorties)
        .expect("both original fighters can reach a shared land region");
    assert!(aircraft_batch_reaches(&w, &AirWing { base_state: own_base, ..own }, Some(id), province));
    let enemy_id = enemy.id;
    enemy.target_zone = Some(zone);
    w.air.wings.push(enemy);
    assign_aircraft_models(&mut w, CountryId(pol), enemy_id, &[(Some(enemy_model), 100)]).unwrap();
    for a in &mut w.air.wings {
        if a.id == wing {
            a.base_state = own_base;
        } else if (a.owner == c || a.owner == pol) && a.id != enemy_id {
            a.mission = AirMission::None;
        }
    }
    for (owner, id) in [(c, wing), (pol, enemy_id)] {
        assert!(
            crate::sim::air_operations::air_mission_order_error(&w, CountryId(owner), id, AirMission::AirSuperiority, Some(zone)).is_none()
        );
        let _ = crate::sim::world_commands::apply_commands(
            &mut w,
            &[Command::AirNavy(crate::sim::AirNavyCommand::SetAirMission {
                owner: CountryId(owner),
                wing_id: id,
                mission: AirMission::AirSuperiority,
                target_zone: Some(zone),
            })],
        );
        // This loss-accounting witness starts with established deployments.
        // SetAirMission resets region recovery; a newly reassigned short-
        // range wing's positive but tiny sorties need not cause integer loss.
        w.air.wings.iter_mut().find(|a| a.id == id).unwrap().days_in_zone = 90;
        refresh_air_wing_efficiency(&mut w, id);
        let active = w.air.wings.iter().find(|a| a.id == id).unwrap();
        let a = crate::sim::air_operations::air_mission_assessment(&w, active);
        assert!(a.blocked.is_none() && a.sorties > 0, "real reachable mission for country {owner}: {a:?}");
        assert_eq!(active.mission_efficiency, a.efficiency);
        assert!(
            a.efficiency > crate::sim::air_operations::air_mission_assessment(&w, &AirWing { days_in_zone: 0, ..*active }).efficiency,
            "established deployment recovers efficiency using the real base capacity and range"
        );
    }
    dissolve_non_aggression(&mut w, c, pol);
    declare_war(&mut w, CountryId(c), CountryId(pol));
    assert!(w.wars.at_war(c, pol));
    // Established radar coverage makes this single-day combat witness
    // observe the enemy. With no radar, 220 real sorties only detected
    // 0.58% of the opposing force; valid fire then rounded to zero losses.
    // Complete legal original-data projects in Poland's own controlled
    // states, as pre-existing infrastructure in this deployment fixture.
    let radar_kind = crate::country_ai::BuildingKind::Radar;
    let radar_cap = w.st.buildings.defs["radar_station"].state_max as u8;
    assert_eq!(radar_cap, 6);
    assert_eq!(w.st.tech.building_level_cap(&w.research.researched[pol as usize], "radar_station", radar_cap), radar_cap);
    let radar_before = crate::sim::air_defense::air_detection(&w, CountryId(pol), zone);
    let radar_states: Vec<_> =
        (0..w.st.states.len()).filter(|&s| w.state_owner[s] == pol && crate::sim::world_map_state::state_holder(&w, s) == pol).collect();
    assert!(!radar_states.is_empty());
    for s in radar_states {
        while queueable_air_defense_level(&w, pol, s, radar_kind) > 0 {
            assert!(complete_project(&mut w, pol, crate::country_ai::Project { state: s as u32, kind: radar_kind, ..Default::default() }));
        }
        assert_eq!(w.buildings.state_radar[s], radar_cap);
        assert!(
            !complete_project(&mut w, pol, crate::country_ai::Project { state: s as u32, kind: radar_kind, ..Default::default() }),
            "completed station respects the researched original state cap"
        );
    }
    let radar_after = crate::sim::air_defense::air_detection(&w, CountryId(pol), zone);
    assert!(
        radar_after.radar_coverage > radar_before.radar_coverage && radar_after.engaged_fraction > radar_before.engaged_fraction,
        "controlled legal radar network must cover the actual combat region: {radar_after:?}"
    );
    assert!(crate::sim::air_defense::air_detection(&w, CountryId(c), zone).engaged_fraction > 0.0);
    assert!(crate::sim::air_defense::air_detection(&w, CountryId(pol), zone).engaged_fraction > 0.0);
    let own_sorties = crate::sim::air_operations::air_mission_assessment(&w, w.air.wings.iter().find(|a| a.id == wing).unwrap()).sorties;
    let enemy_sorties =
        crate::sim::air_operations::air_mission_assessment(&w, w.air.wings.iter().find(|a| a.id == enemy_id).unwrap()).sorties;
    let enemy_detection = crate::sim::air_defense::air_detection(&w, CountryId(pol), zone);
    // Engine rule docs/air.md#air-overlap. The two bases reach only about 4% of each other's area,
    // so under the old coverage rule the sortie-less side left no footprint and the share fell back
    // to the 25% contact floor. With the coverage floor (docs/air.md#air-coverage-floor) both
    // wings sortie, and the smaller footprint lies wholly inside the larger one.
    let contacts = air_owner_contacts(&w);
    assert!(contacts.allows(zone, c, pol));
    assert_eq!(contacts.reach(zone, CountryId(c), pol), 1.0);
    let before = w.pools.fighters[c as usize];
    let mut parallel = w.clone();
    rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| aoww_core::testkit::scenarios::air_combat(&mut w));
    rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap().install(|| aoww_core::testkit::scenarios::air_combat(&mut parallel));
    assert_eq!(crate::sim::world_day::checksum(&parallel), crate::sim::world_day::checksum(&w));
    assert_eq!(crate::testkit::world_bytes(&parallel), crate::testkit::world_bytes(&w));
    let remaining = w.air.wings.iter().find(|a| a.id == wing).map_or(0, |a| a.count);
    assert!(
        remaining <= 100,
        "model-aware World combat caused real losses: own sorties={own_sorties}, enemy sorties={enemy_sorties}, enemy detection={enemy_detection:?}, original anonymous opponent={anonymous_enemy:?}"
    );
    assert_eq!(before - w.pools.fighters[c as usize], (100 - remaining) as i32);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing).and_then(|a| a.batch_of(Some(id))).unwrap_or(0), remaining);
    let path = crate::testkit::TempSave::new("air-service");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.air.air_service.aircraft_service = Default::default();
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
    aoww_core::testkit::scenarios::air_combat(&mut w);
    aoww_core::testkit::scenarios::air_combat(&mut loaded);
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
pub(in crate::sim) fn military_air_service_production_enters_named_stock_and_missing_attributes_do_not_consume_ic() {
    let (mut w, c, id, _) = fighter_world();
    w.production.production_lines[c as usize].clear();
    crate::sim::equipment_designs::add_design_production(&mut w, CountryId(c), id, 5, 1.0, None, true).unwrap();
    let before = w.air.air_service.aircraft_service.named_stock(c, id);
    for _ in 0..30 {
        aoww_core::testkit::scenarios::production(&mut w);
    }
    assert!(w.air.air_service.aircraft_service.named_stock(c, id) > before);
    w.equipment.equipment_designs[c as usize].iter_mut().find(|d| d.id == id).unwrap().plan.stats.remove("air_defence");
    let before = w.production.production_lines[c as usize][0].progress;
    let total = w.pools.fighters[c as usize];
    aoww_core::testkit::scenarios::production(&mut w);
    assert_eq!(w.production.production_lines[c as usize][0].progress, before);
    assert_eq!(w.pools.fighters[c as usize], total);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
pub(in crate::sim) fn backend_batch_1011_air_real_defines_named_losses_and_save_continuation() {
    let (mut w, c, id, wing) = fighter_world();
    assert_eq!(
        (
            w.st.defines.air_accident_chance_base,
            w.st.defines.air_accident_balance,
            w.st.defines.air_accident_reliability,
            w.st.defines.air_accident_effect
        ),
        (0.1, 0.1, 2.0, 0.007)
    );
    assert!(w.st.on_actions.get("on_ace_killed_on_accident").is_some());
    assert!(crate::sim::equipment_inventory::equipment_design_any(&w, id).unwrap().plan.stats.contains_key("reliability"));
    for a in &mut w.air.wings {
        a.mission = AirMission::None;
    }
    assign_aircraft_models(&mut w, CountryId(c), wing, &[(Some(id), 100)]).unwrap();
    let index = w.air.wings.iter().position(|a| a.id == wing).unwrap();
    w.air.wings[index].mission = AirMission::AirSuperiority;
    w.air.wings[index].days_in_zone = 30;
    let zone = (0..w.st.num_air_zones as u16)
        .find(|&z| {
            w.air.wings[index].target_zone = Some(z);
            crate::sim::air_operations::air_mission_assessment(&w, &w.air.wings[index]).sorties > 0
        })
        .expect("real wing reaches at least one zone");
    w.air.wings[index].target_zone = Some(zone);
    // Fuel the actual airport store, so the measured sorties are not a shortage remainder.
    crate::testkit::fuel_fixture_airports(&mut w);
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.air_accident_chance_base = 100.0;
    d.air_accident_balance = 1.0;
    d.air_accident_effect = 0.002;
    let before = w.pools.fighters[c as usize];
    air_accidents(&mut w);
    let remaining = w.air.wings.iter().find(|a| a.id == wing).unwrap().count;
    assert!(remaining < 100);
    assert_eq!(before - w.pools.fighters[c as usize], (100 - remaining) as i32);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing).unwrap().batch_of(Some(id)), Some(remaining));
    w.air.air_service.aircraft_service.check_invariants(&service_source(&w)).unwrap();
    let mut b = Bin::writer();
    b.header(&mut crate::save::Header::default());
    aoww_core::testkit::steps::state_all(&mut w, &mut b);
    let mut loaded = w.clone();
    crate::testkit::decode_world(&mut loaded, b.written().unwrap()).unwrap();
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
    w.day += 1;
    loaded.day += 1;
    air_accidents(&mut w);
    air_accidents(&mut loaded);
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w));
}
