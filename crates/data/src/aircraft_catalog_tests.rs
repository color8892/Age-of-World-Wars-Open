use super::*;
use std::collections::BTreeSet;

/// A scratch folder that is removed when the test is done with it.
pub(super) struct Scratch(std::path::PathBuf);

impl std::ops::Deref for Scratch {
    type Target = std::path::Path;
    fn deref(&self) -> &std::path::Path {
        &self.0
    }
}

impl AsRef<std::path::Path> for Scratch {
    fn as_ref(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(super) fn fixture_dir(name: &str, files: &[(&str, &str)]) -> Scratch {
    let root = std::env::temp_dir().join(format!("aoww_glm4_aircraft_catalog_{name}_{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    for (rel, body) in files {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, body).unwrap();
    }
    Scratch(root)
}

/// 涵蓋：正常載入、常數、繼承、顯式 0、缺欄位、slot 三態、default 兩態。
/// @常數依計畫放在檔案頂層。
const PLANES: &str = r#"@base_speed = 400
equipments = {
    limit = { has_dlc = "Fixture DLC" }
    arche = {
        is_archetype = yes
        type = fighter
        year = 1933
        air_defence = 4
        air_agility = 30
        fuel_consumption = 0.05
        build_cost_ic = 4
        maximum_speed = @base_speed
        module_slots = {
            w = { required = yes allowed_module_categories = { fighter_weapon } }
            e = { required = yes allowed_module_categories = { plane_engine_type } }
            x = { required = no allowed_module_categories = { fighter_weapon recon_camera } }
        }
        default_modules = { w = empty e = eng1 }
    }
    v0 = {
        archetype = arche
        module_slots = inherit
        air_attack = 0
        maximum_speed = @base_speed
    }
    v1 = {
        archetype = arche
        parent = v0
        year = 1936
        air_defence = 9
        maximum_speed = 425
    }
    ghost_parent = { parent = missing_def year = 1900 }
    cyc_a = { parent = cyc_b }
    cyc_b = { parent = cyc_a }
    inherit_only = { module_slots = inherit }
    dup = { air_defence = 1 }
    dup = { air_defence = 2 }
}"#;

/// 固定型號所在的第二個來源檔（對照原版 x_plane_airframes.txt 的角色）。
const X_PLANES: &str = r#"equipments = {
    fighter_equipment_example = { type = fighter year = 1933 air_attack = 18 air_defence = 10 air_agility = 50 maximum_speed = 500 }
}"#;

const MODULES: &str = r#"@bad = not_a_number
equipment_modules = {
    limit = { has_dlc = "Fixture DLC" }
    eng1 = { category = plane_engine_type add_stats = { thrust = 10 build_cost_ic = 12 } }
    gun1 = { category = fighter_weapon add_stats = { air_attack = 5 air_agility = -2 } }
    gun2 = {
        category = fighter_weapon
        parent = gun1
        add_stats = { air_attack = 12 }
        multiply_stats = { air_agility = 0.5 }
    }
    wacky = { category = fighter_weapon add_stats = { air_attack = inf } }
    nanmod = { category = fighter_weapon add_stats = { air_defence = nan } }
    wtmod = { category = plane_engine_type add_stats = { thrust = 5 weight = 3 } }
    catless = { add_stats = { air_attack = 9 } }
    abbr_module = { category = fighter_weapon abbreviation = "abt" add_stats = { air_attack = 1 } }
    unknown_stat_user = { category = fighter_weapon add_stats = { uses_bad_const = @missing_const } }
    dlc_gated = { category = fighter_weapon has_dlc = "Fixture DLC" add_stats = { air_attack = 1 } }
}"#;

fn fixture(name: &str) -> Scratch {
    fixture_dir(
        name,
        &[
            ("common/units/equipment/plane_airframes.txt", PLANES),
            ("common/units/equipment/x_plane_airframes.txt", X_PLANES),
            ("common/units/equipment/modules/00_plane_modules.txt", MODULES),
        ],
    )
}

fn fit(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs.iter().map(|(s, m)| (s.to_string(), m.to_string())).collect()
}

fn approx(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn aircraft_catalog_loads_fixture_and_records_sources_and_gates() {
    let dir = fixture("load");
    let cat = AircraftCatalog::load(&dir).expect("載入應成功");
    assert_eq!(cat.schema_version, 1);
    for id in ["arche", "v0", "v1"] {
        assert!(cat.airframes.contains_key(id), "{id} 應在目錄");
    }
    assert!(cat.modules.contains_key("eng1"));
    // 三個來源檔排序記錄；SHA256 為 64 位十六進位。
    let paths: Vec<_> = cat.source_files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        paths,
        vec![
            "common/units/equipment/modules/00_plane_modules.txt",
            "common/units/equipment/plane_airframes.txt",
            "common/units/equipment/x_plane_airframes.txt",
        ]
    );
    assert!(cat.source_files.iter().all(|f| f.sha256.len() == 64));
    // 頂層 limit 閘門保留為 owned Script（兩檔各一）。
    assert_eq!(cat.file_gates.len(), 2);
    let gate = cat.file_gates.iter().find(|g| g.section == "equipments").unwrap();
    assert_eq!(gate.script.get_str("has_dlc"), Some("Fixture DLC"));
    // @bad 不可解析 → bad_constant issue，不當 0。
    assert!(cat.issues.iter().any(|i| i.kind == "bad_constant" && i.detail.contains("@bad")), "{:?}", cat.issues);
    // fixture 的其餘診斷都是刻意的（unresolved 常數、重複 id）；
    // 除此之外不應有 parse warning 或未預期項。
    let unexpected: Vec<_> =
        cat.issues.iter().filter(|i| !matches!(i.kind, "bad_constant" | "unresolved_constant" | "duplicate_airframe_id")).collect();
    assert!(unexpected.is_empty(), "{unexpected:?}");
}

#[test]
fn aircraft_catalog_constants_substitute_and_unresolved_stay_raw() {
    let dir = fixture("consts");
    let cat = AircraftCatalog::load(&dir).unwrap();
    // @base_speed = 400 已替換。
    assert_eq!(cat.airframes["arche"].stats.get("maximum_speed").map(String::as_str), Some("400"));
    // @missing_const 未定義 → 模組數值保留原樣並記 unresolved_constant。
    assert_eq!(cat.modules["unknown_stat_user"].add_stats.get("uses_bad_const").map(String::as_str), Some("@missing_const"));
    assert!(cat.issues.iter().any(|i| i.kind == "unresolved_constant" && i.source.ends_with("00_plane_modules.txt")));
}

#[test]
fn aircraft_catalog_missing_field_differs_from_explicit_zero() {
    let dir = fixture("zeros");
    let cat = AircraftCatalog::load(&dir).unwrap();
    assert!(!cat.airframes["arche"].stats.contains_key("air_attack"), "缺欄位");
    assert_eq!(cat.airframes["v0"].stats.get("air_attack").map(String::as_str), Some("0"), "顯式 0");
    // 引號欄位保真。
    assert_eq!(cat.modules["abbr_module"].quoted.get("abbreviation").map(String::as_str), Some("abt"));
    // 定義層 scalar gate。
    assert_eq!(cat.modules["dlc_gated"].scalar_gates.get("has_dlc").map(String::as_str), Some("Fixture DLC"));
}

#[test]
fn aircraft_catalog_resolves_multi_generation_inheritance_child_over_parent() {
    let dir = fixture("inherit");
    let cat = AircraftCatalog::load(&dir).unwrap();
    let r = cat.resolve_airframe("v1").unwrap();
    assert_eq!(r.chain, vec!["v1", "v0", "arche"]);
    assert!(r.sources.iter().all(|s| s == "common/units/equipment/plane_airframes.txt") && r.sources.len() == 3);
    // child-over-parent：v1 的 9 蓋過 arche 的 4；v0 的顯式 0 成為 air_attack 基數。
    assert_eq!(r.stats.get("air_attack").map(String::as_str), Some("0"));
    assert_eq!(r.stats.get("air_defence").map(String::as_str), Some("9"));
    assert_eq!(r.stat_sources.get("air_defence").map(String::as_str), Some("common/units/equipment/plane_airframes.txt"));
    // v1 自己的 year（1936），不是 arche 的 1933。
    assert_eq!(r.year, Some(1936));
    assert_eq!(r.types, vec!["fighter"]);
    // module_slots = inherit → 沿用 arche 的顯式區塊。
    match &r.module_slots {
        ResolvedSlots::Block(map) => {
            let w = &map["w"];
            assert_eq!(w.required, Some(true));
            assert_eq!(w.allowed_module_categories, vec!["fighter_weapon"]);
        }
        other => panic!("slots 應為 Block: {other:?}"),
    }
    // default_modules：鏈上第一個區塊（arche 的）。
    match &r.default_modules {
        DefaultsSpec::Block(m) => {
            assert_eq!(m.get("w").map(String::as_str), Some("empty"));
            assert_eq!(m.get("e").map(String::as_str), Some("eng1"));
        }
        other => panic!("defaults 應為 Block: {other:?}"),
    }
    assert!(r.incomplete.is_empty());
    // 模組 child-over-parent：gun2 的 air_attack 12 蓋過 gun1 的 5，agility -2 繼承。
    let g = cat.resolve_module("gun2").unwrap();
    assert_eq!(g.chain, vec!["gun2", "gun1"]);
    assert_eq!(g.category.as_deref(), Some("fighter_weapon"));
    assert_eq!(g.add_stats.get("air_attack").map(String::as_str), Some("12"));
    assert_eq!(g.add_stats.get("air_agility").map(String::as_str), Some("-2"));
    assert_eq!(g.multiply_stats.get("air_agility").map(String::as_str), Some("0.5"));
}

#[test]
fn aircraft_catalog_cycle_and_missing_parent_are_rejected() {
    let dir = fixture("chains");
    let cat = AircraftCatalog::load(&dir).unwrap();
    assert!(matches!(
        cat.resolve_airframe("cyc_a"),
        Err(ResolveError::Cycle { id, chain })
            if id == "cyc_a" && chain == vec!["cyc_a".to_string(), "cyc_b".to_string()]
    ));
    assert!(matches!(
        cat.resolve_airframe("ghost_parent"),
        Err(ResolveError::MissingParent { parent, .. }) if parent == "missing_def"
    ));
    assert!(matches!(cat.resolve_airframe("no_such_id"), Err(ResolveError::Unknown { .. })));
    assert!(matches!(cat.resolve_module("no_such_module"), Err(ResolveError::Unknown { .. })));
}

#[test]
fn aircraft_catalog_inherit_without_block_is_unresolved() {
    let dir = fixture("unresolved_slots");
    let cat = AircraftCatalog::load(&dir).unwrap();
    let r = cat.resolve_airframe("inherit_only").unwrap();
    assert!(matches!(r.module_slots, ResolvedSlots::Unresolved { .. }));
    assert!(r.incomplete.iter().any(|s| s.contains("module_slots = inherit")));
    let check = cat.validate_fit("inherit_only", &BTreeMap::new());
    assert!(!check.ok, "unresolved slots cannot be declared a valid fit");
    assert!(!check.unresolved.is_empty());
    assert!(cat.preview("inherit_only", &BTreeMap::new()).is_err());
}

#[test]
fn aircraft_catalog_default_cannot_reference_nonexistent_slot() {
    let dir = fixture("orphan_default");
    let mut cat = AircraftCatalog::load(&dir).unwrap();
    let id = "small_plane_airframe_1";
    // Use any fixture frame with an explicit slot block, preserving the parser fixture.
    let id = if cat.airframes.contains_key(id) {
        id.to_string()
    } else {
        cat.airframes
            .iter()
            .find(|(_, d)| matches!(d.module_slots, SlotsSpec::Block(_)))
            .map(|(id, _)| id.clone())
            .expect("fixture has slots")
    };
    cat.airframes.get_mut(&id).unwrap().default_modules =
        DefaultsSpec::Block(BTreeMap::from([("does_not_exist".into(), "engine_1_1x".into())]));
    let check = cat.validate_fit(&id, &BTreeMap::new());
    assert!(!check.ok);
    assert!(check.errors.iter().any(|e| matches!(e, FitError::UnknownSlot { slot } if slot == "does_not_exist")));
    assert!(cat.preview(&id, &BTreeMap::new()).is_err());
}

#[test]
fn aircraft_catalog_duplicate_id_is_diagnostic_and_dropped() {
    let dir = fixture("dupes");
    let cat = AircraftCatalog::load(&dir).unwrap();
    assert!(!cat.airframes.contains_key("dup"), "重複 id 全部剔除，不猜覆蓋順序");
    let issue = cat.issues.iter().find(|i| i.kind == "duplicate_airframe_id").expect("應有重複 id 診斷");
    assert!(issue.detail.contains("dup"));
    assert!(matches!(cat.resolve_airframe("dup"), Err(ResolveError::Unknown { .. })));
}

#[test]
fn aircraft_catalog_duplicate_archetypes_recorded_separately() {
    let dir = fixture_dir(
        "duparch",
        &[
            (
                "common/units/equipment/plane_airframes.txt",
                r#"equipments = {
                small_plane_airframe = { is_archetype = yes type = fighter module_slots = { w = { allowed_module_categories = { fighter_weapon } } } }
            }"#,
            ),
            (
                "common/units/equipment/x_plane_airframes.txt",
                r#"duplicate_archetypes = {
                small_plane_cas_airframe = {
                    archetype = small_plane_airframe
                    type = cas
                    picture = archetype_CAS_equipment
                    variant_name = { small_plane_cas_airframe_1 = CAS_equipment_1 }
                }
            }
            equipments = {
                small_plane_cas_airframe_1 = { archetype = small_plane_cas_airframe year = 1936 }
            }"#,
            ),
            ("common/units/equipment/modules/00_plane_modules.txt", "equipment_modules = { eng1 = { category = plane_engine_type } }"),
        ],
    );
    let cat = AircraftCatalog::load(&dir).unwrap();
    assert_eq!(cat.airframes.len(), 3, "two explicit definitions plus the materialized duplicate root");
    assert_eq!(cat.resolve_airframe("small_plane_cas_airframe_1").unwrap().types, vec!["cas"]);
    let dup = &cat.duplicate_archetypes["small_plane_cas_airframe"];
    assert_eq!(dup.archetype.as_deref(), Some("small_plane_airframe"));
    assert_eq!(dup.types, vec!["cas"]);
    assert_eq!(dup.source, "common/units/equipment/x_plane_airframes.txt");
    assert!(dup.raw_blocks.iter().any(|s| s.name == "variant_name"), "variant_name 區塊原樣保留");
}

