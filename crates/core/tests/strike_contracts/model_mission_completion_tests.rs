//! Per-model completion transport; these do not establish a new interception formula.
use aoww_core::save::Bin;
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWing;
use aoww_core::sim::AirWingType;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::World;
use aoww_core::sim::raids;
use aoww_core::testkit::steps::assign_aircraft_models;
use std::collections::BTreeMap;
use std::sync::Arc;

#[test]
fn model_completion_ground_xp_credits_only_payload_eligible_completed_batches() {
    let (mut full, id, small, large) = fixture();
    prepare_air_flights_day(&mut full);
    let p = target(&full, id);
    let mut half = full.clone();
    let mut zero = full.clone();
    for w in [&mut half, &mut zero] {
        w.air.hour_runtime.mission_completion.insert(id, 0.9);
    }
    half.air.hour_runtime.batch_mission_completion.insert((id, Some(small)), 0.0);
    half.air.hour_runtime.batch_mission_completion.insert((id, Some(large)), 1.0);
    for model in [small, large] {
        zero.air.hour_runtime.batch_mission_completion.insert((id, Some(model)), 0.0);
    }
    for w in [&mut full, &mut half, &mut zero] {
        award_air_ground_target(w, CountryId(0), AirMission::CloseAirSupport, p, f64::INFINITY, None);
    }
    let credited = |w: &World| w.air.wing_flights.iter().find(|r| r.wing == id).unwrap().completion_sorties_micro;
    assert!(credited(&full) > 0);
    assert!(
        (credited(&half) as i128 * 2 - credited(&full) as i128).abs() <= 1,
        "two equal physical batches complete half their eligible sorties, independently of the wing summary"
    );
    assert_eq!(credited(&zero), 0, "fully disrupted payload cannot earn completion XP");
    let before = aoww_core::sim::world_day::checksum(&half);
    award_air_ground_target(&mut half, CountryId(0), AirMission::CloseAirSupport, p, f64::INFINITY, None);
    assert_eq!(aoww_core::sim::world_day::checksum(&half), before, "the existing daily maximum receipt still prevents duplicate XP");
}

