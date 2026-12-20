use super::*;
use crate::aircraft_catalog::{AirframeDef, DefaultsSpec, ModuleDef, SlotsSpec};

/// fixture 模組：gun1/gun2 同分類不同成本、engine1/engine2 分屬兩個引擎
/// 分類、radar1 特殊分類、naval1 不相容分類、nocat 無 category。
fn fixture_catalog() -> AircraftCatalog {
    let mut cat = AircraftCatalog::default();
    let mut gun1 = module_def("gun1", Some("fighter_weapon"));
    gun1.add_stats.insert("air_attack".into(), "5".into());
    gun1.add_stats.insert("build_cost_ic".into(), "5".into());
    let mut gun2 = module_def("gun2", Some("fighter_weapon"));
    gun2.add_stats.insert("air_attack".into(), "9".into());
    gun2.add_stats.insert("build_cost_ic".into(), "8".into());
    let mut engine1 = module_def("engine1", Some("plane_engine_type"));
    engine1.add_stats.insert("build_cost_ic".into(), "10".into());
    let mut engine2 = module_def("engine2", Some("twin_plane_engine_type"));
    engine2.add_stats.insert("build_cost_ic".into(), "20".into());
    let mut radar1 = module_def("radar1", Some("special_category"));
    radar1.add_stats.insert("build_cost_ic".into(), "3".into());
    let mut naval1 = module_def("naval1", Some("nav_bomber_weapon"));
    naval1.add_stats.insert("build_cost_ic".into(), "6".into());
    let nocat = module_def("nocat", None);
    for m in [gun1, gun2, engine1, engine2, radar1, naval1, nocat] {
        cat.modules.insert(m.id.clone(), m);
    }

    // plane：w（必填，武器）、e（必填，兩種引擎分類都收）、
    // s（可選，特殊）、aux（可選，武器＋特殊）。
    // default：w=empty（原版慣例：required 武器槽 default 為空）、
    // e=engine1、s=radar1。
    let mut plane = airframe_def("plane");
    plane.stats.insert("build_cost_ic".into(), "4".into());
    plane.stats.insert("maximum_speed".into(), "100".into());
    plane.module_slots = SlotsSpec::Block(BTreeMap::from([
        ("w".to_string(), slot(true, &["fighter_weapon"])),
        ("e".to_string(), slot(true, &["plane_engine_type", "twin_plane_engine_type"])),
        ("s".to_string(), slot(false, &["special_category"])),
        ("aux".to_string(), slot(false, &["fighter_weapon", "special_category"])),
    ]));
    plane.default_modules = DefaultsSpec::Block(BTreeMap::from([
        ("w".to_string(), EMPTY_MODULE.to_string()),
        ("e".to_string(), "engine1".to_string()),
        ("s".to_string(), "radar1".to_string()),
    ]));
    cat.airframes.insert(plane.id.clone(), plane);

    // plane_b：e 槽只收 plane_engine_type（engine2 不相容）、s 槽同名、
    // t 可選；無 default_modules（required 未填的 Incomplete 案例）。
    let mut plane_b = airframe_def("plane_b");
    plane_b.module_slots = SlotsSpec::Block(BTreeMap::from([
        ("w".to_string(), slot(true, &["fighter_weapon"])),
        ("e".to_string(), slot(true, &["plane_engine_type"])),
        ("s".to_string(), slot(false, &["special_category"])),
        ("t".to_string(), slot(false, &["special_category"])),
    ]));
    cat.airframes.insert(plane_b.id.clone(), plane_b);

    // plane_c：所有必填槽都有非 empty default → 空配置即可完整預覽。
    let mut plane_c = airframe_def("plane_c");
    plane_c.stats.insert("build_cost_ic".into(), "4".into());
    plane_c.module_slots = SlotsSpec::Block(BTreeMap::from([
        ("w".to_string(), slot(true, &["fighter_weapon"])),
        ("e".to_string(), slot(true, &["plane_engine_type"])),
    ]));
    plane_c.default_modules =
        DefaultsSpec::Block(BTreeMap::from([("w".to_string(), "gun1".to_string()), ("e".to_string(), "engine1".to_string())]));
    cat.airframes.insert(plane_c.id.clone(), plane_c);

    // broken_inherit：module_slots = inherit 但無父定義 → 槽位未解。
    let mut broken = airframe_def("broken_inherit");
    broken.module_slots = SlotsSpec::Inherit;
    cat.airframes.insert(broken.id.clone(), broken);

    // bad_default：default 指向不存在的槽位與模組 → status 保留拒絕。
    let mut bad = airframe_def("bad_default");
    bad.module_slots = SlotsSpec::Block(BTreeMap::from([("w".to_string(), slot(true, &["fighter_weapon"]))]));
    bad.default_modules = DefaultsSpec::Block(BTreeMap::from([
        ("ghost_slot".to_string(), "gun1".to_string()),
        ("w".to_string(), "ghost_module".to_string()),
    ]));
    cat.airframes.insert(bad.id.clone(), bad);

    // arche_missing：archetype 不在目錄（機身層 incomplete 診斷）。
    let mut arche = airframe_def("arche_missing");
    arche.archetype = Some("ghost_arche".to_string());
    arche.module_slots = SlotsSpec::Block(BTreeMap::from([("w".to_string(), slot(true, &["fighter_weapon"]))]));
    cat.airframes.insert(arche.id.clone(), arche);

    // fixed_model：沒有 module_slots（固定型號）。
    cat.airframes.insert("fixed_model".to_string(), airframe_def("fixed_model"));

    // missing_parent：父定義不存在 → 繼承未解。
    let mut orphan = airframe_def("missing_parent");
    orphan.parent = Some("ghost_parent".to_string());
    cat.airframes.insert(orphan.id.clone(), orphan);

    cat
}

