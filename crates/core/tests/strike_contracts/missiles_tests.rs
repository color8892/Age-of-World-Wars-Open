//! Deferred v159 actual missile identity, platform, one-use and persistence witnesses.
use aoww_core::naval_ship_catalog::HullDef;
use aoww_core::naval_ship_catalog::ModuleDef;
use aoww_core::naval_ship_catalog::ShipRole;
use aoww_core::naval_ship_runtime::ShipDraft;
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::naval_ship_runtime::SinkRequest;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::NONE;
use aoww_core::sim::NavalMission;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::equipment_designs::grant_equipment_design;
use aoww_core::sim::naval_repair_return::prune_naval_repair_returns;
use aoww_core::sim::naval_ships::named_counts;
use aoww_core::sim::raids::RaidUnit;
use aoww_core::testkit::scenarios::add_produced_missiles;
use aoww_core::testkit::scenarios::advance_naval_navigation;
use aoww_core::testkit::scenarios::cancel_raid;
use aoww_core::testkit::scenarios::complete_special_project;
use aoww_core::testkit::scenarios::missile_launch_assessment;
use aoww_core::testkit::scenarios::missile_launch_distance;
use aoww_core::testkit::scenarios::move_named_fleet_to;
use aoww_core::testkit::scenarios::naval_work_day;
use aoww_core::testkit::scenarios::prune_naval_condition;
use aoww_core::testkit::scenarios::reconcile_carrier_air_wings;
use aoww_core::testkit::scenarios::reconcile_missile_launchers;
use aoww_core::testkit::scenarios::refresh_country_mods;
use aoww_core::testkit::scenarios::settle_current_military_deadlines;
use aoww_core::testkit::scenarios::synchronize_naval_counts;
use aoww_core::testkit::scenarios::tick_missile_strikes;
use aoww_core::testkit::steps::change_named_missile_stock;
use aoww_core::testkit::steps::grant_special_project_tech;
use aoww_sim_naval_air::naval_mines::reconcile_naval_mine_runtime;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