use aoww_core::sim::carrier_recovery::tick_carrier_sortie_phases;
use aoww_core::testkit::scenarios::aa_strike_losses;
use aoww_core::testkit::scenarios::air_combat_hour;
use aoww_core::testkit::scenarios::air_search_hour;
use aoww_core::testkit::scenarios::air_strike_strength;
use aoww_core::testkit::scenarios::air_strikes_hour;
use aoww_core::testkit::scenarios::aircraft_batch_mission_supported;
use aoww_core::testkit::scenarios::aircraft_batch_payload;
use aoww_core::testkit::scenarios::aircraft_batch_reaches;
use aoww_core::testkit::scenarios::aircraft_completed_sorties_at;
use aoww_core::testkit::scenarios::aircraft_completed_strike_stat_at;
use aoww_core::testkit::scenarios::aircraft_design_profiles_valid;
use aoww_core::testkit::scenarios::aircraft_ground_support_daylight;
use aoww_core::testkit::scenarios::aircraft_ground_support_night;
use aoww_core::testkit::scenarios::aircraft_sortie_stat_factor;
use aoww_core::testkit::scenarios::aircraft_sorties_at;
use aoww_core::testkit::scenarios::aircraft_strike_stat_at;
use aoww_core::testkit::scenarios::award_air_ground_target;
use aoww_core::testkit::scenarios::cas_window_sources;
use aoww_core::testkit::scenarios::naval_operations_hour;
use aoww_core::testkit::scenarios::prepare_air_flights_day;
use aoww_core::testkit::scenarios::tick_carrier_recoveries;
use aoww_core::testkit::scenarios::tick_naval_search;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_core::testkit::steps::new_wing;
use aoww_core::testkit::steps::strategic_bombing_outcome;
use aoww_core::testkit::strict_script as script;
use aoww_sim_naval_air::air_hour_runtime::air_batch_mission_completion;
use aoww_sim_naval_air::air_hour_runtime::air_mission_completion;
pub(super) fn fixture() -> (World, u32, u32, u32) {
    fixture_with_defence(0.0)
}
fn fixture_with_defence(extra_defence: f64) -> (World, u32, u32, u32) {
    let mut w = aoww_core::testkit::aircraft::fixture();
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.buildings.state_air_base.fill(10);
    w.pools.fuel.fill(1_000_000);
    let st = Arc::make_mut(&mut w.st);
    st.prov_air_zone.fill(0);
    st.state_air_zone.fill(0);
    st.num_air_zones = 1;
    let catalog = Arc::make_mut(&mut st.aircraft_catalog).as_mut().unwrap();
    catalog.airframes.get_mut("test_plane").unwrap().stats.insert("air_range".into(), "100000".into());
    for (name, bombing) in [("bombs", "6"), ("bombs_big", "18")] {
        let module = catalog.modules.get_mut(name).unwrap();
        module.restrictions.retain(|s| s.name != "allow_mission_type");
        module.restrictions.push(aoww_core::aircraft_catalog::NamedScript {
            name: "allow_mission_type".into(),
            script: script("cas attack_logistics naval_bomber port_strike strategic_bomber"),
        });
        module.add_stats.insert("air_bombing".into(), bombing.into());
        // Permission alone does not supply port payload. Explicit synthetic
        // mission deltas keep both named models armed through the assembler;
        // the child's own CAS delta otherwise hides its parent's naval delta.
        module.restrictions.push(aoww_core::aircraft_catalog::NamedScript{name:"mission_type_stats".into(),
            script:script("limit = { port_strike } add_stats = { weight = 4 naval_strike_attack = 2 } add_average_stats = { naval_strike_targetting = 4 }")});
    }
    catalog.modules.get_mut("torpedo").unwrap().restrictions.push(aoww_core::aircraft_catalog::NamedScript{
        name:"mission_type_stats".into(),script:script("limit = { port_strike } add_stats = { weight = 5 naval_strike_attack = 10 } add_average_stats = { naval_strike_targetting = 10 }")});
    if extra_defence != 0.0 {
        catalog.modules.get_mut("engine_2").unwrap().add_stats.insert("air_defence".into(), extra_defence.to_string());
    }
    let d = Arc::make_mut(&mut st.defines);
    d.air_damage_scale = 0.0;
    d.air_accident_chance_base = 0.0;
    d.air_detect_night = 0.0;
    d.air_detect_occupation = 0.2;
    d.air_detect_radar = 0.0;
    d.air_detect_aircrafts = 0.2;
    d.air_detect_efficiency_base = 1.0;
    d.air_detect_efficiency_radar = 0.0;
    d.air_detect_efficiency_random = 0.0;
    let (small, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(
        &mut w,
        CountryId(0),
        "test_plane",
        "Completion small",
        &BTreeMap::from([("fixed_main_weapon_slot".into(), "bombs".into())]),
    )
    .unwrap();
    let (large, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(
        &mut w,
        CountryId(0),
        "test_plane",
        "Completion large",
        &BTreeMap::from([
            ("fixed_main_weapon_slot".into(), "bombs_big".into()),
            ("fixed_auxiliary_weapon_slot_1".into(), "torpedo".into()),
            ("engine_type_slot".into(), "engine_2".into()),
        ]),
    )
    .unwrap();
    for model in [small, large] {
        change_named_aircraft_stock(&mut w, CountryId(0), model, EquipmentType::Cas, 10).unwrap();
    }
    let base = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 0).unwrap();
    let mut wing = new_wing(&mut w, CountryId(0), base as u16, AirWingType::CAS, 20);
    wing.target_zone = Some(0);
    wing.mission = AirMission::CloseAirSupport;
    let id = wing.id;
    w.air.wings.push(wing);
    assign_aircraft_models(&mut w, CountryId(0), id, &[(Some(small), 10), (Some(large), 10)]).unwrap();
    let (fighter, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(
        &mut w,
        CountryId(1),
        "test_plane",
        "Completion interceptor",
        &BTreeMap::from([("fixed_main_weapon_slot".into(), "gun".into())]),
    )
    .unwrap();
    change_named_aircraft_stock(&mut w, CountryId(1), fighter, EquipmentType::Fighter, 10).unwrap();
    let base = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 1).unwrap();
    let mut wing = new_wing(&mut w, CountryId(1), base as u16, AirWingType::Fighter, 10);
    wing.target_zone = Some(0);
    wing.mission = AirMission::Interception;
    let enemy = wing.id;
    w.air.wings.push(wing);
    assign_aircraft_models(&mut w, CountryId(1), enemy, &[(Some(fighter), 10)]).unwrap();
    for id in [id, enemy] {
        let xp = (w.st.defines.air_wing_xp_levels[1] as f64 / w.st.defines.air_wing_xp_max as f64 * 10000.0).ceil() as u16;
        w.air.wing_experience.push(raids::WingExperience { wing: id, xp });
    }
    w.air.wing_experience.sort_by_key(|r| r.wing);
    w.wars.declare(0, 1);
    assert!(aircraft_design_profiles_valid(&w));
    (w, id, small, large)
}
fn wing(w: &World, id: u32) -> AirWing {
    *w.air.wings.iter().find(|a| a.id == id).unwrap()
}
fn target(w: &World, id: u32) -> usize {
    let a = wing(w, id);
    w.st.states[a.base_state as usize].capital as usize
}
fn factors(w: &mut World, id: u32, small: u32, large: u32) {
    w.air.hour_runtime.mission_completion.insert(id, 0.5);
    w.air.hour_runtime.batch_mission_completion.insert((id, Some(small)), 0.0);
    w.air.hour_runtime.batch_mission_completion.insert((id, Some(large)), 1.0);
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-5, "{a} != {b}");
}
fn window(w: &mut World, hour: u64) {
    w.event_queue.script_military_hour = Some(hour);
    tick_carrier_recoveries(w, hour);
    tick_carrier_sortie_phases(w, hour);
    air_search_hour(w, hour);
    tick_naval_search(w, hour);
    naval_operations_hour(w, hour);
    air_combat_hour(w, hour);
    air_strikes_hour(w, hour);
}
fn full_save(w: &World) -> World {
    let mut writer = Bin::writer();
    writer.header(&mut aoww_core::testkit::steps::save_header(w));
    aoww_core::testkit::steps::state_all(&mut w.clone(), &mut writer);
    let mut loaded = w.clone();
    loaded.air.hour_runtime = Default::default();
    aoww_core::testkit::decode_world(&mut loaded, writer.written().unwrap()).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(w));
    loaded
}

