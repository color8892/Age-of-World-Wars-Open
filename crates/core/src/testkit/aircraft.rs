use crate::{
    aircraft_catalog::AircraftCatalog,
    sim::{WarMode, WeatherCondition, World},
    tech::{TechData, Technology},
};
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};
pub const FRAME: &str = "test_plane";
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

pub(crate) fn catalog() -> AircraftCatalog {
    static SERIAL: AtomicU32 = AtomicU32::new(0);
    let temp = std::env::temp_dir();
    let root = temp.join(format!("aoww-aircraft-design-{}-{}", std::process::id(), SERIAL.fetch_add(1, Ordering::Relaxed)));
    assert!(root.starts_with(&temp));
    std::fs::create_dir_all(root.join("common/units/equipment/modules")).unwrap();
    std::fs::write(root.join("common/units/equipment/plane_airframes.txt"), AIRFRAMES).unwrap();
    std::fs::write(root.join("common/units/equipment/x_plane_airframes.txt"), "equipments={}").unwrap();
    std::fs::write(root.join("common/units/equipment/modules/00_plane_modules.txt"), MODULES).unwrap();
    let catalog = AircraftCatalog::load(&root).unwrap();
    assert!(catalog.issues.is_empty(), "{:?}", catalog.issues);
    std::fs::remove_dir_all(root).unwrap();
    catalog
}

pub fn fixture() -> World {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    let st = Arc::make_mut(&mut w.st);
    st.aircraft_catalog = Arc::new(Some(catalog()));
    st.tech = Arc::new(TechData {
        techs: vec![Technology { id: "plane".into(), enables: vec![FRAME.into()], ..Default::default() }],
        ..Default::default()
    });
    w.research.researched.iter_mut().for_each(|r| *r = vec![true]);
    w.air.experience.fill(50_000);
    w.air.wings.clear();
    crate::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.air.air_service.aircraft_service = Default::default();
    w.pools.fighters.fill(0);
    w.pools.cas.fill(0);
    w.pools.bombers.fill(0);
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w.pools.fuel.fill(100_000);
    w
}
