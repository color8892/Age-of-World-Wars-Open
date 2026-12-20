//! Original named-carrier raid fixture shared by core and app tests only.
use super::raids::RaidUnit;
use super::{AirWingType, Arc, BTreeMap, CountryId, EquipmentType, NONE, ProvKind, WarMode, WeatherCondition, World};
use crate::aircraft_catalog::AircraftCatalog;
use crate::naval_ship_catalog::{HullDef, ShipCatalog, ShipRole};
use crate::naval_ship_runtime::{ShipDraft, ShipRuntime};
use crate::sim::air_navy::new_wing;
use crate::sim::air_wing_reorganization::split_air_wing_batches;
use crate::sim::aircraft_service::operations::change_named_aircraft_stock;
use crate::sim::aircraft_service::transfers::assign_aircraft_models;
use crate::tech::{TechData, Technology};
use std::sync::atomic::{AtomicU32, Ordering};

const FRAME: &str = "test_plane";
// Preserve the aircraft designer fixture's full native-shaped catalog, including
// its module rules; app tests must exercise the same model as the core witnesses.
const AIRFRAMES: &str = r#"equipments = {
 test_frame = { is_archetype=yes type=fighter type_override=fixed_main_weapon_slot
  allowed_types={fighter cas tactical_bomber} allow_mission_type=training
  build_cost_ic=10 reliability=0.8 fuel_consumption=1 resources={aluminium=2 rubber=1}
  module_slots={
   fixed_main_weapon_slot={required=yes allowed_module_categories={fighter_weapon cas_weapon}}
   fixed_auxiliary_weapon_slot_1={required=no allowed_module_categories={fighter_weapon cas_weapon nav_bomber_weapon}}
   engine_type_slot={required=yes allowed_module_categories={plane_engine_type}}
   special_type_slot_1={required=no allowed_module_categories={plane_special_module_small}}
  }
  default_modules={fixed_main_weapon_slot=empty engine_type_slot=engine_1}
 }
 test_plane={archetype=test_frame module_slots=inherit weight=3 air_range=200
  air_defence=10 air_agility=20 maximum_speed=300}
}"#;
const MODULES: &str = r#"equipment_modules = {
 engine_1={category=plane_engine_type add_stats={thrust=10 build_cost_ic=3}}
 engine_2={parent=engine_1 category=plane_engine_type add_stats={thrust=20 build_cost_ic=5} multiply_stats={maximum_speed=0.2}}
 engine_other={category=plane_engine_type add_stats={thrust=15 build_cost_ic=4}}
 gun={category=fighter_weapon add_equipment_type={fighter} xp_cost=1
  allow_mission_type={air_superiority interception} add_stats={weight=2 air_attack=4 build_cost_ic=2}}
 bombs={category=cas_weapon add_equipment_type=cas xp_cost=2
  allow_mission_type={cas attack_logistics naval_bomber}
  add_stats={build_cost_ic=1}
  mission_type_stats={limit={cas attack_logistics} add_stats={weight=4 air_agility=-4 air_ground_attack=6}}
  mission_type_stats={limit={naval_bomber} add_stats={weight=4 naval_strike_attack=2} add_average_stats={naval_strike_targetting=4}}
 }
 bombs_big={parent=bombs category=cas_weapon
  mission_type_stats={limit={cas attack_logistics} add_stats={weight=4 air_agility=-4 air_ground_attack=12}}
 }
 torpedo={category=nav_bomber_weapon xp_cost=2 allow_mission_type={naval_bomber}
  add_stats={build_cost_ic=6}
  mission_type_stats={limit={naval_bomber} add_stats={weight=5 naval_strike_attack=10} add_average_stats={naval_strike_targetting=10}}
 }
 fuel_tanks={category=plane_special_module_small xp_cost=1
  add_stats={weight=1 build_cost_ic=1} multiply_stats={air_range=0.5}}
 materials={category=plane_special_module_small xp_cost=1
  add_stats={build_cost_ic=0} build_cost_resources={aluminium=-2}}
 brakes={category=plane_special_module_small xp_cost=1 forbid_module_categories={nav_bomber_weapon} add_stats={weight=1 build_cost_ic=1}}
}"#;