#[test]
fn model_completion_actual_combat_preserves_resistance_result_without_reapplying_losses() {
    let (mut w, id, small, large) = fixture();
    for hour in 0..=8 {
        window(&mut w, hour);
    }
    let a = wing(&w, id);
    let p = target(&w, id);
    let x = w.air.hour_runtime.batch_mission_completion[&(id, Some(small))];
    let y = w.air.hour_runtime.batch_mission_completion[&(id, Some(large))];
    assert!(x > 0.0 && x < 1.0 && y > 0.0 && y < 1.0 && (x - y).abs() > 1e-6, "actual model resistance must differ: {x}, {y}");
    let expected = 10.0
        * (aircraft_batch_payload(&w, &a, Some(small), "air_ground_attack") * x
            + aircraft_batch_payload(&w, &a, Some(large), "air_ground_attack") * y)
        * aircraft_sortie_stat_factor(&w, &a);
    close(aircraft_completed_strike_stat_at(&w, &a, p, "air_ground_attack"), expected);
    let averaged = aircraft_strike_stat_at(&w, &a, p, "air_ground_attack") * air_mission_completion(&w, id);
    assert!((expected - averaged).abs() > 1e-5, "different payloads must not borrow a wing average");
    let physical = w.air.air_service.aircraft_service.snapshot();
    let scalar = w.pools.cas.clone();
    aircraft_ground_support_daylight(&w, CountryId(0), p);
    aircraft_ground_support_night(&w, CountryId(0), p);
    assert_eq!(w.air.air_service.aircraft_service.snapshot(), physical);
    assert_eq!(w.pools.cas, scalar);
}

