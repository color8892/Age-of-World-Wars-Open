use aoww_core::map::ProvKind;
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWingType;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::WarMode;
use aoww_core::sim::WeatherCondition;
use aoww_core::sim::World;
use aoww_core::sim::equipment_bonuses::equipment_model_combat;
#[cfg(feature = "real-data-tests")]
use aoww_core::sim::equipment_bonuses::equipment_reward_matches;
use aoww_core::sim::equipment_bonuses::equipment_reward_snapshot;
use aoww_core::sim::equipment_bonuses::equipment_reward_snapshot_valid;
use aoww_core::sim::equipment_designs;
use aoww_core::sim::res;
use aoww_core::testkit::scenarios::air_wing_superiority_power;
use aoww_core::testkit::scenarios::aircraft_base_location;
use aoww_core::testkit::scenarios::aircraft_batch_equipment_modifier;
use aoww_core::testkit::scenarios::aircraft_batch_has_target;
use aoww_core::testkit::scenarios::aircraft_batch_property;
use aoww_core::testkit::scenarios::aircraft_batch_reaches;
use aoww_core::testkit::scenarios::aircraft_batch_superiority_power;
use aoww_core::testkit::scenarios::aircraft_model_stat_for;
use aoww_core::testkit::scenarios::aircraft_strike_stat_at;
use aoww_core::testkit::scenarios::refresh_air_operation_presence;
use aoww_core::testkit::script;
use aoww_core::testkit::steps::clear_dynamic_country_state;
use aoww_core::testkit::steps::new_wing;
use aoww_logistics::fuel as airport_fuel;
use std::collections::BTreeMap;
use std::sync::Arc;
fn world() -> World {
    let data = aoww_core::testkit::grid_data(12, 4, &["GER", "POL"], 1, 2);
    aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 4, 0)), &data, WarMode::None, 1.0)
}
fn model(w: &mut World, owner: u16) -> u32 {
    let id = w.equipment.next_design_id;
    w.equipment.next_design_id += 1;
    let mut d = equipment_designs::EquipmentDesign {
        id,
        version: id,
        name: format!("Model {id}"),
        kind: Some(EquipmentType::InfantryWeapons),
        ready: true,
        ..Default::default()
    };
    d.plan.equipment = "test_equipment".into();
    d.plan.ic_cost = 1000;
    d.plan.complete = true;
    d.plan.stats = BTreeMap::from([("soft_attack".into(), 10.0), ("air_range".into(), 100.0), ("reliability".into(), 0.8)]);
    d.plan.resources[res::STEEL] = 10;
    d.equipment_rewards = equipment_reward_snapshot(w, CountryId(owner), &d.plan.equipment, &[], None, false);
    w.equipment.equipment_designs[owner as usize].push(d);
    id
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} != {b}");
}
#[test]
fn aircraft_special_equipment_modifiers_have_zero_baseline_and_real_holder_fuel() {
    let mut w = world();
    let id = model(&mut w, 0);
    let design = &mut w.equipment.equipment_designs[0][0];
    design.kind = Some(EquipmentType::Fighter);
    design.plan.stats.insert("fuel_consumption".into(), 4.0);
    design.mio_equipment_bonus.insert("fuel_consumption_factor".into(), 0.1);
    design.mio_equipment_bonus.insert("night_penalty".into(), -0.25);
    design.mio_equipment_bonus.insert("air_superiority".into(), 0.1);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus={bonus={test_equipment={fuel_consumption_factor=-0.2 instant=yes}}}"),
        1,
    );
    let wing = new_wing(&mut w, CountryId(1), 0, AirWingType::Fighter, 10);
    close(aircraft_batch_property(&w, &wing, Some(id), "fuel_consumption").unwrap(), 3.6);
    close(aircraft_batch_equipment_modifier(&w, &wing, Some(id), "night_penalty"), -0.25);
    close(aircraft_batch_equipment_modifier(&w, &wing, Some(id), "air_superiority"), 0.1);
    assert!(
        !w.equipment.equipment_designs[0][0].plan.stats.contains_key("night_penalty"),
        "missing raw keys cannot erase actual modifier bonuses"
    );
}
#[test]
fn air_wing_superiority_power_reads_the_native_stat_as_power_not_a_bonus() {
    let mut w = world();
    let strong = model(&mut w, 0);
    let quad = model(&mut w, 0);
    for (design, stat) in w.equipment.equipment_designs[0].iter_mut().zip([1.0, 0.0]) {
        design.kind = Some(EquipmentType::Fighter);
        design.plan.stats.insert("air_superiority".into(), stat);
        design.plan.stats.insert("air_range".into(), 10_000.0);
        design.plan.stats.insert("maximum_speed".into(), 300.0);
    }
    let state = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 1).unwrap() as u16;
    let mut wing = new_wing(&mut w, CountryId(1), state, AirWingType::Fighter, 30);
    wing.mission = AirMission::AirSuperiority;
    wing.target_zone = Some(w.st.state_air_zone[state as usize]);
    // The installed stat is the power itself: a fighter stat of 1 is the
    // whole power, never `1 + stat`; a quad engine's 0 contributes nothing.
    close(aircraft_batch_superiority_power(&w, &wing, Some(strong)), 1.0);
    close(aircraft_batch_superiority_power(&w, &wing, Some(quad)), 0.0);
    // MIO scales the raw power like the equipment stat and designer preview.
    w.equipment.equipment_designs[0][0].mio_equipment_bonus.insert("air_superiority".into(), 0.25);
    close(aircraft_batch_superiority_power(&w, &wing, Some(strong)), 1.25);
    w.equipment.equipment_designs[0][0].plan.stats.insert("air_superiority".into(), 1.25);
    close(aircraft_batch_superiority_power(&w, &wing, Some(strong)), 1.5625);
    w.equipment.equipment_designs[0][1].mio_equipment_bonus.insert("air_superiority".into(), 0.25);
    close(aircraft_batch_superiority_power(&w, &wing, Some(quad)), 0.0);
    // The foreign model's frozen MIO survives; instant rewards belong to
    // the wing holder, and add once to the percentage bonus, not the power.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus={bonus={test_equipment={air_superiority=0.5 instant=yes}}}"),
        1,
    );
    close(aircraft_batch_superiority_power(&w, &wing, Some(strong)), 2.1875);
    close(aircraft_batch_superiority_power(&w, &wing, Some(quad)), 0.0);
    let mut maker_wing = wing;
    maker_wing.owner = 0;
    close(aircraft_batch_superiority_power(&w, &maker_wing, Some(strong)), 1.5625);
    close(
        aoww_core::sim::equipment_bonuses::equipment_model_stat(
            &w,
            CountryId(1),
            aoww_core::sim::equipment_inventory::equipment_design_any(&w, strong).unwrap(),
            "air_superiority",
        )
        .unwrap(),
        2.1875,
    );
    // Airframes without the value keep the fighter baseline, not zero.
    w.equipment.equipment_designs[0][0].plan.stats.remove("air_superiority");
    close(aircraft_batch_superiority_power(&w, &wing, Some(strong)), 1.75);
    w.equipment.equipment_designs[0][0].mio_equipment_bonus.remove("air_superiority");
    close(aircraft_batch_superiority_power(&w, &wing, Some(strong)), 1.5);
    // Mixed models contribute their own weighted power to the wing.
    use aoww_core::aircraft_service_runtime::{AircraftServiceLedger, ServiceRole, ServiceSnapshot, WingEntry};
    let wing_id = wing.id;
    w.air.wings = vec![wing];
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.pools.fighters[1] = 30;
    w.air.air_service.aircraft_service = AircraftServiceLedger::restore(ServiceSnapshot {
        properties: Default::default(),
        origins: Default::default(),
        stock: Vec::new(),
        wings: vec![WingEntry { wing: wing_id, owner: 1, role: ServiceRole::Fighter, batches: vec![(Some(strong), 20), (Some(quad), 10)] }],
    })
    .unwrap();
    close(air_wing_superiority_power(&w, &w.air.wings[0]), (30.0 + 0.0) / 30.0);
    // An unreachable powerful batch must not dilute or inflate the
    // reachable weighted average. A negative range reaches no province.
    w.equipment.equipment_designs[0][1].plan.stats.insert("air_superiority".into(), 100.0);
    w.equipment.equipment_designs[0][1].plan.stats.insert("air_range".into(), -1.0);
    assert!(!aircraft_batch_has_target(&w, &w.air.wings[0], Some(quad)));
    close(air_wing_superiority_power(&w, &w.air.wings[0]), 1.5);
    // Anonymous stock keeps the researched representative baseline and never
    // borrows a named model's team.
    w.air.air_service.aircraft_service = AircraftServiceLedger::restore(ServiceSnapshot {
        properties: Default::default(),
        origins: Default::default(),
        stock: Vec::new(),
        wings: vec![WingEntry { wing: wing_id, owner: 1, role: ServiceRole::Fighter, batches: vec![(None, 30)] }],
    })
    .unwrap();
    close(air_wing_superiority_power(&w, &w.air.wings[0]), 1.0);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary equipment and technology definitions")]