#[test]
fn aircraft_catalog_slot_fields_and_definition_gates_are_preserved() {
    let dir = fixture_dir(
        "slots",
        &[
            (
                "common/units/equipment/plane_airframes.txt",
                r#"equipments = {
                af = {
                    type = { fighter interceptor }
                    module_slots = {
                        w = { required = yes allowed_module_categories = { fighter_weapon } limit = { has_dlc = "Slot DLC" } custom_field = 7 }
                    }
                    allow = { has_dlc = "Def DLC" }
                    can_be_produced = { NOT = { has_idea = X } }
                }
            }"#,
            ),
            ("common/units/equipment/x_plane_airframes.txt", X_PLANES),
            ("common/units/equipment/modules/00_plane_modules.txt", "equipment_modules = { eng1 = { category = plane_engine_type } }"),
        ],
    );
    let cat = AircraftCatalog::load(&dir).unwrap();
    let af = &cat.airframes["af"];
    assert_eq!(af.types, vec!["fighter", "interceptor"], "type 裸值列表全保留");
    match &af.module_slots {
        SlotsSpec::Block(map) => {
            let w = &map["w"];
            assert_eq!(w.required, Some(true));
            assert_eq!(w.allowed_module_categories, vec!["fighter_weapon"]);
            assert_eq!(w.unknown_scalars.get("custom_field").map(String::as_str), Some("7"));
            assert_eq!(w.gates[0].script.get_str("has_dlc"), Some("Slot DLC"));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(af.gates[0].name, "allow");
    assert_eq!(af.gates[0].script.get_str("has_dlc"), Some("Def DLC"));
    assert!(af.restrictions.iter().any(|s| s.name == "can_be_produced"), "非數值限制腳本原樣保留");
}

#[test]
fn aircraft_catalog_validate_fit_reports_typed_errors() {
    let dir = fixture("validate");
    let cat = AircraftCatalog::load(&dir).unwrap();
    let check = cat.validate_fit("no_such", &fit(&[]));
    assert!(!check.ok);
    assert_eq!(check.errors[0], FitError::UnknownAirframe("no_such".into()));

    let check = cat.validate_fit("v1", &fit(&[("nope", "gun1")]));
    assert!(check.errors.contains(&FitError::UnknownSlot { slot: "nope".into() }));

    let check = cat.validate_fit("v1", &fit(&[("w", "no_mod")]));
    assert_eq!(check.errors[0], FitError::UnknownModule { slot: "w".into(), module: "no_mod".into(), via_default: false });

    // category 取自資料：engine 裝武器槽 → 不相容。
    let check = cat.validate_fit("v1", &fit(&[("w", "eng1")]));
    assert!(matches!(
        &check.errors[0],
        FitError::CategoryMismatch { module_category, allowed, .. }
            if module_category.as_deref() == Some("plane_engine_type")
                && allowed == &vec!["fighter_weapon".to_string()]
    ));
    // 無 category 的模組無法確認相容 → 一律 mismatch，不猜。
    let check = cat.validate_fit("v1", &fit(&[("x", "catless")]));
    assert!(matches!(&check.errors[0], FitError::CategoryMismatch { module_category: None, .. }));
    // slots unresolved 時無法驗證顯式輸入。
    let check = cat.validate_fit("inherit_only", &fit(&[("w", "gun1")]));
    assert!(matches!(&check.errors[0], FitError::SlotsUnresolved { .. }));
}

#[test]
fn aircraft_catalog_validate_fit_required_default_and_empty_semantics() {
    let dir = fixture("required");
    let cat = AircraftCatalog::load(&dir).unwrap();
    // 全空：w 缺（default 是 empty），e 沿用 default eng1。
    let check = cat.validate_fit("v1", &fit(&[]));
    assert!(!check.ok);
    assert!(check.errors.contains(&FitError::RequiredSlotNotFilled { slot: "w".into(), detail: "default 為 empty".into() }));
    assert!(check.notes.iter().any(|n| n.contains("e 沿用 default 模組 eng1")));
    // 顯式 empty 的 required 槽是獨立錯誤。
    let check = cat.validate_fit("v1", &fit(&[("w", "empty")]));
    assert!(check.errors.contains(&FitError::RequiredSlotExplicitlyEmpty { slot: "w".into() }));
    // 正確填滿 → ok；gates 恆未評估。
    let check = cat.validate_fit("v1", &fit(&[("w", "gun1"), ("e", "eng1")]));
    assert!(check.ok, "{:?}", check.errors);
    assert!(check.gates_not_evaluated);
}

#[test]
fn aircraft_catalog_preview_add_multiply_hand_computed() {
    let dir = fixture("preview");
    let cat = AircraftCatalog::load(&dir).unwrap();
    // gun2 裝 w 與 x 兩個槽位 → 計兩次；e 用 eng1。
    let p = cat.preview("v1", &fit(&[("w", "gun2"), ("e", "eng1"), ("x", "gun2")])).unwrap();
    assert_eq!(p.fitted, vec![("e".into(), "eng1".into()), ("w".into(), "gun2".into()), ("x".into(), "gun2".into())]);
    // air_attack：(0 + 12 + 12) × 1 = 24（v0 的顯式 0 是基數）。
    assert!(approx(p.totals["air_attack"], 24.0 * crate::defines::AIR_ATTACK_FACTOR));
    // air_agility：(30 + (-2)×2) × (1 + 0.5×2) = 26 × 2 = 52；負加法不 clamp。
    assert!(approx(p.totals["air_agility"], 52.0));
    assert!(approx(p.raw["air_agility"].multiply, 1.0));
    // air_defence：基數 9 無模組。
    assert!(approx(p.totals["air_defence"], 9.0));
    assert_eq!(p.raw["air_defence"].base, Some(9.0));
    // maximum_speed：v1 顯式 425（蓋過 @base_speed 替換出的 400）。
    assert!(approx(p.totals["maximum_speed"], 425.0));
    // build_cost_ic：4（arche）+ 12（eng1）= 16，同時是 production_cost_ic。
    assert!(approx(p.totals["build_cost_ic"], 16.0));
    assert_eq!(p.production_cost_ic, Some(16.0));
    // fuel_consumption：arche 的 0.05。
    assert!(approx(p.totals["fuel_consumption"], 0.05));
    // thrust／weight 不在 totals，列入 incomplete。
    assert!(!p.totals.contains_key("thrust") && !p.totals.contains_key("weight"));
    assert!(p.incomplete_features.iter().any(|f| f.starts_with("thrust")));
    assert!(p.incomplete_features.iter().any(|f| f.starts_with("weight")));
    assert!(p.gates_not_evaluated);
}

#[test]
fn aircraft_catalog_preview_rejects_non_finite_values() {
    let dir = fixture("nonfinite");
    let cat = AircraftCatalog::load(&dir).unwrap();
    let err = cat.preview("v1", &fit(&[("w", "wacky"), ("e", "eng1")])).unwrap_err();
    assert!(matches!(&err, PreviewError::NonFiniteValue { key, value, .. }
        if key == "air_attack" && value == "inf"));
    let err = cat.preview("v1", &fit(&[("w", "nanmod"), ("e", "eng1")])).unwrap_err();
    assert!(matches!(&err, PreviewError::NonFiniteValue { key, .. } if key == "air_defence"));
    assert!(err.to_string().contains("非有限"));
}

#[test]
fn aircraft_catalog_preview_missing_cost_is_missing_not_free() {
    let dir = fixture_dir(
        "missing_cost",
        &[
            (
                "common/units/equipment/plane_airframes.txt",
                r#"equipments = {
                af = { type = fighter module_slots = { w = { required = no allowed_module_categories = { fighter_weapon } } } }
            }"#,
            ),
            ("common/units/equipment/x_plane_airframes.txt", X_PLANES),
            (
                "common/units/equipment/modules/00_plane_modules.txt",
                r#"equipment_modules = {
                gun1 = { category = fighter_weapon add_stats = { air_attack = 5 } }
            }"#,
            ),
        ],
    );
    let cat = AircraftCatalog::load(&dir).unwrap();
    let p = cat.preview("af", &fit(&[("w", "gun1")])).unwrap();
    assert!(approx(p.totals["air_attack"], 5.0 * crate::defines::AIR_ATTACK_FACTOR));
    assert_eq!(p.production_cost_ic, None, "沒有成本資料是 missing，不是 0／免費");
    assert!(!p.totals.contains_key("build_cost_ic"));
}

