//! Actual v164 aviation/naval hour routing, paid receipts and save/thread continuation.
use aoww_core::save::Bin;
use aoww_core::sim::AirMission;
use aoww_core::sim::NavalMission;
use aoww_core::sim::World;
#[cfg(test)]
use aoww_core::testkit::scenarios::air_detection_at;
use aoww_core::testkit::scenarios::air_mission_assessment_at;
use aoww_core::testkit::scenarios::docked_enemy_ships;
use aoww_core::testkit::scenarios::step_air;
use aoww_core::testkit::scenarios::step_navy;
use aoww_core::testkit::steps::assign_aircraft_models;
use aoww_sim_politics::branch_experience::accrue_branch_experience;
use aoww_world::state::air_hour_runtime::AirWingClock;
use std::collections::BTreeMap;
use std::collections::BTreeSet;

#[test]
fn batch_completion_is_exact_and_unengaged_models_do_not_borrow_wing_disruption() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let wing = new_wing(&mut w, CountryId(0), 0, AirWingType::CAS, 10).id;
    w.air.hour_runtime.mission_completion.insert(wing, 0.25);
    assert_eq!(air_batch_mission_completion(&w, wing, None), 0.25);
    w.air.hour_runtime.batch_mission_completion.insert((wing, Some(17)), 0.1);
    assert_eq!(air_batch_mission_completion(&w, wing, Some(17)), 0.1);
    assert_eq!(air_batch_mission_completion(&w, wing, None), 1.0);
    assert_eq!(air_batch_mission_completion(&w, wing, Some(18)), 1.0);
    w.air.hour_runtime.batch_mission_completion.insert((wing, None), 0.7);
    assert_eq!(air_batch_mission_completion(&w, wing, None), 0.7);
    assert_eq!(air_batch_mission_completion(&w, wing + 1, Some(17)), 1.0);
}

#[test]
fn batch_completion_country_and_identity_cleanup_cannot_follow_an_old_holder() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.air.wings.clear();
    for owner in [0, 1, 1] {
        let wing = new_wing(&mut w, CountryId(owner), owner, AirWingType::CAS, 10);
        w.air.wings.push(wing);
    }
    let (first, second, third) = (w.air.wings[0].id, w.air.wings[1].id, w.air.wings[2].id);
    w.air.hour_runtime.wings = w.air.wings.iter().map(|w| AirWingClock { wing: w.id, owner: w.owner, ..Default::default() }).collect();
    for wing in [first, second, third] {
        w.air.hour_runtime.mission_completion.insert(wing, 0.2);
        w.air.hour_runtime.batch_mission_completion.insert((wing, None), 0.3);
    }
    clear_air_hour_country(&mut w, 0);
    assert_eq!(air_batch_mission_completion(&w, first, None), 1.0);
    assert_eq!(air_batch_mission_completion(&w, second, None), 0.3);
    w.air.wings[1].owner = 0;
    reconcile_air_hour_identities(&mut w);
    assert_eq!(air_batch_mission_completion(&w, second, None), 1.0);
    assert_eq!(air_batch_mission_completion(&w, third, None), 0.3, "another holder's same-window result survives the callback");
    reconcile_air_hour_identities(&mut w);
    assert_eq!(air_batch_mission_completion(&w, third, None), 0.3, "identity-neutral deadline reconciliation cannot restore full payload");
    w.air.hour_runtime.batch_mission_completion.insert((first, None), 0.1);
    w.air.hour_runtime.mission_completion.insert(first, 0.1);
    w.air.wings.retain(|w| w.id != first);
    clear_air_hour_country(&mut w, 0);
    assert!(!w.air.hour_runtime.batch_mission_completion.contains_key(&(first, None)));
    assert!(!w.air.hour_runtime.mission_completion.contains_key(&first));
    assert_eq!(air_batch_mission_completion(&w, third, None), 0.3);
}

#[test]
fn batch_completion_is_phase_local_and_full_load_discards_pending_inputs() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.air.wings.clear();
    let wing = new_wing(&mut w, CountryId(0), 0, AirWingType::CAS, 10);
    let id = wing.id;
    w.air.wings.push(wing);
    let bytes = aoww_core::testkit::world_bytes(&w);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    w.air.hour_runtime.mission_completion.insert(id, 0.5);
    w.air.hour_runtime.batch_mission_completion.insert((id, None), 0.25);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    assert_eq!(aoww_core::testkit::world_bytes(&w), bytes, "same-window inputs do not change the public save schema");
    let mut writer = Bin::writer();
    writer.header(&mut aoww_core::testkit::steps::save_header(&w));
    aoww_core::testkit::steps::state_all(&mut w.clone(), &mut writer);
    aoww_core::testkit::decode_world(&mut w, writer.written().unwrap()).unwrap();
    assert!(w.air.hour_runtime.batch_mission_completion.is_empty());
    assert!(w.air.hour_runtime.mission_completion.is_empty());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
}

use crate::air_operations_tests;
use aoww_core::save::Header;
use aoww_core::sim::AirWingType;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::Fleet;
use aoww_core::sim::WarMode;
use aoww_core::sim::Wars;
use aoww_core::sim::WeatherCondition;
use aoww_core::sim::carrier_recovery::tick_carrier_sortie_phases;
use aoww_core::sim::naval_ships::named_naval_zones;
use aoww_core::sim::raids;
use aoww_core::testkit::raid as raids_tests;
use aoww_core::testkit::scenarios::accrue_air_field_experience;
use aoww_core::testkit::scenarios::air_combat_hour;
use aoww_core::testkit::scenarios::air_detection_with_assessments;
use aoww_core::testkit::scenarios::air_search_detections;
use aoww_core::testkit::scenarios::air_search_hour;
use aoww_core::testkit::scenarios::air_strikes_hour;
use aoww_core::testkit::scenarios::aircraft_batch_mission_supported;
use aoww_core::testkit::scenarios::aircraft_batch_payload;
use aoww_core::testkit::scenarios::aircraft_batch_reaches;
use aoww_core::testkit::scenarios::aircraft_wing_batches;
use aoww_core::testkit::scenarios::apply_carrier_cycle_losses;
use aoww_core::testkit::scenarios::gain_air_wing_xp;
use aoww_core::testkit::scenarios::naval_operations_hour;
use aoww_core::testkit::scenarios::prepare_air_flights_day;
use aoww_core::testkit::scenarios::refresh_air_operation_presence;
use aoww_core::testkit::scenarios::refresh_air_operation_presence_with_assessments;
use aoww_core::testkit::scenarios::refresh_air_presence_and_resolve_strikes;
use aoww_core::testkit::scenarios::tick_carrier_recoveries;
use aoww_core::testkit::scenarios::tick_naval_search;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_core::testkit::steps::new_wing;
use aoww_sim_naval_air::air_hour_runtime::air_batch_mission_completion;
use aoww_sim_naval_air::air_hour_runtime::clear_air_hour_country;
use aoww_sim_naval_air::air_hour_runtime::reconcile_air_hour_identities;
use aoww_sim_naval_air::air_hour_runtime::state_air_hour_runtime;
use std::sync::Arc;

