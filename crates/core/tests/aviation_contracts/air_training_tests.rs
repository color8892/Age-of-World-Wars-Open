//! Deferred v152–153 flights, training, physical completion, pilot and save fixtures.
//! Written during feature work; compile/run only at the user's unified test stage.
use aoww_core::aircraft_service_runtime::AircraftServiceLedger;
use aoww_core::aircraft_service_runtime::ServiceRole;
use aoww_core::aircraft_service_runtime::ServiceSnapshot;
use aoww_core::aircraft_service_runtime::WingEntry;
use aoww_core::save::Bin;
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWingType;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::WarMode;
use aoww_core::sim::WeatherCondition;
use aoww_core::sim::World;
use aoww_core::sim::equipment_designs;
use aoww_core::testkit::scenarios::burn_fuel;
use aoww_core::testkit::scenarios::step_air;
use aoww_core::testkit::scenarios::tick_training_missions;
use aoww_core::testkit::steps::clear_dynamic_country_state;
use aoww_sim_naval_air::AirMissionBlock;
use aoww_sim_naval_air::air_operations;
use std::collections::BTreeMap;
use std::sync::Arc;

fn world() -> World {
    let data = aoww_core::testkit::grid_data(12, 4, &["GER", "POL"], 1, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 4, 0)), &data, WarMode::None, 1.0);
    w.air.wings.clear();
    w.pools.fighters.fill(0);
    w.pools.cas.fill(0);
    w.pools.bombers.fill(0);
    w.pools.transports.fill(0);
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w.pools.fuel.fill(100_000);
    w.air.experience.fill(0);
    w.experience.branch_experience_carry.fill([0; 2]);
    w
}
fn wing(w: &mut World, owner: u16, count: u32, mission: AirMission) -> u32 {
    let base = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(w, s) == owner).unwrap();
    w.buildings.state_air_base[base] = 10;
    let mut wing = new_wing(w, CountryId(owner), base as u16, AirWingType::Fighter, count);
    wing.mission = mission;
    if mission != AirMission::Training {
        wing.target_zone = Some(w.st.state_air_zone[base]);
        wing.days_in_zone = 90;
    }
    let id = wing.id;
    w.pools.fighters[owner as usize] += count as i32;
    w.air.wings.push(wing);
    id
}
fn model(w: &mut World, wing: u32, fuel: Option<f64>) -> u32 {
    let id = w.equipment.next_design_id;
    w.equipment.next_design_id += 1;
    let physical = *w.air.wings.iter().find(|w| w.id == wing).unwrap();
    let (kind, role) = match physical.wing_type {
        AirWingType::Fighter => (EquipmentType::Fighter, ServiceRole::Fighter),
        AirWingType::CAS => (EquipmentType::Cas, ServiceRole::Cas),
        AirWingType::StrategicBomber => (EquipmentType::Bomber, ServiceRole::Bomber),
        _ => panic!("unsupported fixture role"),
    };
    let mut design = equipment_designs::EquipmentDesign {
        id,
        version: id,
        name: format!("Trainer {id}"),
        kind: Some(kind),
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
        ("reliability".into(), 0.8),
    ]);
    if let Some(fuel) = fuel {
        design.plan.stats.insert("fuel_consumption".into(), fuel);
    }
    let owner = physical.owner;
    w.equipment.equipment_designs[owner as usize].push(design);
    let mut snapshot = w.air.air_service.aircraft_service.snapshot();
    snapshot.wings.push(WingEntry { wing, owner, role, batches: vec![(Some(id), physical.count)] });
    w.air.air_service.aircraft_service = AircraftServiceLedger::restore(ServiceSnapshot {
        properties: snapshot.properties,
        origins: snapshot.origins,
        stock: snapshot.stock,
        wings: snapshot.wings,
    })
    .unwrap();
    id
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} != {b}");
}
use aoww_core::testkit::scenarios::air_search_hour;
use aoww_core::testkit::scenarios::air_strike_strength;
use aoww_core::testkit::scenarios::air_strikes_hour;
use aoww_core::testkit::scenarios::air_wing_experience_bonus;
use aoww_core::testkit::scenarios::aircraft_batch_payload;
use aoww_core::testkit::scenarios::aircraft_batch_reaches;
use aoww_core::testkit::scenarios::aircraft_strike_stat_at;
use aoww_core::testkit::scenarios::award_air_combat_wing_xp;
use aoww_core::testkit::scenarios::award_air_ground_target;
use aoww_core::testkit::scenarios::award_air_mission_completion;
use aoww_core::testkit::scenarios::prepare_air_flights_day;
use aoww_core::testkit::scenarios::reconcile_air_wing_pilots;
use aoww_core::testkit::scenarios::state_air_flights;
use aoww_core::testkit::scenarios::state_air_recon;
use aoww_core::testkit::scenarios::state_naval_air_recon;
use aoww_core::testkit::script;
use aoww_core::testkit::steps::new_wing;
use aoww_sim_naval_air::air_hour_runtime::air_combat_interval;
use aoww_sim_naval_air::air_training::store_air_wing_xp;
fn temporary(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("aoww-v152-{name}-{}", std::process::id()))
}