const EQUIPMENT: &str = r#"equipments={
 nuclear_missile_equipment={is_archetype=yes is_buildable=yes type=nuclear_missile build_cost_ic=800
   allow_mission_type={drop_nuke} can_be_produced={always=yes}}
 nuclear_missile_equipment_1={archetype=nuclear_missile_equipment year=1945 one_use_only=yes air_range=4000 maximum_speed=6500 air_bombing=500}
 guided_missile_equipment={is_archetype=yes is_buildable=yes type=missile build_cost_ic=36 allow_mission_type={strategic_bomber} can_be_produced={always=yes}}
 guided_missile_equipment_1={archetype=guided_missile_equipment year=1944 one_use_only=yes air_range=500 maximum_speed=640 air_bombing=450}
 ballistic_missile_equipment={is_archetype=yes is_buildable=yes type=ballistic_missile build_cost_ic=50 allow_mission_type={barrage_mission} can_be_produced={always=yes}}
 ballistic_missile_equipment_1={archetype=ballistic_missile_equipment year=1944 one_use_only=yes air_range=640 maximum_speed=5760 air_bombing=550}
 sam_missile_equipment={is_archetype=yes is_buildable=yes type=sam_missile build_cost_ic=60 allow_mission_type={sam_mission} can_be_produced={always=yes}}
 sam_missile_equipment_1={archetype=sam_missile_equipment year=1944 one_use_only=yes air_range=4000 maximum_speed=5760 air_attack=0.25}
}"#;
static SERIAL: AtomicU32 = AtomicU32::new(1);
fn equipment_data() -> aoww_core::equipment::EquipmentData {
    let path = std::path::Path::new("target/validation/v159-tests/tmp").join(format!(
        "missile-equipment-{}-{}",
        std::process::id(),
        SERIAL.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&path).unwrap();
    std::fs::write(path.join("missiles.txt"), EQUIPMENT).unwrap();
    let data = aoww_core::equipment::load(&path).unwrap();
    std::fs::remove_file(path.join("missiles.txt")).unwrap();
    std::fs::remove_dir(path).unwrap();
    data
}
pub(crate) fn fixture() -> (World, u32, u32, u32, u64) {
    let mut data = aoww_core::testkit::grid_data(12, 6, &["GER", "POL"], 2, 2);
    let map = Arc::new(aoww_core::testkit::grid_map(12, 7, 1));
    // A coastal province is not a working port. Give the fixture a real
    // starting naval-base level before constructing its physical ship location.
    for state in &mut data.states {
        if let Some(&p) = state.provinces.iter().find(|&&p| map.defs[p as usize].coastal) {
            state.naval_bases.push((p, 1));
        }
    }
    let mut w = aoww_core::sim::new_world(map, &data, WarMode::None, 1.0);
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    w.buildings.state_mil.fill(20);
    w.buildings.state_civ.fill(10);
    w.buildings.state_civ_damage.fill(0);
    w.buildings.state_mil_damage.fill(0);
    let equipment = equipment_data();
    let st = Arc::make_mut(&mut w.st);
    st.equipment = Arc::new(equipment);
    let tech = Arc::make_mut(&mut st.tech);
    tech.techs.push(aoww_core::tech::Technology {
        id: "sp:missile_fixture_project".into(),
        enables: vec![
            "nuclear_missile_equipment_1".into(),
            "guided_missile_equipment_1".into(),
            "ballistic_missile_equipment_1".into(),
            "sam_missile_equipment_1".into(),
        ],
        enables_buildings: vec![("rocket_site".into(), 3)],
        ..Default::default()
    });
    Arc::make_mut(&mut st.buildings).defs.insert(
        "rocket_site".into(),
        aoww_core::buildings::BuildingDef {
            name: "rocket_site".into(),
            is_rocket_site: true,
            rocket_launch_capacity: 1,
            state_max: 3,
            shares_slots: true,
            ..Default::default()
        },
    );
    let navy = Arc::make_mut(&mut st.naval_catalog);
    navy.modules.insert(
        "slbm_launcher".into(),
        ModuleDef {
            name: "slbm_launcher".into(),
            add_equipment_type: Some("missile_launcher".into()),
            allow_equipment_type: vec!["nuclear_missile".into()],
            ..Default::default()
        },
    );
    navy.hulls.insert(
        "nuclear_missile_submarine".into(),
        HullDef {
            name: "nuclear_missile_submarine".into(),
            ship_kind: Some("submarine".into()),
            default_modules: BTreeMap::from([("rocket_slot".into(), "slbm_launcher".into())]),
            stats: BTreeMap::from([("max_strength".into(), 100.0), ("naval_speed".into(), 20.0)]),
            ..Default::default()
        },
    );
    let text = r#"site_nuke={category=nuclear command_power=5 days_to_prepare=2 target_type={province=any} starting_point={building_types={rocket_site}}
       unit_requirements={equipment={type={nuclear_missile_equipment} amount={min=1}}} essential_equipment={nukes=1}
       arrow={type=ballistic} speed_multiplier=0.08 success_factors={success={base=1} critical={base=0} disaster={base=0}}
       success_levels={success={actor_effects={launch_nuke={province=var:ROOT.target_province use_nuke=no}}}}}
       sub_nuke={category=nuclear command_power=5 days_to_prepare=2 target_type={province=any} starting_point={types={submarine}}
       unit_requirements={equipment={type={nuclear_missile_equipment} amount={min=1}}} essential_equipment={nukes=1}
       arrow={type=ballistic} speed_multiplier=0.08 success_factors={success={base=1} critical={base=0} disaster={base=0}}
       success_levels={success={actor_effects={launch_nuke={province=var:ROOT.target_province use_nuke=no}}}}}"#;
    st.raids = Arc::new(aoww_core::raids::RaidData::from_texts(&["nuclear={intel_source=air}"], &[text]).unwrap());
    for r in &mut w.research.researched {
        r.resize(w.st.tech.techs.len(), true);
        r.fill(true);
    }
    w.wars.declare(0, 1);
    w.experience.command_power[0] = aoww_core::sim::world_country::command_power_cap(&w, 0);
    w.strategic.nuclear_stock[0] = [2, 0];
    let state = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 0).unwrap();
    w.buildings.state_rocket_sites[state] = 1;
    let target = w.capital[1];
    let mut d = aoww_core::sim::equipment_designs::EquipmentDesign { name: "Native nuclear model".into(), ..Default::default() };
    d.plan.equipment = "nuclear_missile_equipment_1".into();
    let model = grant_equipment_design(&mut w, CountryId(0), d, &Default::default(), &Default::default(), 0).unwrap();
    change_named_missile_stock(&mut w, CountryId(0), model, 12).unwrap();
    let launcher = aoww_core::sim::missiles::create_missile_launcher(&mut w, CountryId(0), Some(state as u32), None, 0).unwrap();
    aoww_core::sim::missiles::load_missile_launcher(&mut w, CountryId(0), launcher, model, 10).unwrap();
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 0).unwrap();
    let ship = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "submarine".into(),
            role: ShipRole::Submarine,
            hull: "nuclear_missile_submarine".into(),
            variant: None,
            name: "Named missile submarine".into(),
            fleet: None,
            home_port: Some(port),
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap();
    (w, model, launcher, target.raw(), ship.0)
}
fn at_hour(w: &mut World, hour: u64) {
    w.day = hour.div_ceil(24) as u32;
    w.event_queue.script_military_hour = Some(hour);
    tick_missile_strikes(w, hour);
    aoww_core::testkit::scenarios::tick_raid_travel(w, hour);
}
fn prepare(w: &mut World, id: u32) {
    let days = w.st.raids.types[w.war.conflicts.active_raids.iter().find(|r| r.id == id).unwrap().raid_type as usize].days_to_prepare;
    for _ in 0..days {
        aoww_core::testkit::scenarios::tick_raids(w);
    }
}
fn native_type(w: &World, name: &str) -> u16 {
    w.st.raids.type_index[name]
}

