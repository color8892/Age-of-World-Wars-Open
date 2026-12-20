use super::*;
use std::sync::atomic::{AtomicU32, Ordering};

const MODELS: &str = r#"equipments={
     artillery_equipment={is_archetype=yes year=1936 build_cost_ic=3 soft_attack=10 resources={steel=1}}
     artillery_equipment_1={archetype=artillery_equipment year=1939 build_cost_ic=4 soft_attack=20}
     forbidden={is_archetype=yes can_license=no year=1936 build_cost_ic=20}
     forbidden_1={archetype=forbidden year=1940}
    }"#;
fn source_dir(text: &str) -> std::path::PathBuf {
    static SERIAL: AtomicU32 = AtomicU32::new(0);
    let temp = std::env::temp_dir();
    let root = temp.join(format!("aoww-license-{}-{}", std::process::id(), SERIAL.fetch_add(1, Ordering::Relaxed)));
    assert!(root.starts_with(&temp));
    std::fs::create_dir_all(root.join("common/units/equipment/upgrades")).unwrap();
    std::fs::write(root.join("common/units/equipment/models.txt"), text).unwrap();
    root
}
#[test]
fn license_source_catalog_inheritance_and_malformed_costs() {
    let root = source_dir(MODELS);
    let catalog = LicenseCatalog::load(&root).unwrap();
    assert!(catalog.can_license("artillery_equipment_1"));
    assert!(!catalog.can_license("artillery_equipment"));
    assert!(!catalog.can_license("forbidden_1"));
    assert!(!catalog.can_license("missing"));
    std::fs::write(
        root.join("common/units/equipment/upgrades/u.txt"),
        "upgrades={engine={linear_cost={cost_by_level_for_licensed_equipment=5}}}",
    )
    .unwrap();
    assert_eq!(LicenseCatalog::load(&root).unwrap().licensed_upgrade_costs["engine"], 500);
    for value in ["nan", "-1", "999999999999999999999"] {
        std::fs::write(
            root.join("common/units/equipment/upgrades/u.txt"),
            format!("upgrades={{engine={{linear_cost={{cost_by_level_for_licensed_equipment={value}}}}}}}"),
        )
        .unwrap();
        assert!(LicenseCatalog::load(&root).is_err());
    }
    std::fs::remove_file(root.join("common/units/equipment/upgrades/u.txt")).unwrap();
    for text in ["equipments={a={can_license=maybe}}", "equipments={a={parent=b} b={parent=a}}", "equipments={a={year=nan}}"] {
        std::fs::write(root.join("common/units/equipment/models.txt"), text).unwrap();
        assert!(LicenseCatalog::load(&root).is_err());
    }
    std::fs::remove_dir_all(root).unwrap();
}
