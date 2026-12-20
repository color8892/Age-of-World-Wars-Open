//! Query/view-asserting tests extracted from `aoww-core` air test files.

use aoww_core::aircraft_service_runtime::{AircraftServiceLedger, ServiceRole, ServiceSnapshot, StockEntry, WingEntry};
use aoww_core::sim::CountryId;
use aoww_core::sim::equipment_designs::EquipmentDesign;
use aoww_core::sim::{AirWing, DivisionTemplate, EquipmentType, FULL, WarMode, WeatherCondition};
use aoww_core::testkit::world;
use aoww_world::types::{AirMission, AirWingType, NavalMission};
use std::sync::Arc;

fn push_wing(w: &mut aoww_core::sim::World, id: u32, owner: u16, base_state: u16, wing_type: AirWingType, count: u32) -> u32 {
    w.air.wings.push(AirWing { id, owner, base_state, wing_type, count, ..Default::default() });
    id
}

#[test]
fn player_ui_air_batches_small_world_preflight_is_readonly_and_mixed_assignment_settles() {
    let (mut w, _) = world(WarMode::None);
    w.air.wings.clear();
    w.pools.fighters[0] = 170;
    w.equipment.next_design_id = 103;
    let model_a = 101u32;
    let model_b = 102u32;
    for (id, name) in [(model_a, "Batch A"), (model_b, "Batch B")] {
        let mut design = EquipmentDesign {
            id,
            version: 1,
            name: name.into(),
            kind: Some(EquipmentType::Fighter),
            ready: true,
            allow_without_tech: true,
            ..Default::default()
        };
        design.plan.equipment = "fighter_equipment_1".into();
        design.plan.complete = true;
        design.plan.ic_cost = 1000;
        design.plan.stats = std::collections::BTreeMap::from([
            ("air_defence".into(), 10.0),
            ("air_attack".into(), 10.0),
            ("air_agility".into(), 50.0),
            ("maximum_speed".into(), 500.0),
            ("air_range".into(), 1000.0),
            ("fuel_consumption".into(), 1.0),
        ]);
        w.equipment.equipment_designs[0].push(design);
    }
    let id = push_wing(&mut w, 901, 0, 0, AirWingType::Fighter, 100);
    w.air.air_service.aircraft_service = AircraftServiceLedger::restore(ServiceSnapshot {
        stock: vec![
            StockEntry { owner: 0, role: ServiceRole::Fighter, model: Some(model_a), count: 30 },
            StockEntry { owner: 0, role: ServiceRole::Fighter, model: Some(model_b), count: 40 },
        ],
        wings: vec![WingEntry { owner: 0, wing: id, role: ServiceRole::Fighter, batches: vec![(None, 100)] }],
        ..Default::default()
    })
    .unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    let q = crate::query::client::AirBatchQueries::new(&aoww::query::RULES, &w, 0, id);
    let v = q.view().unwrap();
    assert!(v.rows.iter().any(|r| r.model == Some(model_a) && r.available == 30));
    assert!(v.rows.iter().any(|r| r.model == Some(model_b) && r.available == 40));
    let command = q.command(&[(None, 30), (Some(model_a), 30), (Some(model_b), 40)]).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(crate::query::client::AirBatchQueries::new(&aoww::query::RULES, &w, 1, id).view().is_err());
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    let held = w.air.air_service.aircraft_service.wing_assignment(id).unwrap();
    assert_eq!(held.batch_of(None), Some(30));
    assert_eq!(held.batch_of(Some(model_a)), Some(30));
    assert_eq!(held.batch_of(Some(model_b)), Some(40));
    assert_eq!(w.pools.fighters[0], 170);
    let q = crate::query::client::AirBatchQueries::new(&aoww::query::RULES, &w, 0, id);
    assert!(q.command(&[(None, 30), (Some(model_a), 31), (Some(model_b), 40)]).is_err());
}

#[test]
fn air_recon_rows_and_scout_mission_menu_reflect_recon_state() {
    let (mut w, _) = world(WarMode::None);
    w.air.wings.clear();
    let base = (0..w.st.states.len()).find(|&s| aoww_world::state_holder(&w, s) == 0).unwrap();
    let id = push_wing(&mut w, 902, 0, base as u16, AirWingType::Scout, 100);
    w.air.wings[0].mission = AirMission::Recon;
    w.air.recon_intel.resize_with(1, Default::default);
    w.air.recon_intel[0].observer = 0;
    w.air.recon_intel[0].target = 1;
    w.air.recon_intel[0].pool_micro = [100_000, 100_000, 0, 100_000];
    let published = crate::query::government::air_recon_rows(&aoww::query::RULES, &w, 0);
    assert_eq!(published.len(), 1);
    let menu = crate::query::presentation::air_wing_missions(&aoww::query::RULES, &w, id);
    assert!(menu.contains(&(10, AirMission::Recon)));
    assert!(!menu.iter().any(|&(_, m)| matches!(m, AirMission::Training | AirMission::StrategicBombing | AirMission::CloseAirSupport)));
}