#[test]
fn missile_raid_cancellation_returns_only_unfired_warhead_and_keeps_loaded_model() {
    let (mut w, model, launcher, target, _) = fixture();
    let source = aoww_core::sim::missiles::missile_launcher_location(&w, launcher).unwrap().province;
    let unit = RaidUnit { kind: RaidUnit::MISSILE_LAUNCHER, id: launcher };
    let t = native_type(&w, "site_nuke");
    let raid = aoww_core::sim::raids::setup::create_raid(&mut w, 0, t, target, source, unit, 0).unwrap();
    assert_eq!(w.strategic.nuclear_stock[0][0], 1);
    assert!(aoww_core::sim::missiles::unload_missile_launcher(&mut w, CountryId(0), launcher, 1).is_err());
    cancel_raid(&mut w, 0, raid).unwrap();
    assert_eq!(w.strategic.nuclear_stock[0][0], 2);
    assert_eq!((aoww_core::sim::missiles::missile_stock_count(&w, CountryId(0), model), w.strategic.missile_launchers[0].count), (2, 10));
}
#[test]
fn missile_nuclear_raid_has_true_ballistic_route_and_consumes_ammunition_and_warhead_once() {
    let (mut w, model, launcher, target, _) = fixture();
    let source = aoww_core::sim::missiles::missile_launcher_location(&w, launcher).unwrap().province;
    let t = native_type(&w, "site_nuke");
    let raid = aoww_core::sim::raids::setup::create_raid(
        &mut w,
        0,
        t,
        target,
        source,
        RaidUnit { kind: RaidUnit::MISSILE_LAUNCHER, id: launcher },
        0,
    )
    .unwrap();
    prepare(&mut w, raid);
    aoww_core::sim::raids::execution::launch_raid(&mut w, 0, raid).unwrap();
    assert_eq!(
        (
            w.strategic.missile_launchers[0].count,
            aoww_core::sim::missiles::missile_stock_count(&w, CountryId(0), model),
            w.strategic.nuclear_stock[0][0]
        ),
        (9, 2, 1)
    );
    let r = &w.war.conflicts.active_raids[0];
    assert!(!r.return_enabled);
    assert_eq!(r.missile.as_ref().unwrap().design, model);
    assert_eq!(r.route.as_ref().unwrap().mode, aoww_core::sim::raid_routes::RaidRoute::BALLISTIC);
    let due = r.travel_hour + r.remaining_hours as u64;
    at_hour(&mut w, due);
    assert!(w.war.conflicts.active_raids.is_empty());
    assert_eq!(w.war.conflicts.raid_history.len(), 1);
    assert_eq!(w.strategic.nuclear_strikes.len(), 1);
    at_hour(&mut w, due);
    assert_eq!((w.war.conflicts.raid_history.len(), w.strategic.nuclear_strikes.len(), w.strategic.nuclear_stock[0][0]), (1, 1, 1));
    assert_eq!(w.strategic.missile_launchers[0].count, 9);
}
#[test]
fn missile_site_capture_cancels_preparation_but_never_refunds_loaded_ammunition() {
    let (mut w, model, launcher, target, _) = fixture();
    let source = aoww_core::sim::missiles::missile_launcher_location(&w, launcher).unwrap().province;
    let t = native_type(&w, "site_nuke");
    aoww_core::sim::raids::setup::create_raid(&mut w, 0, t, target, source, RaidUnit { kind: RaidUnit::MISSILE_LAUNCHER, id: launcher }, 0)
        .unwrap();
    w.controller[source as usize] = aoww_types::CountryId(1);
    reconcile_missile_launchers(&mut w);
    assert!(w.war.conflicts.active_raids.is_empty());
    assert!(w.strategic.missile_launchers.is_empty());
    assert_eq!(w.strategic.nuclear_stock[0][0], 2);
    assert_eq!(aoww_core::sim::missiles::missile_stock_count(&w, CountryId(0), model), 2);
}
#[test]
fn saving_a_captured_missile_site_writes_the_reconciled_world_but_leaves_the_live_one_alone() {
    let (mut w, _, launcher, target, _) = fixture();
    let source = aoww_core::sim::missiles::missile_launcher_location(&w, launcher).unwrap().province;
    let t = native_type(&w, "site_nuke");
    aoww_core::sim::raids::setup::create_raid(&mut w, 0, t, target, source, RaidUnit { kind: RaidUnit::MISSILE_LAUNCHER, id: launcher }, 0)
        .unwrap();
    w.controller[source as usize] = aoww_types::CountryId(1);
    let live = w.clone();
    let path = aoww_core::testkit::TempSave::new("missile-save");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    assert_eq!(
        (w.war.conflicts.active_raids.len(), w.strategic.missile_launchers.len()),
        (1, 1),
        "saving does not reconcile the live world"
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&live));
    let mut loaded = live.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert!(
        loaded.war.conflicts.active_raids.is_empty() && loaded.strategic.missile_launchers.is_empty(),
        "the save holds the reconciled world"
    );
    reconcile_missile_launchers(&mut w);
    assert_eq!(
        aoww_core::sim::world_day::checksum(&loaded),
        aoww_core::sim::world_day::checksum(&w),
        "reconciling later reaches the saved state"
    );
}
#[test]
fn missile_conventional_strike_freezes_physical_payload_and_records_real_damage_once() {
    let (mut w, _, launcher, target, _) = fixture();
    aoww_core::sim::missiles::unload_missile_launcher(&mut w, CountryId(0), launcher, 10).unwrap();
    let (model, _) =
        aoww_core::sim::missiles_strikes::start_missile_production(&mut w, CountryId(0), "ballistic_missile_equipment_1", 1).unwrap();
    add_produced_missiles(&mut w, CountryId(0), model, 2);
    aoww_core::sim::missiles::load_missile_launcher(&mut w, CountryId(0), launcher, model, 2).unwrap();
    let state = aoww_core::sim::world_map_state::state_of_province(&w, target).unwrap();
    let before = w.buildings.state_mil[state];
    let id = aoww_core::sim::missiles_strikes::launch_missiles(&mut w, CountryId(0), launcher, target, 1).unwrap();
    let due = w.strategic.missile_strikes[0].due_hour;
    assert_eq!(w.strategic.missile_strikes[0].mission, 1);
    assert_eq!(w.strategic.missile_strikes[0].flight.design, model);
    assert_eq!(w.strategic.missile_launchers[0].count, 1);
    at_hour(&mut w, due);
    assert!(w.strategic.missile_strikes.is_empty());
    assert_eq!(w.strategic.missile_history[0].strike.id, id);
    assert_eq!(w.strategic.missile_history[0].military_levels, 1);
    assert_eq!(w.buildings.state_mil[state], before - 1);
    at_hour(&mut w, due);
    assert_eq!(w.strategic.missile_history.len(), 1);
    assert_eq!(w.buildings.state_mil[state], before - 1);
    assert_eq!(w.strategic.missile_launchers[0].count, 1);
}
#[test]
fn missile_only_real_fitted_submarine_family_and_named_production_line_are_accepted() {
    let (mut w, _, _, _, ship) = fixture();
    let mut incompatible = w.clone();
    Arc::make_mut(&mut Arc::make_mut(&mut incompatible.st).naval_catalog).modules.remove("slbm_launcher");
    assert!(aoww_core::sim::missiles::create_missile_launcher(&mut incompatible, CountryId(0), None, Some(ship), 0).is_err());
    let before = w.production.production_lines.clone();
    let next = w.production.next_line_id;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::AddProductionLine {
            owner: CountryId(0),
            equipment_type: EquipmentType::BallisticMissile,
            factories: 1,
        })],
    );
    assert_eq!(w.production.production_lines, before);
    assert_eq!(w.production.next_line_id, next);
    let (design, line) =
        aoww_core::sim::missiles_strikes::start_missile_production(&mut w, CountryId(0), "ballistic_missile_equipment_1", 1).unwrap();
    assert_eq!(w.production.production_lines[0].iter().find(|p| p.id == line).unwrap().design_id, design);
    assert!(aoww_core::sim::missiles_strikes::start_missile_production(&mut w, CountryId(0), "ballistic_missile_equipment", 1).is_err());
}
#[test]
fn missile_special_project_hidden_output_technology_unlocks_actual_native_production() {
    let (mut w, _, _, _, _) = fixture();
    let tech = (w.st.tech.techs.len() - 1) as u16;
    w.research.researched[0].fill(false);
    assert!(
        aoww_core::sim::missiles_strikes::start_missile_production(&mut w, CountryId(0), "nuclear_missile_equipment_1", 1)
            .unwrap_err()
            .to_string()
            .contains("technology")
    );
    grant_special_project_tech(&mut w, 0, tech);
    let (model, line) =
        aoww_core::sim::missiles_strikes::start_missile_production(&mut w, CountryId(0), "nuclear_missile_equipment_1", 1).unwrap();
    assert_eq!(
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(0), model).unwrap().kind,
        Some(EquipmentType::NuclearMissile)
    );
    assert_eq!(w.production.production_lines[0].iter().find(|l| l.id == line).unwrap().design_id, model);
    assert_eq!(aoww_core::sim::missiles::missile_stock_count(&w, CountryId(0), model), 0);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires original missile, launcher and building definitions")]