#[test]
fn local_training_needs_no_region_range_or_combat_recovery() {
    let mut w = world();
    let id = wing(&mut w, 0, 100, AirMission::Training);
    let model = model(&mut w, id, Some(1.0));
    w.air.wings.iter_mut().find(|wing| wing.id == id).unwrap().days_in_zone = 0;
    w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == model).unwrap().plan.stats.insert("air_range".into(), 0.0);
    assert_eq!(aoww_core::testkit::scenarios::air_mission_order_error(&w, CountryId(0), id, AirMission::Training, None), None);
    // Refill the actual airport store for the final model/mission, as the daily phase does first.
    aoww_core::testkit::fuel_fixture_airports(&mut w);
    let a = aoww_core::testkit::scenarios::air_mission_assessment(&w, &w.air.wings[0]);
    assert_eq!((a.blocked, a.efficiency, a.sorties), (None, 100, 100));
    assert_eq!((a.coverage, a.night_effect), (1.0, 1.0));
    step_air(&mut w);
    close(aoww_core::sim::air_training::air_wing_xp(&w, id), 7.0);
    assert_eq!(w.air.wings[0].days_in_zone, 0);
    assert_eq!(w.pools.fuel[0], 100_000 - 504);
    assert_eq!(w.air.experience[0], 210);
}

#[test]
fn repeated_daily_training_keeps_cap_and_small_national_xp() {
    let mut w = world();
    let id = wing(&mut w, 0, 1, AirMission::Training);
    store_air_wing_xp(&mut w, id, 299.0);
    prepare_air_flights_day(&mut w);
    close(aoww_core::sim::air_training::air_wing_xp(&w, id), 300.0);
    let paid = w.pools.fuel[0];
    let national = w.air.experience[0];
    let checksum = aoww_core::sim::world_day::checksum(&w);
    prepare_air_flights_day(&mut w);
    tick_training_missions(&mut w);
    assert_eq!((w.pools.fuel[0], w.air.experience[0], aoww_core::sim::world_day::checksum(&w)), (paid, national, checksum));
    for _ in 0..4 {
        w.day += 1;
        prepare_air_flights_day(&mut w);
    }
    close(aoww_core::sim::air_training::air_wing_xp(&w, id), 300.0);
    assert_eq!(w.air.experience[0], 10);
    assert_eq!(w.experience.branch_experience_carry[0][1], 5000);
    store_air_wing_xp(&mut w, id, 950.0);
    w.day += 1;
    prepare_air_flights_day(&mut w);
    close(aoww_core::sim::air_training::air_wing_xp(&w, id), 950.0);
}

#[test]
fn training_and_interception_share_one_physical_fuel_budget() {
    let mut w = world();
    let train = wing(&mut w, 0, 100, AirMission::Training);
    let intercept = wing(&mut w, 0, 100, AirMission::Interception);
    model(&mut w, train, Some(1.0));
    model(&mut w, intercept, Some(1.0));
    w.pools.fuel[0] = 336;
    // Both wings share one actual airport store, refilled once from the national pool.
    aoww_core::testkit::fuel_fixture_airports(&mut w);
    for wing in &w.air.wings {
        assert_eq!(aoww_core::testkit::scenarios::air_mission_assessment(&w, wing).sorties, 63);
    }
    prepare_air_flights_day(&mut w);
    assert_eq!(w.pools.fuel[0], 0);
    close(aoww_core::sim::air_training::air_wing_xp(&w, train), 4.41);
    assert_eq!(w.air.wing_flights.iter().map(|r| r.fuel_used).sum::<i64>(), 336);
    for wing in &w.air.wings {
        assert_eq!(aoww_core::testkit::scenarios::air_mission_assessment(&w, wing).sorties, 63, "settled sorties survive their fuel debit");
    }
    assert!(w.air.wing_flights.iter().all(|r| r.fuel_shortfall));
}