fn aircraft_world() -> World {
    static SERIAL: AtomicU32 = AtomicU32::new(0);
    let temp = std::env::temp_dir();
    let root = temp.join(format!("aoww-carrier-raid-fixture-{}-{}", std::process::id(), SERIAL.fetch_add(1, Ordering::Relaxed)));
    assert!(root.starts_with(&temp));
    std::fs::create_dir_all(root.join("common/units/equipment/modules")).unwrap();
    std::fs::write(root.join("common/units/equipment/plane_airframes.txt"), AIRFRAMES).unwrap();
    std::fs::write(root.join("common/units/equipment/x_plane_airframes.txt"), "equipments={}").unwrap();
    std::fs::write(root.join("common/units/equipment/modules/00_plane_modules.txt"), MODULES).unwrap();
    let catalog = AircraftCatalog::load(&root).unwrap();
    assert!(catalog.issues.is_empty(), "{:?}", catalog.issues);
    std::fs::remove_dir_all(root).unwrap();
    let (mut w, _) = crate::testkit::world(WarMode::None);
    let st = Arc::make_mut(&mut w.st);
    st.aircraft_catalog = Arc::new(Some(catalog));
    st.tech = Arc::new(TechData {
        techs: vec![Technology { id: "plane".into(), enables: vec![FRAME.into()], ..Default::default() }],
        ..Default::default()
    });
    w.research.researched.iter_mut().for_each(|r| *r = vec![true]);
    w.air.experience.fill(50_000);
    w.air.wings.clear();
    w.air.air_service.aircraft_service = Default::default();
    w.pools.fighters.fill(0);
    w.pools.cas.fill(0);
    w.pools.bombers.fill(0);
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w.pools.fuel.fill(100_000);
    w
}

fn carrier_world() -> (World, u32, u32, u64) {
    let air = aircraft_world();
    let (mut w, _) = crate::testkit::coastal_world(WarMode::None);
    w.air.wings.clear();
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.air.air_service.aircraft_service = Default::default();
    w.naval.runtime = ShipRuntime::default();
    w.pools.fighters.fill(0);
    w.pools.cas.fill(0);
    w.pools.bombers.fill(0);
    w.pools.scouts.fill(0);
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    w.pools.fuel.fill(100_000);
    w.air.experience.fill(50_000);
    w.state_grid.weather.fill(WeatherCondition::Clear);
    let mut planes = crate::sim::aircraft_designs::aircraft_catalog(&air).unwrap().clone();
    planes.airframes.get_mut("test_frame").unwrap().stats.insert("carrier_capable".into(), "yes".into());
    planes.airframes.get_mut("test_plane").unwrap().stats.insert("air_range".into(), "10000".into());
    let mut navy = ShipCatalog::default();
    navy.hulls.insert(
        "test_carrier".into(),
        HullDef {
            name: "test_carrier".into(),
            ship_kind: Some("carrier".into()),
            stats: BTreeMap::from([("carrier_size".into(), 2.0), ("max_strength".into(), 100.0), ("naval_speed".into(), 30.0)]),
            ..Default::default()
        },
    );
    let st = Arc::make_mut(&mut w.st);
    st.aircraft_catalog = Arc::new(Some(planes));
    st.tech = air.st.tech.clone();
    st.naval_catalog = Arc::new(navy);
    st.prov_air_zone.fill(0);
    st.state_air_zone.fill(0);
    st.num_sea_zones = 1;
    for (p, z) in st.prov_sea_zone.iter_mut().enumerate() {
        *z = if st.map.defs[p].kind == ProvKind::Sea { 0 } else { NONE };
    }
    w.research.researched.iter_mut().for_each(|r| *r = vec![true]);
    let (model, _) = crate::sim::aircraft_designs::create_aircraft_design(
        &mut w,
        CountryId(0),
        "test_plane",
        "Deck fighter",
        &BTreeMap::from([("fixed_main_weapon_slot".into(), "gun".into())]),
    )
    .unwrap();
    change_named_aircraft_stock(&mut w, CountryId(0), model, EquipmentType::Fighter, 10).unwrap();
    let base = (0..w.st.states.len()).find(|&s| crate::sim::world_map_state::state_holder(&w, s) == 0).unwrap();
    w.buildings.state_air_base[base] = 10;
    let mut wing = new_wing(&mut w, CountryId(0), base as u16, AirWingType::Fighter, 10);
    wing.target_zone = Some(0);
    wing.days_in_zone = 90;
    let id = wing.id;
    w.air.wings.push(wing);
    assign_aircraft_models(&mut w, CountryId(0), id, &[(Some(model), 10)]).unwrap();
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 0).unwrap();
    // The coastal grid provides eligible provinces, but its history has no
    // naval bases. A named carrier requires an actual operational home port.
    Arc::make_mut(&mut w.st).naval_bases[port as usize] = 1;
    assert!(crate::sim::air_navy::is_port_of(&w, port as usize, CountryId(0)));
    let ship = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "carrier".into(),
            role: ShipRole::Capital,
            hull: "test_carrier".into(),
            variant: None,
            name: "Test carrier".into(),
            fleet: None,
            home_port: Some(port),
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap();
    w.pools.ships[0] = 1;
    (w, id, model, ship.0)
}