fn air_wing_superiority_native_stats_bonuses_and_presence_agree() {
    use aoww_core::aircraft_service_runtime::{AircraftServiceLedger, ServiceRole, ServiceSnapshot, WingEntry};
    let dir = aoww_core::testkit::game_dir().expect("installed data is required");
    // Native definitions on a tiny synthetic map: this checks the actual
    // consumer without loading a full world or advancing its daily clock.
    // All provinces must fit the native airframe's 550 km range so this
    // fixture isolates superiority power and the physical plane threshold.
    let data = aoww_core::testkit::grid_data(6, 4, &["GER", "POL"], 1, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(6, 4, 0)), &data, WarMode::None, 1.0);
    let st = Arc::make_mut(&mut w.st);
    st.equipment = Arc::new(aoww_core::equipment::load(&dir.join("common/units/equipment")).unwrap());
    st.tech = Arc::new(aoww_core::tech::load(&dir).unwrap());
    st.num_air_zones = 1;
    st.prov_air_zone.fill(0);
    st.state_air_zone.fill(0);
    for researched in &mut w.research.researched {
        researched.resize(w.st.tech.techs.len(), false);
        for (i, tech) in w.st.tech.techs.iter().enumerate() {
            if tech.enables.iter().any(|e| e == "small_plane_airframe_1")
                || tech.enables_modules.iter().any(|m| m == "light_mg_2x" || m == "engine_1_1x")
            {
                researched[i] = true;
            }
        }
    }
    // Resolve the native small airframe from the equipment-directory loader;
    // an earlier fixture used the game root and loaded an empty catalog. Read
    // 1.25 from the native heavy-fighter archetype rule and copy only that
    // source value into a second fixture model to test non-unit scaling.
    let source = std::fs::read_to_string(dir.join("common/units/equipment/x_plane_airframes.txt")).unwrap();
    let (root, warnings) = aoww_core::pdx::parse(&source);
    assert!(warnings.is_empty());
    let heavy_power = root
        .get_block("duplicate_archetypes")
        .unwrap()
        .get_block("medium_plane_fighter_airframe")
        .unwrap()
        .get_block("for_each")
        .unwrap()
        .get_block("air_superiority")
        .unwrap()
        .get_f64("set")
        .unwrap();
    close(heavy_power, 1.25);
    let equipment = "small_plane_airframe_1";
    let modules = BTreeMap::from([("fixed_main_weapon_slot".into(), "light_mg_2x".into())]);
    let native_plan = w.st.equipment.resolve_design(equipment, None, &modules, &Default::default()).unwrap();
    close(native_plan.stats["air_superiority"], 1.0);
    let mut ids = Vec::new();
    for power in [1.0, heavy_power] {
        let mut plan = native_plan.clone();
        plan.stats.insert("air_superiority".into(), power);
        close(plan.stats["air_superiority"], power);
        let id = w.equipment.next_design_id;
        w.equipment.next_design_id += 1;
        w.equipment.equipment_designs[0].push(equipment_designs::EquipmentDesign {
            id,
            version: 1,
            name: equipment.into(),
            kind: Some(EquipmentType::Fighter),
            ready: true,
            plan,
            mio_equipment_bonus: BTreeMap::from([("air_superiority".into(), 0.05)]),
            ..Default::default()
        });
        ids.push(id);
    }
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("add_equipment_bonus={{bonus={{{equipment}={{air_superiority=0.1 instant=yes}}}}}}")),
        1,
    );
    let state = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 1).unwrap() as u16;
    w.buildings.state_air_base[state as usize] = 10;
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w.pools.fuel.fill(1_000_000);
    let mut wing = new_wing(&mut w, CountryId(1), state, AirWingType::Fighter, 50);
    wing.mission = AirMission::AirSuperiority;
    wing.target_zone = Some(0);
    wing.days_in_zone = 30;
    for (&id, power) in ids.iter().zip([1.0, 1.25]) {
        close(aircraft_batch_superiority_power(&w, &wing, Some(id)), power * 1.15);
        close(
            aircraft_batch_superiority_power(&w, &wing, Some(id)),
            aircraft_model_stat_for(&w, CountryId(1), id, wing.mission, "air_superiority").unwrap(),
        );
        let mut maker = wing;
        maker.owner = 0;
        close(aircraft_batch_superiority_power(&w, &maker, Some(id)), power * 1.05);
    }
    // Anonymous stock uses its own native researched representative and
    // only the current holder's instant grant, never either frozen MIO.
    let (representative, _) =
        w.st.equipment.aircraft.representative_model(&w.st.tech, &w.research.researched[1], AirWingType::Fighter).unwrap();
    assert_eq!(representative, "small_plane_airframe_1", "the fixture researches a resolvable native representative");
    let raw =
        w.st.equipment
            .resolve_design(&representative, None, &Default::default(), &Default::default())
            .unwrap()
            .stats
            .get("air_superiority")
            .copied()
            .unwrap_or(1.0);
    let old = aircraft_batch_superiority_power(&w, &wing, None);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("add_equipment_bonus={{bonus={{{representative}={{air_superiority=0.2 instant=yes}}}}}}")),
        1,
    );
    close(aircraft_batch_superiority_power(&w, &wing, None), old + raw * 0.2);
    let mut maker = wing;
    maker.owner = 0;
    close(aircraft_batch_superiority_power(&w, &maker, None), raw);
    // Native stat=1 must reach the existing 50-plane threshold exactly.
    // Use the named model without bonuses for this final consumer check.
    w.equipment.equipment_designs[0][0].mio_equipment_bonus.clear();
    let maker_state = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 0).unwrap() as u16;
    let mut wing = new_wing(&mut w, CountryId(0), maker_state, AirWingType::Fighter, 50);
    w.buildings.state_air_base[wing.base_state as usize] = 10;
    wing.mission = AirMission::AirSuperiority;
    wing.target_zone = Some(0);
    wing.days_in_zone = 30;
    let wing_id = wing.id;
    w.air.wings = vec![wing];
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.pools.fighters[0] = 50;
    w.air.air_service.aircraft_service = AircraftServiceLedger::restore(ServiceSnapshot {
        properties: Default::default(),
        origins: Default::default(),
        stock: vec![],
        wings: vec![WingEntry { wing: wing_id, owner: 0, role: ServiceRole::Fighter, batches: vec![(Some(ids[0]), 50)] }],
    })
    .unwrap();
    let base = aircraft_base_location(&w, &w.air.wings[0]).unwrap().province;
    w.logistics.airport_fuel_buffers = vec![airport_fuel::AirportFuelBuffer {
        owner: 0,
        province: base,
        capacity_micro: 1_000_000_000,
        stored_micro: 1_000_000_000,
        transferred_micro: 1_000_000_000,
        last_refill_day: Some(w.day),
        ..Default::default()
    }];
    assert_eq!(aoww_core::sim::air_operations::air_mission_assessment(&w, &w.air.wings[0]).efficiency, 100);
    refresh_air_operation_presence(&mut w);
    assert_eq!(w.war.zones.air_superiority[0], Some((0, 100)));
    w.air.wings[0].count = 49;
    w.pools.fighters[0] = 49;
    w.air.air_service.aircraft_service = AircraftServiceLedger::restore(ServiceSnapshot {
        properties: Default::default(),
        origins: Default::default(),
        stock: vec![],
        wings: vec![WingEntry { wing: wing_id, owner: 0, role: ServiceRole::Fighter, batches: vec![(Some(ids[0]), 49)] }],
    })
    .unwrap();
    refresh_air_operation_presence(&mut w);
    assert_eq!(w.war.zones.air_superiority[0], None);
}
#[test]
fn equipment_rewards_strike_payload_uses_holder_and_keeps_missing_attacks_zero() {
    use aoww_core::aircraft_service_runtime::{AircraftServiceLedger, ServiceRole, ServiceSnapshot, WingEntry};
    let mut w = world();
    let armed = model(&mut w, 0);
    let unarmed = model(&mut w, 0);
    for d in &mut w.equipment.equipment_designs[0] {
        d.kind = Some(EquipmentType::Bomber);
        d.plan.stats.insert("air_range".into(), 10_000.0);
        d.plan.stats.insert("maximum_speed".into(), 300.0);
    }
    w.equipment.equipment_designs[0][0].plan.stats.insert("air_bombing".into(), 4.0);
    w.equipment.equipment_designs[0][0].plan.stats.insert("air_ground_attack".into(), 2.0);
    w.equipment.equipment_designs[0][0].mio_equipment_bonus.insert("air_bombing".into(), 0.25);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus = { bonus = { test_equipment = { air_bombing = 0.5 air_ground_attack = 0.5 instant = yes } } }"),
        1,
    );
    let state = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 1).unwrap() as u16;
    let mut wing = new_wing(&mut w, CountryId(1), state, AirWingType::StrategicBomber, 30);
    wing.mission = AirMission::StrategicBombing;
    wing.target_zone = Some(w.st.state_air_zone[state as usize]);
    wing.mission_efficiency = 50;
    let wing_id = wing.id;
    w.air.wings = vec![wing];
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.pools.bombers[1] = 30;
    w.air.air_service.aircraft_service = AircraftServiceLedger::restore(ServiceSnapshot {
        properties: Default::default(),
        origins: Default::default(),
        stock: Vec::new(),
        wings: vec![WingEntry {
            wing: wing_id,
            owner: 1,
            role: ServiceRole::Bomber,
            batches: vec![(Some(armed), 20), (Some(unarmed), 10)],
        }],
    })
    .unwrap();
    let province = w.st.states[state as usize].capital as usize;
    close(aircraft_strike_stat_at(&w, &w.air.wings[0], province, "air_bombing"), 70.0);
    w.air.wings[0].mission = AirMission::LogisticsStrike;
    close(aircraft_strike_stat_at(&w, &w.air.wings[0], province, "air_ground_attack"), 30.0);
    w.air.wings[0].mission = AirMission::StrategicBombing;
    close(
        aoww_core::sim::equipment_bonuses::equipment_model_stat(
            &w,
            CountryId(0),
            aoww_core::sim::equipment_inventory::equipment_design_any(&w, armed).unwrap(),
            "air_bombing",
        )
        .unwrap(),
        5.0,
    );
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing_id).unwrap().total(), 30, "reading bonuses never changes aircraft");
}