#[test]
fn aircraft_catalog_preview_unresolved_constant_is_not_zero() {
    let dir = fixture("unresolved_stat");
    let cat = AircraftCatalog::load(&dir).unwrap();
    let p = cat.preview("v1", &fit(&[("w", "unknown_stat_user"), ("e", "eng1")])).unwrap();
    assert!(!p.totals.contains_key("uses_bad_const"), "無法解析的常數不當 0");
    assert!(p.incomplete_features.iter().any(|f| f == "unresolved_constant:uses_bad_const"));
    assert!(p.diagnostics.iter().any(|d| d.contains("uses_bad_const")));
}

// -- 真實資料（缺資料必須明確失敗，不可靜默跳過） ----------------------

fn game_dir() -> Option<std::path::PathBuf> {
    crate::pdx::test_game_dir()
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn aircraft_catalog_real_data_loads_and_resolves_named_definitions() {
    let Some(dir) = game_dir() else { return };
    assert!(AircraftCatalog::real_data_available(&dir), "真實資料不存在於 {}（需要 {}）", dir.display(), AIRFRAME_FILES.join(", "));
    let cat = AircraftCatalog::load(&dir).expect("真實資料應可載入");
    assert!(
        cat.issues.iter().all(|i| i.kind != "parse_warning" && !i.kind.starts_with("duplicate")),
        "原版資料不應有 parse warning 或重複 id: {:?}",
        cat.issues
    );
    assert_eq!(cat.schema_version, 1);

    // -- small_plane_airframe_1：數值與來源對照原檔 plane_airframes.txt --
    let s1 = &cat.airframes["small_plane_airframe_1"];
    assert_eq!(s1.source, "common/units/equipment/plane_airframes.txt");
    assert_eq!(s1.year, Some(1936));
    assert_eq!(s1.parent.as_deref(), Some("small_plane_airframe_0"));
    assert_eq!(s1.archetype.as_deref(), Some("small_plane_airframe"));
    assert_eq!(s1.stats.get("maximum_speed").map(String::as_str), Some("425"));
    assert_eq!(s1.stats.get("air_defence").map(String::as_str), Some("9"));
    assert_eq!(s1.stats.get("air_agility").map(String::as_str), Some("40"));
    assert_eq!(s1.stats.get("weight").map(String::as_str), Some("4"));
    assert_eq!(s1.stats.get("build_cost_ic").map(String::as_str), Some("5"));
    match &s1.module_slots {
        SlotsSpec::Block(map) => {
            let w = &map["fixed_main_weapon_slot"];
            assert_eq!(w.required, Some(true));
            assert!(w.allowed_module_categories.contains(&"fighter_weapon".to_string()));
        }
        other => panic!("small_plane_airframe_1 應有顯式 slots: {other:?}"),
    }
    // 父代 small_plane_airframe_0 是 `module_slots = inherit`。
    assert!(matches!(cat.airframes["small_plane_airframe_0"].module_slots, SlotsSpec::Inherit));

    let r = cat.resolve_airframe("small_plane_airframe_1").unwrap();
    assert_eq!(r.chain, vec!["small_plane_airframe_1", "small_plane_airframe_0", "small_plane_airframe"]);
    assert_eq!(r.types, vec!["fighter"], "type 從原型繼承");
    match &r.module_slots {
        ResolvedSlots::Block(map) => assert!(map.contains_key("engine_type_slot")),
        other => panic!("{other:?}"),
    }

    // -- engine_1_1x：數值對照原檔 modules/00_plane_modules.txt --
    let e = &cat.modules["engine_1_1x"];
    assert_eq!(e.source, "common/units/equipment/modules/00_plane_modules.txt");
    assert_eq!(e.category.as_deref(), Some("plane_engine_type"));
    assert_eq!(e.add_stats.get("thrust").map(String::as_str), Some("11"));
    assert_eq!(e.add_stats.get("build_cost_ic").map(String::as_str), Some("12"));
    assert_eq!(e.add_stats.get("fuel_consumption").map(String::as_str), Some("0.16"));
    assert_eq!(e.quoted.get("abbreviation").map(String::as_str), Some("e11"));
    // engine_2_1x 繼承 engine_1_1x 的 category。
    let e2 = cat.resolve_module("engine_2_1x").unwrap();
    assert_eq!(e2.chain, vec!["engine_2_1x", "engine_1_1x"]);
    assert_eq!(e2.category.as_deref(), Some("plane_engine_type"));
    assert_eq!(e2.add_stats.get("thrust").map(String::as_str), Some("16"));
    assert_eq!(e2.multiply_stats.get("maximum_speed").map(String::as_str), Some("0.20"));

    // -- 頂層 DLC 閘門保留 --
    let gate = cat
        .file_gates
        .iter()
        .find(|g| g.section == "equipment_modules" && g.file.ends_with("00_plane_modules.txt"))
        .expect("00_plane_modules 的 limit 閘門應保留");
    assert_eq!(gate.script.get_str("has_dlc"), Some("By Blood Alone"));

    // -- 純預覽手算：small_plane_airframe_1 + light_mg_2x + engine_2_1x --
    let p = cat
        .preview("small_plane_airframe_1", &fit(&[("fixed_main_weapon_slot", "light_mg_2x"), ("engine_type_slot", "engine_2_1x")]))
        .unwrap();
    assert!(approx(p.totals["air_attack"], 5.0 * crate::defines::AIR_ATTACK_FACTOR), "light_mg_2x 加 5");
    assert!(approx(p.totals["air_defence"], 9.0));
    assert!(approx(p.totals["air_agility"], 40.0));
    assert!(approx(p.totals["maximum_speed"], 510.0), "425 × (1 + 0.20)");
    assert!(approx(p.totals["build_cost_ic"], 20.0), "5 + 1 + 14");
    assert_eq!(p.production_cost_ic, Some(20.0));
    assert!(approx(p.totals["fuel_consumption"], 0.21), "arche 0.05 + engine 0.16: {:?}", p.totals["fuel_consumption"]);
    assert!(!p.totals.contains_key("thrust") && !p.totals.contains_key("weight"));
    assert!(p.gates_not_evaluated);

    // -- 不硬編總數：只檢查計數自洽與來源可回溯 --
    assert!(!cat.airframes.is_empty() && !cat.modules.is_empty());
    assert_eq!(cat.source_files.len(), 3 + usize::from(dir.join(TRANSPORT_FILE).is_file()));
    let all_sources: BTreeSet<&str> =
        cat.airframes.values().map(|d| d.source.as_str()).chain(cat.modules.values().map(|d| d.source.as_str())).collect();
    let listed: BTreeSet<&str> = cat.source_files.iter().map(|f| f.path.as_str()).collect();
    assert!(all_sources.is_subset(&listed), "{all_sources:?} 不在 {listed:?} 內");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn aircraft_catalog_real_data_writes_human_summary() {
    let Some(dir) = game_dir() else { return };
    assert!(AircraftCatalog::real_data_available(&dir), "真實資料不存在於 {}", dir.display());
    let cat = AircraftCatalog::load(&dir).unwrap();
    let mut out = String::new();
    out.push_str("飛機設計器目錄 — 真實資料摘要\n");
    out.push_str(&format!("schema_version={}\n", cat.schema_version));
    out.push_str(&format!("airframes={}\n", cat.airframes.len()));
    out.push_str(&format!("modules={}\n", cat.modules.len()));
    out.push_str(&format!("duplicate_archetypes={}\n", cat.duplicate_archetypes.len()));
    out.push_str(&format!("file_gates={}\n", cat.file_gates.len()));
    out.push_str(&format!("issues={}\n", cat.issues.len()));
    for i in &cat.issues {
        out.push_str(&format!("  issue: {i}\n"));
    }
    out.push_str("source_files (path sha256):\n");
    for f in &cat.source_files {
        out.push_str(&format!("  {} {}\n", f.path, f.sha256));
    }
    out.push_str(&format!(
        "archetypes: {}\n",
        cat.airframes.values().filter(|d| d.is_archetype == Some(true)).map(|d| d.id.clone()).collect::<Vec<_>>().join(", ")
    ));
    let r = cat.resolve_airframe("small_plane_airframe_1").unwrap();
    let slots = match &r.module_slots {
        ResolvedSlots::Block(m) => format!("{} slots", m.len()),
        other => format!("{other:?}"),
    };
    out.push_str(&format!("small_plane_airframe_1 chain: {} ({slots})\n", r.chain.join(" -> ")));
    let e = cat.resolve_module("engine_2_1x").unwrap();
    out.push_str(&format!("engine_2_1x chain: {} category={:?}\n", e.chain.join(" -> "), e.category));
    out.push_str("gates_not_evaluated=true（科技／DLC／國家限制本模組不評估）\n");
    out.push_str("本報告只驗證資料目錄；World／命令接入由 Core 整合測試另行驗證。\n");
    let out_dir = std::path::Path::new("target/verification/aircraft-catalog");
    std::fs::create_dir_all(out_dir).unwrap();
    std::fs::write(out_dir.join("summary.txt"), out).unwrap();
}