#[test]
fn model_completion_all_one_preserves_small_mixed_aggregate_sortie_rounding() {
    let (mut w, id, small, large) = fixture();
    // Two one-plane batches at 50%: the old aggregate projection is one plane,
    // although separately flooring each model would incorrectly produce zero.
    w.air.air_service.aircraft_service.withdraw(0, id, Some(small), 9).unwrap();
    w.air.air_service.aircraft_service.withdraw(0, id, Some(large), 9).unwrap();
    let a = w.air.wings.iter_mut().find(|a| a.id == id).unwrap();
    a.count = 2;
    a.mission_efficiency = 50;
    let a = *a;
    let p = target(&w, id);
    w.air.hour_runtime.batch_mission_completion.insert((id, Some(small)), 1.0);
    w.air.hour_runtime.batch_mission_completion.insert((id, Some(large)), 1.0);
    assert_eq!(aircraft_sorties_at(&w, &a, p), 1);
    close(aircraft_completed_sorties_at(&w, &a, p), 1.0);
    w.air.hour_runtime.batch_mission_completion.insert((id, Some(small)), 0.25);
    w.air.hour_runtime.batch_mission_completion.insert((id, Some(large)), 0.75);
    close(aircraft_completed_sorties_at(&w, &a, p), 0.5);
}

