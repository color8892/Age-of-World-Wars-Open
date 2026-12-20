use super::*;
fn conversion_fixture(text: &str) -> EquipmentData {
    let mut data = EquipmentData::default();
    let (root, warnings) = pdx::parse(text);
    assert!(warnings.is_empty());
    for item in &root.items {
        data.designs.insert_equipment(item.key.unwrap(), item.value.as_block().unwrap()).unwrap();
    }
    data
}
#[test]
fn conversion_rules_inherit_overrides_and_distinguish_unknown_from_no() {
    let mut data = conversion_fixture(
        "base={ is_archetype=yes type=armor is_convertable=yes can_convert_from={ source } } parent={ archetype=base is_convertable=no } child={ archetype=base parent=parent } override={ archetype=base parent=parent is_convertable=yes can_convert_from={} } modular={ is_archetype=yes type=armor } source={ archetype=base }",
    );
    let inherited = data.equipment_conversion_rules("child").unwrap();
    assert_eq!(inherited.convertable, Some(false));
    assert_eq!(inherited.sources, Some(BTreeSet::from(["source".into()])));
    let explicit = data.equipment_conversion_rules("override").unwrap();
    assert_eq!(explicit.convertable, Some(true));
    assert_eq!(explicit.sources, Some(BTreeSet::new()));
    assert_eq!(data.equipment_conversion_rules("modular").unwrap(), ConversionRules::default());
    data.designs.duplicate("role", "child", Some("base"), Some("parent".into()), None);
    assert_eq!(data.equipment_conversion_rules("role").unwrap(), inherited);
    assert!(data.equipment_conversion_rules("unknown").is_err());
    let cycle = conversion_fixture("a={ parent=b } b={ parent=a }");
    assert!(cycle.equipment_conversion_rules("a").is_err());
}
#[test]
fn conversion_rules_malformed_present_data_is_a_hard_failure() {
    for fields in [
        "is_convertable=maybe",
        "is_convertable={ yes }",
        "is_convertable=yes is_convertable=no",
        "can_convert_from=source",
        "can_convert_from={ source=yes }",
        "can_convert_from={ {} }",
        "can_convert_from={ source } can_convert_from={ other }",
    ] {
        let text = format!("base={{ {fields} }}");
        assert!(std::panic::catch_unwind(|| conversion_fixture(&text)).is_err(), "accepted {fields}");
    }
}
#[test]
fn conversion_profile_consumes_native_denial_and_exact_source_list() {
    let mut data = conversion_fixture(
        "armor={ is_archetype=yes type=armor build_cost_ic=2 } tank={ archetype=armor } rejected={ archetype=armor is_convertable=no } restricted={ archetype=armor can_convert_from={ tank } }",
    );
    data.designs.duplicate("role", "tank", Some("armor"), None, Some(BTreeSet::from(["armor".into()])));
    // Apply a destination restriction to a role sharing the same actual
    // chassis so the admission check, rather than the physical gate, decides.
    data.designs.bases.get_mut("role").unwrap().conversion = data.designs.bases["restricted"].conversion.clone();
    let old = DesignPlan { equipment: "tank".into(), complete: true, ..Default::default() };
    let target = DesignPlan { equipment: "role".into(), complete: true, ..Default::default() };
    assert_eq!(data.land_conversion_profile(&old, &target, 0.9, 0.0).unwrap().0, 180);
    data.designs.bases.get_mut("role").unwrap().conversion.sources = Some(BTreeSet::new());
    assert!(data.land_conversion_profile(&old, &target, 0.9, 0.0).unwrap_err().contains("can_convert_from"));
    data.designs.bases.get_mut("role").unwrap().conversion = ConversionRules { convertable: Some(false), sources: None };
    assert!(data.land_conversion_profile(&old, &target, 0.9, 0.0).unwrap_err().contains("forbids conversion"));
    let denied = DesignPlan { equipment: "rejected".into(), complete: true, ..Default::default() };
    assert!(data.land_conversion_profile(&denied, &target, 0.9, 0.0).unwrap_err().contains("forbids conversion"));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn conversion_rules_native_planes_carriers_and_unknown_train_are_distinct() {
    let Some(dir) = crate::pdx::test_game_dir() else {
        return;
    };
    let data = load(&dir.join("common/units/equipment")).unwrap();
    for equipment in ["small_plane_airframe", "small_plane_airframe_1", "cv_small_plane_airframe_1", "armored_car_equipment_1"] {
        assert_eq!(data.equipment_conversion_rules(equipment).unwrap().convertable, Some(true), "{equipment}");
    }
    assert_eq!(data.equipment_conversion_rules("strat_bomber_intercontinental_equipment_1").unwrap().convertable, Some(false));
    for equipment in ["train_equipment_1", "guided_missile_equipment_1", "light_tank_chassis_1"] {
        assert_eq!(data.equipment_conversion_rules(equipment).unwrap().convertable, None, "{equipment}");
    }
    assert_eq!(
        data.equipment_conversion_rules("ship_hull_carrier_conversion_bb").unwrap().sources.unwrap(),
        BTreeSet::from(
            ["ship_hull_heavy_1", "ship_hull_heavy_2", "ship_hull_heavy_3", "ship_hull_heavy_4", "ship_hull_super_heavy_1"]
                .map(str::to_owned)
        )
    );
    assert_eq!(
        data.equipment_conversion_rules("light_tank_artillery_equipment_1").unwrap().sources.unwrap(),
        BTreeSet::from(["light_tank_equipment_1".into()])
    );
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn conversion_zero_level_native_design_quotes_equal_and_real_level_change_is_priced() {
    let Some(dir) = crate::pdx::test_game_dir() else {
        return;
    };
    let data = load(&dir.join("common/units/equipment")).unwrap();
    let fitted = BTreeMap::from([
        ("turret_type_slot".into(), "tank_light_two_man_tank_turret".into()),
        ("main_armament_slot".into(), "tank_small_cannon".into()),
        ("special_type_slot_1".into(), "tank_radio_1".into()),
    ]);
    let old = data.resolve_design("light_tank_chassis_1", None, &fitted, &BTreeMap::new()).unwrap();
    let new = data
        .resolve_design(
            &old.equipment,
            Some(&old),
            &BTreeMap::from([("special_type_slot_1".into(), "tank_radio_2".into())]),
            &BTreeMap::new(),
        )
        .unwrap();
    assert!(old.complete && new.complete);
    let zero = data
        .resolve_design(
            &old.equipment,
            Some(&old),
            &BTreeMap::new(),
            &BTreeMap::from([("tank_nsb_engine_upgrade".into(), 0), ("tank_nsb_armor_upgrade".into(), 0)]),
        )
        .unwrap();
    assert_eq!(zero.ic_cost, old.ic_cost);
    assert_eq!(zero.stats, old.stats);
    assert_eq!(zero.resources, old.resources);
    let quote = data.land_conversion_profile(&old, &new, 0.9, 0.0).unwrap();
    assert_eq!(data.land_conversion_profile(&zero, &new, 0.9, 0.0).unwrap(), quote);
    let mut zero_target = new.clone();
    zero_target.upgrades.insert("tank_nsb_engine_upgrade".into(), 0);
    assert_eq!(data.land_conversion_profile(&old, &zero_target, 0.9, 0.0).unwrap(), quote);
    // Losing an upgrade level is free; gaining levels adds their per-level cost.
    let higher = data
        .resolve_design(&old.equipment, Some(&old), &BTreeMap::new(), &BTreeMap::from([("tank_nsb_engine_upgrade".into(), 1)]))
        .unwrap();
    assert_eq!(data.land_conversion_profile(&higher, &new, 0.9, 0.0).unwrap().0, quote.0);
    let mut upgraded = new.clone();
    upgraded.upgrades.insert("tank_nsb_engine_upgrade".into(), 2);
    assert!(data.land_conversion_profile(&old, &upgraded, 0.9, 0.0).unwrap().0 > quote.0);
}
#[test]
fn mio_conversion_profile_chassis_identity_and_explicit_module_cost_rules() {
    let mut data = EquipmentData::default();
    let (root, _) = pdx::parse(
        "armor = { is_archetype = yes type = armor build_cost_ic = 2 resources = { steel = 1 } } tank_1 = { archetype = armor } tank_2 = { archetype = armor parent = tank_1 }",
    );
    for item in &root.items {
        data.designs.insert_equipment(item.key.unwrap(), item.value.as_block().unwrap()).unwrap();
    }
    let (root, _) = pdx::parse(
        "old = { category = guns add_stats = { build_cost_ic = 1 } dismantle_cost_ic = 0.5 } new = { category = guns add_stats = { build_cost_ic = 10 } can_convert_from = { module_category = guns convert_cost_ic = 4 } can_convert_from = { module = old convert_cost_ic = 3 } }",
    );
    for item in &root.items {
        data.designs.insert_module(item.key.unwrap(), item.value.as_block().unwrap());
    }
    let old = DesignPlan {
        equipment: "tank_1".into(),
        modules: BTreeMap::from([("gun".into(), "old".into())]),
        complete: true,
        resources: core::array::from_fn(|r| i32::from(r == aoww_types::res::STEEL)),
        ..Default::default()
    };
    let mut new = old.clone();
    new.modules.insert("gun".into(), "new".into());
    new.resources[aoww_types::res::TUNGSTEN] = 1;
    let (cost, resources) = data.land_conversion_profile(&old, &new, 0.9, 0.0).unwrap();
    assert_eq!(cost, 480, "2 chassis IC ? .9 plus exact-module conversion 3, preceding category 4");
    assert_eq!(resources[aoww_types::res::STEEL], 0.0);
    assert_eq!(resources[aoww_types::res::TUNGSTEN], 1.0);
    assert!(data.land_conversion_profile(&old, &old, 0.9, 0.0).is_err());
    new.equipment = "tank_2".into();
    assert!(data.land_conversion_profile(&old, &new, 0.9, 0.0).is_err(), "same archetype is not the same numbered chassis");
    data.designs.duplicate("td_1", "tank_1", Some("armor"), None, Some(BTreeSet::from(["armor".into()])));
    new.equipment = "td_1".into();
    assert_eq!(data.land_conversion_profile(&old, &new, 0.9, 0.0).unwrap().0, 480);
}
fn modules(gun: &str, turret: &str) -> BTreeMap<String, String> {
    BTreeMap::from([("main_armament_slot".into(), gun.into()), ("turret_type_slot".into(), turret.into())])
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn design_slot_rules_real_turrets_grant_categories_and_replacement_revokes_them() {
    let Some(dir) = crate::pdx::test_game_dir() else {
        return;
    };
    let data = load(&dir.join("common/units/equipment")).unwrap();
    let changes = modules("tank_medium_howitzer", "tank_medium_two_man_tank_turret");
    let plan = data.resolve_design("medium_tank_artillery_chassis_1", None, &changes, &BTreeMap::new()).unwrap();
    assert!(plan.complete);
    assert!(plan.combat_stats().soft_attack >= 35.0);
    assert_eq!(plan.ic_cost, (plan.stats["build_cost_ic"] * 100.0).round() as i64);
    assert!(
        data.resolve_design(&plan.equipment, Some(&plan), &BTreeMap::from([("turret_type_slot".into(), "empty".into())]), &BTreeMap::new())
            .is_err()
    );
    assert!(data.resolve_design("light_tank_artillery_chassis_1", None, &changes, &BTreeMap::new()).is_err());
    let inherited = data
        .resolve_design(
            "medium_tank_artillery_chassis_1",
            None,
            &modules("tank_medium_howitzer_2", "tank_medium_two_man_tank_turret"),
            &BTreeMap::new(),
        )
        .unwrap();
    assert!(inherited.combat_stats().soft_attack > plan.combat_stats().soft_attack);
    assert_eq!(plan, data.resolve_design(&plan.equipment, None, &changes, &BTreeMap::new()).unwrap());
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn design_slot_rules_real_fixed_superstructure_distinguishes_role_types() {
    let Some(dir) = crate::pdx::test_game_dir() else {
        return;
    };
    let data = load(&dir.join("common/units/equipment")).unwrap();
    let changes = modules("tank_medium_howitzer", "tank_light_fixed_superstructure_turret");
    assert!(data.resolve_design("light_tank_chassis_1", None, &changes, &BTreeMap::new()).is_err());
    assert!(data.resolve_design("light_tank_artillery_chassis_1", None, &changes, &BTreeMap::new()).unwrap().complete);
    let td = data
        .resolve_design(
            "medium_tank_destroyer_chassis_1",
            None,
            &modules("tank_high_velocity_cannon_2", "tank_medium_two_man_tank_turret"),
            &BTreeMap::new(),
        )
        .unwrap();
    assert!(td.combat_stats().ap_attack > 50.0);
    assert!(
        data.resolve_design(
            "medium_tank_chassis_1",
            None,
            &modules("tank_anti_air_cannon_2", "tank_medium_two_man_tank_turret"),
            &BTreeMap::new()
        )
        .is_err()
    );
}
#[test]
fn design_slot_rules_inherited_scalar_and_list_forbids() {
    let mut data = EquipmentData::default();
    let (root, _) = pdx::parse(
        "base={ is_archetype=yes type={ armor artillery } build_cost_ic=1 module_slots={ gun={ allowed_module_categories={ gun } } } } model={ archetype=base } parent={ category=gun forbid_equipment_type={ artillery anti_air } add_stats={ soft_attack=7 } } child={ parent=parent } exact={ category=gun forbid_equipment_type_exact_match=armor }",
    );
    data.designs.insert_equipment("base", root.get_block("base").unwrap()).unwrap();
    data.designs.insert_equipment("model", root.get_block("model").unwrap()).unwrap();
    for name in ["parent", "child", "exact"] {
        data.designs.insert_module(name, root.get_block(name).unwrap());
    }
    let choose = |name: &str| BTreeMap::from([("gun".into(), name.into())]);
    assert!(data.resolve_design("model", None, &choose("child"), &BTreeMap::new()).is_err());
    assert!(data.resolve_design("model", None, &choose("exact"), &BTreeMap::new()).is_ok());
    data.designs.bases.get_mut("base").unwrap().types = Some(BTreeSet::from(["armor".into()]));
    assert!(data.resolve_design("model", None, &choose("exact"), &BTreeMap::new()).is_err());
    let plan = data.resolve_design("model", None, &choose("child"), &BTreeMap::new()).unwrap();
    assert_eq!(plan.stats["soft_attack"], 7.0);
}