fn module_def(id: &str, category: Option<&str>) -> ModuleDef {
    ModuleDef {
        id: id.to_string(),
        source: "fixture/modules.txt".to_string(),
        parent: None,
        category: category.map(str::to_owned),
        add_stats: BTreeMap::new(),
        multiply_stats: BTreeMap::new(),
        stats: BTreeMap::new(),
        gates: Vec::new(),
        scalar_gates: BTreeMap::new(),
        restrictions: Vec::new(),
        quoted: BTreeMap::new(),
    }
}

fn airframe_def(id: &str) -> AirframeDef {
    AirframeDef {
        id: id.to_string(),
        source: "fixture/planes.txt".to_string(),
        parent: None,
        archetype: None,
        year: Some(1936),
        types: vec!["fighter".to_string()],
        is_archetype: None,
        stats: BTreeMap::new(),
        module_slots: SlotsSpec::Missing,
        default_modules: DefaultsSpec::Missing,
        gates: Vec::new(),
        scalar_gates: BTreeMap::new(),
        restrictions: Vec::new(),
        quoted: BTreeMap::new(),
    }
}

fn slot(required: bool, categories: &[&str]) -> SlotDef {
    SlotDef {
        required: Some(required),
        allowed_module_categories: categories.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    }
}

/// StatPreview 沒有 derive PartialEq（catalog 的既有形態，本層不改）；
/// 測試以逐欄位比較代替。
fn same_preview(a: &StatPreview, b: &StatPreview) -> bool {
    a.airframe == b.airframe
        && a.fitted == b.fitted
        && a.totals == b.totals
        && a.raw == b.raw
        && a.production_cost_ic == b.production_cost_ic
        && a.incomplete_features == b.incomplete_features
        && a.diagnostics == b.diagnostics
        && a.gates_not_evaluated == b.gates_not_evaluated
}