fn missile_original_data_declares_actual_one_use_models_native_missions_and_fitted_launchers() {
    let Some(dir) = aoww_core::testkit::game_dir() else {
        return;
    };
    let equipment = aoww_core::equipment::load(&dir.join("common/units/equipment")).unwrap();
    for (model, kind, range, speed, mission) in [
        ("guided_missile_equipment_1", EquipmentType::GuidedMissile, 500.0, 640.0, "strategic_bomber"),
        ("ballistic_missile_equipment_1", EquipmentType::BallisticMissile, 640.0, 5760.0, "barrage_mission"),
        ("nuclear_missile_equipment_1", EquipmentType::NuclearMissile, 4000.0, 6500.0, "drop_nuke"),
    ] {
        assert_eq!(equipment.kind_of(model), Some(kind));
        assert!(equipment.missile_one_use_only(model));
        assert!(equipment.missile_missions(model).iter().any(|m| m == mission));
        let plan = equipment.resolve_design(model, None, &Default::default(), &Default::default()).unwrap();
        assert_eq!(plan.stats["air_range"], range);
        assert_eq!(plan.stats["maximum_speed"], speed);
    }
    let buildings = aoww_core::buildings::load(&dir.join("common/buildings")).unwrap();
    let site = &buildings.defs["rocket_site"];
    assert_eq!((site.rocket_launch_capacity, site.rocket_production, site.state_max, site.base_cost), (1, 0, 3, 6400));
    let catalog = aoww_core::naval_ship_catalog::ShipCatalog::load(&dir).unwrap();
    assert_eq!(catalog.modules["slbm_launcher"].allow_equipment_type, vec!["nuclear_missile".to_owned()]);
    assert_eq!(catalog.modules["sub_missile_launcher"].add_equipment_type.as_deref(), Some("missile_launcher"));
    assert_eq!(catalog.modules["sub_missile_launcher"].allow_equipment_type, vec!["missile".to_owned(), "ballistic_missile".to_owned()]);
    let mut tech = aoww_core::tech::load(&dir).unwrap();
    let dlcs = std::collections::HashSet::from(["Gotterdammerung".to_owned()]);
    let projects = aoww_core::special_projects::load(&dir, &dlcs, &mut tech).unwrap();
    for model in ["ballistic_missile_equipment_1", "ballistic_missile_equipment_2", "nuclear_missile_equipment_1"] {
        assert!(
            projects
                .projects
                .iter()
                .filter_map(|p| p.output.tech)
                .any(|i| tech.techs[i as usize].id.starts_with("sp:") && tech.techs[i as usize].enables.iter().any(|m| m == model)),
            "native project output must unlock {model}"
        );
    }
}

