use aoww_core::intelligence::{load, upgrade_native_levels};
use aoww_core::pdx;

#[test]
fn agency_upgrade_native_loader_keeps_level_order_constants_and_unresolved_tokens() {
    let (root, warnings) = pdx::parse(
        "@amount = 4.9999999 upgrade = { level = { modifier = { starting_compliance = @amount fascism_acceptance = -0.000019 } } level = {} level = { modifier = { starting_compliance = unresolved } } }",
    );
    assert!(warnings.is_empty());
    let levels =
        upgrade_native_levels(root.get_block("upgrade").unwrap(), &aoww_core::modifiers::FixedModifiers::constants_from_block(&root));
    assert_eq!(levels.len(), 3);
    assert_eq!(levels[0].get("starting_compliance"), Some(Some(499_999)));
    assert_eq!(levels[0].get("fascism_acceptance"), Some(Some(-1)));
    assert_eq!(levels[1].get("starting_compliance"), None);
    assert_eq!(levels[2].get("starting_compliance"), Some(None));
}

#[test]
fn agency_upgrade_native_loader_does_not_reconstruct_original_digits_from_legacy_float() {
    let (root, _) =
        pdx::parse("level = { modifier = { starting_compliance = 4.9999999 } } level = { modifier = { starting_compliance = @missing } }");
    let levels = upgrade_native_levels(&root, &Default::default());
    assert_eq!("4.9999999".parse::<f32>().unwrap(), 5.0);
    assert_eq!(levels[0].get("starting_compliance"), Some(Some(499_999)));
    assert_eq!(levels[1].get("starting_compliance"), Some(None));
}

#[test]
fn agency_upgrade_native_file_loader_preserves_static_and_level_original_constants() {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let temp = std::env::temp_dir().canonicalize().unwrap();
    let dir = temp.join(format!("aoww-native-upgrades-{}-{unique}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    std::fs::create_dir_all(dir.join("common/modifiers")).unwrap();
    std::fs::create_dir_all(dir.join("common/intelligence_agency_upgrades")).unwrap();
    std::fs::write(
        dir.join("common/modifiers/00_static_modifiers.txt"),
        "@raw = 4.9999999 @raw = 9 attache_sent = { starting_compliance = @raw } unresolved = { starting_compliance = @missing }",
    )
    .unwrap();
    std::fs::write(
        dir.join("common/intelligence_agency_upgrades/01.txt"),
        "@raw = 2.000019 branch = { first = { level = { modifier = { starting_compliance = @raw } } } }",
    )
    .unwrap();
    std::fs::write(
        dir.join("common/intelligence_agency_upgrades/02.txt"),
        "branch = { second = { level = { modifier = { starting_compliance = @raw } } } }",
    )
    .unwrap();
    let data = load(&dir).unwrap();
    assert_eq!(dir.canonicalize().unwrap().parent(), Some(temp.as_path()));
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(data.static_native_modifiers["attache_sent"].get("starting_compliance"), Some(Some(499_999)));
    assert_eq!(data.static_native_modifiers["unresolved"].get("starting_compliance"), Some(None));
    assert!(data.static_modifier_scripts.contains_key("attache_sent"));
    let registry = aoww_core::modifiers::numeric::Registry::default();
    let source = aoww_core::modifiers::numeric::Source::parse(
        &data.static_modifier_scripts["attache_sent"],
        &data.static_modifier_constants["attache_sent"],
        &registry,
        aoww_core::modifiers::numeric::Context::NumericOnly,
    )
    .unwrap();
    let aoww_core::modifiers::numeric::Lookup::Registered(descriptor) = registry.lookup("starting_compliance") else {
        panic!("fixed native input")
    };
    assert_eq!(source.rows.raw(descriptor.id), Some(499_999), "complete numeric payload retains the original file token");
    assert_eq!(data.upgrades.iter().map(|upgrade| upgrade.id.as_str()).collect::<Vec<_>>(), ["first", "second"]);
    assert_eq!(data.upgrades[0].level_native_modifiers[0].get("starting_compliance"), Some(Some(200_001)));
    assert_eq!(data.upgrades[1].level_native_modifiers[0].get("starting_compliance"), Some(None));
}