/// 涵蓋：空 map＝沿用 default（default 本身可不完整）；SetModule 覆蓋；
/// ClearOverride 恢復預設；SetEmpty 不恢復預設；status／notes 保留；
/// required 槽顯式 empty 是被接受的編輯但狀態 Incomplete。
#[test]
fn aircraft_draft_defaults_override_clear_and_empty_semantics() {
    let cat = fixture_catalog();
    let mut draft = AircraftDraft::new(&cat, "plane").expect("草稿建立");
    assert_eq!(draft.airframe_id(), "plane");
    assert!(draft.overrides().is_empty(), "空 map＝沿用預設");

    // 預設裡 required 的 w 槽是 empty：草稿暫時不完整，preview 失敗，
    // 錯誤原樣保留（不是零成本成功值）。
    let initial = draft.status(&cat);
    assert_eq!(initial.readiness, DraftReadiness::Incomplete);
    assert!(initial.errors.iter().any(|e| matches!(e, FitError::RequiredSlotNotFilled { slot, .. } if slot == "w")));
    assert!(draft.preview(&cat).is_err());
    assert!(initial.gates_not_evaluated);

    // 補上武器後結構完整：成本 = 基數4 + gun1 5 + engine1 10 + radar1 3。
    draft.set_module(&cat, "w", "gun1").expect("gun1 與 w 槽相容");
    let base_preview = draft.preview(&cat).expect("完整配置可預覽");
    assert_eq!(base_preview.production_cost_ic, Some(22.0));
    assert!(
        same_preview(&base_preview, &cat.preview("plane", &BTreeMap::from([("w".to_string(), "gun1".to_string())])).unwrap()),
        "草稿 preview 與 catalog 直呼完全一致"
    );
    let complete = draft.status(&cat);
    assert_eq!(complete.readiness, DraftReadiness::StructurallyComplete);
    assert!(complete.gates_not_evaluated, "結構完整仍 GateUnknown");
    assert!(complete.notes.iter().any(|n| n.contains("e")), "沿用 default 的槽位要有 notes: {:?}", complete.notes);

    // SetModule 覆蓋引擎（engine2 貴 10）：ClearOverride 恢復預設 engine1。
    draft.set_module(&cat, "e", "engine2").expect("engine2 與 e 槽相容");
    assert_eq!(draft.overrides().get("e").map(String::as_str), Some("engine2"));
    assert_eq!(draft.preview(&cat).unwrap().production_cost_ic, Some(32.0));
    draft.clear_override(&cat, "e").expect("clear 成功");
    assert!(!draft.overrides().contains_key("e"));
    assert!(same_preview(&draft.preview(&cat).unwrap(), &base_preview), "ClearOverride 恢復預設");

    // SetEmpty 不恢復預設：radar1 真的被拿掉（可選槽，仍可預覽）。
    draft.set_empty(&cat, "s").expect("set_empty 成功");
    assert!(draft.is_empty_override("s"));
    let emptied = draft.preview(&cat).expect("可選槽清空後仍可預覽");
    assert_eq!(emptied.production_cost_ic, Some(19.0));
    assert!(!same_preview(&emptied, &base_preview));
    draft.clear_override(&cat, "s").expect("clear 成功");
    assert!(same_preview(&draft.preview(&cat).unwrap(), &base_preview), "radar1 回來了");

    // required 構位顯式 empty：編輯接受，狀態 Incomplete（不能視為可完成）。
    draft.set_empty(&cat, "e").expect("required 槽的 set_empty 是合法編輯");
    let status = draft.status(&cat);
    assert_eq!(status.readiness, DraftReadiness::Incomplete);
    assert!(status.errors.iter().any(|e| matches!(e, FitError::RequiredSlotExplicitlyEmpty { slot, .. } if slot == "e")));
    assert!(draft.preview(&cat).is_err(), "未完整配置的 preview 必須失敗");
    draft.clear_override(&cat, "e").expect("clear 成功");
    assert_eq!(draft.status(&cat).readiness, DraftReadiness::StructurallyComplete);
}

