//! Homogeneous exact profiles only; mixed/anonymous regional recovery stays unknown.
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWing;
use aoww_core::sim::AirWingType;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::WarMode;
use aoww_core::sim::WeatherCondition;
use aoww_core::sim::World;
use aoww_core::testkit::steps::assign_aircraft_models;
use aoww_world::state::air_hour_runtime;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use aoww_core::sim::air_navy::air_region_recovery_hours;
use aoww_core::testkit::scenarios::air_combat_hour;
use aoww_core::testkit::scenarios::air_mission_base_assessment;
use aoww_core::testkit::scenarios::air_mission_base_assessment_with_fuel_at;
use aoww_core::testkit::scenarios::air_search_hour;
use aoww_core::testkit::scenarios::air_strikes_hour;
use aoww_core::testkit::scenarios::aircraft_batch_payload;
use aoww_core::testkit::scenarios::aircraft_completed_strike_stat_at;
use aoww_core::testkit::scenarios::aircraft_design_profile;
use aoww_core::testkit::scenarios::aircraft_design_profiles_valid;
use aoww_core::testkit::scenarios::aircraft_sorties_at;
use aoww_core::testkit::scenarios::prepare_air_flights_day;
use aoww_core::testkit::scenarios::refresh_air_operation_presence;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_core::testkit::steps::new_wing;
use aoww_core::testkit::strict_script as script;
fn fixture(subtype: &str) -> (World, u32, u32) {
    let mut w = aoww_core::testkit::aircraft::fixture();
    w.buildings.state_air_base.fill(10);
    w.pools.fuel.fill(1_000_000);
    let st = Arc::make_mut(&mut w.st);
    st.prov_air_zone.fill(0);
    st.state_air_zone.fill(0);
    st.num_air_zones = 1;
    let d = Arc::make_mut(&mut st.defines);
    d.air_accident_chance_base = 0.0;
    let catalog = Arc::make_mut(&mut st.aircraft_catalog).as_mut().unwrap();
    catalog.airframes.get_mut("test_plane").unwrap().stats.insert("air_range".into(), "100000".into());
    let frame = catalog.airframes.get_mut("test_frame").unwrap();
    frame.restrictions.retain(|s| s.name != "allowed_types");
    frame.restrictions.push(aoww_core::aircraft_catalog::NamedScript {
        name: "allowed_types".into(),
        script: script("cas naval_bomber tactical_bomber strategic_bomber"),
    });
    let bombs = catalog.modules.get_mut("bombs").unwrap();
    bombs.stats.remove("add_equipment_type");
    bombs.restrictions.retain(|s| s.name != "add_equipment_type");
    bombs.restrictions.push(aoww_core::aircraft_catalog::NamedScript { name: "add_equipment_type".into(), script: script(subtype) });
    let (model, _) = aoww_core::testkit::scenarios::create_aircraft_design(
        &mut w,
        CountryId(0),
        "test_plane",
        "Exact recovery source",
        &BTreeMap::from([("fixed_main_weapon_slot".into(), "bombs".into())]),
    )
    .unwrap();
    assert_eq!(aircraft_design_profile(&w, model).unwrap().types, vec![subtype.to_owned()]);
    let kind = aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(0), model).unwrap().kind.unwrap();
    change_named_aircraft_stock(&mut w, CountryId(0), model, kind, 100).unwrap();
    let role = if kind == EquipmentType::Cas { AirWingType::CAS } else { AirWingType::StrategicBomber };
    let mut a = new_wing(&mut w, CountryId(0), 0, role, 100);
    a.target_zone = Some(0);
    a.mission = AirMission::CloseAirSupport;
    a.days_in_zone = 1;
    let id = a.id;
    w.air.wings.push(a);
    assign_aircraft_models(&mut w, CountryId(0), id, &[(Some(model), 100)]).unwrap();
    aoww_core::testkit::fuel_fixture_lift_flow_cap(&mut w);
    assert!(aircraft_design_profiles_valid(&w));
    (w, id, model)
}
fn wing(w: &World, id: u32) -> AirWing {
    *w.air.wings.iter().find(|a| a.id == id).unwrap()
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-5, "{a} != {b}");
}
fn window(w: &mut World, hour: u64) {
    w.event_queue.script_military_hour = Some(hour);
    air_search_hour(w, hour);
    air_combat_hour(w, hour);
    air_strikes_hour(w, hour);
}

