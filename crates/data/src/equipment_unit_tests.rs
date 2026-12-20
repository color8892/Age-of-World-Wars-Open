use super::*;

#[test]
fn module_loader_reads_all_repeated_root_blocks_in_source_order() {
    let root = std::env::temp_dir().join(format!("aoww-equipment-module-blocks-{}", std::process::id()));
    std::fs::create_dir_all(root.join("modules")).unwrap();
    std::fs::write(root.join("equipment.txt"),"equipments = { test_archetype = { is_archetype = yes type = test build_cost_ic = 1 module_slots = { main = { allowed_module_categories = { gun } } } } test_model = { archetype = test_archetype module_slots = inherit } }").unwrap();
    std::fs::write(root.join("modules/blocks.txt"),
            "equipment_modules = { first = { category = gun add_stats = { soft_attack = 1 } } } equipment_modules = { second = { category = gun add_stats = { soft_attack = 2 } } first = { category = gun add_stats = { soft_attack = 3 } } }").unwrap();
    let data = load(&root).unwrap();
    std::fs::remove_dir_all(root).unwrap();
    assert_eq!(data.modules["first"].soft_attack, 3.0, "later blocks retain the existing overwrite rule");
    assert_eq!(data.modules["second"].soft_attack, 2.0);
    for (module, value) in [("first", 3.0), ("second", 2.0)] {
        let changes = std::collections::BTreeMap::from([("main".to_owned(), module.to_owned())]);
        let plan = data.resolve_design("test_model", None, &changes, &Default::default()).unwrap();
        assert!(plan.complete);
        assert_eq!(plan.stats["soft_attack"], value, "named designs retain both blocks and exact later overwrite values");
    }
}