fn aviation(mixed: bool) -> World {
    let mut w = aoww_core::testkit::aircraft::fixture();
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.air.wings.clear();
    w.pools.fighters.fill(0);
    let st = Arc::make_mut(&mut w.st);
    st.prov_air_zone.fill(0);
    st.state_air_zone.fill(0);
    st.num_air_zones = 1;
    st.aircraft_catalog = Arc::new(st.aircraft_catalog.as_ref().as_ref().map(|c| {
        let mut c = c.clone();
        c.airframes.get_mut("test_plane").unwrap().stats.insert("air_range".into(), "100000".into());
        c
    }));
    let d = Arc::make_mut(&mut st.defines);
    d.air_accident_chance_base = 0.0;
    d.air_detect_night = 0.0;
    d.air_detect_occupation = 0.2;
    d.air_detect_radar = 0.0;
    d.air_detect_aircrafts = 0.2;
    d.air_detect_efficiency_base = 1.0;
    d.air_detect_efficiency_radar = 0.0;
    d.air_detect_efficiency_random = 0.0;
    d.air_damage_scale = 0.5;
    w.pools.fuel.fill(1_000_000);
    w.buildings.state_air_base.fill(10);
    for owner in [0u16, 1] {
        let base = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == owner).unwrap();
        let mut wing = new_wing(&mut w, CountryId(owner), base as u16, AirWingType::Fighter, 200);
        wing.target_zone = Some(0);
        wing.days_in_zone = 90;
        let id = wing.id;
        w.air.wings.push(wing);
        if mixed && owner == 0 {
            w.pools.fighters[owner as usize] += 200;
        } else {
            let (model, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(
                &mut w,
                CountryId(owner),
                "test_plane",
                "Hourly fighter",
                &BTreeMap::from([("fixed_main_weapon_slot".into(), "gun".into())]),
            )
            .unwrap();
            change_named_aircraft_stock(&mut w, CountryId(owner), model, EquipmentType::Fighter, 200).unwrap();
            assign_aircraft_models(&mut w, CountryId(owner), id, &[(Some(model), 200)]).unwrap();
        }
    }
    w.wars.declare(0, 1);
    step_air(&mut w);
    w
}
fn military_hour(w: &mut World, hour: u64) {
    w.event_queue.script_military_hour = Some(hour);
    tick_carrier_recoveries(w, hour);
    tick_carrier_sortie_phases(w, hour);
    air_search_hour(w, hour);
    tick_naval_search(w, hour);
    naval_operations_hour(w, hour);
    air_combat_hour(w, hour);
    air_strikes_hour(w, hour);
}
fn operation_split_bomber() -> World {
    let mut w = air_operations_tests::fixture(300.0, &[4, 7]);
    let mut wing = new_wing(&mut w, CountryId(0), 0, AirWingType::StrategicBomber, 800);
    wing.target_zone = Some(1);
    wing.mission = AirMission::StrategicBombing;
    w.air.wings.push(wing);
    w.pools.bombers[0] = 800;
    w.wars.declare(0, 1);
    for &p in &w.st.states[1].provinces {
        w.controller[p as usize] = aoww_types::CountryId(1);
    }
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).air_accident_chance_base = 0.0;
    w
}