/// 涵蓋：未知機身／槽位／模組、分類不相容、以 set_module 裝 empty；
/// 所有拒絕都保持草稿 PartialEq 不變。
#[test]
fn aircraft_draft_rejected_edits_leave_draft_byte_equal() {
    let cat = fixture_catalog();

    // 建立期拒絕：未知機身、無槽固定型號、繼承未解、槽位未解。
    assert_eq!(AircraftDraft::new(&cat, "no_such_plane"), Err(DraftError::UnknownAirframe { id: "no_such_plane".into() }));
    assert_eq!(AircraftDraft::new(&cat, "fixed_model"), Err(DraftError::NoSlots { id: "fixed_model".into() }));
    assert_eq!(
        AircraftDraft::new(&cat, "missing_parent"),
        Err(DraftError::UnresolvedAirframe { id: "missing_parent".into(), reason: "父定義 ghost_parent 不在目錄".into() })
    );
    assert!(matches!(AircraftDraft::new(&cat, "broken_inherit"), Err(DraftError::SlotsUnresolved { .. })));

    let mut draft = AircraftDraft::new(&cat, "plane").unwrap();
    draft.set_module(&cat, "w", "gun1").unwrap();
    let before = draft.clone();

    assert_eq!(draft.set_module(&cat, "ghost", "gun1"), Err(DraftError::UnknownSlot { slot: "ghost".into() }));
    assert_eq!(
        draft.set_module(&cat, "w", "no_such_module"),
        Err(DraftError::UnknownModule { slot: "w".into(), module: "no_such_module".into() })
    );
    assert_eq!(
        draft.set_module(&cat, "w", "engine1"),
        Err(DraftError::CategoryMismatch {
            slot: "w".into(),
            module: "engine1".into(),
            module_category: Some("plane_engine_type".into()),
            allowed: vec!["fighter_weapon".into()],
        })
    );
    assert_eq!(draft.set_empty(&cat, "ghost"), Err(DraftError::UnknownSlot { slot: "ghost".into() }));
    assert_eq!(draft.clear_override(&cat, "ghost"), Err(DraftError::UnknownSlot { slot: "ghost".into() }));
    assert_eq!(draft.set_module(&cat, "w", EMPTY_MODULE), Err(DraftError::EmptyViaSetModule { slot: "w".into() }));
    assert_eq!(draft, before, "拒絕的編輯必須讓草稿完全不變");
    assert_eq!(draft.overrides().len(), 1, "拒絕時沒有寫入任何鍵");
}

/// 涵蓋：必填未填仍可編輯其他槽；狀態持續 Incomplete 直到補齊。
#[test]
fn aircraft_draft_required_unfilled_editable_but_incomplete() {
    let cat = fixture_catalog();
    let mut draft = AircraftDraft::new(&cat, "plane_b").expect("草稿建立");

    // plane_b 無 default：w、e2 兩個必填槽都未填 → Incomplete。
    let initial = draft.status(&cat);
    assert_eq!(initial.readiness, DraftReadiness::Incomplete);
    assert_eq!(initial.errors.iter().filter(|e| matches!(e, FitError::RequiredSlotNotFilled { .. })).count(), 2);
    // 「其他必填槽位未填」不拒絕本槽位的有效編輯。
    draft.set_module(&cat, "t", "radar1").expect("可選槽位照常可編輯");
    draft.set_module(&cat, "w", "gun2").expect("必填槽位照常可編輯");
    assert_eq!(draft.overrides().len(), 2);
    assert_eq!(draft.status(&cat).readiness, DraftReadiness::Incomplete, "e 仍未填，狀態保持不完整");

    // 補上 e 之後才完整。
    draft.set_module(&cat, "e", "engine1").expect("engine1 與 e 槽相容");
    assert_eq!(draft.status(&cat).readiness, DraftReadiness::StructurallyComplete);
}