#[test]
fn model_completion_named_anonymous_payloads_and_local_range_are_independent() {
    let (mut w, id, small, large) = fixture();
    factors(&mut w, id, small, large);
    w.pools.cas[0] += 10;
    w.air.wings.iter_mut().find(|a| a.id == id).unwrap().count = 30;
    assign_aircraft_models(&mut w, CountryId(0), id, &[(Some(small), 10), (Some(large), 10), (None, 10)]).unwrap();
    w.air.hour_runtime.batch_mission_completion.insert((id, None), 0.25);
    let a = wing(&w, id);
    let p = target(&w, id);
    let expected = 10.0
        * (aircraft_batch_payload(&w, &a, Some(large), "air_ground_attack")
            + 0.25 * aircraft_batch_payload(&w, &a, None, "air_ground_attack"))
        * aircraft_sortie_stat_factor(&w, &a);
    close(aircraft_completed_strike_stat_at(&w, &a, p, "air_ground_attack"), expected);
    close(aircraft_completed_sorties_at(&w, &a, p), 12.5);
    // The same model completion must not make an unreachable batch contribute.
    let st = Arc::make_mut(&mut w.st);
    Arc::make_mut(&mut st.aircraft_catalog)
        .as_mut()
        .unwrap()
        .modules
        .get_mut("fuel_tanks")
        .unwrap()
        .multiply_stats
        .insert("air_range".into(), "-1".into());
    let (short, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(
        &mut w,
        CountryId(0),
        "test_plane",
        "Completion zero range",
        &BTreeMap::from([("fixed_main_weapon_slot".into(), "bombs".into()), ("special_type_slot_1".into(), "fuel_tanks".into())]),
    )
    .unwrap();
    change_named_aircraft_stock(&mut w, CountryId(0), short, EquipmentType::Cas, 10).unwrap();
    w.air.wings.iter_mut().find(|a| a.id == id).unwrap().count = 40;
    assign_aircraft_models(&mut w, CountryId(0), id, &[(Some(small), 10), (Some(large), 10), (Some(short), 10), (None, 10)]).unwrap();
    w.air.hour_runtime.batch_mission_completion.insert((id, Some(short)), 1.0);
    let a = wing(&w, id);
    let distant = (1..w.controller.len())
        .find(|&p| {
            w.st.is_land(p)
                && !aircraft_batch_reaches(&w, &a, Some(short), p)
                && aircraft_batch_reaches(&w, &a, Some(large), p)
                && aircraft_batch_reaches(&w, &a, None, p)
        })
        .unwrap();
    let expected = 10.0
        * (aircraft_batch_payload(&w, &a, Some(large), "air_ground_attack")
            + 0.25 * aircraft_batch_payload(&w, &a, None, "air_ground_attack"))
        * aircraft_sortie_stat_factor(&w, &a);
    close(aircraft_completed_strike_stat_at(&w, &a, distant, "air_ground_attack"), expected);
    assert!(aircraft_design_profiles_valid(&w));
}

#[test]
fn model_completion_bombing_and_logistics_apply_model_factor_once() {
    let (mut w, id, small, large) = fixture();
    factors(&mut w, id, small, large);
    let state = wing(&w, id).base_state as usize;
    let p = w.st.states[state].capital as usize;
    for (mission, key) in [(AirMission::StrategicBombing, "air_bombing"), (AirMission::LogisticsStrike, "air_ground_attack")] {
        w.air.wings.iter_mut().find(|a| a.id == id).unwrap().mission = mission;
        let a = wing(&w, id);
        assert!(aircraft_batch_reaches(&w, &a, Some(large), p));
        for model in [small, large] {
            assert!(aircraft_batch_mission_supported(&w, &a, Some(model)));
            assert!(aircraft_batch_payload(&w, &a, Some(model), key) > 0.0, "both real models must carry the selected mission payload");
        }
        let expected = 10.0
            * aircraft_batch_payload(&w, &a, Some(large), key)
            * aircraft_sortie_stat_factor(&w, &a)
            * aoww_core::sim::air_operations::air_mission_assessment(&w, &a).night_effect;
        assert!(expected > 0.0);
        close(air_strike_strength(&w, CountryId(0), 0, mission, state), expected);
        let physical = w.air.air_service.aircraft_service.snapshot();
        let count = wing(&w, id).count;
        let outcome = strategic_bombing_outcome(&mut w, state, expected, 8.0);
        assert!(outcome.budget > 0.0);
        assert_eq!(w.air.air_service.aircraft_service.snapshot(), physical);
        assert_eq!(wing(&w, id).count, count);
    }
}

#[test]
fn model_completion_full_save_next_actual_window_and_same_hour_retry_agree() {
    let (mut w, id, small, large) = fixture();
    for hour in 0..8 {
        window(&mut w, hour);
    }
    let mut loaded = full_save(&w);
    for world in [&mut w, &mut loaded] {
        window(world, 8);
        let a = wing(world, id);
        let p = target(world, id);
        assert!(world.air.hour_runtime.batch_mission_completion.contains_key(&(id, Some(small))));
        assert!(world.air.hour_runtime.batch_mission_completion.contains_key(&(id, Some(large))));
        assert!(aircraft_completed_strike_stat_at(world, &a, p, "air_ground_attack") > 0.0);
        aoww_core::assert_world_unchanged!(*world, {
            air_combat_hour(world, 8);
        });
    }
    assert_eq!(w.air.hour_runtime.batch_mission_completion, loaded.air.hour_runtime.batch_mission_completion);
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&loaded));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires original interception coefficient sources")]
fn native_model_completion_keeps_installed_resistance_coefficients_through_actual_payload() {
    let root = aoww_core::testkit::game_dir().expect("native data REQUIRED");
    let native = aoww_core::defines::load(&root.join("common/defines")).unwrap();
    assert_eq!(native.air_disruption_factor, 4.0);
    assert_eq!(native.air_disruption_defence_defence_factor, 0.5);
    assert_eq!(native.air_disruption_defence_speed_factor, 1.0);
    assert_eq!(native.air_disruption_defence_attack_factor, 0.5);
    let (mut w, id, small, large) = fixture();
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.air_disruption_factor = native.air_disruption_factor;
    d.air_disruption_speed_factor = native.air_disruption_speed_factor;
    d.air_disruption_agility_factor = native.air_disruption_agility_factor;
    d.air_disruption_attack_factor = native.air_disruption_attack_factor;
    d.air_disruption_detection_factor = native.air_disruption_detection_factor;
    d.air_disruption_defence_defence_factor = native.air_disruption_defence_defence_factor;
    d.air_disruption_defence_speed_factor = native.air_disruption_defence_speed_factor;
    d.air_disruption_defence_attack_factor = native.air_disruption_defence_attack_factor;
    for hour in 0..=8 {
        window(&mut w, hour);
    }
    let a = wing(&w, id);
    let p = target(&w, id);
    let small_factor = air_batch_mission_completion(&w, id, Some(small));
    let large_factor = air_batch_mission_completion(&w, id, Some(large));
    assert!((small_factor - large_factor).abs() > 1e-6);
    let expected = 10.0
        * (aircraft_batch_payload(&w, &a, Some(small), "air_ground_attack") * small_factor
            + aircraft_batch_payload(&w, &a, Some(large), "air_ground_attack") * large_factor)
        * aircraft_sortie_stat_factor(&w, &a);
    close(aircraft_completed_strike_stat_at(&w, &a, p, "air_ground_attack"), expected);
    // Installed coefficients and result transport are witnessed here; this
    // does not establish native spatial pairing or a new disruption formula.
}