// A small physical map with unchanged installed hull/module/missile/raid data.
// Only geography, inventory, research and the ship order's starting progress
// are fixture inputs; this is not a calibration of total construction IC.
fn native_submarine_platform(hull: &str, equipment: &str) -> Option<(World, u64, u32, u32, u32, u32)> {
    let dir = aoww_core::testkit::game_dir()?;
    let map = Arc::new(aoww_core::testkit::grid_map(12, 7, 1));
    let mut data = aoww_core::testkit::grid_data(12, 6, &["GER", "POL"], 2, 2);
    for state in &mut data.states {
        if let Some(&p) = state.provinces.iter().find(|&&p| map.defs[p as usize].coastal) {
            state.naval_bases.push((p, 1));
        }
    }
    data.installed_dlcs = std::collections::HashSet::from(["Gotterdammerung".to_owned()]);
    data.equipment = aoww_core::equipment::load(&dir.join("common/units/equipment")).unwrap();
    data.naval_catalog = Arc::new(aoww_core::naval_ship_catalog::ShipCatalog::load(&dir).unwrap());
    data.defines = aoww_core::defines::load(&dir.join("common/defines")).unwrap();
    data.buildings = aoww_core::buildings::load(&dir.join("common/buildings")).unwrap();
    data.tech = aoww_core::tech::load(&dir).unwrap();
    data.special_projects = Arc::new(aoww_core::special_projects::load(&dir, &data.installed_dlcs, &mut data.tech).unwrap());
    data.raids = Arc::new(aoww_core::raids::RaidData::load(&dir).unwrap());
    let mut w = aoww_core::sim::new_world(map, &data, WarMode::None, 1.0);
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    w.research.researched.iter_mut().for_each(|r| r.fill(true));
    w.wars.declare(0, 1);
    w.experience.command_power[0] = aoww_core::sim::world_country::command_power_cap(&w, 0);
    w.strategic.nuclear_stock[0] = [2, 0];
    // Exercise the real project output/visibility adapters, including the
    // no-Man-the-Guns pre-fitted hull branch, without prototype long runs.
    for name in ["sp_naval_rocket_launching_submarine", "sp_naval_nuclear_missile_submarine", "sp_nuclear_warheads"] {
        let project = w.st.special_projects.project_index[name];
        assert!(complete_special_project(&mut w, 0, project, None, true), "native project output: {name}");
    }
    aoww_core::testkit::set_offsite_dockyards(&mut w, 0, 3);
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 0).unwrap();
    let before = named_counts(&w);
    let order = aoww_core::sim::naval_construction::work_orders::queue_named_ship(
        &mut w,
        CountryId(0),
        hull,
        None,
        "Native missile platform",
        port,
        3,
    )
    .unwrap();
    let index = w.naval.work.iter().position(|o| o.id == order).unwrap();
    assert!(w.naval.work[index].cost > 0.01);
    // The final IC is still supplied by the actual dockyard daily consumer.
    w.naval.work[index].progress = w.naval.work[index].cost - 0.01;
    naval_work_day(&mut w, &[3, 0]);
    assert_eq!(w.naval.work[index].status, "completed");
    let ship = w.naval.runtime.active_ships().find(|s| s.name == "Native missile platform").unwrap().id.0;
    assert_eq!(w.naval.runtime.ship(ShipId(ship)).unwrap().hull, hull);
    assert_eq!(named_counts(&w)[0].submarines, before[0].submarines + 1);
    let fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[ship]).unwrap();
    assert_eq!(w.st.defines.missile_launcher_capacity, 10);
    assert_eq!(w.st.defines.missile_launcher_slots, 1);
    assert_eq!(aoww_core::sim::missiles::missile_platform_slots(&w, CountryId(0), None, Some(ship)), 1);
    let launcher = aoww_core::sim::missiles::create_missile_launcher(&mut w, CountryId(0), None, Some(ship), 0).unwrap();
    let (model, _) = aoww_core::sim::missiles_strikes::start_missile_production(&mut w, CountryId(0), equipment, 1).unwrap();
    add_produced_missiles(&mut w, CountryId(0), model, 12);
    aoww_core::sim::missiles::load_missile_launcher(&mut w, CountryId(0), launcher, model, 10).unwrap();
    assert_eq!(aoww_core::sim::missiles::missile_stock_count(&w, CountryId(0), model), 2);
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(
        aoww_core::sim::missiles::load_missile_launcher(&mut w, CountryId(0), launcher, model, 1).is_err(),
        "eleventh round must not exceed the native slot"
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "capacity rejection must preserve every physical ledger");
    assert!(aoww_core::sim::missiles::create_missile_launcher(&mut w, CountryId(0), None, Some(ship), 1).is_err());
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "invalid slot must not consume an identity");
    advance_naval_navigation(&mut w, 0);
    let zone =
        w.st.prov_sea_zone
            .iter()
            .enumerate()
            .find(|&(p, &z)| z != NONE && w.st.map.defs[p].kind == aoww_core::map::ProvKind::Sea)
            .unwrap()
            .1
            .to_owned();
    let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap();
    f.mission = NavalMission::Patrol;
    f.target_zone = Some(zone);
    w.day = 1;
    w.event_queue.script_military_hour = Some(24);
    advance_naval_navigation(&mut w, 24);
    let location = aoww_core::sim::missiles::missile_launcher_location(&w, launcher).unwrap();
    assert_eq!(w.st.map.defs[location.province as usize].kind, aoww_core::map::ProvKind::Sea);
    assert_eq!(location.position, w.st.map.centroid[location.province as usize]);
    let at_sea = aoww_core::testkit::world_bytes(&w);
    assert!(aoww_core::sim::missiles::load_missile_launcher(&mut w, CountryId(0), launcher, model, 1).is_err());
    assert!(aoww_core::sim::missiles::unload_missile_launcher(&mut w, CountryId(0), launcher, 1).is_err());
    assert_eq!(aoww_core::testkit::world_bytes(&w), at_sea, "national ammunition cannot teleport to or from a sailing boat");
    advance_naval_navigation(&mut w, 24);
    assert_eq!(aoww_core::testkit::world_bytes(&w), at_sea, "same-hour navigation must not repeat movement receipts");
    let target = (1..w.controller.len())
        .filter(|&p| w.st.is_land(p) && w.controller[p] == 1)
        .map(|p| (missile_launch_distance(&w, launcher, p as u32).unwrap(), p as u32))
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
        .unwrap()
        .1;
    Some((w, ship, fleet, launcher, model, target))
}

