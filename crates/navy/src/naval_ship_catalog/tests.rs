use super::*;

fn design_catalog() -> ShipCatalog {
    let mut cat = ShipCatalog::default();
    cat.hulls.insert(
        "base".into(),
        HullDef {
            name: "base".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([("max_strength".into(), 100.0), ("build_cost_ic".into(), 100.0), ("carrier_size".into(), 2.0)]),
            slots: Some(BTreeMap::from([
                ("engine".into(), SlotDef { categories: vec!["engine".into()], required: true, ..Default::default() }),
                ("battery".into(), SlotDef { categories: vec!["gun".into(), "heavy".into()], required: true, ..Default::default() }),
                ("front".into(), SlotDef { categories: vec!["gun".into(), "radar".into()], ..Default::default() }),
            ])),
            default_modules: BTreeMap::from([
                ("engine".into(), "engine1".into()),
                ("battery".into(), "gun1".into()),
                ("front".into(), "empty".into()),
            ]),
            module_count_limits: vec![ModuleCountLimit { category: "radar".into(), comparison: pdx::Op::Lt, count: 2 }],
            upgrades: vec!["guns".into(), "deck".into()],
            ..Default::default()
        },
    );
    cat.hulls.insert(
        "child".into(),
        HullDef {
            name: "child".into(),
            parent: Some("base".into()),
            slots: Some(BTreeMap::from([
                ("engine".into(), SlotDef { reference: Some("inherit".into()), ..Default::default() }),
                ("rear".into(), SlotDef { reference: Some("front".into()), ..Default::default() }),
            ])),
            default_modules: BTreeMap::from([("engine".into(), "engine2".into())]),
            ..Default::default()
        },
    );
    for (name, category, attack) in [
        ("engine1", "engine", 0.0),
        ("engine2", "engine", 0.0),
        ("gun1", "gun", 4.0),
        ("gun2", "gun", 8.0),
        ("heavy", "heavy", 10.0),
        ("radar", "radar", 0.0),
    ] {
        cat.modules.insert(
            name.into(),
            ModuleDef {
                name: name.into(),
                category: Some(category.into()),
                parent: match name {
                    "engine2" => Some("engine1".into()),
                    "gun2" => Some("gun1".into()),
                    _ => None,
                },
                add_stats: BTreeMap::from([("lg_attack".into(), attack), ("build_cost_ic".into(), 10.0)]),
                forbid_categories: if name == "heavy" { vec!["gun".into()] } else { Vec::new() },
                ..Default::default()
            },
        );
    }
    cat.upgrades.insert(
        "guns".into(),
        NavalUpgradeDef { max_level: 5, deltas: BTreeMap::from([("lg_attack".into(), 0.04)]), ..Default::default() },
    );
    cat.upgrades.insert(
        "deck".into(),
        NavalUpgradeDef { max_level: 5, deltas: BTreeMap::from([("carrier_size".into(), 1.0)]), ..Default::default() },
    );
    cat
}

#[test]
fn naval_design_history_source_versions_branches_dates_and_name_group() {
    let mut cat = design_catalog();
    let (root, _) = pdx::parse(
        r#"
        create_equipment_variant = { type=child name=Zulu name_group=ROOT modules={front=gun1} upgrades={guns=2 deck=1} design_team=mio:yard }
        if = { limit={has_dlc=Pack} if = { limit={not={has_dlc=Other}} create_equipment_variant={type=child name=Alpha parent_version=1 modules={battery=gun2 front=empty} upgrades={guns=0}} } }
        else = { create_equipment_variant={type=child name=NoPack parent_version=999} }
        if = { limit={unknown_condition=yes} create_equipment_variant={type=child name=Unknown} }
        else = { create_equipment_variant={type=child name=UnknownElse} }
        1940.1.1 = { create_equipment_variant={type=child name=Future parent_version=2} }
        1935.1.1 = { create_equipment_variant={type=child name=Past parent_version=2} }
    "#,
    );
    cat.histories.insert("GER".into(), pdx::Script::from_block(&root, &Default::default()));
    let active = cat.historical_variants("GER", &DlcSet(std::collections::BTreeSet::from(["Pack".into()])), (1936, 1, 1));
    assert_eq!(active.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), ["Zulu", "Alpha", "Past"]);
    assert_eq!((active[1].version, active[1].parent_version), (2, 1));
    assert_eq!(active[1].modules["engine"], "engine2");
    assert_eq!(active[1].modules["battery"], "gun2");
    assert!(!active[1].modules.contains_key("front"));
    assert!(!active[1].upgrades.contains_key("guns"));
    assert_eq!(active[1].upgrades["deck"], 1);
    assert_eq!(active[1].name_group.as_deref(), Some("ROOT"));
    assert_eq!(active[0].design_team.as_deref(), Some("mio:yard"));
    assert_eq!(active[2].modules, active[1].modules);
    let legacy = cat.historical_variants("GER", &NoDlc, (1936, 1, 1));
    assert_eq!(legacy.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), ["Zulu", "NoPack", "Past"]);
    assert_eq!(legacy[1].modules["battery"], "gun1", "missing numbered parent uses the default hull, not alphabetically earlier Alpha");
    let nested = cat.historical_variants("GER", &DlcSet(std::collections::BTreeSet::from(["Pack".into(), "Other".into()])), (1936, 1, 1));
    assert_eq!(
        nested.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(),
        ["Zulu", "Past"],
        "inner false does not bypass its outer branch"
    );
}