/// 涵蓋：switch Reset 全丟（含原因與排序）、PreserveCompatible 依新槽位
/// 規則保留／丟棄（同名相容、同名不相容、empty 佔位）、切換失敗不改草稿。
#[test]
fn aircraft_draft_switch_reset_vs_preserve_compatible() {
    let cat = fixture_catalog();
    let mut draft = AircraftDraft::new(&cat, "plane").unwrap();
    draft.set_module(&cat, "w", "gun1").unwrap();
    draft.set_module(&cat, "e", "engine2").unwrap();
    draft.set_empty(&cat, "s").unwrap();
    let before = draft.clone();

    // 切換失敗（未知機身）：Err 且草稿原樣。
    assert_eq!(
        draft.switch_airframe(&cat, "ghost_plane", SwitchStrategy::PreserveCompatible),
        Err(DraftError::UnknownAirframe { id: "ghost_plane".into() })
    );
    assert_eq!(draft, before, "切換失敗不得改動草稿");
    assert_eq!(draft.switch_airframe(&cat, "fixed_model", SwitchStrategy::Reset), Err(DraftError::NoSlots { id: "fixed_model".into() }));
    assert_eq!(draft, before);

    // Reset：全部丟棄，原因 StrategyReset，槽位有序。
    let report = draft.switch_airframe(&cat, "plane_b", SwitchStrategy::Reset).expect("Reset 成功");
    assert_eq!(report.from_airframe, "plane");
    assert_eq!(report.to_airframe, "plane_b");
    assert_eq!(draft.airframe_id(), "plane_b");
    assert!(draft.overrides().is_empty(), "Reset 之後無任何 override");
    assert_eq!(report.kept, Vec::<(String, String)>::new());
    let slots: Vec<&str> = report.discarded.iter().map(|d| d.slot.as_str()).collect();
    assert_eq!(slots, vec!["e", "s", "w"], "丟棄清單依槽位排序");
    assert!(report.discarded.iter().all(|d| d.reason == DiscardReason::StrategyReset));

    // PreserveCompatible：w 同名相容保留；engine2 在新 e 槽分類不合丟棄；
    // s 的顯式 empty 因新機身同名槽位存在而保留。
    let mut draft = AircraftDraft::new(&cat, "plane").unwrap();
    draft.set_module(&cat, "w", "gun1").unwrap();
    draft.set_module(&cat, "e", "engine2").unwrap();
    draft.set_empty(&cat, "s").unwrap();
    let report = draft.switch_airframe(&cat, "plane_b", SwitchStrategy::PreserveCompatible).expect("Preserve 成功");
    assert_eq!(
        report.kept,
        vec![("s".to_string(), EMPTY_MODULE.to_string()), ("w".to_string(), "gun1".to_string())],
        "保留清單依槽位排序，empty 佔位隨同名槽位保留"
    );
    assert_eq!(draft.overrides().get("w").map(String::as_str), Some("gun1"));
    assert_eq!(draft.overrides().get("s").map(String::as_str), Some(EMPTY_MODULE));
    assert_eq!(report.discarded.len(), 1);
    assert_eq!(report.discarded[0].slot, "e");
    assert_eq!(
        report.discarded[0].reason,
        DiscardReason::CategoryMismatch {
            module_category: Some("twin_plane_engine_type".into()),
            allowed: vec!["plane_engine_type".into()],
        }
    );
}

/// 涵蓋：槽位未解的機身不能建草稿（上輪「未解繼承不能標為有效」）；
/// 錯誤 default 的機身可建草稿但 status／preview 原樣保留 catalog 拒絕。
#[test]
fn aircraft_draft_unresolved_slots_and_bad_defaults_surface() {
    let cat = fixture_catalog();

    // 槽位未解 → 建草稿直接 Err，不吞掉上輪修正。
    assert!(matches!(
        AircraftDraft::new(&cat, "broken_inherit"),
        Err(DraftError::SlotsUnresolved { id, .. }) if id == "broken_inherit"
    ));

    // 錯誤 default（ghost_slot／ghost_module）→ 建草稿成功，但 status
    // 完整保留 validate_fit 的 UnknownSlot／UnknownModule(via_default)。
    let draft = AircraftDraft::new(&cat, "bad_default").unwrap();
    let status = draft.status(&cat);
    assert_eq!(status.readiness, DraftReadiness::StructurallyInvalid);
    assert!(status.errors.iter().any(|e| matches!(e, FitError::UnknownSlot { slot } if slot == "ghost_slot")));
    assert!(status.errors.iter().any(|e| matches!(
        e,
        FitError::UnknownModule { slot, module, via_default: true }
            if slot == "w" && module == "ghost_module"
    )));
    assert!(status.airframe_incomplete.is_empty(), "不該有假的機身層診斷");
    match draft.preview(&cat) {
        Err(PreviewError::InvalidFit(errors)) => assert!(!errors.is_empty()),
        other => panic!("錯誤 default 的預覽必須失敗，實際 {other:?}"),
    }

    // 機身層 incomplete（archetype 不在目錄）也要浮到 status。
    let draft = AircraftDraft::new(&cat, "arche_missing").unwrap();
    let status = draft.status(&cat);
    assert!(
        status.airframe_incomplete.iter().any(|m| m.contains("ghost_arche")),
        "archetype 缺失的診斷要保留: {:?}",
        status.airframe_incomplete
    );
}