#[test]
fn equipment_rewards_legacy_named_aircraft_use_their_own_range() {
    let mut w = world();
    let id = model(&mut w, 0);
    let state = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 0).unwrap() as u16;
    let mut wing = new_wing(&mut w, CountryId(0), state, AirWingType::StrategicBomber, 10);
    wing.mission = AirMission::StrategicBombing;
    let target = (0..w.st.map.num_provinces())
        .find(|&p| {
            w.st.map.defs[p].kind == ProvKind::Land
                && w.st.map.centroid[p] != w.st.map.centroid[w.st.states[state as usize].capital as usize]
        })
        .unwrap();
    w.equipment.equipment_designs[0][0].kind = Some(EquipmentType::Bomber);
    w.equipment.equipment_designs[0][0].plan.stats.insert("air_range".into(), 0.0);
    assert!(!aircraft_batch_reaches(&w, &wing, Some(id), target), "named aircraft cannot use the generic bomber range");
    w.equipment.equipment_designs[0][0].plan.stats.insert("air_range".into(), 10_000.0);
    assert!(aircraft_batch_reaches(&w, &wing, Some(id), target));
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus = { bonus = { test_equipment = { air_range = -1 instant = yes } } }"),
        0,
    );
    assert!(!aircraft_batch_reaches(&w, &wing, Some(id), target), "the actual holder bonus participates in range");
}