#[test]
fn empty_fuel_grounded_training_cannot_replay_after_same_day_refill() {
    let mut w = world();
    let id = wing(&mut w, 0, 100, AirMission::Training);
    w.pools.fuel[0] = 0;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).mission_efficiency_at_lack_of_fuel = 0.0;
    assert_eq!(aoww_core::testkit::scenarios::air_mission_assessment(&w, &w.air.wings[0]).blocked, Some(AirMissionBlock::NoFuel));
    prepare_air_flights_day(&mut w);
    w.pools.fuel[0] = 1000;
    prepare_air_flights_day(&mut w);
    close(aoww_core::sim::air_training::air_wing_xp(&w, id), 0.0);
    assert_eq!(w.pools.fuel[0], 1000);
    w.day += 1;
    prepare_air_flights_day(&mut w);
    close(aoww_core::sim::air_training::air_wing_xp(&w, id), 7.0);
    assert_eq!(w.pools.fuel[0], 496);
}

#[test]
fn mission_switch_disband_and_reserve_do_not_charge_aircraft_twice() {
    let mut w = world();
    let id = wing(&mut w, 0, 100, AirMission::Training);
    prepare_air_flights_day(&mut w);
    let paid = w.pools.fuel[0];
    let base = w.air.wings[0].base_state;
    let target_zone = Some(w.st.state_air_zone[base as usize]);
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::SetAirMission {
            owner: CountryId(0),
            wing_id: id,
            mission: AirMission::AirSuperiority,
            target_zone,
        }),
    );
    assert_eq!(aoww_core::testkit::scenarios::air_mission_assessment(&w, &w.air.wings[0]).blocked, Some(AirMissionBlock::FlightSettled));
    prepare_air_flights_day(&mut w);
    assert_eq!(w.pools.fuel[0], paid);
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::DisbandAirWing { owner: CountryId(0), wing_id: id }),
    );
    w.divisions.clear();
    w.naval.fleet_registry.fleets.clear();
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    w.pools.convoys.fill(0);
    burn_fuel(&mut w);
    assert_eq!(w.pools.fuel[0], paid, "reserve aircraft and paid flights have no legacy aggregate debit");
    assert_eq!(aoww_core::sim::air_navy::reserves(&w)[0].fighters, 100);
}

#[test]
fn fractional_fuel_survives_disband_but_country_recycling_clears_it() {
    let mut w = world();
    let id = wing(&mut w, 0, 1, AirMission::Training);
    prepare_air_flights_day(&mut w);
    assert_eq!(w.air.fuel_carry[0], 40_000);
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::DisbandAirWing { owner: CountryId(0), wing_id: id }),
    );
    assert_eq!(w.air.fuel_carry[0], 40_000);
    clear_dynamic_country_state(&mut w, 0);
    assert_eq!(w.air.fuel_carry[0], 0);
}

#[test]
fn current_holder_rewards_mio_and_country_fuel_modifiers_reach_training() {
    let mut w = world();
    let id = wing(&mut w, 0, 1, AirMission::Training);
    let model = model(&mut w, id, Some(1.0));
    w.equipment.equipment_designs[0]
        .iter_mut()
        .find(|d| d.id == model)
        .unwrap()
        .mio_equipment_bonus
        .insert("fuel_consumption".into(), -0.25);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus = { bonus = { training_equipment = { fuel_consumption = -0.25 instant = yes } } }"),
        0,
    );
    w.countries.country_mods[0].air_fuel_consumption_factor = -0.2;
    close(aoww_core::sim::air_training::air_mission_fuel(&w, &w.air.wings[0], 1).unwrap(), 2.016);
    prepare_air_flights_day(&mut w);
    assert_eq!(w.pools.fuel[0], 99_998);
    assert_eq!(w.air.fuel_carry[0], 16_000);
}