/// 涵蓋：不同編輯順序得到相同 preview；同模組兩槽計兩次；
/// 空配置（沿用含成本的 default）不被當免費。
#[test]
fn aircraft_draft_preview_order_independent_double_count_not_free() {
    let cat = fixture_catalog();

    // 不同插入順序、相同最終配置 → preview 相等。
    let mut a = AircraftDraft::new(&cat, "plane").unwrap();
    a.set_module(&cat, "w", "gun1").unwrap();
    a.set_module(&cat, "aux", "gun1").unwrap();
    let mut b = AircraftDraft::new(&cat, "plane").unwrap();
    b.set_module(&cat, "aux", "gun1").unwrap();
    b.set_module(&cat, "w", "gun1").unwrap();
    let preview_a = a.preview(&cat).expect("可預覽");
    assert!(same_preview(&preview_a, &b.preview(&cat).unwrap()), "插入順序不影響預覽");

    // gun1 的 air_attack add 5（機身無基數）：裝一槽 +5，兩槽 +10（同一模組計兩次）；讀入時乘 AIR_ATTACK_FACTOR。
    assert_eq!(preview_a.totals.get("air_attack"), Some(&(10.0 * crate::defines::AIR_ATTACK_FACTOR)));
    assert_eq!(preview_a.production_cost_ic, Some(4.0 + 10.0 + 3.0 + 5.0 + 5.0));
    let mut single = AircraftDraft::new(&cat, "plane").unwrap();
    single.set_module(&cat, "w", "gun1").unwrap();
    assert_eq!(single.preview(&cat).unwrap().totals.get("air_attack"), Some(&(5.0 * crate::defines::AIR_ATTACK_FACTOR)));

    // 空配置沿用 default（gun1＋engine1），是真實成本不是免費。
    let empty = AircraftDraft::new(&cat, "plane_c").unwrap();
    let preview = empty.preview(&cat).expect("plane_c 預設即可完整");
    assert_eq!(preview.production_cost_ic, Some(19.0));
    assert_ne!(preview.production_cost_ic, Some(0.0), "空 override 不是免費");
    assert!(same_preview(&preview, &cat.preview("plane_c", &BTreeMap::new()).unwrap()), "空 override 的預覽與 catalog 直呼一致");
}