fn native_platform_sink(w: &mut World, ship: u64) {
    let before = named_counts(w);
    w.naval.runtime.mark_sunk(&[SinkRequest { ship: ShipId(ship), by: Some(1) }], w.day).unwrap();
    prune_naval_condition(w);
    prune_naval_repair_returns(w);
    synchronize_naval_counts(w, &before);
    reconcile_carrier_air_wings(w);
    reconcile_naval_mine_runtime(w);
    aoww_core::testkit::scenarios::reconcile_unit_fuel_buffers(w);
    reconcile_missile_launchers(w);
}

fn native_platform_restore(w: &World) -> World {
    let hull = &w.naval.runtime.ships().next().unwrap().hull;
    let directory = std::path::Path::new("target/validation/native-submarine-platform/tmp");
    std::fs::create_dir_all(directory).unwrap();
    let path = directory.join(format!("{hull}-{}-{}.aoww", std::process::id(), SERIAL.fetch_add(1, Ordering::Relaxed)));
    let encoded = w.clone();
    aoww_core::sim::save_state::save_to(&encoded, &path).expect("native platform external full World save");
    let mut restored = w.clone();
    restored.strategic.missile_launchers.clear();
    restored.strategic.missile_strikes.clear();
    restored.war.conflicts.active_raids.clear();
    restored.war.conflicts.raid_history.clear();
    restored.event_queue.script_military_hour = None;
    aoww_core::sim::save_state::load_from(&mut restored, &path).expect("native platform external full World load");
    std::fs::remove_file(path).unwrap();
    restored.event_queue.script_military_hour = w.event_queue.script_military_hour;
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), aoww_core::sim::world_day::checksum(w));
    assert_eq!(aoww_core::testkit::world_bytes(&restored), aoww_core::testkit::world_bytes(w));
    restored
}