#[test]
fn known_model_without_fuel_is_blocked_and_zero_consumption_is_valid() {
    let mut w = world();
    let id = wing(&mut w, 0, 100, AirMission::Training);
    let model = model(&mut w, id, None);
    assert_eq!(aoww_core::testkit::scenarios::air_mission_assessment(&w, &w.air.wings[0]).blocked, Some(AirMissionBlock::MissingFuelData));
    prepare_air_flights_day(&mut w);
    assert_eq!(w.pools.fuel[0], 100_000);
    close(aoww_core::sim::air_training::air_wing_xp(&w, id), 0.0);
    w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == model).unwrap().plan.stats.insert("fuel_consumption".into(), 0.0);
    w.pools.fuel[0] = 0;
    prepare_air_flights_day(&mut w);
    close(aoww_core::sim::air_training::air_wing_xp(&w, id), 7.0);
    assert_eq!(w.pools.fuel[0], 0);
}

#[test]
fn pilot_losses_and_fresh_replacements_preserve_xp_mass() {
    let mut w = world();
    let id = wing(&mut w, 0, 100, AirMission::Training);
    prepare_air_flights_day(&mut w);
    store_air_wing_xp(&mut w, id, 100.0);
    w.air.wings[0].count = 90;
    w.pools.fighters[0] = 90;
    close(aoww_core::sim::air_training::air_wing_xp(&w, id), (100.0 * 100.0 - 300.0 * 0.7 * 10.0) / 90.0);
    reconcile_air_wing_pilots(&mut w);
    w.air.wings[0].count = 100;
    w.pools.fighters[0] = 100;
    reconcile_air_wing_pilots(&mut w);
    close(aoww_core::sim::air_training::air_wing_xp(&w, id), 79.0);
    let mut writer = Bin::writer();
    writer.header(&mut aoww_core::save::Header::default());
    state_air_flights(&mut w, &mut writer);
    assert!(writer.written().is_ok(), "historical flight counts remain valid after pilot-count changes");
    store_air_wing_xp(&mut w, id, 0.05);
    aoww_core::testkit::scenarios::add_air_wing_experience(&mut w, id, -1);
    close(aoww_core::sim::air_training::air_wing_xp(&w, id), 0.0);
    assert_eq!(w.air.wing_flights.iter().find(|r| r.wing == id).unwrap().xp_carry, 0, "scripted XP reset cannot resurrect the fraction");
}

#[test]
fn wing_levels_use_native_endpoints_for_combat_night_and_accidents() {
    let mut w = world();
    let id = wing(&mut w, 0, 100, AirMission::AirSuperiority);
    for (xp, level, attack, agility, accidents) in [
        (0.0, 0, -0.15, -0.15, 0.5),
        (100.0, 1, -0.075, -0.075, 0.25),
        (300.0, 2, 0.0, 0.0, 0.0),
        (700.0, 3, 0.1, 0.15, -0.5),
        (900.0, 4, 0.2, 0.3, -1.0),
    ] {
        store_air_wing_xp(&mut w, id, xp);
        assert_eq!(aoww_core::sim::air_training::air_wing_level(&w, id), level);
        let b = air_wing_experience_bonus(&w, id);
        close(b.attack as f64, attack);
        close(b.agility as f64, agility);
        close(b.accidents as f64, accidents);
    }
    let veteran = aoww_core::testkit::scenarios::air_mission_assessment(&w, &w.air.wings[0]).night_effect;
    store_air_wing_xp(&mut w, id, 0.0);
    assert!(veteran > aoww_core::testkit::scenarios::air_mission_assessment(&w, &w.air.wings[0]).night_effect);
}

#[test]
fn actual_air_combat_awards_own_wing_xp_once_per_day() {
    let mut w = world();
    let a = wing(&mut w, 0, 100, AirMission::AirSuperiority);
    let b = wing(&mut w, 1, 100, AirMission::AirSuperiority);
    w.air.wings[1].target_zone = w.air.wings[0].target_zone;
    w.wars.declare(0, 1);
    store_air_wing_xp(&mut w, a, 300.0);
    store_air_wing_xp(&mut w, b, 300.0);
    step_air(&mut w);
    aoww_core::testkit::scenarios::air_combat(&mut w);
    for id in [a, b] {
        assert_eq!(w.air.wing_flights.iter().find(|r| r.wing == id).unwrap().combat_day, Some(w.day));
    }
    let records = w.air.wing_flights.clone();
    let zone = w.air.wings[0].target_zone.unwrap();
    let accepted = std::collections::BTreeSet::from([zone]);
    award_air_combat_wing_xp(&mut w, &[(a, 0, zone, 100), (b, 1, zone, 100)], &accepted);
    assert_eq!(w.air.wing_flights, records, "experience cannot be replayed even if the combat caller repeats");
}