/// Synthetic fixture: one fitted submarine hangar and two physical CV fighters.
pub fn submarine_carrier_world() -> (World, u32, u32, u64) {
    let (mut w, parent, model, carrier) = carrier_world();
    let port = w.naval.runtime.ship(crate::naval_ship_runtime::ShipId(carrier)).unwrap().home_port;
    let cat = Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog);
    cat.modules.insert(
        "sub_deck".into(),
        crate::naval_ship_catalog::ModuleDef {
            name: "sub_deck".into(),
            add_equipment_type: Some("carrier".into()),
            add_stats: BTreeMap::from([("submarine_carrier_size".into(), 1.0)]),
            ..Default::default()
        },
    );
    cat.hulls.insert(
        "test_sub_deck".into(),
        HullDef {
            name: "test_sub_deck".into(),
            ship_kind: Some("submarine".into()),
            default_modules: BTreeMap::from([("deck".into(), "sub_deck".into())]),
            stats: BTreeMap::from([("carrier_size".into(), 99.0), ("max_strength".into(), 100.0), ("naval_speed".into(), 20.0)]),
            ..Default::default()
        },
    );
    let block = crate::pdx::parse(
        "type=fighter need={test_plane=1} land_air_wing_size=100 carrier_air_wing_size=10 submarine_carrier_air_wing_size=3",
    )
    .0;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).unit_data).air_wings.record("fixture_cv_fighter", &block);
    let sub = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "submarine".into(),
            role: ShipRole::Submarine,
            hull: "test_sub_deck".into(),
            variant: None,
            name: "Submarine aircraft base".into(),
            fleet: None,
            home_port: port,
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.3,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.submarines[0] += 1;
    let wing = split_air_wing_batches(&mut w, CountryId(0), parent, &[(Some(model), 2)], None).unwrap();
    crate::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), wing, sub).unwrap();
    (w, wing, model, sub)
}

/// Synthetic mega-carrier carrying a physically named ordinary fighter model.
pub fn mega_carrier_world() -> (World, u32, u32, u64) {
    let (mut w, wing, model, carrier) = carrier_world();
    let port = w.naval.runtime.ship(crate::naval_ship_runtime::ShipId(carrier)).unwrap().home_port;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).aircraft_catalog)
        .as_mut()
        .unwrap()
        .airframes
        .get_mut("test_plane")
        .unwrap()
        .stats
        .insert("carrier_capable".into(), "no".into());
    let catalog = Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog);
    catalog.modules.insert(
        "mega_deck".into(),
        crate::naval_ship_catalog::ModuleDef {
            name: "mega_deck".into(),
            mega_carrier: Some("yes".into()),
            add_equipment_type: Some("capital_ship".into()),
            add_stats: BTreeMap::from([("carrier_size".into(), 3.0)]),
            ..Default::default()
        },
    );
    catalog.hulls.insert(
        "test_mega".into(),
        HullDef {
            name: "test_mega".into(),
            ship_kind: Some("carrier".into()),
            default_modules: BTreeMap::from([("deck".into(), "mega_deck".into())]),
            stats: BTreeMap::from([("max_strength".into(), 100.0), ("naval_speed".into(), 20.0)]),
            ..Default::default()
        },
    );
    let block = crate::pdx::parse("type=fighter need={test_plane=1} land_air_wing_size=100 mega_carrier_air_wing_size=10").0;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).unit_data).air_wings.record("fixture_land_fighter", &block);
    let ship = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "carrier".into(),
            role: ShipRole::Capital,
            hull: "test_mega".into(),
            variant: None,
            name: "Mega aircraft base".into(),
            fleet: None,
            home_port: port,
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.3,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.ships[0] += 1;
    crate::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), wing, ship).unwrap();
    (w, wing, model, ship)
}

pub fn carrier_raid_world() -> (World, RaidUnit, u32, u64) {
    let (mut w, wing, _, ship) = carrier_world();
    let text = "carrier_raid = { category = test_category command_power = 10 days_to_prepare = 2
        target_type = { province = any } starting_point = { types = { carrier } }
        arrow = { type = air }
        unit_requirements = { equipment = { type = { test_plane } amount = { min = 1 } } }
        essential_equipment = { support_equipment = 2 }
        success_factors = { success = { base = 1 } critical = { base = 0 } disaster = { base = 0 } }
        success_levels = { success = { destroy_additional_equipment = 0
            actor_effects = { add_political_power = 1 } } } }";
    let catalog = crate::raids::RaidData::from_texts(&["test_category = { intel_source = air }"], &[text]).unwrap();
    Arc::make_mut(&mut w.st).raids = Arc::new(catalog);
    w.equipment.stockpiles[0][1] = 20;
    w.experience.command_power[0] = crate::sim::world_country::command_power_cap(&w, 0);
    crate::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), wing, ship).unwrap();
    let target = w.capital[1];
    (w, RaidUnit { kind: RaidUnit::WING, id: wing }, target.raw(), ship)
}
