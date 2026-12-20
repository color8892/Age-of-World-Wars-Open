use aoww_core::equipment::{EquipmentData, load};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

fn load_source(equipment: &str, duplicates: &str) -> EquipmentData {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let path = std::env::temp_dir().join(format!("aoww-role-catalog-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(path.join("modules")).unwrap();
    std::fs::write(path.join("a_roles.txt"), duplicates).unwrap();
    std::fs::write(path.join("z_equipment.txt"), equipment).unwrap();
    std::fs::write(path.join("modules/gun.txt"), "equipment_modules={ old_gun={category=gun add_stats={build_cost_ic=1} multiply_stats={hardness=.5}} aa_gun={category=gun forbid_equipment_type_exact_match=armor add_stats={build_cost_ic=2 air_attack=18}} }").unwrap();
    let result = std::panic::catch_unwind(|| load(&path).unwrap());
    std::fs::remove_dir_all(path).unwrap();
    match result {
        Ok(data) => data,
        Err(error) => std::panic::resume_unwind(error),
    }
}

const CHASSIS: &str = "equipments={
 medium_tank_chassis={is_archetype=yes type=armor build_cost_ic=10 hardness=.6 resources={steel=1}
 module_slots={main={required=yes allowed_module_categories={gun}}} default_modules={main=old_gun}}
 medium_tank_chassis_1={archetype=medium_tank_chassis year=1936 hardness=.7}
 medium_tank_chassis_2={archetype=medium_tank_chassis parent=medium_tank_chassis_1 year=1940}
}";

#[test]
fn tank_role_declared_duplicate_applies_per_model_sets_to_inherited_representative_and_named_stats() {
    let data = load_source(
        CHASSIS,
        "duplicate_archetypes={ arbitrary_role={archetype=medium_tank_chassis type={armor anti_air} for_each={hardness={set=.4} variant_name={find_and_replace={chassis equipment}}}} }",
    );
    assert_eq!(data.stats("arbitrary_role").hardness, 0.6, "for_each excludes the archetype");
    for model in ["arbitrary_role_1", "arbitrary_role_2"] {
        assert_eq!(data.kind_of(model), Some(aoww_core::sim::EquipmentType::Tanks));
        assert_eq!(data.stats(model).hardness, 0.4);
        let plan = data.resolve_design(model, None, &BTreeMap::new(), &BTreeMap::new()).unwrap();
        assert!(plan.complete);
        assert!((plan.stats["hardness"] - 0.6).abs() < 0.000001, "native set precedes fitted-module multiplication");
        assert_eq!(plan.ic_cost, 1100);
    }
    assert_eq!(data.stats("medium_tank_chassis_2").hardness, 0.7, "source inheritance is unchanged");
    assert!(data.equipment_types("arbitrary_role_2").contains("anti_air"));
    assert_eq!(data.kind_of("invented_role_1"), None);
    assert_eq!(data.duplicate_source("arbitrary_role"), None);
    assert_eq!(data.duplicate_source("medium_tank_chassis_1"), None);
    assert_eq!(data.duplicate_source("arbitrary_role_2"), Some("medium_tank_chassis_2"));
    assert_eq!(
        data.design_types_for_kind(aoww_core::sim::EquipmentType::Tanks),
        ["arbitrary_role_1", "arbitrary_role_2", "medium_tank_chassis_1", "medium_tank_chassis_2"].map(String::from)
    );
}

#[test]
fn tank_role_module_math_preserves_source_identity_and_same_physical_conversion() {
    let data = load_source(
        CHASSIS,
        "duplicate_archetypes={ medium_tank_artillery_chassis={archetype=medium_tank_chassis type={armor artillery} for_each={hardness={set=.4}}} }",
    );
    let args = BTreeMap::new();
    let role = data.resolve_design("medium_tank_artillery_chassis_2", None, &args, &BTreeMap::new()).unwrap();
    assert!(role.complete);
    assert!((role.stats["hardness"] - 0.6).abs() < 0.000001);
    assert_eq!(role.ic_cost, 1100);
    assert_eq!(role.modules, BTreeMap::from([("main".into(), "old_gun".into())]));
    let source = data.resolve_design("medium_tank_chassis_2", None, &args, &BTreeMap::new()).unwrap();
    assert!(data.land_conversion_profile(&source, &role, 0.9, 0.0).is_ok(), "declared role shares its original numbered physical chassis");
    let previous = data.resolve_design("medium_tank_chassis_1", None, &args, &BTreeMap::new()).unwrap();
    assert!(data.land_conversion_profile(&previous, &role, 0.9, 0.0).is_err(), "a newer physical chassis stays rejected");
}

#[test]
fn tank_role_explicit_numbered_definition_keeps_existing_override_precedence() {
    let mut source = CHASSIS.trim_end().strip_suffix('}').unwrap().to_owned();
    source.push_str("special_role_1={archetype=special_role build_cost_ic=7 hardness=.9} }");
    let data = load_source(
        &source,
        "duplicate_archetypes={ special_role={archetype=medium_tank_chassis type={armor anti_air} for_each={hardness={set=.4}}} }",
    );
    let plan = data.resolve_design("special_role_1", None, &BTreeMap::new(), &BTreeMap::new()).unwrap();
    assert!((plan.stats["hardness"] - 1.35).abs() < 0.000001);
    assert_eq!(plan.ic_cost, 800);
    assert_eq!(data.stats("special_role_1").hardness, 0.9);
    assert_eq!(data.stats("special_role_2").hardness, 0.4);
}

#[test]
fn tank_role_sets_reject_unsupported_or_malformed_gameplay_transformations() {
    for each in [
        "hardness={add=.1}",
        "hardness={multiply=2}",
        "hardness=.4",
        "hardness={set=NaN}",
        "hardness={set=1e100}",
        "hardness={set=.4 set=.5}",
        "hardness={set=.4} hardness={set=.5}",
        "unmodeled_power={set=1}",
    ] {
        let text = format!("duplicate_archetypes={{role={{archetype=medium_tank_chassis type={{armor anti_air}} for_each={{{each}}}}}}}");
        assert!(std::panic::catch_unwind(|| load_source(CHASSIS, &text)).is_err(), "must not silently accept {each}");
    }
    for declaration in [
        "role={archetype=unknown type={armor artillery}}",
        "role={type={armor anti_air}}",
        "role={archetype=medium_tank_chassis type={armor anti_air} for_each=yes}",
    ] {
        let text = format!("duplicate_archetypes={{{declaration}}}");
        assert!(std::panic::catch_unwind(|| load_source(CHASSIS, &text)).is_err(), "{declaration}");
    }
}

#[test]
fn aircraft_duplicate_literal_sets_preserve_roles_and_source_cost() {
    let data = load_source(
        "equipments={medium_plane_airframe={is_archetype=yes type=tactical_bomber build_cost_ic=10 air_superiority=1} medium_plane_airframe_1={archetype=medium_plane_airframe year=1936}}",
        "duplicate_archetypes={medium_plane_fighter_airframe={archetype=medium_plane_airframe type=heavy_fighter for_each={air_superiority={set=1.25}}} medium_plane_scout_plane_airframe={archetype=medium_plane_airframe type=scout_plane for_each={air_superiority={set=0}}}}",
    );
    let args = BTreeMap::new();
    let source = data.resolve_design("medium_plane_airframe_1", None, &args, &BTreeMap::new()).unwrap();
    assert_eq!(source.stats["air_superiority"], 1.0);
    for (role, value) in [("medium_plane_fighter_airframe_1", 1.25), ("medium_plane_scout_plane_airframe_1", 0.0)] {
        let plan = data.resolve_design(role, None, &args, &BTreeMap::new()).unwrap();
        assert_eq!(plan.stats["air_superiority"], value);
        assert_eq!(plan.ic_cost, source.ic_cost);
    }
    assert_eq!(data.kind_of("medium_plane_fighter_airframe_1"), Some(aoww_core::sim::EquipmentType::Fighter));
    assert_eq!(data.kind_of("medium_plane_scout_plane_airframe_1"), Some(aoww_core::sim::EquipmentType::Scout));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed native armor roles/modules and airframe definitions")]
fn native_tank_role_catalog_materializes_all_declared_roles_and_resolves_real_aa_fit_with_source_identity() {
    let root = aoww_core::testkit::game_dir().expect("native equipment REQUIRED");
    let data = load(&root.join("common/units/equipment")).unwrap();
    let args = BTreeMap::new();
    for (source, role, hardness) in [
        ("light_tank_chassis_1", "light_tank_aa_chassis_1", 0.5),
        ("medium_tank_chassis_1", "medium_tank_artillery_chassis_1", 0.65),
        ("medium_tank_chassis_1", "medium_tank_aa_chassis_1", 0.65),
        ("medium_tank_chassis_1", "medium_tank_amphibious_chassis_1", 0.7),
        ("heavy_tank_chassis_1", "heavy_tank_aa_chassis_1", 0.8),
        ("modern_tank_chassis_1", "modern_tank_artillery_chassis_1", 0.85),
        ("super_heavy_tank_chassis_1", "super_heavy_tank_aa_chassis_1", 0.9),
    ] {
        assert_eq!(data.kind_of(role), Some(aoww_core::sim::EquipmentType::Tanks), "{role}");
        assert!((data.stats(role).hardness as f64 - hardness).abs() < 0.000001, "representative {role}");
        let plan = data.resolve_design(role, None, &args, &BTreeMap::new()).unwrap();
        assert!((plan.stats["hardness"] - hardness).abs() < 0.000001, "named {role}");
        assert_eq!(data.equipment_conversion_rules(role).unwrap(), data.equipment_conversion_rules(source).unwrap());
    }
    for role in [
        "light_tank_flame_chassis_1",
        "medium_tank_flame_chassis_1",
        "heavy_tank_flame_chassis_1",
        "modern_tank_destroyer_chassis_1",
        "super_heavy_tank_destroyer_chassis_1",
    ] {
        assert_eq!(data.kind_of(role), Some(aoww_core::sim::EquipmentType::Tanks), "{role}");
        assert!(data.resolve_design(role, None, &args, &BTreeMap::new()).is_ok());
    }
    let gun = BTreeMap::from([("main_armament_slot".into(), "tank_anti_air_cannon".into())]);
    let aa = data.resolve_design("light_tank_aa_chassis_1", None, &gun, &BTreeMap::new()).unwrap();
    assert!(aa.complete && aa.combat_stats().air_attack > 0.0);
    assert!(
        data.resolve_design("light_tank_chassis_1", None, &gun, &BTreeMap::new()).is_err(),
        "native AA restriction must still reject pure armor"
    );
    let source_gun = BTreeMap::from([("main_armament_slot".into(), "tank_small_cannon".into())]);
    let source = data.resolve_design("light_tank_chassis_1", None, &source_gun, &BTreeMap::new()).unwrap();
    assert!(data.land_conversion_profile(&source, &aa, 0.9, 0.0).is_ok());
    for (name, value) in [("medium_plane_fighter_airframe_1", 1.25), ("medium_plane_scout_plane_airframe_1", 0.0)] {
        assert_eq!(data.resolve_design(name, None, &args, &BTreeMap::new()).unwrap().stats["air_superiority"], value);
    }
}