#[test]
fn flight_save_roundtrip_bad_tail_atomicity_and_legacy_training_clear() {
    let mut w = world();
    let id = wing(&mut w, 0, 1, AirMission::Training);
    prepare_air_flights_day(&mut w);
    let path = temporary("save.bin");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let bytes = aoww_core::testkit::scenarios::unseal(std::fs::read(&path).unwrap());
    let mut restored = world();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), aoww_core::sim::world_day::checksum(&w));
    assert_eq!(restored.air.wing_flights, w.air.wing_flights);
    assert_eq!(restored.air.fuel_carry, w.air.fuel_carry);
    let mut tail = Bin::writer();
    state_air_recon(&mut w, &mut tail);
    state_naval_air_recon(&mut w, &mut tail);
    let tail_len = tail.written().unwrap().len();
    let before = aoww_core::testkit::world_bytes(&restored);
    let mut damaged = bytes;
    let last = damaged.len() - tail_len - 4;
    damaged[last..last + 4].copy_from_slice(&1_000_000u32.to_le_bytes());
    std::fs::write(&path, aoww_core::testkit::scenarios::seal(damaged)).unwrap();
    assert!(aoww_core::sim::save_state::load_from(&mut restored, &path).is_err());
    assert_eq!(aoww_core::testkit::world_bytes(&restored), before);
    std::fs::remove_file(path).unwrap();
    let _ = id;
}

#[test]
fn native_xp_defines_and_static_modifier_overrides_reject_malformed_present_data() {
    let dir = temporary("rules");
    std::fs::create_dir_all(dir.join("defines")).unwrap();
    std::fs::create_dir_all(dir.join("modifiers")).unwrap();
    std::fs::write(dir.join("defines/00.lua"),"NDefines.NAir.AIR_WING_XP_MAX = 2000\nNDefines.NAir.AIR_WING_XP_LEVELS = { 200, 600, 1400, 1800 }\nNDefines.NAir.AIR_WING_XP_TRAINING_MAX = 600\n").unwrap();
    std::fs::write(
        dir.join("modifiers/00.txt"),
        "air_wing_experience_bonus_max = { air_attack_factor = 0.4 air_accidents_factor = -0.8 }\n",
    )
    .unwrap();
    let d = aoww_core::defines::load(&dir.join("defines")).unwrap();
    assert_eq!(d.air_wing_xp_levels, [200.0, 600.0, 1400.0, 1800.0]);
    assert_eq!(d.air_wing_training_max, 600.0);
    assert_eq!(d.air_wing_experience_max.attack, 0.4);
    std::fs::write(dir.join("modifiers/00.txt"), "air_wing_experience_bonus_max = { air_attack_factor = NaN }").unwrap();
    assert!(aoww_core::defines::load(&dir.join("defines")).is_err());
    std::fs::write(dir.join("modifiers/00.txt"), "").unwrap();
    std::fs::write(dir.join("defines/00.lua"), "NDefines.NAir.AIR_WING_XP_LEVELS = { 100, 100, 700, 900 }\n").unwrap();
    assert!(aoww_core::defines::load(&dir.join("defines")).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed game files")]
fn installed_air_wing_experience_and_training_coefficients_are_loaded() {
    let dir = aoww_core::testkit::game_dir().expect("requires installed game files");
    let d = aoww_core::defines::load(&dir.join("common/defines")).unwrap();
    assert_eq!(
        (d.air_wing_xp_max, d.air_wing_training_max, d.air_training_wing_xp, d.air_training_country_xp),
        (1000.0, 300.0, 7.0, 0.003)
    );
    assert_eq!(d.air_wing_xp_levels, [100.0, 300.0, 700.0, 900.0]);
    assert_eq!(d.air_mission_fuel_costs[11], 0.6);
    assert_eq!((d.air_wing_experience_min.attack, d.air_wing_experience_max.attack), (-0.15, 0.2));
    assert_eq!((d.air_wing_xp_killed, d.air_wing_xp_friendly_reduction, d.air_wing_xp_combat), (300.0, 0.3, 0.8));
    assert_eq!((d.air_wing_xp_ground, d.air_wing_xp_recon), (0.28, 0.05));
}

fn payload_wing(w: &mut World, mission: AirMission, count: u32) -> (u32, u32, usize) {
    let id = wing(w, 0, count, mission);
    let kind = if matches!(mission, AirMission::StrategicBombing | AirMission::LogisticsStrike) {
        AirWingType::StrategicBomber
    } else {
        AirWingType::CAS
    };
    w.pools.fighters[0] -= count as i32;
    if kind == AirWingType::CAS {
        w.pools.cas[0] += count as i32;
    } else {
        w.pools.bombers[0] += count as i32;
    }
    let state = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(w, s) == 1).unwrap();
    let p = w.st.states[state].capital as usize;
    let target = w.st.prov_air_zone[p];
    let wing = w.air.wings.iter_mut().find(|w| w.id == id).unwrap();
    wing.wing_type = kind;
    wing.target_zone = Some(target);
    let model = model(w, id, Some(1.0));
    w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == model).unwrap().plan.stats.extend([
        ("air_bombing".into(), 12.0),
        ("air_ground_attack".into(), 6.0),
        ("naval_strike_attack".into(), 2.0),
        ("naval_strike_targetting".into(), 4.0),
    ]);
    w.wars.declare(0, 1);
    (id, model, p)
}