/// 涵蓋：candidates 只含結構相容模組、依 id 排序、gates_not_evaluated 恆
/// true（≠已解鎖）；無分類與不相容模組不入列；未知槽位 Err。
#[test]
fn aircraft_draft_candidates_structural_sorted_gates_unknown() {
    let cat = fixture_catalog();
    let draft = AircraftDraft::new(&cat, "plane").unwrap();

    let w = draft.eligible_modules(&cat, "w").expect("w 槽候選");
    assert_eq!(w.slot, "w");
    assert_eq!(w.candidates, vec!["gun1".to_string(), "gun2".to_string()], "依 id 排序");
    assert!(w.gates_not_evaluated, "候選不等於已解鎖");
    assert!(!w.candidates.iter().any(|c| c == EMPTY_MODULE), "empty 佔位不是候選");

    // aux 收武器＋特殊分類：radar1（special_category）也入列，
    // 引擎、海軍炸彈與無分類模組都不入列。
    let aux = draft.eligible_modules(&cat, "aux").unwrap();
    assert_eq!(aux.candidates, vec!["gun1".to_string(), "gun2".to_string(), "radar1".to_string()]);

    // s 只收特殊分類；無候選時是空清單而非錯誤。
    let s = draft.eligible_modules(&cat, "s").unwrap();
    assert_eq!(s.candidates, vec!["radar1".to_string()]);

    assert!(matches!(
        draft.eligible_modules(&cat, "ghost"),
        Err(DraftError::UnknownSlot { slot }) if slot.as_str() == "ghost"
    ));
}

/// 真實資料：兩個實際機身的 set→preview→clear 對照 catalog 原始預設。
/// 資料缺失必須明確失敗（不默默略過）。
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn aircraft_draft_real_data_two_airframes_set_preview_clear() {
    let Some(dir) = crate::pdx::test_game_dir() else { return };
    assert!(
        AircraftCatalog::real_data_available(&dir),
        "真實資料不存在於 {}（需要 plane_airframes.txt／x_plane_airframes.txt／00_plane_modules.txt）",
        dir.display()
    );
    let cat = AircraftCatalog::load(&dir).expect("真實資料應可載入");

    // 機身一：small_plane_airframe（archetype 本體，plane_airframes.txt）。
    // required 武器槽 default 為 empty：全新草稿是不完整的（原版慣例）。
    let mut draft = AircraftDraft::new(&cat, "small_plane_airframe").expect("small_plane_airframe 應可建草稿");
    assert_eq!(draft.status(&cat).readiness, DraftReadiness::Incomplete);
    assert!(draft.preview(&cat).is_err(), "缺武器的預設不能給出成功預覽");

    // 補上 light_mg_2x（fighter_weapon）→ 完整可預覽。
    draft.set_module(&cat, "fixed_main_weapon_slot", "light_mg_2x").expect("light_mg_2x 應與 fixed_main_weapon_slot 相容");
    let fitted = draft.preview(&cat).expect("補武器後可預覽");
    assert!(
        same_preview(
            &fitted,
            &cat.preview("small_plane_airframe", &BTreeMap::from([("fixed_main_weapon_slot".to_string(), "light_mg_2x".to_string())]))
                .unwrap()
        ),
        "草稿 preview 與 catalog 直呼一致"
    );
    let base_cost = fitted.totals.get("build_cost_ic").copied().expect("有成本");
    println!(
        "small_plane_airframe（{}）+ light_mg_2x: build_cost_ic {base_cost}, air_attack {:?}",
        cat.airframes["small_plane_airframe"].source,
        fitted.totals.get("air_attack")
    );

    // engine_type_slot 允許 twin_plane_engine_type：engine_1_1x → engine_1_2x。
    draft.set_module(&cat, "engine_type_slot", "engine_1_2x").expect("engine_1_2x 應與 engine_type_slot 相容");
    let swapped = draft.preview(&cat).expect("換引擎後可預覽");
    let after = swapped.totals.get("build_cost_ic").copied().expect("有成本");
    assert!(after > base_cost, "engine_1_2x（24）比 engine_1_1x（12）貴: {base_cost} → {after}");
    println!("small_plane_airframe 換 engine_1_2x: build_cost_ic {base_cost} → {after}");
    println!("incomplete_features: {:?}", swapped.incomplete_features);

    // ClearOverride 之後與「只裝武器」的原始預設 preview 完全一致。
    draft.clear_override(&cat, "engine_type_slot").expect("clear 成功");
    assert!(same_preview(&draft.preview(&cat).unwrap(), &fitted), "clear 後回到原始配置");
    draft.clear_override(&cat, "fixed_main_weapon_slot").expect("clear 成功");
    assert!(draft.preview(&cat).is_err(), "全部 clear 後回到不完整狀態");

    // 機身二：small_plane_airframe_1（parent 鏈＋自帶顯式槽位）。
    let mut draft2 = AircraftDraft::new(&cat, "small_plane_airframe_1").expect("small_plane_airframe_1 應可建草稿");
    assert_eq!(draft2.status(&cat).readiness, DraftReadiness::Incomplete);
    draft2.set_module(&cat, "fixed_main_weapon_slot", "light_mg_2x").expect("light_mg_2x 應與 fixed_main_weapon_slot 相容");
    let with_gun = draft2.preview(&cat).expect("裝武器後可預覽");
    assert!(with_gun.totals.get("air_attack").copied().unwrap_or(0.0) > 0.0, "裝上機槍後 air_attack 必須出現");
    println!(
        "small_plane_airframe_1（{}）+ light_mg_2x: air_attack {:?}, build_cost_ic {:?}",
        cat.airframes["small_plane_airframe_1"].source,
        with_gun.totals.get("air_attack"),
        with_gun.production_cost_ic,
    );
    draft2.clear_override(&cat, "fixed_main_weapon_slot").unwrap();
    assert!(draft2.preview(&cat).is_err(), "clear 後回到不完整狀態");

    // 候選清單：武器槽含 light_mg_2x，不含引擎；排序且 gates 未評估。
    let candidates = draft2.eligible_modules(&cat, "fixed_main_weapon_slot").expect("候選");
    assert!(candidates.candidates.iter().any(|c| c == "light_mg_2x"));
    assert!(!candidates.candidates.iter().any(|c| c == "engine_1_1x"));
    assert!(candidates.candidates.windows(2).all(|w| w[0] < w[1]), "候選依 id 排序");
    assert!(!candidates.candidates.is_empty(), "fighter_weapon 應有多個候選");
    assert!(!candidates.candidates.iter().any(|c| c == EMPTY_MODULE));
    assert!(candidates.gates_not_evaluated, "候選不等於已解鎖");
    println!("fixed_main_weapon_slot 結構相容候選數: {}（門檻未評估）", candidates.candidates.len());
}