#[test]
fn search_phase_assessments_match_fresh_detection_and_presence_then_expire() {
    let mut w = aviation(false);
    for hour in [0, 7, 8, 23, 24] {
        w.air.hour_runtime.hour = Some(hour);
        prepare_air_flights_day(&mut w);
        // Force stale stored values: both paths must use live paid assessments.
        for wing in &mut w.air.wings {
            wing.mission_efficiency = 100;
        }
        let assessments: Vec<_> = w.air.wings.iter().map(|wing| air_mission_assessment_at(&w, wing, hour)).collect();
        let expected: Vec<_> = (0..2).map(|owner| air_detection_at(&w, CountryId(owner), 0, hour)).collect();
        let mut fresh = w.clone();
        refresh_air_operation_presence(&mut fresh);
        refresh_air_operation_presence_with_assessments(&mut w, &assessments);
        assert_eq!(w.war.zones.air_superiority, fresh.war.zones.air_superiority);
        assert_eq!(w.war.zones.cas, fresh.war.zones.cas);
        assert_eq!(w.war.zones.bombers, fresh.war.zones.bombers);
        assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&fresh));
        for owner in 0..2 {
            assert_eq!(air_detection_with_assessments(&w, CountryId(owner), 0, hour, &assessments), expected[owner as usize]);
            assert_eq!(
                air_detection_at(&w, CountryId(owner), 0, hour),
                expected[owner as usize],
                "presence refresh cannot invalidate these assessments"
            );
        }
        // No persistent cache: changed weather and aircraft must be observed by
        // public queries and the following search, including in the same hour.
        let wing = &w.air.wings[0];
        let model = aircraft_wing_batches(&w, wing)[0].0.unwrap();
        let losses = BTreeMap::from([((wing.owner, wing.id, model), wing.count / 2)]);
        assert!(apply_carrier_cycle_losses(&mut w, &losses));
        w.state_grid.weather.fill(WeatherCondition::MonsoonRain);
        let next: Vec<_> = w.air.wings.iter().map(|wing| air_mission_assessment_at(&w, wing, hour)).collect();
        assert_ne!(assessments[0], next[0]);
        for owner in 0..2 {
            assert_eq!(
                air_detection_with_assessments(&w, CountryId(owner), 0, hour, &next),
                air_detection_at(&w, CountryId(owner), 0, hour)
            );
        }
    }
}
#[test]
fn air_search_parallel_detection_matches_serial_queries_without_mutation() {
    let pools: Vec<_> = [1, 8].into_iter().map(|threads| rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap()).collect();
    for allied in [false, true] {
        let mut w = aviation(false);
        if allied {
            w.wars = Wars::new(w.st.n_countries);
            w.diplomacy.factions.leader[0] = Some(0);
            w.diplomacy.factions.leader[1] = Some(0);
            assert!(aoww_core::sim::world_autonomy::is_ally(&w, 0, 1));
        }
        w.buildings.state_radar.fill(2);
        let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
        d.air_detect_radar = 0.3;
        d.air_detect_night = -0.1;
        d.air_detect_efficiency_base = 0.3;
        d.air_detect_efficiency_radar = 0.2;
        d.air_detect_efficiency_random = 0.2;
        let seed = w;
        // Include an invalid target and a dead owner in the direct immutable
        // query oracle, even though search excludes their blocked wings.
        for dead in [false, true] {
            for hour in [0, 7, 8, 23, 24, 32] {
                // Every case starts with a fresh legal physical ledger; its
                // paid-flight day can never run backwards across scenarios.
                let mut w = seed.clone();
                w.day = (hour / 24) as u32;
                w.event_queue.script_military_hour = Some(hour);
                w.air.hour_runtime.hour = Some(hour);
                prepare_air_flights_day(&mut w);
                w.state_grid.weather.fill(if hour < 24 { WeatherCondition::Clear } else { WeatherCondition::MonsoonRain });
                // Dead-owner handling is a direct query-only guard test. Do
                // not serialize or advance a country without its cleanup.
                w.alive[1] = !dead;
                let assessments: Vec<_> = w.air.wings.iter().map(|wing| air_mission_assessment_at(&w, wing, hour)).collect();
                let keys = [(0, 0), (0, 1), (u16::MAX, 0)];
                let before = (!dead).then(|| (aoww_core::sim::world_day::checksum(&w), aoww_core::testkit::world_bytes(&w)));
                for len in [0, 1, keys.len()] {
                    let keys = &keys[..len];
                    let expected: Vec<_> = keys.iter().map(|&(zone, owner)| air_detection_at(&w, CountryId(owner), zone, hour)).collect();
                    for pool in &pools {
                        let actual = pool.install(|| air_search_detections(&w, keys, hour, &assessments));
                        assert_eq!(actual, expected, "allied={allied}, dead={dead}, hour={hour}, keys={len}");
                    }
                }
                if let Some((checksum, bytes)) = before {
                    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
                    assert_eq!(aoww_core::testkit::world_bytes(&w), bytes, "parallel assessment cannot mutate saves or RNG");
                }
            }
        }
    }
}
#[test]
fn air_search_parallel_windows_thread_bytes_and_full_save_boundary_agree() {
    let one_pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight_pool = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    for allied in [false, true] {
        let mut seed = aviation(false);
        if allied {
            seed.wars = Wars::new(seed.st.n_countries);
            seed.diplomacy.factions.leader[0] = Some(0);
            seed.diplomacy.factions.leader[1] = Some(0);
        }
        let mut one = seed.clone();
        let mut eight = seed.clone();
        for hour in 0..24 {
            for (world, pool) in [(&mut one, &one_pool), (&mut eight, &eight_pool)] {
                // Existing physical wings remain intact while eligibility
                // changes from two keys to one and back at window boundaries.
                world.air.wings[1].mission = match hour {
                    8 => AirMission::None,
                    16 => AirMission::Training,
                    _ => AirMission::AirSuperiority,
                };
                world.event_queue.script_military_hour = Some(hour);
                pool.install(|| air_search_hour(world, hour));
                assert_eq!(world.air.hour_runtime.windows.len(), if matches!(hour, 8 | 16) { 1 } else { 2 });
            }
            assert_eq!(one.air.hour_runtime.windows, eight.air.hour_runtime.windows);
            assert_eq!(one.air.hour_runtime.detection, eight.air.hour_runtime.detection);
            assert_eq!(aoww_core::sim::world_day::checksum(&one), aoww_core::sim::world_day::checksum(&eight));
            assert_eq!(aoww_core::testkit::world_bytes(&one), aoww_core::testkit::world_bytes(&eight));
        }
        one.day = 1;
        one.event_queue.script_military_hour = None;
        eight.day = 1;
        eight.event_queue.script_military_hour = None;
        let path = aoww_core::testkit::TempSave::new("air-search-parallel");
        aoww_core::sim::save_state::save_to(&one, &path).unwrap();
        let mut loaded = seed;
        aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
        assert_eq!(aoww_core::testkit::world_bytes(&one), aoww_core::testkit::world_bytes(&loaded));
        for hour in 24..=32 {
            for (world, pool) in [(&mut one, &one_pool), (&mut eight, &eight_pool), (&mut loaded, &eight_pool)] {
                world.event_queue.script_military_hour = Some(hour);
                pool.install(|| air_search_hour(world, hour));
            }
            assert_eq!(one.air.hour_runtime.windows, eight.air.hour_runtime.windows);
            assert_eq!(one.air.hour_runtime.detection, loaded.air.hour_runtime.detection);
            assert_eq!(aoww_core::sim::world_day::checksum(&one), aoww_core::sim::world_day::checksum(&loaded));
            assert_eq!(aoww_core::testkit::world_bytes(&one), aoww_core::testkit::world_bytes(&eight));
            assert_eq!(aoww_core::testkit::world_bytes(&one), aoww_core::testkit::world_bytes(&loaded));
        }
        let windows = &one.air.hour_runtime.windows;
        assert_eq!((windows[0].owner, windows[0].start, windows[0].due), (0, 32, 40));
        assert_eq!((windows[1].owner, windows[1].start, windows[1].due), (1, 25, 33));
    }
}
#[test]
fn air_operation_presence_refresh_keeps_filtered_bombers_without_resolving_strikes() {
    let mut w = operation_split_bomber();
    step_air(&mut w);
    w.air.hour_runtime.hour = Some(0);
    w.air.hour_runtime.strike_filter = Some(BTreeSet::new());
    let assessment = air_mission_assessment_at(&w, &w.air.wings[0], 0);
    assert!(assessment.blocked.is_none());
    let planes = aoww_air_combat::sortie_planes(w.air.wings[0].count, assessment.efficiency) as i32;
    assert!(planes > 0);
    let buildings = (w.buildings.state_civ.clone(), w.buildings.state_mil.clone());
    let fuel = w.pools.fuel.clone();
    refresh_air_operation_presence(&mut w);
    assert_eq!(w.war.zones.bombers[1][0], planes, "strike filtering cannot remove regional presence");
    assert_eq!(w.air.wings[0].mission_efficiency, assessment.efficiency);
    assert_eq!((w.buildings.state_civ.clone(), w.buildings.state_mil.clone()), buildings);
    assert!(w.air.bombing_runtime.fractions.is_empty());
    assert_eq!(w.air.hour_runtime.last_strike_hour, None);
    refresh_air_presence_and_resolve_strikes(&mut w);
    assert_eq!(w.war.zones.bombers[1][0], planes);
    assert_eq!((w.buildings.state_civ.clone(), w.buildings.state_mil.clone()), buildings);
    assert!(w.air.bombing_runtime.fractions.is_empty(), "an empty strike filter still excludes damage");
    assert_eq!(w.pools.fuel, fuel, "neither presence wrapper repays daily flight fuel");
    assert_eq!(w.day, 0);
}
#[test]
fn air_operation_split_strikes_wait_for_first_window_and_deduplicate_hour_eight() {
    let mut w = operation_split_bomber();
    step_air(&mut w);
    let fuel = w.pools.fuel.clone();
    for hour in 0..8 {
        w.event_queue.script_military_hour = Some(hour);
        air_search_hour(&mut w, hour);
        air_strikes_hour(&mut w, hour);
        assert!(w.air.bombing_runtime.fractions.is_empty(), "no bombing damage before the complete strike window");
    }
    let id = w.air.wings[0].id;
    assert_eq!(w.air.hour_runtime.wings.iter().find(|r| r.wing == id).unwrap().next_strike, 8);
    w.event_queue.script_military_hour = Some(8);
    air_search_hour(&mut w, 8);
    air_strikes_hour(&mut w, 8);
    assert!(w.war.zones.bombers[1][0] > 0);
    assert!(
        w.air.bombing_runtime.fractions.iter().any(|r| r.state == 1 && r.hp_micro > 0),
        "the explicit strike wrapper must resolve the actual reachable target at h8"
    );
    assert_eq!(w.air.hour_runtime.wings.iter().find(|r| r.wing == id).unwrap().next_strike, 16);
    assert_eq!(w.air.hour_runtime.last_strike_hour, Some(8));
    assert_eq!(w.pools.fuel, fuel, "the completed strike does not repay its physical sorties");
    let settled = aoww_core::testkit::world_bytes(&w);
    air_search_hour(&mut w, 8);
    air_strikes_hour(&mut w, 8);
    assert_eq!(aoww_core::testkit::world_bytes(&w), settled, "same-hour replay cannot repeat damage or payment");
    assert_eq!(w.day, 0);
}
fn add_cas(w: &mut World) -> u32 {
    let base = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(w, s) == 0).unwrap();
    let (model, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(
        w,
        CountryId(0),
        "test_plane",
        "Hourly CAS",
        &BTreeMap::from([("fixed_main_weapon_slot".into(), "bombs".into())]),
    )
    .unwrap();
    change_named_aircraft_stock(w, CountryId(0), model, EquipmentType::Cas, 40).unwrap();
    let mut wing = new_wing(w, CountryId(0), base as u16, AirWingType::CAS, 40);
    wing.target_zone = Some(0);
    wing.days_in_zone = 90;
    let id = wing.id;
    w.air.wings.push(wing);
    assign_aircraft_models(w, CountryId(0), id, &[(Some(model), 40)]).unwrap();
    gain_air_wing_xp(w, id, w.st.defines.air_wing_xp_levels[1] as f64 + 1.0, w.st.defines.air_wing_xp_max as f64);
    id
}
fn runtime_bytes(w: &mut World) -> Result<Vec<u8>, String> {
    let mut b = Bin::writer();
    b.header(&mut Header::default());
    state_air_hour_runtime(w, &mut b);
    b.written().map_err(String::from)
}
#[test]
fn air_country_field_xp_budget_survives_save_and_excludes_training() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.air.experience[0] = 0;
    w.experience.branch_experience_carry[0][1] = 0;
    accrue_air_field_experience(&mut w, CountryId(0), 0.005);
    assert_eq!(w.air.experience[0], 0);
    assert_eq!(w.experience.branch_experience_carry[0][1], 5_000);
    let bytes = runtime_bytes(&mut w).unwrap();
    let mut restored = w.clone();
    restored.air.hour_runtime = Default::default();
    let mut b = Bin::reader(bytes);
    b.header(&mut Header::default());
    state_air_hour_runtime(&mut restored, &mut b);
    b.done().unwrap();
    accrue_branch_experience(&mut restored, CountryId(0), true, 3.0);
    accrue_air_field_experience(&mut restored, CountryId(0), 20.0);
    assert_eq!(restored.air.experience[0], 500, "passive/training budget and native field cap are independent");
    assert_eq!(restored.experience.branch_experience_carry[0][1], 0);
    accrue_air_field_experience(&mut restored, CountryId(0), 20.0);
    assert_eq!(restored.air.experience[0], 500);
    restored.day += 1;
    accrue_air_field_experience(&mut restored, CountryId(0), 0.005);
    assert_eq!(restored.experience.branch_experience_carry[0][1], 5_000);
    assert_eq!(restored.air.hour_runtime.daily_country_xp[0].micro, 5_000);
    clear_air_hour_country(&mut restored, 0);
    assert!(restored.air.hour_runtime.daily_country_xp.is_empty());
    let mut malformed = w.clone();
    malformed.air.hour_runtime.daily_country_xp[0].day = w.day + 1;
    assert!(runtime_bytes(&mut malformed).is_err());
    let mut malformed = w.clone();
    malformed.air.hour_runtime.daily_country_xp[0].micro = 2_000_001;
    assert!(runtime_bytes(&mut malformed).is_err());
}
#[test]
fn air_hour_runtime_full_window_search_real_named_and_mixed_combat_and_no_same_hour_replay() {
    for mixed in [false, true] {
        let mut w = aviation(mixed);
        let initial = w.pools.fighters.clone();
        let fuel = w.pools.fuel.clone();
        let p = air_detection_at(&w, CountryId(0), 0, 0).chance;
        for h in 0..8 {
            military_hour(&mut w, h);
            assert_eq!(w.pools.fighters, initial, "no combat before the complete eight-hour window");
        }
        let search = w.air.hour_runtime.windows.iter().find(|r| r.owner == 0).unwrap();
        assert!((search.no_contact - (1.0 - p).powi(8)).abs() < 1e-12);
        military_hour(&mut w, 8);
        assert!(
            w.pools.fighters[0] < initial[0] || w.pools.fighters[1] < initial[1],
            "the actual named/mixed adapter must consume real aircraft"
        );
        assert_eq!(w.pools.fuel, fuel, "hourly phases do not repay the daily flight request");
        aoww_core::testkit::assert_world_unchanged!(w, military_hour(&mut w, 8));
    }
}
#[test]
fn air_hour_runtime_port_deadline_is_sixteen_hours_and_survives_the_day_boundary() {
    let mut w = aviation(false);
    let id = w.air.wings[0].id;
    // The clock is tested independently of target availability: no docked hull can mint a completion.
    w.air.wings[0].mission = AirMission::PortStrike;
    military_hour(&mut w, 0);
    assert_eq!(w.air.hour_runtime.wings.iter().find(|r| r.wing == id).unwrap().next_strike, 16);
    for h in 1..24 {
        military_hour(&mut w, h);
    }
    assert_eq!(w.air.hour_runtime.wings.iter().find(|r| r.wing == id).unwrap().next_strike, 32);
    w.day = 1;
    w.event_queue.script_military_hour = None;
    let bytes = runtime_bytes(&mut w).unwrap();
    let mut restored = w.clone();
    restored.air.hour_runtime = Default::default();
    let mut b = Bin::reader(bytes);
    b.header(&mut Header::default());
    state_air_hour_runtime(&mut restored, &mut b);
    b.done().unwrap();
    military_hour(&mut restored, 24);
    assert_eq!(restored.air.hour_runtime.wings.iter().find(|r| r.wing == id).unwrap().next_strike, 32);
}
#[test]
fn air_hour_runtime_anonymous_navy_accumulates_small_losses_and_deduplicates_hour() {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    w.air.wings.clear();
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = Default::default();
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    w.wars.declare(0, 1);
    for owner in [0u16, 1] {
        let base = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == owner).unwrap();
        Arc::make_mut(&mut w.st).naval_bases[base as usize] = 1;
        let id = w.naval.fleet_registry.next_fleet_id;
        w.naval.fleet_registry.next_fleet_id += 1;
        w.naval.fleet_registry.fleets.push(Fleet {
            id,
            owner,
            base_prov: base,
            capitals: 0,
            screens: 2,
            submarines: 0,
            target_zone: Some(0),
            mission: NavalMission::Patrol,
            mission_efficiency: 100,
        });
        w.pools.ships[owner as usize] = 2;
    }
    let mut mixed = w.clone();
    let port = mixed.naval.fleet_registry.fleets.iter().find(|f| f.owner == 1).unwrap().base_prov;
    let mut catalog = aoww_core::naval_ship_catalog::ShipCatalog::default();
    catalog.hulls.insert(
        "hour_screen".into(),
        aoww_core::naval_ship_catalog::HullDef {
            name: "hour_screen".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([("max_strength".into(), 100.0), ("naval_speed".into(), 20.0)]),
            ..Default::default()
        },
    );
    Arc::make_mut(&mut mixed.st).naval_catalog = Arc::new(catalog);
    let mut ships = Vec::new();
    for i in 0..2 {
        ships.push(
            mixed
                .naval
                .runtime
                .register(aoww_core::naval_ship_runtime::ShipDraft {
                    owner: 1,
                    class: "screen_ship".into(),
                    role: aoww_core::naval_ship_catalog::ShipRole::Screen,
                    hull: "hour_screen".into(),
                    variant: None,
                    name: format!("Mixed screen {i}"),
                    fleet: None,
                    home_port: Some(port),
                    hp: 100.0,
                    hp_max: 100.0,
                    experience: 0.0,
                    pride: false,
                })
                .unwrap()
                .0,
        );
    }
    mixed.pools.ships[1] += 2;
    let fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut mixed, CountryId(1), port, &ships).unwrap();
    let f = mixed.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap();
    f.target_zone = Some(0);
    f.mission = NavalMission::Patrol;
    mixed.naval.fleet_registry.fleets.sort_by_key(|f| u8::from(!mixed.naval.fleets.contains_key(&f.id)));
    step_navy(&mut mixed);
    assert!(!named_naval_zones(&mixed).contains(&0));
    Arc::make_mut(&mut Arc::make_mut(&mut mixed.st).defines).naval_search.base = 10_000.0;
    for h in 0..24 {
        mixed.event_queue.script_military_hour = Some(h);
        tick_naval_search(&mut mixed, h);
        naval_operations_hour(&mut mixed, h);
    }
    assert!(
        ships.iter().any(|&id| mixed.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(id)).unwrap().status
            == aoww_core::naval_ship_runtime::ShipStatus::Sunk),
        "the mixed hourly aggregate must resolve its loss to a real named hull"
    );
    assert_eq!(mixed.pools.ships[1], 3);
    step_navy(&mut w);
    let initial = w.pools.ships.clone();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).naval_search.base = 10_000.0;
    for h in 0..23 {
        w.event_queue.script_military_hour = Some(h);
        tick_naval_search(&mut w, h);
        naval_operations_hour(&mut w, h);
        assert_eq!(w.pools.ships, initial);
    }
    tick_naval_search(&mut w, 23);
    naval_operations_hour(&mut w, 23);
    assert!(w.pools.ships[0] < initial[0] && w.pools.ships[1] < initial[1]);
    aoww_core::testkit::assert_world_unchanged!(w, naval_operations_hour(&mut w, 23));
    assert!(w.air.hour_runtime.naval_carries.iter().all(|r| r.owed.iter().all(|&n| n < 24)));
}
fn run_day(w: &mut World, threads: usize) {
    rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
        step_air(w);
        step_navy(w);
        aoww_core::testkit::steps::rebuild_front(w);
        aoww_core::testkit::steps::hours(w);
        w.day += 1;
        w.event_queue.script_military_hour = None;
    });
}
#[test]
fn air_hour_runtime_nonempty_hours_thread_bytes_and_full_save_continuation_agree() {
    let mut seed = aviation(false);
    add_cas(&mut seed);
    let initial = seed.pools.fighters.clone();
    let mut one = seed.clone();
    let mut eight = seed.clone();
    run_day(&mut one, 1);
    run_day(&mut eight, 8);
    assert!(one.pools.fighters[0] < initial[0] || one.pools.fighters[1] < initial[1]);
    assert_eq!(aoww_core::sim::world_day::checksum(&one), aoww_core::sim::world_day::checksum(&eight));
    assert_eq!(aoww_core::testkit::world_bytes(&one), aoww_core::testkit::world_bytes(&eight));
    let path = aoww_core::testkit::TempSave::new("v164-air-hour");
    aoww_core::sim::save_state::save_to(&one, &path).unwrap();
    let mut loaded = seed.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&one), aoww_core::sim::world_day::checksum(&loaded));
    assert_eq!(aoww_core::testkit::world_bytes(&one), aoww_core::testkit::world_bytes(&loaded));
    run_day(&mut one, 1);
    run_day(&mut loaded, 8);
    assert_eq!(aoww_core::sim::world_day::checksum(&one), aoww_core::sim::world_day::checksum(&loaded));
    assert_eq!(aoww_core::testkit::world_bytes(&one), aoww_core::testkit::world_bytes(&loaded));
}
#[test]
fn air_hour_runtime_actual_hours_cas_first_window_and_saved_cross_day_open_at_due_hour() {
    let mut seed = aviation(false);
    for wing in &mut seed.air.wings {
        wing.mission = AirMission::None;
    }
    let cas = add_cas(&mut seed);
    let province = seed.capital[0];
    seed.air.hour_runtime.support_probe = Some((0, province.raw()));
    let mut first = seed.clone();
    run_day(&mut first, 1);
    for h in 0..8 {
        assert_eq!(first.air.hour_runtime.support_samples.iter().find(|s| s.0 == h).unwrap().1, (0.0, 0.0));
    }
    let support = first.air.hour_runtime.support_samples.iter().find(|s| s.0 == 8).unwrap().1;
    assert!(support.0 > 0.0 && support.1 > 0.0, "actual World::hours must make CAS available to its land batch at h8");
    for h in 9..16 {
        assert_eq!(
            first.air.hour_runtime.support_samples.iter().find(|s| s.0 == h).unwrap().1,
            (0.0, 0.0),
            "one CAS strike window cannot be refilled every land hour"
        );
    }
    assert!(first.air.hour_runtime.support_samples.iter().find(|s| s.0 == 16).unwrap().1.0 > 0.0);

    let mut crossing = seed;
    crossing.air.hour_runtime.support_samples.clear();
    // A real mission activated at h20 has its first full window at absolute h28.
    military_hour(&mut crossing, 20);
    assert_eq!(crossing.air.hour_runtime.wings.iter().find(|r| r.wing == cas).unwrap().combat_ready, 28);
    for h in 21..24 {
        military_hour(&mut crossing, h);
    }
    crossing.day = 1;
    crossing.event_queue.script_military_hour = None;
    let path = aoww_core::testkit::TempSave::new("v164-cas-window");
    aoww_core::sim::save_state::save_to(&crossing, &path).unwrap();
    let mut loaded = crossing.clone();
    loaded.air.hour_runtime = Default::default();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    loaded.air.hour_runtime.support_probe = Some((0, province.raw()));
    crossing.air.hour_runtime.support_samples.clear();
    run_day(&mut crossing, 1);
    run_day(&mut loaded, 8);
    for h in 24..28 {
        assert_eq!(loaded.air.hour_runtime.support_samples.iter().find(|s| s.0 == h).unwrap().1, (0.0, 0.0));
    }
    let support = loaded.air.hour_runtime.support_samples.iter().find(|s| s.0 == 28).unwrap().1;
    assert!(support.0 > 0.0 && support.1 > 0.0);
    assert_eq!(aoww_core::testkit::world_bytes(&crossing), aoww_core::testkit::world_bytes(&loaded));
    assert_eq!(aoww_core::sim::world_day::checksum(&crossing), aoww_core::sim::world_day::checksum(&loaded));
}
#[test]
fn air_hour_runtime_actual_hours_final_raid_return_deletes_cargo_clocks_and_saves_without_repayment() {
    let mut w = aviation(false);
    let wing = *w.air.wings.iter().find(|a| a.owner == 0).unwrap();
    let model = *w.air.air_service.aircraft_service.wing_assignment(wing.id).unwrap().named.keys().next().unwrap();
    let unit = raids::RaidUnit { kind: raids::RaidUnit::WING, id: wing.id };
    let source = aoww_core::sim::raids::setup::air_base_location(&w, wing.base_state as usize).unwrap().province;
    let target = w.capital[1];
    let (raid_world, _, _, _) = raids_tests::world();
    let mut catalog = (*raid_world.st.raids).clone();
    let def = &mut catalog.types[0];
    def.unit_requirements = vec![aoww_core::raids::UnitRequirement {
        equipment_types: vec!["test_plane".into()],
        amount: aoww_core::raids::Bounds { min: 2.0, max: None },
        ..Default::default()
    }];
    def.essential_equipment = BTreeMap::from([("fighter_equipment".into(), 3)]);
    def.additional_equipment = BTreeMap::from([("fighter_equipment".into(), 6)]);
    def.outcomes[2].actor_effects = None;
    def.outcomes[2].victim_effects = None;
    Arc::make_mut(&mut w.st).raids = Arc::new(catalog);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).raid_unit_speed_multiplier = 1.0;
    w.experience.command_power[0] = aoww_core::sim::world_country::command_power_cap(&w, 0);
    change_named_aircraft_stock(&mut w, CountryId(0), model, EquipmentType::Fighter, 6).unwrap();
    w.divisions.clear();
    w.army_command.armies.clear();
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.pools.fuel.fill(200_000);
    // Freeze a real twelve-hour outbound route. The symmetric return then
    // lands at the actual World::hours final absolute boundary, h24.
    let travel = aoww_core::sim::raids::execution::raid_travel(&w, 0, &w.st.raids.types[0], source, target.raw(), unit, &[]).unwrap();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).raid_unit_speed_multiplier =
        (travel.distance_km / (11.5 * travel.speed_kmh)) as f32;
    let command_before = w.experience.command_power.clone();
    let id = aoww_core::sim::raids::setup::create_raid(&mut w, 0, 0, target.raw(), source, unit, 0).unwrap();
    let reserved_command = w.war.conflicts.active_raids[0].command_power;
    assert_eq!(reserved_command, 1000, "the existing raid rule reserves ten command power in hundredths");
    assert_eq!(command_before[0] - w.experience.command_power[0], reserved_command);
    raids_tests::prepare_raid(&mut w, id);
    aoww_core::sim::raids::execution::launch_raid(&mut w, 0, id).unwrap();
    assert_eq!(w.war.conflicts.active_raids[0].remaining_hours, 12);
    let cargo: Vec<_> = w.war.conflicts.active_raids[0].cargo.iter().filter_map(|c| c.wing).collect();
    assert!(!cargo.is_empty());
    air_search_hour(&mut w, 0);
    assert!(
        cargo.iter().all(|&id| w.air.hour_runtime.wings.iter().any(|r| r.wing == id)),
        "the real reserved cargo must first acquire clocks before return removes it"
    );
    let mut boundary = w.clone();
    for hour in 1..24 {
        boundary.event_queue.script_military_hour = Some(hour);
        aoww_core::testkit::scenarios::tick_raid_travel(&mut boundary, hour);
    }
    assert_eq!(boundary.war.conflicts.raid_history[0].hour, 12);
    assert!(boundary.war.conflicts.active_raids[0].returning);
    assert_eq!(boundary.war.conflicts.active_raids[0].remaining_hours, 1);
    assert!(
        cargo.iter().all(|&id| boundary.air.wings.iter().any(|a| a.id == id)),
        "cargo identity must still exist at h23; only the final h24 boundary releases it"
    );
    let fuel = w.pools.fuel.clone();
    let aircraft = w.pools.fighters[0];
    aoww_core::testkit::steps::hours(&mut w);
    assert!(w.war.conflicts.active_raids.is_empty(), "the actual frozen return must finish at h24");
    assert_eq!(w.event_queue.script_military_hour, Some(24));
    assert_eq!(w.war.conflicts.raid_history.len(), 1);
    assert_eq!(w.war.conflicts.raid_history[0].hour, 12);
    assert_eq!(w.pools.fighters[0], aircraft - 3, "the six physical cargo planes suffer three actual losses");
    assert_eq!(
        w.air.air_service.aircraft_service.named_stock(0, model),
        3,
        "only the three surviving physical cargo planes return to stock"
    );
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(unit.id).unwrap().total(), wing.count);
    assert!(cargo.iter().all(|&id| !w.air.wings.iter().any(|a| a.id == id)
        && w.air.air_service.aircraft_service.wing_assignment(id).is_none()
        && !w.air.hour_runtime.wings.iter().any(|r| r.wing == id)
        && !w.air.hour_runtime.sorties.iter().any(|r| r.wing == id)));
    assert_eq!(w.pools.fuel, fuel, "returning aircraft do not refund or charge flight fuel");
    assert_eq!(w.experience.command_power, command_before, "the raid releases exactly its previously reserved command power once");
    w.day += 1;
    w.event_queue.script_military_hour = None;
    let path = aoww_core::testkit::TempSave::new("v164-final-raid-clock");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.air.hour_runtime = Default::default();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&loaded));
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&loaded));
    let settled = aoww_core::testkit::world_bytes(&loaded);
    aoww_core::testkit::scenarios::tick_raid_travel(&mut loaded, 24);
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), settled, "a completed saved return neither charges nor refunds twice");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed native aviation defines")]
fn air_hour_runtime_native_defines_actual_hours_eight_sixteen_and_modified_port_twenty_four() {
    let dir = aoww_core::testkit::game_dir().expect("requires installed native aviation defines");
    let sections = aoww_core::defines::read_sections(&dir.join("common/defines"));
    let air = sections.get("NAIR").expect("native NAir section");
    for (key, value) in
        [("HOURS_DELAY_AFTER_EACH_COMBAT", "4"), ("PORT_STRIKES_DELAY_MULTIPLIER", "2"), ("CARRIER_HOURS_DELAY_AFTER_EACH_COMBAT", "3")]
    {
        assert_eq!(air.get(key).map(String::as_str), Some(value), "native {key}");
    }
    let loaded = aoww_core::defines::load(&dir.join("common/defines")).unwrap();
    assert_eq!(
        (loaded.air_hours_delay_after_combat, loaded.air_port_strikes_delay_multiplier, loaded.carrier_battle.combat_delay),
        (4.0, 2.0, 3)
    );
    // The chosen 0/0/0/2/1 policy totals three hours; this comparison supplies
    // no claim that native data specifies its individual flight stages.
    assert_eq!(2 + 1, loaded.carrier_battle.combat_delay);
    for multiplier in [2.0, 3.0] {
        let (mut w, fighter, _, target) = aoww_core::testkit::carrier::fixture();
        w.air.wings.iter_mut().find(|a| a.id == fighter).unwrap().mission = AirMission::None;
        // The shared design fixture only gives torpedoes naval_bomber.
        // This port test declares its own explicit port capability and payload
        // before the real designer snapshots the model; no mission borrows stats.
        let mut planes = aoww_core::sim::aircraft_designs::aircraft_catalog(&w).unwrap().clone();
        let torpedo = planes.modules.get_mut("torpedo").unwrap();
        for (name, text) in [
            ("allow_mission_type", "port_strike"),
            (
                "mission_type_stats",
                "limit={port_strike} add_stats={weight=5 naval_strike_attack=10} add_average_stats={naval_strike_targetting=10}",
            ),
        ] {
            let (block, warnings) = aoww_core::pdx::parse(text);
            assert!(warnings.is_empty());
            torpedo.restrictions.push(aoww_core::aircraft_catalog::NamedScript {
                name: name.into(),
                script: aoww_core::pdx::Script::from_block(&block, &Default::default()),
            });
        }
        Arc::make_mut(&mut w.st).aircraft_catalog = Arc::new(Some(planes));
        let mut rules = loaded.clone();
        rules.air_port_strikes_delay_multiplier = multiplier;
        rules.air_accident_chance_base = 0.0; // Isolate timing from unrelated random attrition.
        Arc::make_mut(&mut w.st).defines = Arc::new(rules);
        w.buildings.state_air_base.fill(10);
        w.pools.fuel.fill(1_000_000);
        w.wars.declare(0, 1);
        let base = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 1).unwrap();
        let modules = BTreeMap::from([
            ("fixed_main_weapon_slot".into(), "bombs".into()),
            ("fixed_auxiliary_weapon_slot_1".into(), "torpedo".into()),
            ("engine_type_slot".into(), "engine_2".into()),
        ]);
        let (model, _) =
            aoww_core::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(1), "test_plane", "Native window strike", &modules)
                .unwrap();
        change_named_aircraft_stock(&mut w, CountryId(1), model, EquipmentType::Cas, 120).unwrap();
        let mut ids = Vec::new();
        for (mission, count) in [(AirMission::CloseAirSupport, 20), (AirMission::PortStrike, 100)] {
            let mut wing = new_wing(&mut w, CountryId(1), base as u16, AirWingType::CAS, count);
            wing.mission = mission;
            wing.target_zone = Some(0);
            wing.days_in_zone = 90;
            let id = wing.id;
            w.air.wings.push(wing);
            assign_aircraft_models(&mut w, CountryId(1), id, &[(Some(model), count)]).unwrap();
            let hoisted = w.st.defines.air_wing_xp_levels[1] as f64 + 1.0;
            let xp_max = w.st.defines.air_wing_xp_max as f64;
            gain_air_wing_xp(&mut w, id, hoisted, xp_max);
            ids.push(id);
        }
        let port_wing = *w.air.wings.iter().find(|a| a.id == ids[1]).unwrap();
        let target_state = aoww_core::sim::world_map_state::state_of_province(
            &w,
            w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(target)).unwrap().home_port.unwrap(),
        )
        .unwrap();
        assert!(aircraft_batch_mission_supported(&w, &port_wing, Some(model)));
        assert!(aircraft_batch_payload(&w, &port_wing, Some(model), "naval_strike_attack") > 0.0);
        assert!(aircraft_batch_payload(&w, &port_wing, Some(model), "naval_strike_targetting") > 0.0);
        assert!(docked_enemy_ships(&w, CountryId(1), target_state).iter().any(|s| s.0 == target));
        assert!(aircraft_batch_reaches(&w, &port_wing, Some(model), w.st.states[target_state].capital as usize));
        assert_eq!(air_mission_assessment_at(&w, &port_wing, 16).blocked, None);
        let due = if multiplier == 2.0 { 16 } else { 24 };
        let hp = |world: &World| world.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(target)).unwrap().hp;
        let mut before = w.clone();
        for hour in 0..due {
            military_hour(&mut before, hour);
            assert_eq!(hp(&before), 100.0);
        }
        assert_eq!(before.air.hour_runtime.wings.iter().find(|r| r.wing == ids[1]).unwrap().next_strike, due);
        w.air.hour_runtime.support_probe = Some((1, w.capital[1].raw()));
        aoww_core::testkit::steps::hours(&mut w);
        for hour in 0..8 {
            assert_eq!(w.air.hour_runtime.support_samples.iter().find(|s| s.0 == hour).unwrap().1, (0.0, 0.0));
        }
        assert!(w.air.hour_runtime.support_samples.iter().find(|s| s.0 == 8).unwrap().1.0 > 0.0);
        if due == 16 {
            assert!(hp(&w) < 100.0, "native multiplier two must trigger a real docked-hull attack at h16");
        } else {
            assert_eq!(hp(&w), 100.0);
            w.day = 1;
            military_hour(&mut w, 24);
            assert!(hp(&w) < 100.0, "the modified loaded multiplier must trigger a real attack at h24");
            assert_eq!(w.air.hour_runtime.wings.iter().find(|r| r.wing == ids[1]).unwrap().next_strike, 48);
        }
    }
}