#[test]
fn completed_ground_receipts_keep_fractional_daily_max_and_resume_next_day() {
    let mut w = world();
    let (id, _, p) = payload_wing(&mut w, AirMission::CloseAirSupport, 100);
    prepare_air_flights_day(&mut w);
    let hour = (0..24).find(|&h| !air_operations::is_night(&w.st.map, p, h)).unwrap();
    award_air_ground_target(&mut w, CountryId(0), AirMission::CloseAirSupport, p, 25.0, Some(hour));
    close(aoww_core::sim::air_training::air_wing_xp(&w, id), 0.07);
    award_air_ground_target(&mut w, CountryId(0), AirMission::CloseAirSupport, p, 50.0, Some(hour));
    close(aoww_core::sim::air_training::air_wing_xp(&w, id), 0.14);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    award_air_ground_target(&mut w, CountryId(0), AirMission::CloseAirSupport, p, 25.0, Some(hour));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    w.day += 1;
    prepare_air_flights_day(&mut w);
    assert_eq!(w.air.wing_flights[0].completion_day, None);
    award_air_ground_target(&mut w, CountryId(0), AirMission::CloseAirSupport, p, f64::INFINITY, Some(hour));
    close(aoww_core::sim::air_training::air_wing_xp(&w, id), 0.42);
}