/// 真實資料：無槽機身（固定型號）與未知機身得到明確診斷，不當成功 fixture。
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn aircraft_draft_real_data_unsuitable_airframes_diagnosed() {
    let Some(dir) = crate::pdx::test_game_dir() else { return };
    assert!(AircraftCatalog::real_data_available(&dir), "真實資料不存在於 {}", dir.display());
    let cat = AircraftCatalog::load(&dir).expect("真實資料應可載入");

    // rocket_interceptor_equipment_1 是固定型號（x_plane_airframes.txt 的
    // equipments 變體）；其 duplicate archetype 明寫 `module_slots = none`：
    // 建草稿必須被明確拒絕，而不是給出「成功」的空草稿。（jet_fighter_equipment
    // 的 `module_slots = none` 在目前原版資料中已被註解掉，會繼承機身欄位。）
    match AircraftDraft::new(&cat, "rocket_interceptor_equipment_1") {
        Err(e @ DraftError::NoSlots { .. }) => println!("無槽機身診斷: {e}"),
        other => panic!("rocket_interceptor_equipment_1 應以 NoSlots 拒絕，實際 {other:?}"),
    }

    // 未知機身同樣明確拒絕。
    match AircraftDraft::new(&cat, "definitely_not_an_airframe_draft_id") {
        Err(e @ DraftError::UnknownAirframe { .. }) => println!("未知機身診斷: {e}"),
        other => panic!("未知機身應以 UnknownAirframe 拒絕，實際 {other:?}"),
    }

    // 上輪修正不被吞：真實資料的 default_modules 不指向不存在的槽位。
    let status = AircraftDraft::new(&cat, "small_plane_airframe").expect("草稿建立").status(&cat);
    assert!(
        !status.errors.iter().any(|e| matches!(e, FitError::UnknownSlot { .. })),
        "真實資料的 default_modules 不應指向不存在的槽位: {:?}",
        status.errors
    );
}