#[test]
fn air_region_type_exact_profiles_change_actual_paid_sorties_and_payload_once() {
    for subtype in ["naval_bomber", "tactical_bomber"] {
        let (mut w, id, model) = fixture(subtype);
        let before = aoww_core::sim::world_day::checksum(&w);
        assert_eq!(aoww_core::sim::air_navy::air_wing_region_recovery_gain(&w, id), Some((subtype, 0.192)));
        assert_eq!(before, aoww_core::sim::world_day::checksum(&w), "provenance query is pure");

        let a = wing(&w, id);
        close(air_region_recovery_hours(&w, &a, 24), 0.292);
        assert_eq!(air_mission_base_assessment(&w, &a).sorties, 29);
        prepare_air_flights_day(&mut w);
        refresh_air_operation_presence(&mut w);
        let a = wing(&w, id);
        let paid = w.air.wing_flights.iter().find(|r| r.wing == id).unwrap();
        assert_eq!(paid.sorties, 29);
        assert!(paid.fuel_used > 0);
        assert_eq!(a.mission_efficiency, 29);
        let p = w.st.states[a.base_state as usize].capital as usize;
        assert_eq!(aircraft_sorties_at(&w, &a, p), 29);
        let per_plane = aircraft_batch_payload(&w, &a, Some(model), "air_ground_attack");
        assert!(per_plane > 0.0);
        close(aircraft_completed_strike_stat_at(&w, &a, p, "air_ground_attack"), 29.0 * per_plane);
        let checksum = aoww_core::sim::world_day::checksum(&w);
        prepare_air_flights_day(&mut w);
        assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum, "accepted daily flight is not paid twice");
    }
}

#[test]
fn air_region_type_unknown_anonymous_and_mixed_profiles_keep_wing_compatibility() {
    let (mut w, id, model) = fixture("naval_bomber");
    // This second actual assembler output is CAS, sharing the physical Cas role.
    let catalog = Arc::make_mut(&mut Arc::make_mut(&mut w.st).aircraft_catalog).as_mut().unwrap();
    let bombs = catalog.modules.get_mut("bombs_big").unwrap();
    bombs.restrictions.push(aoww_core::aircraft_catalog::NamedScript { name: "add_equipment_type".into(), script: script("cas") });
    let (cas, _) = aoww_core::testkit::scenarios::create_aircraft_design(
        &mut w,
        CountryId(0),
        "test_plane",
        "Different recovery subtype",
        &BTreeMap::from([("fixed_main_weapon_slot".into(), "bombs_big".into())]),
    )
    .unwrap();
    change_named_aircraft_stock(&mut w, CountryId(0), cas, EquipmentType::Cas, 100).unwrap();
    assign_aircraft_models(&mut w, CountryId(0), id, &[(Some(model), 50), (Some(cas), 50)]).unwrap();
    assert_eq!(aoww_core::sim::air_navy::air_wing_region_recovery_gain(&w, id), None);

    close(air_region_recovery_hours(&w, &wing(&w, id), 24), 0.988);
    // Missing old profiles never acquire a fabricated precise subtype.
    w.air.air_service.aircraft_design_profiles.retain(|p| p.design != cas);
    assert_eq!(aoww_core::sim::air_navy::air_wing_region_recovery_gain(&w, id), None);
    let (mut anonymous, _) = aoww_core::testkit::world(WarMode::None);
    let a = new_wing(&mut anonymous, CountryId(0), 0, AirWingType::CAS, 10);
    let aid = a.id;
    anonymous.air.wings.push(a);
    assert_eq!(aoww_core::sim::air_navy::air_wing_region_recovery_gain(&anonymous, aid), None);
    assert_eq!(aoww_core::sim::air_navy::air_wing_region_recovery_gain(&anonymous, u32::MAX), None);
}