#[test]
fn air_recovery_wing_projects_exact_and_mixed_profiles_readonly() {
    let (mut w, _) = world(WarMode::None);
    w.air.wings.clear();
    let id = push_wing(&mut w, 903, 0, 0, AirWingType::CAS, 100);
    let model_a = 201u32;
    let model_b = 202u32;
    for model in [model_a, model_b] {
        let mut design = EquipmentDesign {
            id: model,
            version: 1,
            name: format!("Cas {model}"),
            kind: Some(EquipmentType::Cas),
            ready: true,
            allow_without_tech: true,
            ..Default::default()
        };
        design.plan.equipment = "cas_equipment_1".into();
        design.plan.complete = true;
        design.plan.ic_cost = 1000;
        design.plan.stats = std::collections::BTreeMap::from([
            ("air_defence".into(), 10.0),
            ("air_attack".into(), 10.0),
            ("air_agility".into(), 30.0),
            ("maximum_speed".into(), 400.0),
            ("air_range".into(), 1000.0),
            ("fuel_consumption".into(), 1.0),
        ]);
        w.equipment.equipment_designs[0].push(design);
    }
    w.air.air_service.aircraft_design_profiles.resize_with(1, Default::default);
    w.air.air_service.aircraft_design_profiles[0].design = model_a;
    w.air.air_service.aircraft_design_profiles[0].types = vec!["naval_bomber".into()];
    w.air.air_service.aircraft_service = AircraftServiceLedger::restore(ServiceSnapshot {
        wings: vec![WingEntry { owner: 0, wing: id, role: ServiceRole::Cas, batches: vec![(Some(model_a), 100)] }],
        ..Default::default()
    })
    .unwrap();
    let bytes = aoww_core::sim::world_day::checksum(&w);
    let projection = crate::query::air_recovery::wing(&w, 0, id).unwrap();
    assert!(projection.type_known);
    assert_eq!(projection.aircraft_type, Some("naval_bomber"));
    assert_eq!(projection.daily_gain, Some(0.192));
    assert!(crate::query::air_recovery::wing(&w, 1, id).is_none());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), bytes, "owner-only projection is pure");

    w.air.air_service.aircraft_design_profiles.resize_with(2, Default::default);
    w.air.air_service.aircraft_design_profiles[1].design = model_b;
    w.air.air_service.aircraft_design_profiles[1].types = vec!["cas".into()];
    w.air.air_service.aircraft_service = AircraftServiceLedger::restore(ServiceSnapshot {
        wings: vec![WingEntry { owner: 0, wing: id, role: ServiceRole::Cas, batches: vec![(Some(model_a), 50), (Some(model_b), 50)] }],
        ..Default::default()
    })
    .unwrap();
    let bytes = aoww_core::sim::world_day::checksum(&w);
    let projection = crate::query::air_recovery::wing(&w, 0, id).unwrap();
    assert!(!projection.type_known);
    assert_eq!(projection.aircraft_type, None);
    assert_eq!(projection.daily_gain, None);
    assert!(crate::query::air_recovery::wing(&w, 1, id).is_none());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), bytes, "mixed provenance is read-only Unknown");
}