fn native_platform_hour(w: &mut World, hour: u64) {
    w.day = (hour / 24) as u32;
    w.event_queue.script_military_hour = Some(hour);
    // Use the live deadline consumer, including the nuclear strike scheduled
    // by a successful native raid outcome, before completing a save boundary.
    // Route travel must advance even before its remaining_hours reaches zero.
    tick_missile_strikes(w, hour);
    aoww_core::testkit::scenarios::tick_raid_travel(w, hour);
    settle_current_military_deadlines(w);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native submarine hulls, missile modules, defines and equipment")]
fn missile_original_data_built_rocket_submarine_sails_launches_once_and_saved_flight_survives_sinking() {
    let Some((mut w, ship, _, launcher, model, target)) = native_submarine_platform("rocket_submarine", "guided_missile_equipment_1")
    else {
        return;
    };
    let assessment = missile_launch_assessment(&w, CountryId(0), launcher, target, 1).unwrap();
    assert_eq!(assessment.0.range_km, Some(500.0));
    assert_eq!(assessment.0.speed_kmh, 640.0);
    // No launch means the sunk boat's whole load is lost, never returned.
    let mut unlaunched = w.clone();
    native_platform_sink(&mut unlaunched, ship);
    assert!(unlaunched.strategic.missile_launchers.is_empty());
    assert!(unlaunched.strategic.missile_strikes.is_empty());
    assert_eq!(aoww_core::sim::missiles::missile_stock_count(&unlaunched, CountryId(0), model), 2);
    aoww_core::testkit::assert_world_unchanged!(unlaunched, reconcile_missile_launchers(&mut unlaunched));
    let _ = native_platform_restore(&unlaunched);

    let national = aoww_core::sim::missiles::missile_stock_count(&w, CountryId(0), model);
    let subs = w.pools.submarines[0];
    let strike = aoww_core::sim::missiles_strikes::launch_missiles(&mut w, CountryId(0), launcher, target, 1).unwrap();
    assert_eq!(w.strategic.missile_launchers.iter().find(|l| l.id == launcher).unwrap().count, 9);
    assert_eq!(aoww_core::sim::missiles::missile_stock_count(&w, CountryId(0), model), national);
    assert_eq!(w.pools.submarines[0], subs);
    assert_eq!(w.strategic.missile_strikes.len(), 1);
    let snapshot = w.strategic.missile_strikes[0].clone();
    assert_eq!(snapshot.id, strike);
    assert_eq!(snapshot.flight.amount, 1);
    assert_eq!(snapshot.flight.design, model);
    assert_eq!(snapshot.launched_hour, 24);
    assert_eq!(
        (snapshot.flight.origin_x, snapshot.flight.origin_y),
        aoww_core::sim::missiles::missile_launcher_location(&w, launcher).unwrap().position
    );
    native_platform_sink(&mut w, ship);
    assert_eq!(w.pools.submarines[0], subs - 1);
    assert!(w.strategic.missile_launchers.is_empty());
    assert_eq!(w.strategic.missile_strikes[0].flight, snapshot.flight);
    assert_eq!(aoww_core::sim::missiles::missile_stock_count(&w, CountryId(0), model), national);
    // The fixture sets research directly, so its country modifiers are stale while a loaded world
    // recomputes them; refresh them so the live and the restored world fight with the same ones.
    refresh_country_mods(&mut w);
    let mut restored = native_platform_restore(&w);
    let target_state = aoww_core::sim::world_map_state::state_of_province(&w, target).unwrap();
    let military = w.buildings.state_mil[target_state];
    native_platform_hour(&mut w, snapshot.due_hour);
    native_platform_hour(&mut restored, snapshot.due_hour);
    assert!(w.strategic.missile_strikes.is_empty());
    assert_eq!(w.strategic.missile_history.len(), 1);
    assert_eq!(w.strategic.missile_history[0].strike.flight, snapshot.flight);
    assert!(w.strategic.missile_history[0].effective_payload_micro > 0);
    assert_eq!(w.strategic.missile_history[0].military_levels, 1);
    assert_eq!(w.buildings.state_mil[target_state], military - 1);
    let impact = aoww_core::sim::world_day::checksum(&w);
    native_platform_hour(&mut w, snapshot.due_hour);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), impact, "exact impact-hour retry must not repeat damage");
    let boundary = snapshot.due_hour.div_ceil(24) * 24;
    for hour in snapshot.due_hour + 1..=boundary {
        native_platform_hour(&mut w, hour);
        native_platform_hour(&mut restored, hour);
    }
    assert_eq!(aoww_core::testkit::world_bytes(&restored), aoww_core::testkit::world_bytes(&w));
    let settled = aoww_core::testkit::world_bytes(&w);
    native_platform_hour(&mut w, boundary);
    native_platform_hour(&mut restored, boundary);
    assert_eq!(aoww_core::testkit::world_bytes(&w), settled, "retry must not repeat damage or ordnance debit");
    assert_eq!(aoww_core::testkit::world_bytes(&restored), settled);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native SLBM hull, module, project and 14-day nuclear raid")]