#[test]
fn air_region_type_homogeneous_multiple_models_use_saved_hour_clock_without_weighting() {
    let (mut w, id, first) = fixture("naval_bomber");
    let (second, _) = aoww_core::testkit::scenarios::create_aircraft_design(
        &mut w,
        CountryId(0),
        "test_plane",
        "Same recovery different identity",
        &BTreeMap::from([("fixed_main_weapon_slot".into(), "bombs".into())]),
    )
    .unwrap();
    change_named_aircraft_stock(&mut w, CountryId(0), second, EquipmentType::Cas, 100).unwrap();
    assign_aircraft_models(&mut w, CountryId(0), id, &[(Some(second), 1), (Some(first), 99)]).unwrap();
    assert_eq!(aoww_core::sim::air_navy::air_wing_region_recovery_gain(&w, id), Some(("naval_bomber", 0.192)));
    w.air.hour_runtime.wings.push(air_hour_runtime::AirWingClock {
        wing: id,
        owner: 0,
        zone: Some(0),
        mission: AirMission::CloseAirSupport,
        region_hours: 12,
        ..Default::default()
    });
    let a = wing(&w, id);
    assert_eq!(
        air_mission_base_assessment_with_fuel_at(&w, &a, 1.0, Some(24)).sorties,
        20,
        "saved half-day clock overrides the coarse days_in_zone value"
    );
    assign_aircraft_models(&mut w, CountryId(0), id, &[(Some(first), 99), (Some(second), 1)]).unwrap();
    assert_eq!(aoww_core::sim::air_navy::air_wing_region_recovery_gain(&w, id), Some(("naval_bomber", 0.192)));
    assert_eq!(air_mission_base_assessment_with_fuel_at(&w, &wing(&w, id), 1.0, Some(24)).sorties, 20);
}

#[test]
fn air_region_type_complete_header_fresh_read_and_hour_continuation_preserve_source() {
    let (mut w, id, _) = fixture("tactical_bomber");
    w.day = 1;
    window(&mut w, 24);
    let path = aoww_core::testkit::TempSave::new("air-region-type");
    let checksum = aoww_core::sim::world_day::checksum(&w);
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
    let bytes = std::fs::read(&path).unwrap();
    let (mut fresh, _, _) = fixture("tactical_bomber");
    aoww_core::sim::save_state::load_from(&mut fresh, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&fresh), checksum);
    assert_eq!(aoww_core::sim::air_navy::air_wing_region_recovery_gain(&fresh, id), Some(("tactical_bomber", 0.192)));
    aoww_core::sim::save_state::save_to(&fresh, &path).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    for hour in 25..=32 {
        window(&mut w, hour);
        window(&mut fresh, hour);
        assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&fresh));
        assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&fresh));
    }
}

