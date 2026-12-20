use super::*;
#[test]
fn modifier_stat_capacity_requires_native_support_type_and_exact_known_id() {
    for (raw, expected) in [
        ("modifier_stat = { type = naval_support modifier = naval_general_support value = 100 }", Some(100.0)),
        ("modifier_stat = { type = unrelated modifier = naval_general_support value = 100 }", None),
        ("modifier_stat = { type = naval_support modifier = invented_support value = 100 }", None),
        ("modifier_stat = { type = naval_support modifier = naval_general_support value = unresolved }", None),
    ] {
        let (tree, _) = crate::pdx::parse(raw);
        assert_eq!(stat_map_from_block(&tree).get("naval_general_support").copied(), expected);
    }
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "installed native support and repair equipment required")]
fn native_support_and_repair_ships_have_real_classes_inherited_costs_and_capacity() {
    // This module is tested by aoww-navy, which deliberately has no Core
    // dependency. Required native data is explicit and never a silent skip.
    let root = std::path::PathBuf::from(
        std::env::var_os("AOWW_DATA_DIR").expect("native support test requires AOWW_DATA_DIR; run aoww-navy with real-data-tests"),
    );
    for relative in [
        "common/units/support_ships.txt",
        "common/units/repair_ships.txt",
        "common/units/equipment/support_ships.txt",
        "common/units/equipment/repair_ships.txt",
    ] {
        assert!(root.join(relative).is_file(), "required native support source missing: {}", root.join(relative).display());
    }
    let catalog = ShipCatalog::load(&root).unwrap();
    for (class, hull, points, hp, range, cost) in [
        ("support_ship", "support_ship_1", 100.0, 30.0, 3500.0, 500.0),
        ("support_ship", "support_ship_2", 150.0, 40.0, 5000.0, 650.0),
        ("repair_ship", "repair_ship_1", 100.0, 30.0, 3500.0, 500.0),
        ("repair_ship", "repair_ship_2", 150.0, 40.0, 5000.0, 650.0),
    ] {
        assert!(catalog.classes[class].categories.iter().any(|c| c == "support_ship"));
        assert_eq!(catalog.classes[class].max_organisation, 40.0);
        assert!(catalog.is_warship_hull(hull));
        let design = catalog.compose_design(hull, &BTreeMap::new(), &BTreeMap::new(), false).unwrap();
        assert_eq!(design.ship_kind.as_deref(), Some("support_ship"));
        assert_eq!((design.stats.max_strength, design.stats.naval_range, design.stats.build_cost_ic), (hp, range, cost));
        assert_eq!(if class == "support_ship" { design.stats.naval_general_support } else { design.stats.naval_repair_support }, points);
        assert_eq!(catalog.design_resources(&design).unwrap().get("steel"), Some(&2));
    }
}