#[test]
fn actual_model_mission_menu_exposes_multirole_training_and_keeps_pure_limits() {
    let (mut w, _) = world(WarMode::None);
    w.air.wings.clear();
    let id = push_wing(&mut w, 904, 0, 0, AirWingType::Fighter, 100);
    let model = 301u32;
    let mut design = EquipmentDesign {
        id: model,
        version: 1,
        name: "Trainer".into(),
        kind: Some(EquipmentType::Fighter),
        ready: true,
        ..Default::default()
    };
    design.plan.equipment = "training_equipment".into();
    design.plan.complete = true;
    w.equipment.equipment_designs[0].push(design);
    w.air.air_service.aircraft_service = AircraftServiceLedger::restore(ServiceSnapshot {
        wings: vec![WingEntry { owner: 0, wing: id, role: ServiceRole::Fighter, batches: vec![(Some(model), 100)] }],
        ..Default::default()
    })
    .unwrap();

    let pure: Vec<_> = crate::query::presentation::air_missions(AirWingType::Fighter)
        .iter()
        .copied()
        .filter(|&(_, m)| m != AirMission::NavalKamikaze)
        .collect();
    assert_eq!(crate::query::presentation::air_wing_missions(&aoww::query::RULES, &w, id), pure);

    w.air.air_service.aircraft_design_profiles.resize_with(1, Default::default);
    w.air.air_service.aircraft_design_profiles[0].design = model;
    w.air.air_service.aircraft_design_profiles[0].allowed_missions = vec!["cas".into(), "naval_bomber".into(), "training".into()];
    let choices = crate::query::presentation::air_wing_orders(&aoww::query::RULES, &w, 0, id).unwrap().missions;
    assert!(choices.contains(&(3, AirMission::CloseAirSupport)));
    assert!(choices.contains(&(8, AirMission::NavalStrike)));
    assert!(choices.contains(&(9, AirMission::Training)));
    assert!(!choices.contains(&(1, AirMission::AirSuperiority)));
    assert!(crate::query::presentation::naval_missions().contains(&(6, NavalMission::Training)));
}

#[test]
fn air_wing_orders_projects_completion_day_sorties_and_fuel_shortfall() {
    let (mut w, _) = world(WarMode::None);
    w.air.wings.clear();
    let id = push_wing(&mut w, 905, 0, 0, AirWingType::Fighter, 100);
    w.air.wings[0].mission = AirMission::Training;
    w.air.wing_flights.resize_with(1, Default::default);
    w.air.wing_flights[0].wing = id;
    w.air.wing_flights[0].last_day = Some(w.day);
    w.air.wing_flights[0].fuel_shortfall = true;
    w.air.wing_flights[0].fuel_used = 0;
    w.air.wing_flights[0].completion_day = Some(w.day);
    w.air.wing_flights[0].completion_sorties_micro = 50_000_000;
    let shown = crate::query::presentation::air_wing_orders(&aoww::query::RULES, &w, 0, id).unwrap();
    assert_eq!(shown.completion_day, Some(w.day));
    assert!((shown.completed_sorties - 50.0).abs() < 1e-5);
    assert!(shown.fuel_shortfall);
    assert_eq!(shown.mission_fuel_used, Some(0));
}

#[test]
fn airport_fuel_readonly_projection_distinguishes_pending_from_stored() {
    let (mut w, _) = world(WarMode::None);
    w.air.wings.clear();
    w.logistics.airport_fuel_buffers.clear();
    w.pools.fuel.fill(10_000);
    push_wing(&mut w, 906, 0, 0, AirWingType::Fighter, 10);
    w.air.wings[0].mission = AirMission::Training;
    w.pools.fighters[0] = 10;
    let before = aoww_core::sim::world_day::checksum(&w);
    let panel = crate::query::airport_fuel::panel(&aoww::query::RULES, &w, 0);
    assert!(!panel.bases.is_empty());
    let row = &panel.bases[0];
    let p = row.province;
    assert_eq!(row.stored_micro, 0);
    assert!(row.refill_pending);
    assert!(row.planned_fuel_micro > 0);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);

    w.logistics.airport_fuel_buffers.resize_with(1, Default::default);
    w.logistics.airport_fuel_buffers[0].owner = 0;
    w.logistics.airport_fuel_buffers[0].province = p;
    w.logistics.airport_fuel_buffers[0].stored_micro = 500_000;
    w.logistics.airport_fuel_buffers[0].transferred_micro = 500_000;
    w.logistics.airport_fuel_buffers[0].last_refill_day = Some(w.day);
    let panel = crate::query::airport_fuel::panel(&aoww::query::RULES, &w, 0);
    let row = panel.bases.iter().find(|r| r.province == p).unwrap();
    assert!(!row.refill_pending);
    assert_eq!(row.stored_micro, row.transferred_micro);

    w.buildings.state_air_base[0] = 0;
    w.air.wings.clear();
    w.logistics.airport_fuel_buffers.clear();
    assert!(crate::query::airport_fuel::panel(&aoww::query::RULES, &w, 0).bases.is_empty());
}