#[test]
fn air_region_type_loader_honors_namespace_default_override_and_rejects_invalid() {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!("air-region-defines-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("00.lua"),"NDefines = { NAir = { EFFICIENCY_REGION_CHANGE_DAILY_GAIN_DEFAULT = 0.4 EFFICIENCY_REGION_CHANGE_DAILY_GAIN_NAVAL_BOMBER = 0.23 } NNavy = { EFFICIENCY_REGION_CHANGE_DAILY_GAIN_TACTICAL_BOMBER = 99 } }").unwrap();
    let d = aoww_core::defines::load(&dir).unwrap();
    close(d.efficiency_gain_naval_bomber as f64, 0.23);
    close(d.efficiency_gain_tactical_bomber as f64, 0.4);
    std::fs::write(dir.join("01.lua"), "NDefines.NAir.EFFICIENCY_REGION_CHANGE_DAILY_GAIN_TACTICAL_BOMBER = 0.37").unwrap();
    close(aoww_core::defines::load(&dir).unwrap().efficiency_gain_tactical_bomber as f64, 0.37);
    for invalid in ["-1", "nan", "1e100", "bad"] {
        std::fs::write(dir.join("01.lua"), format!("NDefines.NAir.EFFICIENCY_REGION_CHANGE_DAILY_GAIN_TACTICAL_BOMBER = {invalid}"))
            .unwrap();
        assert!(aoww_core::defines::load(&dir).is_err(), "invalid {invalid}");
    }
    std::fs::remove_file(dir.join("00.lua")).unwrap();
    std::fs::remove_file(dir.join("01.lua")).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires original native regional recovery sources")]
fn native_air_region_type_exact_naval_profile_consumes_installed_gain() {
    let root = aoww_core::testkit::game_dir().expect("native data REQUIRED");
    let d = aoww_core::defines::load(&root.join("common/defines")).unwrap();
    close(d.efficiency_gain_naval_bomber as f64, 0.192);
    close(d.efficiency_gain_tactical_bomber as f64, 0.192);
    // Actual native type declaration, not an inferred NavalStrike subtype.
    let source = std::fs::read_to_string(root.join("common/units/equipment/modules/00_plane_modules.txt")).unwrap();
    let (block, warnings) = aoww_core::pdx::parse(&source);
    assert!(warnings.is_empty());
    let module = block.get_block("equipment_modules").unwrap().get_block("torpedo_mounting").unwrap();
    let types = module.get_block("add_equipment_type").unwrap();
    assert!(types.values().any(|v| v.as_str() == Some("naval_bomber")));
    // Actual native designer/assembler -> saved types -> assessment consumer.
    // The local target-zone fixture isolates readiness, not native geography.
    let (mut original, data) = aoww_core::testkit::real_world(WarMode::None).expect("native world REQUIRED");
    let owner = data.tag("GER").unwrap();
    original.research.researched[owner as usize].fill(true);
    original.air.experience[owner as usize] = 50_000;
    let (model, _) = aoww_core::testkit::scenarios::create_aircraft_design(
        &mut original,
        CountryId(owner),
        "small_plane_airframe_1",
        "Native torpedo recovery",
        &BTreeMap::from([("fixed_main_weapon_slot".into(), "torpedo_mounting".into()), ("engine_type_slot".into(), "engine_2_1x".into())]),
    )
    .unwrap();
    assert_eq!(aircraft_design_profile(&original, model).unwrap().types, vec!["naval_bomber".to_owned()]);
    let base = (0..original.st.states.len())
        .find(|&s| aoww_core::sim::world_map_state::state_holder(&original, s) == owner && original.buildings.state_air_base[s] > 0)
        .unwrap();
    let province = original.st.states[base].capital as usize;
    let st = Arc::make_mut(&mut original.st);
    st.prov_air_zone.fill(u16::MAX);
    st.prov_air_zone[province] = 0;
    st.state_air_zone.fill(0);
    st.num_air_zones = 1;
    original.air.wings.clear();
    original.air.air_service.aircraft_service = Default::default();
    original.state_grid.weather.fill(WeatherCondition::Clear);
    original.buildings.state_air_base[base] = 10;
    change_named_aircraft_stock(&mut original, CountryId(owner), model, EquipmentType::Cas, 100).unwrap();
    let mut a = new_wing(&mut original, CountryId(owner), base as u16, AirWingType::CAS, 100);
    a.days_in_zone = 1;
    a.target_zone = Some(0);
    a.mission = AirMission::NavalStrike;
    let id = a.id;
    original.air.wings.push(a);
    assign_aircraft_models(&mut original, CountryId(owner), id, &[(Some(model), 100)]).unwrap();
    assert_eq!(
        aoww_core::sim::air_navy::air_wing_region_recovery_gain(&original, id),
        Some(("naval_bomber", d.efficiency_gain_naval_bomber))
    );
    let corrected = air_mission_base_assessment(&original, &a);
    assert!(corrected.sorties > 0);
    let mut legacy = original.clone();
    let rules = Arc::make_mut(&mut Arc::make_mut(&mut legacy.st).defines);
    rules.efficiency_gain_naval_bomber = rules.efficiency_gain_cas;
    assert!(corrected.sorties < air_mission_base_assessment(&legacy, &a).sorties);
    let (mut w, id, _) = fixture("naval_bomber");
    let rules = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    rules.efficiency_gain_naval_bomber = d.efficiency_gain_naval_bomber;
    rules.efficiency_gain_tactical_bomber = d.efficiency_gain_tactical_bomber;
    assert_eq!(aoww_core::sim::air_navy::air_wing_region_recovery_gain(&w, id), Some(("naval_bomber", d.efficiency_gain_naval_bomber)));
    prepare_air_flights_day(&mut w);
    refresh_air_operation_presence(&mut w);
    assert_eq!(w.air.wing_flights.iter().find(|r| r.wing == id).unwrap().sorties, 29);
    assert_eq!(wing(&w, id).mission_efficiency, 29);
}