#[test]
fn equipment_rewards_default_only_new_variants_and_instant_updates_existing() {
    let mut w = world();
    let old = model(&mut w, 0);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus = { name = first bonus = { test_equipment = { soft_attack = 0.2 } } }"),
        0,
    );
    close(aoww_core::sim::equipment_inventory::equipment_design_any(&w, old).unwrap().equipment_stat("soft_attack").unwrap(), 10.0);
    let new = model(&mut w, 0);
    close(aoww_core::sim::equipment_inventory::equipment_design_any(&w, new).unwrap().equipment_stat("soft_attack").unwrap(), 12.0);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus = { bonus = { test_equipment = { soft_attack = 0.1 instant = yes } } }"),
        0,
    );
    close(aoww_core::sim::equipment_inventory::equipment_design_any(&w, old).unwrap().equipment_stat("soft_attack").unwrap(), 11.0);
    close(aoww_core::sim::equipment_inventory::equipment_design_any(&w, new).unwrap().equipment_stat("soft_attack").unwrap(), 13.0);
}
#[test]
fn equipment_rewards_share_the_additive_stat_cost_and_resource_layer_with_mio() {
    let mut w = world();
    let id = model(&mut w, 0);
    w.equipment.equipment_designs[0][0].mio_equipment_bonus =
        BTreeMap::from([("soft_attack".into(), 0.5), ("build_cost_ic".into(), -0.2), ("resources".into(), -0.25)]);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "add_equipment_bonus = { bonus = { test_equipment = { soft_attack = 0.2 build_cost_ic = -0.1 resources = -0.25 instant = yes } } }",
        ),
        0,
    );
    let d = aoww_core::sim::equipment_inventory::equipment_design_any(&w, id).unwrap();
    close(d.equipment_stat("soft_attack").unwrap(), 17.0);
    close(d.combat_stats().soft_attack as f64, 17.0);
    assert_eq!(d.effective_ic_cost(), 700);
    close(d.effective_resources()[res::STEEL], 5.0);
}
#[test]
fn equipment_rewards_copies_keep_foreign_provenance_and_do_not_double_count() {
    let mut w = world();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus = { bonus = { test_equipment = { soft_attack = 0.2 } } }"),
        0,
    );
    let source = model(&mut w, 0);
    let source = aoww_core::sim::equipment_inventory::equipment_design_any(&w, source).unwrap().equipment_rewards.clone();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus = { bonus = { test_equipment = { soft_attack = 0.1 } } }"),
        1,
    );
    let buyer = equipment_reward_snapshot(&w, CountryId(1), "test_equipment", &[], Some(&source), false);
    let derivative = equipment_reward_snapshot(&w, CountryId(1), "test_equipment", &[], Some(&buyer), false);
    assert_eq!(buyer, derivative);
    assert!(buyer.contains(&source));
    close(buyer.bonus("soft_attack"), 0.3);
}
#[test]
fn equipment_rewards_instant_bonuses_follow_foreign_equipment_holder() {
    let mut w = world();
    let id = model(&mut w, 0);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus = { bonus = { test_equipment = { soft_attack = 0.4 instant = yes } } }"),
        1,
    );
    let d = aoww_core::sim::equipment_inventory::equipment_design_any(&w, id).unwrap();
    close(d.equipment_stat("soft_attack").unwrap(), 10.0);
    close(aoww_core::sim::equipment_bonuses::equipment_model_stat(&w, CountryId(1), d, "soft_attack").unwrap(), 14.0);
    close(equipment_model_combat(&w, CountryId(1), d).soft_attack as f64, 14.0);
    close(aoww_core::sim::equipment_bonuses::equipment_model_stat(&w, CountryId(0), d, "soft_attack").unwrap(), 10.0);
}
#[test]
fn equipment_rewards_invalid_multi_selector_effect_is_atomic_and_case_sensitive() {
    let mut w = world();
    let id = model(&mut w, 0);
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "add_equipment_bonus = { bonus = { test_equipment = { soft_attack = 0.2 instant = yes } other = { instant = invalid reliability = 0.1 } } }",
        ),
        0,
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(w.countries.equipment_rewards.is_empty());
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus = { bonus = { TEST_EQUIPMENT = { soft_attack = 0.5 instant = yes } } }"),
        0,
    );
    close(aoww_core::sim::equipment_inventory::equipment_design_any(&w, id).unwrap().equipment_stat("soft_attack").unwrap(), 10.0);
}
#[test]
fn equipment_rewards_retirement_stops_new_bonuses_without_erasing_foreign_model_history() {
    let mut w = world();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus = { bonus = { test_equipment = { soft_attack = 0.2 instant = yes } } }"),
        0,
    );
    let id = model(&mut w, 0);
    let frozen = aoww_core::sim::equipment_inventory::equipment_design_any(&w, id).unwrap().equipment_rewards.clone();
    clear_dynamic_country_state(&mut w, 0);
    assert!(w.countries.equipment_rewards[0].retired);
    assert!(equipment_reward_snapshot(&w, CountryId(0), "test_equipment", &[], None, false).is_empty());
    assert!(equipment_reward_snapshot_valid(&w.countries.equipment_rewards, &frozen));
    close(frozen.bonus("soft_attack"), 0.2);
}
#[cfg(feature = "real-data-tests")]
#[test]
fn equipment_rewards_native_types_and_duplicated_airframe_roles_match() {
    let Some((w, _)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    assert!(equipment_reward_matches(&w.st, "armor", "light_tank_chassis_1", &[]));
    assert!(equipment_reward_matches(&w.st, "small_plane_naval_bomber_airframe", "small_plane_airframe_1", &["naval_bomber".into()]));
    assert!(!equipment_reward_matches(&w.st, "small_plane_naval_bomber_airframe", "small_plane_airframe_1", &["fighter".into()]));
}