#[test]
fn model_completion_does_not_reduce_actual_state_aa_physical_exposure() {
    let (mut base, id, small, large) = fixture();
    base.air.wings.iter_mut().find(|a| a.id == id).unwrap().mission = AirMission::LogisticsStrike;
    let p = target(&base, id);
    for power in [0.0, 2.0] {
        let mut full = base.clone();
        let mut disrupted = base.clone();
        for (world, factor) in [(&mut full, 1.0), (&mut disrupted, 0.0)] {
            world.air.hour_runtime.batch_mission_completion.insert((id, Some(small)), factor);
            world.air.hour_runtime.batch_mission_completion.insert((id, Some(large)), factor);
        }
        let a = aa_strike_losses(&mut full, CountryId(0), 0, AirMission::LogisticsStrike, p, 0xC011, power);
        let b = aa_strike_losses(&mut disrupted, CountryId(0), 0, AirMission::LogisticsStrike, p, 0xC011, power);
        assert_eq!(a, b);
        if power > 0.0 {
            assert!(a > 0);
        } else {
            assert_eq!(a, 0);
        }
        assert_eq!(full.air.air_service.aircraft_service.snapshot(), disrupted.air.air_service.aircraft_service.snapshot());
        assert_eq!(full.pools.cas, disrupted.pools.cas);
        assert_eq!(wing(&full, id).count, 20 - a);
        let physical = disrupted.air.air_service.aircraft_service.snapshot();
        close(aircraft_completed_strike_stat_at(&disrupted, &wing(&disrupted, id), p, "air_ground_attack"), 0.0);
        assert_eq!(disrupted.air.air_service.aircraft_service.snapshot(), physical, "payload reads cannot settle physical losses again");
    }
}

#[test]
fn model_completion_actual_cas_sources_share_one_model_budget_across_battles() {
    let (mut w, id, small, large) = fixture();
    factors(&mut w, id, small, large);
    let front = (1..w.controller.len()).filter(|&p| w.st.is_land(p)).take(2).map(|p| p as u32).collect::<Vec<_>>();
    let sources = cas_window_sources(&w, &front, 0);
    close(sources.iter().filter(|s| s.wing == id && s.model == Some(small)).map(|s| s.planes).sum(), 0.0);
    close(sources.iter().filter(|s| s.wing == id && s.model == Some(large)).map(|s| s.planes).sum(), 10.0);
    let request = |p| aoww_sim_land::combat::cas::CasRequest {
        province: p,
        owner: 0,
        battle_side: 0,
        enemy_width: 100.0,
        target_index: p as usize,
        target_hp: 100.0,
        target_org: 100.0,
        payload_factor: 1.0,
        enemy_anti_air: 0.0,
        aa_countries: Vec::new(),
        str_factor: 1.0,
        org_factor: 1.0,
    };
    let mut requests = front.iter().copied().map(request).collect::<Vec<_>>();
    let physical = w.air.air_service.aircraft_service.snapshot();
    let damage = aoww_sim_land::combat::cas::settle_cas_requests(&sources, &mut requests, &w.st.defines.bombing, 0);
    assert_eq!(damage.len(), 2);
    let allocated = damage.iter().flat_map(|d| &d.allocated).collect::<Vec<_>>();
    assert!(allocated.iter().all(|a| a.model == Some(large)));
    let total = allocated.iter().map(|a| a.planes).sum::<f64>();
    assert!(total > 0.0 && total <= 10.0);
    requests.reverse();
    let mut reordered = cas_window_sources(&w, &front, 0);
    reordered.reverse();
    let again = aoww_sim_land::combat::cas::settle_cas_requests(&reordered, &mut requests, &w.st.defines.bombing, 0);
    assert_eq!(
        damage.iter().map(|d| (d.province, d.str_micro, d.org_micro, d.planes.to_bits())).collect::<Vec<_>>(),
        again.iter().map(|d| (d.province, d.str_micro, d.org_micro, d.planes.to_bits())).collect::<Vec<_>>()
    );
    assert!(aoww_sim_land::combat::cas::settle_cas_requests(&sources, &mut requests, &w.st.defines.bombing, 1).is_empty());
    assert_eq!(w.air.air_service.aircraft_service.snapshot(), physical);
}