fn missile_original_data_built_slbm_submarine_prepares_fourteen_days_and_captured_flight_continues_after_save() {
    let Some((mut w, ship, fleet, launcher, model, target)) =
        native_submarine_platform("nuclear_missile_submarine", "nuclear_missile_equipment_1")
    else {
        return;
    };
    let raid_type = native_type(&w, "nuclear_missile_strike_submarine");
    assert_eq!(w.st.raids.types[raid_type as usize].days_to_prepare, 14);
    let command = w.experience.command_power[0];
    let warheads = w.strategic.nuclear_stock[0][0];
    let raid = aoww_core::sim::raid_origins::create_ship_raid(
        &mut w,
        0,
        raid_type,
        target,
        ship,
        RaidUnit { kind: RaidUnit::MISSILE_LAUNCHER, id: launcher },
        0,
    )
    .unwrap();
    assert_eq!(w.strategic.nuclear_stock[0][0], warheads - 1);
    assert!(w.experience.command_power[0] < command);
    assert_eq!(
        w.strategic.missile_launchers.iter().find(|l| l.id == launcher).unwrap().count,
        10,
        "preparation must not consume missile bodies"
    );
    let mut aborted = w.clone();
    native_platform_sink(&mut aborted, ship);
    assert!(aborted.war.conflicts.active_raids.is_empty());
    assert!(aborted.strategic.missile_launchers.is_empty());
    assert_eq!(aborted.strategic.nuclear_stock[0][0], warheads);
    assert_eq!(aborted.experience.command_power[0], command);
    assert_eq!(
        aoww_core::sim::missiles::missile_stock_count(&aborted, CountryId(0), model),
        2,
        "the sunk boat's load is not a national refund"
    );
    let _ = native_platform_restore(&aborted);
    let first = w.day;
    for elapsed in 1..=14 {
        w.day = first + elapsed;
        w.event_queue.script_military_hour = Some(w.day as u64 * 24);
        aoww_core::testkit::scenarios::tick_raids(&mut w);
        assert_eq!(w.war.conflicts.active_raids.iter().find(|r| r.id == raid).unwrap().preparation, elapsed);
        if elapsed < 14 {
            assert!(aoww_core::sim::raids::execution::raid_launch_error(&w, 0, raid).is_some());
        }
    }
    assert!(aoww_core::sim::raids::execution::raid_launch_error(&w, 0, raid).is_none());
    aoww_core::sim::raids::execution::launch_raid(&mut w, 0, raid).unwrap();
    assert_eq!(w.strategic.missile_launchers.iter().find(|l| l.id == launcher).unwrap().count, 9);
    assert_eq!(w.strategic.nuclear_stock[0][0], warheads - 1);
    assert_eq!(aoww_core::sim::missiles::missile_stock_count(&w, CountryId(0), model), 2);
    let snapshot = w.war.conflicts.active_raids.iter().find(|r| r.id == raid).unwrap().clone();
    assert_eq!(snapshot.missile.as_ref().unwrap().amount, 1);
    assert_eq!(snapshot.missile.as_ref().unwrap().design, model);
    assert_eq!(snapshot.route.as_ref().unwrap().mode, aoww_core::sim::raid_routes::RaidRoute::BALLISTIC);
    aoww_core::testkit::assert_world_unchanged!(w, assert!(aoww_core::sim::raids::execution::launch_raid(&mut w, 0, raid).is_err()));
    // The existing ownership adapter moves physical identities and totals;
    // its caller changes the engine fleet title before validating the result.
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap().owner = 1;
    move_named_fleet_to(&mut w, fleet, 1);
    reconcile_naval_mine_runtime(&mut w);
    aoww_core::testkit::scenarios::reconcile_unit_fuel_buffers(&mut w);
    reconcile_missile_launchers(&mut w);
    assert_eq!(w.naval.runtime.ship(ShipId(ship)).unwrap().owner, 1);
    assert!(w.strategic.missile_launchers.is_empty());
    assert_eq!(w.war.conflicts.active_raids[0].missile, snapshot.missile);
    assert_eq!(w.strategic.nuclear_stock[0][0], warheads - 1);
    assert_eq!(aoww_core::sim::missiles::missile_stock_count(&w, CountryId(0), model), 2);
    let mut restored = native_platform_restore(&w);
    let due = snapshot.travel_hour + snapshot.remaining_hours as u64;
    for hour in snapshot.travel_hour + 1..=due {
        native_platform_hour(&mut w, hour);
        native_platform_hour(&mut restored, hour);
    }
    assert!(w.war.conflicts.active_raids.is_empty());
    assert_eq!(w.war.conflicts.raid_history.len(), 1);
    assert_eq!(w.war.conflicts.raid_history[0].id, raid);
    assert_eq!(w.war.conflicts.raid_history[0].origin_ship, Some(ship));
    assert_eq!(w.strategic.nuclear_stock[0][0], warheads - 1);
    let impact = aoww_core::sim::world_day::checksum(&w);
    native_platform_hour(&mut w, due);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), impact, "exact arrival-hour retry must not reroll or reschedule a nuclear strike");
    assert_eq!(w.st.defines.nuke_delay_hours, 2);
    let boundary = (due + w.st.defines.nuke_delay_hours as u64).div_ceil(24) * 24;
    for hour in due + 1..=boundary {
        native_platform_hour(&mut w, hour);
        native_platform_hour(&mut restored, hour);
    }
    assert!(w.strategic.nuclear_strikes.is_empty(), "every scheduled native nuclear deadline has settled");
    assert_eq!(
        w.strategic.nuclear_history.len(),
        usize::from(w.war.conflicts.raid_history[0].outcome >= 2),
        "actual native outcome decides detonation"
    );
    if let Some(result) = w.strategic.nuclear_history.first() {
        assert_eq!(result.strike.actor, 0);
        assert_eq!(result.strike.target, target);
        assert_eq!(result.strike.launched_hour, due);
        assert_eq!(result.strike.due_hour, due + 2);
    }
    assert_eq!(aoww_core::testkit::world_bytes(&restored), aoww_core::testkit::world_bytes(&w));
    // Native outcomes retain their actual deterministic success/failure roll;
    // neither result may reroll or enqueue another strike on an hour retry.
    let settled = aoww_core::testkit::world_bytes(&w);
    native_platform_hour(&mut w, boundary);
    native_platform_hour(&mut restored, boundary);
    assert_eq!(aoww_core::testkit::world_bytes(&w), settled);
    assert_eq!(aoww_core::testkit::world_bytes(&restored), settled);
}
