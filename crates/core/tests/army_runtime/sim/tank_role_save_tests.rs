//! Full-save and licensing continuity for old frozen role stats and new recipes.
use super::FULL;
use super::LicenseCatalog;
use super::WarMode;
use super::World;
use super::res;
use crate::game_data::GameData;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use crate::testkit::script;

fn fixture() -> (World, GameData) {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let temp = std::env::temp_dir().canonicalize().unwrap();
    let root = temp.join(format!("role-save-fixture-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let equipment = root.join("common/units/equipment");
    std::fs::create_dir_all(equipment.join("modules")).unwrap();
    std::fs::write(equipment.join("models.txt"), r#"
        equipments = {
            medium_tank_chassis = { is_archetype=yes type=armor build_cost_ic=10 hardness=.8 resources={steel=1}
                module_slots={ gun={required=yes allowed_module_categories={gun}} } default_modules={gun=basic_gun} }
            medium_tank_chassis_1 = { archetype=medium_tank_chassis year=1938 }
            medium_tank_chassis_2 = { archetype=medium_tank_chassis parent=medium_tank_chassis_1 year=1940 }
            medium_plane_airframe = { is_archetype=yes type=tactical_bomber build_cost_ic=10 air_superiority=1 }
            medium_plane_airframe_1 = { archetype=medium_plane_airframe year=1936 }
        }
        duplicate_archetypes = {
            medium_tank_artillery_chassis = { archetype=medium_tank_chassis type={armor artillery} for_each={hardness={set=.65}} }
            medium_tank_aa_chassis = { archetype=medium_tank_chassis type={armor anti_air} for_each={hardness={set=.65}} }
            medium_tank_amphibious_chassis = { archetype=medium_tank_chassis type={armor amphibious} for_each={hardness={set=.7}} }
            medium_tank_flame_chassis = { archetype=medium_tank_chassis type={armor flame} }
            medium_plane_fighter_airframe = { archetype=medium_plane_airframe type={fighter heavy_fighter} for_each={air_superiority={set=1.25}} }
            medium_plane_scout_plane_airframe = { archetype=medium_plane_airframe type=scout_plane for_each={air_superiority={set=0}} }
        }"#).unwrap();
    std::fs::write(
        equipment.join("modules/guns.txt"),
        r#"equipment_modules={
        basic_gun={category=gun add_stats={build_cost_ic=1 soft_attack=10} multiply_stats={hardness=-.5}}
        role_flame={category=gun allow_equipment_type=flame add_stats={build_cost_ic=1}}
    }"#,
    )
    .unwrap();
    let mut data = crate::testkit::grid_data(24, 6, &["GER", "POL", "FRA"], 2, 2);
    data.equipment = crate::equipment::load(&equipment).unwrap();
    data.license_catalog = LicenseCatalog::load(&root).unwrap();
    let techs = vec![
        crate::tech::Technology { id: "base_one".into(), enables: vec!["medium_tank_chassis_1".into()], ..Default::default() },
        crate::tech::Technology { id: "base_two".into(), enables: vec!["medium_tank_chassis_2".into()], ..Default::default() },
        crate::tech::Technology {
            id: "roles".into(),
            enables: vec![
                "medium_tank_artillery_chassis_1".into(),
                "medium_tank_aa_chassis_1".into(),
                "medium_tank_aa_chassis_2".into(),
                "medium_tank_amphibious_chassis_1".into(),
                "medium_plane_fighter_airframe_1".into(),
                "medium_plane_scout_plane_airframe_1".into(),
            ],
            ..Default::default()
        },
        crate::tech::Technology { id: "flame_project".into(), enables_modules: vec!["role_flame".into()], ..Default::default() },
    ];
    data.tech = crate::tech::TechData { id_to_index: techs.iter().enumerate().map(|(i, t)| (t.id.clone(), i as u16)).collect(), techs };
    data.history[0].technologies = vec!["base_one".into(), "roles".into()];
    for state in &mut data.states {
        state.coal = 100_000;
        state.resources[res::COAL] = 100_000;
    }
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    assert_eq!(root.canonicalize().unwrap().parent(), Some(temp.as_path()));
    std::fs::remove_dir_all(&root).unwrap();
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    w.production.production_manual.fill(true);
    w.commerce.trade.res_shortage.fill([0.0; res::N]);
    w.commerce.trade.res_imported.iter_mut().for_each(|row| row.fill(100_000));
    w.research.tech_manual.fill(true);
    w.state_grid.state_eff.fill(FULL);
    (w, data)
}

#[test]
fn declared_role_unlocks_require_exact_physical_chassis_and_explicit_flame_module_entitlement() {
    let (mut w, _) = fixture();
    assert!(crate::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(0), "medium_tank_aa_chassis_1"));
    assert!(
        !crate::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(0), "medium_tank_aa_chassis_2"),
        "role grant cannot invent newer physical chassis"
    );
    assert!(!crate::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(0), "medium_tank_flame_chassis_1"));
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_technology={flame_project=1}"), 0);
    assert!(crate::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(0), "medium_tank_flame_chassis_1"));
    assert!(!crate::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(0), "medium_tank_flame_chassis_2"));
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_technology={base_one=0 base_two=1}"), 0);
    assert!(!crate::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(0), "medium_tank_flame_chassis_1"));
    assert!(crate::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(0), "medium_tank_flame_chassis_2"));
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_technology={flame_project=0}"), 0);
    assert!(!crate::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(0), "medium_tank_flame_chassis_2"));
}