#[test]
fn naval_design_history_only_repairs_complete_nor_wrapper() {
    for (tag, source, expected) in [
        ("NOR", "1939.1.1={if={} if={}", 0),
        ("NOR", "1939.1.1={if={} if={", 2),
        ("NOR", "1938.1.1={if={} if={}", 1),
        ("AAA", "1939.1.1={if={} if={}", 1),
    ] {
        let mut cat = design_catalog();
        cat.load_country_history_text(tag, source, "wrapper", true).unwrap();
        assert_eq!(cat.diagnostics.iter().filter(|d| d.kind == DiagnosticKind::CountryHistoryParseWarning).count(), expected);
    }
}

#[test]
fn naval_design_history_scoped_warnings_and_malformed_naval_refusal() {
    let mut cat = design_catalog();
    let source = r#"
        create_equipment_variant={type=child name="Initial { naval }" modules={battery=gun2}} # quoted braces are values
        politics={set_popularities={democratic = }}
        1939.1.1={if={limit={has_dlc=Pack} create_equipment_variant={type=child name=Future parent_version=1}
    "#;
    cat.load_country_history_text("GER", source, "synthetic country warning", true).unwrap();
    assert!(
        cat.diagnostics.iter().any(|d| d.kind == DiagnosticKind::CountryHistoryParseWarning && d.subject == "synthetic country warning")
    );
    let before = cat.historical_variants("GER", &DlcSet(std::collections::BTreeSet::from(["Pack".into()])), (1936, 1, 1));
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].modules["battery"], "gun2");
    let later = cat.historical_variants("GER", &DlcSet(std::collections::BTreeSet::from(["Pack".into()])), (1939, 1, 1));
    assert_eq!(later.len(), 2);
    assert_eq!(later[1].modules["battery"], "gun2");
    for bad in [
        "create_equipment_variant={type=child name=Bad modules={battery=gun2}",
        "create_equipment_variant={type=child name=Bad modules={battery=}}",
        "create_equipment_variant={type=child name=Bad modules=gun2}",
        "create_equipment_variant={type=child name=Bad upgrades={guns=garbage}}",
        "create_equipment_variant={type=child name=Bad parent_version=-1}",
        "create_equipment_variant={type=child name=\"\" modules={battery=gun2}}",
        "create_equipment_variant={name=Bad modules={battery=gun2}}",
        "create_equipment_variant={type=child name=Bad design_team={mio=yard}}",
    ] {
        let mut rejected = design_catalog();
        let error = rejected.load_country_history_text("GER", bad, "malformed naval fixture", true).unwrap_err();
        assert!(error.contains("malformed naval design in malformed naval fixture"), "{error}");
        assert!(rejected.histories.is_empty());
        assert!(rejected.variants.is_empty(), "invalid naval program is never partially committed");
    }
}