#[test]
fn air_search_clock_hint_rechecks_identity_after_reordering_and_transfer() {
    let mut w = aviation(false);
    for wing in &mut w.air.wings {
        wing.mission = AirMission::AirSuperiority;
    }
    w.air.hour_runtime.last_search_hour = None;
    air_search_hour(&mut w, 72);
    assert_eq!(w.air.hour_runtime.wings.len(), 2);
    let mut reordered = w.clone();
    reordered.air.wings.reverse();
    air_search_hour(&mut w, 73);
    air_search_hour(&mut reordered, 73);
    assert_eq!(reordered.air.hour_runtime.wings, w.air.hour_runtime.wings);
    // A stale clock with the right ID but a former owner must be discarded
    // even on same-hour retries, before the no-replay return.
    reordered.air.wings.reverse();
    reordered.air.hour_runtime.wings[0].owner = u16::MAX;
    air_search_hour(&mut reordered, 73);
    assert_eq!(reordered.air.hour_runtime.wings.len(), 1);
    air_search_hour(&mut reordered, 74);
    assert_eq!(reordered.air.hour_runtime.wings.len(), 2);
    for (row, wing) in reordered.air.hour_runtime.wings.iter().zip(&reordered.air.wings) {
        assert_eq!((row.wing, row.owner), (wing.id, wing.owner));
    }
}