#[test]
fn actual_strategic_and_logistics_target_callbacks_award_only_legal_payloads() {
    for mission in [AirMission::StrategicBombing, AirMission::LogisticsStrike] {
        let mut w = world();
        let (id, model, p) = payload_wing(&mut w, mission, 100);
        let state = aoww_core::sim::world_map_state::state_of_province(&w, p as u32).unwrap();
        w.buildings.state_mil[state] = 2;
        w.buildings.state_anti_air.fill(0);
        Arc::make_mut(&mut Arc::make_mut(&mut w.st).buildings).defs.insert(
            "arms_factory".into(),
            aoww_core::buildings::BuildingDef {
                name: "arms_factory".into(),
                value: 8.0,
                damage_factor: aoww_core::buildings::BuildingDamageFactor::Explicit(1.0),
                ..Default::default()
            },
        );
        let targets = (0..w.st.states.len())
            .filter(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 1)
            .map(|s| (s, w.st.states[s].capital as usize))
            .collect::<Vec<_>>();
        for &(s, capital) in &targets {
            w.buildings.state_mil[s] = 2;
            Arc::make_mut(&mut w.st).hub[capital] = true;
        }
        aoww_core::testkit::fuel_fixture_airports(&mut w);
        let mut unarmed = w.clone();
        let key = if mission == AirMission::StrategicBombing { "air_bombing" } else { "air_ground_attack" };
        unarmed.equipment.equipment_designs[0].iter_mut().find(|d| d.id == model).unwrap().plan.stats.remove(key);
        let interval = air_combat_interval(&w, mission);
        let start = (0..24u64).find(|&h| !air_operations::is_night(&w.st.map, p, (h + interval) as u32)).unwrap();
        let hour = start + interval;
        for h in start..=hour {
            for scenario in [&mut w, &mut unarmed] {
                scenario.day = (h / 24) as u32;
                scenario.event_queue.script_military_hour = Some(h);
                air_search_hour(scenario, h);
                air_strikes_hour(scenario, h);
            }
        }
        assert!(aoww_core::sim::air_training::air_wing_xp(&w, id) > 0.0);
        assert_eq!(w.air.wing_flights[0].completion_day, Some(w.day));
        if mission == AirMission::StrategicBombing {
            assert!(
                targets.iter().any(|&(s, _)| w.buildings.state_mil[s] < unarmed.buildings.state_mil[s])
                    || !w.air.bombing_runtime.fractions.is_empty(),
                "real building HP was struck"
            );
            assert!(unarmed.air.bombing_runtime.fractions.is_empty());
            assert!(targets.iter().all(|&(s, _)| unarmed.buildings.state_mil[s] == 2));
        } else {
            assert!(targets.iter().any(|&(_, p)| w.logistics.supply_disruption[p] > 0), "real supply hub was struck");
            assert!(targets.iter().all(|&(_, p)| unarmed.logistics.supply_disruption[p] == 0));
        }
        close(aoww_core::sim::air_training::air_wing_xp(&unarmed, id), 0.0);
        assert_eq!(unarmed.air.wing_flights[0].completion_day, None);
        let earned = aoww_core::sim::air_training::air_wing_xp(&w, id);
        air_search_hour(&mut w, hour);
        air_strikes_hour(&mut w, hour);
        close(aoww_core::sim::air_training::air_wing_xp(&w, id), earned);
        w.event_queue.script_military_hour = None;
        unarmed.event_queue.script_military_hour = None;
    }
}

#[test]
fn a5_bombing_cap_applies_to_each_reachable_named_batch_before_sortie_sum() {
    let mut w = world();
    let (first, heavy, target) = payload_wing(&mut w, AirMission::StrategicBombing, 1);
    let (second, light, same_target) = payload_wing(&mut w, AirMission::StrategicBombing, 1);
    assert_eq!(target, same_target);
    w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == heavy).unwrap().plan.stats.insert("air_bombing".into(), 130.0);
    w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == light).unwrap().plan.stats.insert("air_bombing".into(), 10.0);
    for wing in &mut w.air.wings {
        wing.mission_efficiency = 100;
    }
    let heavy_wing = *w.air.wings.iter().find(|wing| wing.id == first).unwrap();
    let light_wing = *w.air.wings.iter().find(|wing| wing.id == second).unwrap();
    assert!(aircraft_batch_reaches(&w, &heavy_wing, Some(heavy), target));
    assert!(aircraft_batch_reaches(&w, &light_wing, Some(light), target));
    // The shipped cap of 100 is per model, not a cap on the whole wing/zone.
    close(aircraft_batch_payload(&w, &heavy_wing, Some(heavy), "air_bombing"), 100.0);
    close(aircraft_batch_payload(&w, &light_wing, Some(light), "air_bombing"), 10.0);
    let original = air_strike_strength(
        &w,
        CountryId(0),
        w.st.prov_air_zone[target],
        AirMission::StrategicBombing,
        aoww_core::sim::world_map_state::state_of_province(&w, target as u32).unwrap(),
    );
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).air_wing_max_stats_bombing = 35.0;
    close(aircraft_batch_payload(&w, &heavy_wing, Some(heavy), "air_bombing"), 35.0);
    close(aircraft_batch_payload(&w, &light_wing, Some(light), "air_bombing"), 10.0);
    close(aircraft_strike_stat_at(&w, &heavy_wing, target, "air_bombing"), 35.0);
    close(aircraft_strike_stat_at(&w, &light_wing, target, "air_bombing"), 10.0);
    let capped = air_strike_strength(
        &w,
        CountryId(0),
        w.st.prov_air_zone[target],
        AirMission::StrategicBombing,
        aoww_core::sim::world_map_state::state_of_province(&w, target as u32).unwrap(),
    );
    close(capped / original, 45.0 / 110.0);
    w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == light).unwrap().plan.stats.insert("air_range".into(), 0.0);
    close(aircraft_strike_stat_at(&w, &light_wing, target, "air_bombing"), 0.0);
    assert!(
        air_strike_strength(
            &w,
            CountryId(0),
            w.st.prov_air_zone[target],
            AirMission::StrategicBombing,
            aoww_core::sim::world_map_state::state_of_province(&w, target as u32).unwrap()
        ) < capped
    );
}