#[test]
fn model_completion_actual_permanent_losses_use_unequal_postledger_model_counts() {
    let (mut w, id, small, large) = fixture_with_defence(40.0);
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    // One actual 8h combat: ten interceptors, attack 4, stats multiplier .2,
    // scale 1000, half the fire per ten-plane CAS batch => damage 4000 each.
    // Defences 10/50 and HP-per-defence 100 mean expected losses 4/.8.
    // Disable the independent speed/agility/night bonuses so the precomputed
    // finite budget is exact; ordinary stochastic rounding remains untouched.
    d.air_damage_scale = 10.0;
    d.air_damage_stats_mult = 0.2;
    d.air_plane_hp_per_defence = 100.0;
    d.air_attack_night_factor = 1.0;
    d.air_better_agility_damage_reduction = 0.0;
    d.air_better_speed_damage_increase = 0.0;
    d.air_top_speed_damage_bonus = 0.0;
    d.air_detect_occupation = 1.0;
    assert_eq!(aoww_core::sim::aircraft_designs::aircraft_model_stat(&w, small, AirMission::CloseAirSupport, "air_defence"), Some(10.0));
    assert_eq!(aoww_core::sim::aircraft_designs::aircraft_model_stat(&w, large, AirMission::CloseAirSupport, "air_defence"), Some(50.0));
    for hour in 0..=8 {
        window(&mut w, hour);
    }
    let assignment = w.air.air_service.aircraft_service.wing_assignment(id).unwrap();
    let nsmall = assignment.batch_of(Some(small)).unwrap_or(0);
    let nlarge = assignment.batch_of(Some(large)).unwrap_or(0);
    assert_eq!(nsmall, 6, "the actual producer must settle four permanent small-model losses");
    assert!((9..=10).contains(&nlarge), ".8 expected losses round to zero or one: {nlarge}");
    assert!(nsmall > 0 && nlarge > 0 && nsmall != nlarge);
    let a = wing(&w, id);
    assert_eq!(a.count, nsmall + nlarge);
    assert_eq!(w.pools.cas[0], a.count as i32);
    let x = air_batch_mission_completion(&w, id, Some(small));
    let y = air_batch_mission_completion(&w, id, Some(large));
    assert!(x > 0.0 && x < 1.0 && y > 0.0 && y < 1.0 && (x - y).abs() > 1e-6);
    let p = target(&w, id);
    let expected = (nsmall as f64 * aircraft_batch_payload(&w, &a, Some(small), "air_ground_attack") * x
        + nlarge as f64 * aircraft_batch_payload(&w, &a, Some(large), "air_ground_attack") * y)
        * aircraft_sortie_stat_factor(&w, &a);
    let before = w.air.air_service.aircraft_service.snapshot();
    let scalar = w.pools.cas.clone();
    close(aircraft_completed_strike_stat_at(&w, &a, p, "air_ground_attack"), expected);
    close(aircraft_completed_strike_stat_at(&w, &a, p, "air_ground_attack"), expected);
    let old_average = aircraft_strike_stat_at(&w, &a, p, "air_ground_attack") * air_mission_completion(&w, id);
    assert!((expected - old_average).abs() > 1e-5);
    assert_eq!(w.air.air_service.aircraft_service.snapshot(), before);
    assert_eq!(w.pools.cas, scalar);
}