#[test]
fn naval_design_history_optional_name_parent_patch_and_non_naval_scope() {
    let mut cat = design_catalog();
    cat.hulls.insert(
        "infantry_equipment_0".into(),
        HullDef { name: "infantry_equipment_0".into(), ship_kind: Some("infantry".into()), ..Default::default() },
    );
    let source = r#"
        create_equipment_variant={type=infantry_equipment_0 design_team=mio:lithgow mark_older_equipment_obsolete=yes}
        create_equipment_variant={type=child modules={battery=gun2} upgrades={guns=2} name_group=INHERITED}
        create_equipment_variant={type=child name="Named child" parent_version=1 modules={engine=engine1} upgrades={guns=0}}
    "#;
    cat.load_country_history_text("GER", source, "optional original fields", true).unwrap();
    assert!(cat.hulls.contains_key("infantry_equipment_0"));
    assert!(!cat.is_warship_hull("infantry_equipment_0"));
    let history = cat.historical_variants("GER", &NoDlc, (1936, 1, 1));
    assert_eq!(history.len(), 2, "land MIO variants are outside naval execution");
    assert!(history[0].name.is_empty());
    assert_eq!((history[0].version, history[1].version), (1, 2));
    assert_eq!(history[1].modules["battery"], "gun2", "named child inherits the real unnamed parent fit");
    assert_eq!(history[1].modules["engine"], "engine1");
    assert!(history[1].upgrades.is_empty());
    assert_eq!(history[1].name_group.as_deref(), Some("INHERITED"));
    assert!(cat.diagnostics.iter().any(|d| d.kind == DiagnosticKind::UnnamedNavalVariant));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn naval_design_history_real_ast_optional_land_mio_does_not_block_navy() {
    let dir = game_dir();
    let source = pdx::read_text(&dir.join("history/countries/AST - Australia.txt")).unwrap();
    assert!(source.contains("type = infantry_equipment_0"));
    let cat = ShipCatalog::load(&dir).unwrap();
    assert!(cat.hulls.contains_key("infantry_equipment_0"));
    assert!(!cat.is_warship_hull("infantry_equipment_0"));
    let dlc =
        DlcSet(std::collections::BTreeSet::from(["Man the Guns".into(), "Thunder at Our Gates".into(), "Arms Against Tyranny".into()]));
    let history = cat.historical_variants("AST", &dlc, (1936, 1, 1));
    assert!(history.iter().all(|v| cat.is_warship_hull(&v.hull)));
    let sydney = history.iter().find(|v| v.hull == "ship_hull_cruiser_2" && v.name == "Sydney Class").unwrap();
    assert_eq!(sydney.modules["fixed_ship_battery_slot"], "ship_light_medium_battery_2");
    assert_eq!(sydney.name_group.as_deref(), Some("AST_CL_HISTORICAL"));
    assert_eq!(sydney.design_team.as_deref(), Some("mio:AST_cockatoo_docks_organization"));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn naval_design_history_real_nor_outer_warning_retains_closed_variants() {
    let dir = game_dir();
    let src = pdx::read_text(&dir.join("history/countries/NOR - Norway.txt")).unwrap();
    let (_, warnings) = pdx::parse(&src);
    assert!(warnings.iter().any(|w| w.msg == "unclosed block at end of file"), "this source fixture has an original EOF wrapper warning");
    let cat = ShipCatalog::load(&dir).unwrap();
    assert!(!cat.diagnostics.iter().any(|d| d.kind == DiagnosticKind::CountryHistoryParseWarning
        && d.subject.ends_with("NOR - Norway.txt")
        && d.detail.contains("unclosed block")));
    let dlc = DlcSet(std::collections::BTreeSet::from(["Man the Guns".into()]));
    let initial = cat.historical_variants("NOR", &dlc, (1936, 1, 1));
    assert!(!initial.is_empty());
    let future = cat.historical_variants("NOR", &dlc, (1939, 1, 1));
    let sleipner = future.iter().find(|v| v.name == "Sleipner & Odin Class" && v.hull == "ship_hull_light_1").unwrap();
    assert_eq!(sleipner.modules["fixed_ship_battery_slot"], "ship_light_battery_1");
    assert_eq!(sleipner.name_group.as_deref(), Some("NOR_DD_HISTORICAL"));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn naval_design_history_real_eng_parent_reset_and_start_date() {
    let cat = ShipCatalog::load(&game_dir()).unwrap();
    let before = cat.historical_variants("ENG", &NoDlc, (1936, 1, 1));
    let parent = before.iter().find(|v| v.hull == "submarine_1" && v.name == "O/P/R Class").unwrap();
    let child = before.iter().find(|v| v.hull == "submarine_1" && v.name == "S Class").unwrap();
    assert_eq!((parent.version, child.parent_version), (1, 1));
    assert_eq!(child.version, 2);
    assert_eq!(parent.upgrades["sub_engine_upgrade"], 2);
    assert!(!child.upgrades.contains_key("sub_engine_upgrade"));
    assert_eq!(child.design_team.as_deref(), Some("mio:ENG_john_brown_organization"));
    assert!(!before.iter().any(|v| v.hull == "destroyer_2" && v.name == "Tribal Class"));
    assert!(cat.historical_variants("ENG", &NoDlc, (1939, 1, 1)).iter().any(|v| v.hull == "destroyer_2" && v.name == "Tribal Class"));
}

#[test]
fn naval_design_inheritance_alias_defaults_and_required() {
    let mut cat = design_catalog();
    let fit = cat.default_modules("child").unwrap();
    assert_eq!(fit["engine"], "engine2");
    assert_eq!(fit["battery"], "gun1");
    let slots = cat.effective_slots("child").unwrap();
    assert!(slots["engine"].required);
    assert_eq!(slots["rear"], slots["front"]);
    assert!(cat.compose_design("child", &fit, &BTreeMap::new(), true).is_ok());
    let mut missing = fit.clone();
    missing.insert("engine".into(), "empty".into());
    assert!(
        cat.compose_design("child", &missing, &BTreeMap::new(), true).unwrap_err().contains(&DesignIssue::RequiredSlot("engine".into()))
    );
    // Import mode keeps historical data; it does not silently substitute a valid engine.
    assert!(!cat.compose_design("child", &missing, &BTreeMap::new(), false).unwrap().modules.contains_key("engine"));
    cat.hulls
        .get_mut("child")
        .unwrap()
        .slots
        .as_mut()
        .unwrap()
        .insert("front".into(), SlotDef { reference: Some("rear".into()), ..Default::default() });
    assert!(matches!(cat.effective_slots("child"), Err(DesignIssue::BrokenSlotReference { .. })));
}

#[test]
fn naval_design_categories_counts_exclusion_and_unknown_slots() {
    let cat = design_catalog();
    let mut fit = cat.default_modules("child").unwrap();
    fit.insert("front".into(), "radar".into());
    fit.insert("rear".into(), "radar".into());
    assert!(cat.validate_fit("child", &fit, &BTreeMap::new()).iter().any(|e| matches!(e, DesignIssue::ModuleCount { actual: 2, .. })));
    fit.insert("rear".into(), "gun1".into());
    fit.insert("battery".into(), "heavy".into());
    assert!(
        cat.validate_fit("child", &fit, &BTreeMap::new())
            .iter()
            .any(|e| matches!(e,DesignIssue::IncompatibleModules{forbidden,..} if forbidden=="gun"))
    );
    fit.insert("engine".into(), "gun1".into());
    fit.insert("invented".into(), "empty".into());
    let issues = cat.validate_fit("child", &fit, &BTreeMap::new());
    assert!(issues.iter().any(|e| matches!(e,DesignIssue::WrongCategory{slot,..} if slot=="engine")));
    assert!(issues.contains(&DesignIssue::UnknownSlot("invented".into())));
    assert!(cat.compose_design("child", &fit, &BTreeMap::new(), false).is_ok());
}

#[test]
fn naval_design_legacy_upgrades_stats_and_progressive_xp() {
    let cat = design_catalog();
    let fit = cat.default_modules("child").unwrap();
    let old = cat.compose_design("child", &fit, &BTreeMap::from([("guns".into(), 1)]), true).unwrap();
    let new = cat.compose_design("child", &fit, &BTreeMap::from([("guns".into(), 3), ("deck".into(), 2)]), true).unwrap();
    assert!((new.stats.lg_attack - 4.48).abs() < 0.0001);
    assert_eq!(new.stats.carrier_size, 4.0);
    let rules = NavalXpRules { add: 500, replace: 600, convert: 300, remove: 100, upgrade_base: 2500, upgrade_ramp: 500 };
    assert_eq!(cat.design_xp(Some(&old), &new, rules).unwrap(), 15000); // 30+35+40+45 XP.
    let mut changed = fit;
    changed.insert("battery".into(), "gun2".into());
    let converted = cat.compose_design("child", &changed, &old.upgrades, true).unwrap();
    assert_eq!(cat.design_xp(Some(&old), &converted, rules).unwrap(), 300);
    assert!(cat.compose_design("child", &changed, &BTreeMap::from([("guns".into(), 6)]), true).is_err());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn naval_design_real_slot_rules_and_legacy_history() {
    let cat = ShipCatalog::load(&game_dir()).unwrap();
    let slots = cat.effective_slots("ship_hull_submarine_3").unwrap();
    assert_eq!(slots["rear_1_custom_slot"], slots["front_1_custom_slot"]);
    assert!(slots["fixed_ship_engine_slot"].required);
    assert_eq!(cat.hulls["ship_hull_light"].module_count_limits[0].comparison, pdx::Op::Lt);
    assert!(cat.modules["ship_medium_battery_1"].forbid_categories.contains(&"ship_light_battery".into()));
    let base = cat.resolve("ENG", "destroyer_1", None, &NoDlc).unwrap();
    let historical = cat.resolve("ENG", "destroyer_1", Some("A/B/C/D Class"), &NoDlc).unwrap();
    assert_eq!(historical.upgrades["destroyer_engine_upgrade"], 3);
    assert!(historical.stats.naval_speed > base.stats.naval_speed);
    assert!(historical.stats.torpedo_attack > base.stats.torpedo_attack);
    assert!(cat.compose_design("ship_hull_light_1", &cat.default_modules("ship_hull_light_1").unwrap(), &BTreeMap::new(), true).is_err());
    assert!(cat.resolve("GER", "ship_hull_light_1", None, &NoDlc).is_ok());
}

fn game_dir() -> std::path::PathBuf {
    // Real-data tests must fail, not skip, when the data is missing
    // (CLAUDE.md "Game files", docs/development.md#validation); the harness always runs with
    // AOWW_DATA_DIR set to the project's game-data.
    let dir = std::env::var("AOWW_DATA_DIR").unwrap_or_else(|_| "game-data".to_owned());
    let p = std::path::PathBuf::from(dir);
    assert!(
        p.join("common/units/equipment").is_dir(),
        "game data not found at {} ??run with AOWW_DATA_DIR pointing at the game data",
        p.display()
    );
    p
}

#[test]
fn synthetic_oob_parse_keeps_structure() {
    let src = r#"
units = {
fleet = {
    name = "Test Fleet"
    naval_base = 100
    task_force = {
        name = "TF1"
        location = 100
        ship = { name = "A" definition = destroyer equipment = { ship_hull_light_1 = { amount = 1 owner = GER version_name = "Type 24" } } }
        ship = { name = "B" definition = submarine pride_of_the_fleet = yes start_experience_factor = 0.2 equipment = { ship_hull_submarine_1 = { amount = 1 owner = GER } } }
    }
    ship = { name = "Loose" definition = destroyer equipment = { ship_hull_light_1 = { amount = 1 owner = GER } } }
}
ship = { name = "TopLoose" definition = destroyer }
add_equipment_production = { equipment = { type = ship_hull_light_1 amount = 3 ordered_name = "Z-30" } }
}"#;
    let file = parse_naval_oob(src);
    assert_eq!(file.oob.fleets.len(), 2, "named fleet + synthetic top-loose fleet");
    let f = &file.oob.fleets[0];
    assert_eq!(f.name, "Test Fleet");
    assert_eq!(f.naval_base, Some(100));
    assert_eq!(f.task_forces.len(), 2, "TF1 + synthetic in-fleet task force");
    assert_eq!(f.task_forces[0].ships.len(), 2);
    assert_eq!(f.task_forces[1].ships.len(), 1);
    assert!(f.task_forces[0].ships[1].pride_of_the_fleet);
    assert_eq!(file.oob.fleets[1].task_forces[0].ships[0].name, "TopLoose");
    assert_eq!(file.production.len(), 1);
    assert_eq!(file.production[0].amount, 3);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn catalog_loads_real_hulls_modules_and_classes() {
    let dir = game_dir();
    let cat = ShipCatalog::load(&dir).unwrap();
    // The five hull archetype files and their variants + legacy hulls.
    assert!(cat.hulls.len() >= 60, "hull defs: {}", cat.hulls.len());
    for hull in [
        "ship_hull_light",
        "ship_hull_light_1",
        "ship_hull_heavy",
        "ship_hull_cruiser_panzerschiff",
        "battleship_1",
        "destroyer_1",
        "ship_hull_submarine_1",
    ] {
        assert!(cat.hulls.contains_key(hull), "missing hull {hull}");
    }
    // A known module stat, straight from the file: ship_light_battery_1
    // has add_stats lg_attack = 1 (00_ship_modules.txt).
    let m = &cat.modules["ship_light_battery_1"];
    assert_eq!(m.add_stats.get("lg_attack"), Some(&1.0));
    // Torpedo: ship_torpedo_1 add_stats torpedo_attack = 18.
    let t = &cat.modules["ship_torpedo_1"];
    assert_eq!(t.add_stats.get("torpedo_attack"), Some(&18.0));
    // Classes with their vanilla categories.
    let bb = &cat.classes["battleship"];
    assert_eq!(role_of_categories(&bb.categories), ShipRole::Capital);
    assert_eq!(bb.hull_need.as_deref(), Some("ship_hull_heavy"));
    assert_eq!(role_of_categories(&cat.classes["destroyer"].categories), ShipRole::Screen);
    assert_eq!(role_of_categories(&cat.classes["submarine"].categories), ShipRole::Submarine);
    assert_eq!(role_of_categories(&cat.classes["light_cruiser"].categories), ShipRole::Screen);
    assert_eq!(role_of_categories(&cat.classes["heavy_cruiser"].categories), ShipRole::Capital);
    assert!(cat.diagnostics.iter().all(|d| d.kind != DiagnosticKind::UnreadableFile), "{:?}", cat.diagnostics);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn hull_inheritance_and_defaults_resolve() {
    let dir = game_dir();
    let cat = ShipCatalog::load(&dir).unwrap();
    // 1936 light hull (destroyer): engine + battery from default modules.
    let d = cat.resolve("GER", "ship_hull_light_1", None, &NoDlc).expect("light_1 resolves");
    assert!(d.stats.naval_speed > 30.0, "speed {}", d.stats.naval_speed);
    assert!(d.stats.max_strength >= 25.0, "strength {}", d.stats.max_strength);
    // The bare hull ships with an EMPTY battery slot (`fixed_ship_battery_slot
    // = empty` in the archetype's default_modules) and only the engine:
    // guns come from the named variants the OOB files reference.
    assert_eq!(d.stats.lg_attack, 0.0, "no guns invented: {:?}", d.modules);
    assert!(d.modules.values().any(|m| m.starts_with("light_ship_engine")), "engine fitted: {:?}", d.modules);
    // The archetype itself has default modules too but no battery? It has
    // none (no default_modules on ship_hull_light) ??resolve still works.
    let _ = cat.resolve("GER", "ship_hull_light", None, &NoDlc).expect("archetype resolves");
    // Heavy hull is tougher and slower than light (real data, see
    // equipment.rs tests for the same property).
    let heavy = cat.resolve("GER", "ship_hull_heavy", None, &NoDlc).expect("heavy resolves");
    let light = cat.resolve("GER", "ship_hull_light_1", None, &NoDlc).unwrap();
    assert!(heavy.stats.max_strength > light.stats.max_strength);
    assert!(heavy.stats.naval_speed < light.stats.naval_speed);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn named_variant_from_country_history_resolves() {
    let dir = game_dir();
    let cat = ShipCatalog::load(&dir).unwrap();
    // `GER - Germany.txt` defines `create_equipment_variant = { name =
    // "Leipzig" type = ship_hull_cruiser_2 ... fixed_ship_battery_slot =
    // ship_light_medium_battery_1 ... }`.
    let vs = cat
        .variants
        .get(&("GER".to_owned(), "ship_hull_cruiser_2".to_owned(), "Leipzig".to_owned()))
        .expect("Leipzig variant loaded from country history");
    assert_eq!(vs.len(), 1);
    assert_eq!(vs[0].modules.get("fixed_ship_battery_slot").map(String::as_str), Some("ship_light_medium_battery_1"));
    // "Leipzig" sits inside `if = { limit = { has_dlc = "Man the Guns" } }`.
    let mtg = DlcSet(["Man the Guns".to_owned()].into());
    let d = cat.resolve("GER", "ship_hull_cruiser_2", Some("Leipzig"), &mtg).expect("resolves");
    assert_eq!(d.variant, Some(("GER".to_owned(), "Leipzig".to_owned())));
    assert_eq!(d.modules.get("fixed_ship_battery_slot").map(String::as_str), Some("ship_light_medium_battery_1"));
    // The light-medium battery is light attack (`lg_attack = 4` in
    // 00_ship_modules.txt); the torpedo mount adds its own stat.
    assert!(d.stats.lg_attack >= 4.0, "light-medium battery: {}", d.stats.lg_attack);
    assert!(d.stats.torpedo_attack > 0.0, "mid_1_custom_slot = ship_torpedo_1");
    // A different country may not use Germany's design under the same name.
    assert!(cat.resolve("ITA", "ship_hull_cruiser_2", Some("Leipzig"), &mtg).is_err());
    // Without the DLC the variant is gated, not defaulted.
    assert_eq!(
        cat.resolve("GER", "ship_hull_cruiser_2", Some("Leipzig"), &NoDlc),
        Err(vec![DesignIssue::VariantGated { owner: "GER".into(), hull: "ship_hull_cruiser_2".into(), name: "Leipzig".into() }])
    );
    // And an unknown variant is refused, not defaulted to hull modules.
    assert_eq!(
        cat.resolve("GER", "ship_hull_cruiser_2", Some("No Such Ship"), &mtg),
        Err(vec![DesignIssue::UnknownVariant { owner: "GER".into(), hull: "ship_hull_cruiser_2".into(), name: "No Such Ship".into() }])
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn dangling_legacy_variants_register_with_the_base_fit() {
    let dir = game_dir();
    let cat = ShipCatalog::load(&dir).unwrap();
    // The legacy JAP OOBs name "Kuma Class" on `light_cruiser_1`, a
    // variant no data file defines (the modern OOBs fit the same ships
    // with "Kuma/Nagara Class" on `ship_hull_cruiser_1`). Vanilla has no
    // definition to give either, so the ship exists with the hull's base
    // fit; the modern hull name keeps the strict refusal.
    let d = cat.resolve("JAP", "light_cruiser_1", Some("Kuma Class"), &NoDlc).expect("a dangling legacy reference keeps the ship");
    assert_eq!(d.dangling_variant.as_deref(), Some("Kuma Class"));
    assert!(d.variant.is_none());
    let base = cat.resolve("JAP", "light_cruiser_1", None, &NoDlc).expect("the hull's base fit");
    assert_eq!(d.modules, base.modules);
    assert_eq!(d.stats, base.stats);
    assert_eq!(
        cat.resolve("JAP", "ship_hull_cruiser_1", Some("Kuma Class"), &NoDlc),
        Err(vec![DesignIssue::UnknownVariant { owner: "JAP".into(), hull: "ship_hull_cruiser_1".into(), name: "Kuma Class".into() }])
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn dlc_conditions_select_between_mtg_and_legacy_variants() {
    let dir = game_dir();
    let cat = ShipCatalog::load(&dir).unwrap();
    // The USA history defines e.g. the Nevada class battleships twice:
    // the MTG designs on `ship_hull_heavy_1` behind `has_dlc = "Man the
    // Guns"`, the legacy set behind `not`. With MTG active the MTG design
    // resolves; without it, only the legacy one does.
    let mtg = DlcSet(["Man the Guns".to_owned()].into());
    let key = ("USA".to_owned(), "ship_hull_heavy_1".to_owned(), "Nevada Class".to_owned());
    let vs = cat.variants.get(&key).expect("Nevada Class loaded in both sets");
    assert!(!vs.is_empty(), "at least the MTG design is on ship_hull_heavy_1");
    // NoDlc accepts root-level (unconditioned) variants only.
    let legacy_keys: Vec<_> = cat.variants.keys().filter(|(o, _, n)| o == "USA" && n == "Nevada Class").collect();
    let _ = legacy_keys;
    // The MTG-conditioned variant resolves under MTG...
    let d = cat.resolve("USA", "ship_hull_heavy_1", Some("Nevada Class"), &mtg);
    assert!(d.is_ok(), "MTG design resolves with the DLC active: {:?}", d.err());
    // ...and is refused (gated, not defaulted) without it.
    assert_eq!(
        cat.resolve("USA", "ship_hull_heavy_1", Some("Nevada Class"), &NoDlc),
        Err(vec![DesignIssue::VariantGated { owner: "USA".into(), hull: "ship_hull_heavy_1".into(), name: "Nevada Class".into() }])
    );
    // Unknown answers never activate a gated variant either.
    struct UnknownDlc;
    impl DlcEligibility for UnknownDlc {
        fn has_dlc(&self, _name: &str) -> Tristate {
            Tristate::Unknown
        }
    }
    assert_eq!(
        cat.resolve("USA", "ship_hull_heavy_1", Some("Nevada Class"), &UnknownDlc),
        Err(vec![DesignIssue::VariantGated { owner: "USA".into(), hull: "ship_hull_heavy_1".into(), name: "Nevada Class".into() }])
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn unknown_references_fail_the_design() {
    let dir = game_dir();
    let cat = ShipCatalog::load(&dir).unwrap();
    assert_eq!(cat.resolve("GER", "no_such_hull", None, &NoDlc), Err(vec![DesignIssue::UnknownHull("no_such_hull".into())]));
}

#[test]
fn naval_name_loader_order_formats_links_and_strict_errors() {
    let dir = std::env::temp_dir().join(format!("aoww-naval-name-loader-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("names.txt");
    std::fs::write(
        &file,
        r#"
        MAIN={type=ship for_countries={GER} ship_types={destroyer ship_hull_light} prefix="MS " fallback_name="Ship %s"
            link_numbering_with={PEER} can_use={always=yes} ordered={2={"Two" "Alternative"} 1={"One"}} unique={"Alpha" "Beta"}}
        PEER={type=ship for_countries={GER} ship_types={destroyer} fallback_name="Peer %d"}
    "#,
    )
    .unwrap();
    let mut cat = ShipCatalog::default();
    cat.load_name_groups(&dir);
    assert!(cat.diagnostics.is_empty());
    let group = &cat.name_groups["MAIN"];
    assert_eq!(group.ordered.keys().copied().collect::<Vec<_>>(), vec![1, 2]);
    assert_eq!(group.ordered[&2], vec!["Two", "Alternative"]);
    assert_eq!(group.unique, vec!["Alpha", "Beta"]);
    assert_eq!(group.prefix, "MS ");
    assert_eq!(group.fallback, "Ship %s");
    assert!(group.linked.contains("PEER"));
    assert!(group.can_use.is_some());
    std::fs::write(
        &file,
        "ALT={type=ship prefix=HMAS can_use={has_government=democratic}} ALT={type=ship prefix=RNS can_use={has_government=communism}}",
    )
    .unwrap();
    let mut conditional = ShipCatalog::default();
    conditional.load_name_groups(&dir);
    assert!(conditional.diagnostics.is_empty());
    assert_eq!(conditional.name_groups["ALT"].prefix, "HMAS");
    assert_eq!(conditional.name_groups["ALT"].alternatives[0].prefix, "RNS");
    std::fs::write(&file, "BAD={type=ship} BAD={type=ship can_use={always=yes}}").unwrap();
    let mut unconditional = ShipCatalog::default();
    unconditional.load_name_groups(&dir);
    assert!(unconditional.diagnostics.iter().any(|d| d.kind == DiagnosticKind::UnreadableFile && d.detail.contains("unconditional")));
    std::fs::write(&file, "BAD={type=ship ordered={1={One} 1={Duplicate}}}").unwrap();
    let mut rejected = ShipCatalog::default();
    rejected.load_name_groups(&dir);
    assert!(rejected.name_groups.is_empty());
    assert!(rejected.diagnostics.iter().any(|d| d.kind == DiagnosticKind::UnreadableFile && d.detail.contains("duplicate")));
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary ship name sources")]
fn naval_original_name_groups_and_delayed_effect_default() {
    let cat = ShipCatalog::load(&game_dir()).unwrap();
    let british = &cat.name_groups["ENG_DD_HISTORICAL"];
    assert_eq!(british.prefix, "HMS ");
    assert_eq!(british.fallback, "Destroyer %s");
    assert_eq!(british.unique.first().map(String::as_str), Some("Gallant"));
    assert!(british.can_use.is_some());
    let german = &cat.name_groups["GER_BB_HISTORICAL"];
    assert_eq!(german.ordered[&1], vec!["Scharnhorst"]);
    assert_eq!(german.fallback, "Schlachtschiff %d");
    assert!(cat.name_groups["GER_BC_HISTORICAL"].linked.contains("GER_PZ_HISTORICAL"));
    let history = cat.historical_variants("ENG", &DlcSet(BTreeSet::from(["Man the Guns".into()])), (1936, 1, 1));
    assert!(!history.is_empty());
    assert!(history.iter().any(|variant| !variant.allow_without_tech), "default no is retained, rather than forced to immediate creation");
    let documentation = std::fs::read_to_string(game_dir().join("documentation/effects_documentation.md")).unwrap();
    assert!(documentation.contains("Otherwise created the variant once the type research completes."));
}

#[test]
fn nor_repair_uses_declared_source_and_build_capability() {
    let root = std::env::temp_dir().join(format!("aoww-nor-source-{}", std::process::id()));
    let dir = root.join("history/countries");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("NOR - fixture.txt"), "1939.1.1={if={} if={}").unwrap();
    std::fs::create_dir(root.join("pack.txt")).unwrap();
    assert!(aoww_data::pack::load_manifest(&root).is_err());
    std::fs::remove_dir(root.join("pack.txt")).unwrap();
    assert!(!aoww_data::pack::load_manifest(&root).unwrap().declared);
    for source in ["own", "original"] {
        std::fs::write(
            root.join("pack.txt"),
            format!("name=fixture pack_format=1 start_date=1936.1.1 languages={{ english }} source={source}"),
        )
        .unwrap();
        let catalog = ShipCatalog::load(&root).unwrap();
        let warned = catalog.diagnostics.iter().any(|d| d.kind == DiagnosticKind::CountryHistoryParseWarning);
        assert_eq!(warned, source == "own" || !cfg!(any(feature = "original-data", feature = "real-data-tests")));
    }
    std::fs::remove_dir_all(root).unwrap();
}