#[test]
fn ground_receipt_requires_paid_day_current_mission_range_and_positive_payload() {
    let mut w = world();
    let (id, model, p) = payload_wing(&mut w, AirMission::CloseAirSupport, 100);
    award_air_ground_target(&mut w, CountryId(0), AirMission::CloseAirSupport, p, f64::INFINITY, None);
    close(aoww_core::sim::air_training::air_wing_xp(&w, id), 0.0);
    prepare_air_flights_day(&mut w);
    let mut out = w.clone();
    out.equipment.equipment_designs[0].iter_mut().find(|d| d.id == model).unwrap().plan.stats.insert("air_range".into(), 0.0);
    award_air_ground_target(&mut out, CountryId(0), AirMission::CloseAirSupport, p, f64::INFINITY, None);
    close(aoww_core::sim::air_training::air_wing_xp(&out, id), 0.0);
    w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == model).unwrap().plan.stats.remove("air_ground_attack");
    award_air_ground_target(&mut w, CountryId(0), AirMission::CloseAirSupport, p, f64::INFINITY, None);
    close(aoww_core::sim::air_training::air_wing_xp(&w, id), 0.0);
    w.air.wings[0].mission = AirMission::Training;
    award_air_mission_completion(&mut w, id, 100.0);
    close(aoww_core::sim::air_training::air_wing_xp(&w, id), 0.0);
}

#[test]
fn completion_save_v152_migration_refusal_and_bad_clock_are_atomic() {
    let mut w = world();
    let (id, model, p) = payload_wing(&mut w, AirMission::CloseAirSupport, 100);
    // Full loads validate models against the same physical equipment catalog.
    let dir = temporary("v153-completion-equipment");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("00.txt"),"equipments = { training_airframe = { is_archetype = yes } training_equipment = { archetype = training_airframe build_cost_ic = 10 air_attack = 20 air_defence = 15 air_agility = 50 maximum_speed = 300 air_range = 10000 reliability = 0.8 fuel_consumption = 1 air_bombing = 12 air_ground_attack = 6 naval_strike_attack = 2 naval_strike_targetting = 4 } }").unwrap();
    let equipment = aoww_core::equipment::load(&dir).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    let design = w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == model).unwrap();
    design.plan = equipment.resolve_design("training_equipment", None, &Default::default(), &Default::default()).unwrap();
    design.allow_without_tech = true;
    Arc::make_mut(&mut w.st).equipment = Arc::new(equipment);
    prepare_air_flights_day(&mut w);
    award_air_ground_target(&mut w, CountryId(0), AirMission::CloseAirSupport, p, 50.0, None);
    let path = temporary("v153-completion.bin");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut restored = w.clone();
    restored.air.wing_flights.clear();
    restored.air.wing_experience.clear();
    restored.air.fuel_carry.fill(0);
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(restored.air.wing_flights, w.air.wing_flights);
    let before = aoww_core::sim::world_day::checksum(&restored);
    award_air_ground_target(&mut restored, CountryId(0), AirMission::CloseAirSupport, p, 50.0, None);
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), before);
    let mut broken = w.clone();
    broken.air.wing_flights[0].completion_day = Some(w.day + 1);
    let mut b = Bin::writer();
    state_air_flights(&mut broken, &mut b);
    assert!(b.written().is_err());
    assert!(aoww_core::sim::air_training::air_wing_xp(&restored, id) > 0.0);
}

#[test]
fn native_lack_of_fuel_retains_quarter_training_without_negative_stock_or_debt() {
    let mut w = world();
    let id = wing(&mut w, 0, 100, AirMission::Training);
    w.pools.fuel[0] = 0;
    assert_eq!(aoww_core::testkit::scenarios::air_mission_assessment(&w, &w.air.wings[0]).sorties, 25);
    prepare_air_flights_day(&mut w);
    close(aoww_core::sim::air_training::air_wing_xp(&w, id), 1.75);
    assert_eq!(w.pools.fuel[0], 0);
    assert!(w.air.wing_flights[0].fuel_shortfall);
    assert_eq!(w.air.fuel_carry[0], 0, "unavailable fuel is not a later debt");
}