#[test]
fn raids_panel_exposes_nuclear_history_only_to_victim_or_attacker() {
    let (mut w, _) = world(WarMode::None);
    w.strategic.nuclear_history.resize_with(1, Default::default);
    w.strategic.nuclear_history[0].strike.actor = 0;
    w.strategic.nuclear_history[0].victim = 0;
    assert!(crate::query::raids::panel(&aoww::query::RULES, &w, 1).nuclear_history.is_empty());
    assert_eq!(crate::query::raids::panel(&aoww::query::RULES, &w, 0).nuclear_history.len(), 1);
}

#[test]
fn paradrop_queries_project_designated_transports_weather_and_catalog() {
    let (mut w, _) = world(WarMode::None);
    w.air.wings.clear();
    w.pools.fuel.fill(100_000);
    w.experience.command_power.fill(10_000);
    w.state_grid.weather.fill(WeatherCondition::Clear);
    let st = Arc::make_mut(&mut w.st);
    st.num_air_zones = 1;
    st.prov_air_zone.fill(0);
    st.state_air_zone.fill(0);
    let airport_state = st.states[0].id;
    let map = Arc::get_mut(&mut st.map).unwrap();
    map.air_bases.insert(airport_state, aoww_core::map::AirBaseLocation { province: 2, position: map.centroid[2] });
    Arc::make_mut(&mut st.unit_data).sub_units.insert(
        "paratrooper".into(),
        aoww_core::units_data::SubUnit {
            name: "paratrooper".into(),
            can_be_parachuted: true,
            manpower: 2_000,
            weight: 1.0,
            supply_consumption: 1.0,
            max_strength: 25.0,
            max_organisation: 60.0,
            default_morale: 0.3,
            combat_width: 2.0,
            need: [("infantry_equipment".into(), 100)].into(),
            ..Default::default()
        },
    );
    let mut template = DivisionTemplate { name: "Actual lift".into(), ..Default::default() };
    template.set_layout_cells(&[(0, 0, "paratrooper")], &w.st.unit_data).unwrap();
    w.training_state.templates[0].push(template);
    let tid = (w.training_state.templates[0].len() - 1) as u8;
    w.divisions.retain(|d| d.owner == 0);
    w.divisions.truncate(1);
    w.divisions[0].loc = 4;
    w.divisions[0].template_id = tid;
    w.divisions[0].org = FULL;
    w.divisions[0].strength = FULL;
    let division = w.divisions[0].id;
    w.buildings.state_air_base[0] = 10;
    let first = push_wing(&mut w, 907, 0, 0, AirWingType::Transport, 100);
    w.air.wings[0].days_in_zone = 30;
    w.air.wings[0].mission_efficiency = 100;
    let chosen = push_wing(&mut w, 908, 0, 0, AirWingType::Transport, 100);
    w.air.wings[1].days_in_zone = 30;
    w.air.wings[1].mission_efficiency = 100;

    w.countries.country_mods[0].paratrooper_weight_factor = -0.1;
    let catalog = crate::query::paradrop::catalog(&aoww::query::RULES, &w, 0);
    assert_eq!(catalog.divisions[0].planes_needed, 41);

    let plan = aoww_core::sim::paradrop::create_air_invasion(&mut w, CountryId(0), 4, &[division]).unwrap();
    w.air.invasions[0].selected_wings = vec![chosen];
    let view = crate::query::paradrop::plan_assessment(&aoww::query::RULES, &w, 0, plan);
    assert_eq!(view.members[0].wings, vec![chosen]);
    assert_ne!(view.members[0].wings, vec![first]);

    w.air.wings[1].mission = AirMission::AirSupply;
    let view = crate::query::paradrop::plan_assessment(&aoww::query::RULES, &w, 0, plan);
    assert_eq!(view.members[0].error, Some(crate::view::paradrop::ParadropError::InsufficientTransport));

    w.air.wings[1].mission = AirMission::None;
    w.state_grid.weather.fill(WeatherCondition::MonsoonRain);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).air_rain_efficiency = 0.4;
    assert_eq!(crate::query::paradrop::assessment(&aoww::query::RULES, &w, 0, 4, &[division]).idle_planes, 80);

    w.controller[2] = aoww_types::CountryId(1);
    let panel = crate::query::paradrop::assessment(&aoww::query::RULES, &w, 0, 4, &[division]);
    assert_eq!(panel.idle_planes, 0);
    assert!(!panel.transports[0].available);
    assert_eq!(panel.launch_error_after_prepare, Some(crate::view::paradrop::ParadropError::InsufficientTransport));
}
