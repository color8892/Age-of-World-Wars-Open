use super::*;
use crate::aircraft_catalog::{AirframeDef, DefaultsSpec, EMPTY_MODULE, FileGate, ModuleDef, NamedScript, SlotsSpec};
use std::collections::BTreeSet;

// -- fixture 與 adapter ------------------------------------------------

/// 最小腳本求值：僅建模 fixture 與真實資料流程用到的關鍵字
/// （has_dlc／has_idea／always／NOT／if／else_if／else），其餘一律
/// None（未知）。AND 與 if/else 鏡射 `World::trigger`（script.rs
/// `all`）的三值語意。
fn eval_script(script: &Script, dlcs: &BTreeSet<String>, ideas: &BTreeSet<String>) -> Option<bool> {
    let mut unknown = false;
    let mut chain: Option<Option<bool>> = None;
    for item in &script.items {
        let key = item.key.as_deref().unwrap_or("");
        let result = match key {
            "if" | "else_if" | "else" => {
                let Some(block) = item.value.as_block() else { continue };
                let limit = if key == "else" {
                    Some(true)
                } else {
                    block
                        .items
                        .iter()
                        .find(|x| x.key.as_deref() == Some("limit"))
                        .map(|l| l.value.as_block().and_then(|b| eval_script(b, dlcs, ideas)))
                        .unwrap_or(Some(true))
                };
                let earlier = if key == "if" { Some(false) } else { chain.unwrap_or(Some(false)) };
                let taken = match (earlier, limit) {
                    (Some(true), _) | (_, Some(false)) => Some(false),
                    (Some(false), Some(true)) => Some(true),
                    _ => None,
                };
                chain = if key == "else" {
                    None
                } else {
                    Some(match (earlier, limit) {
                        (Some(true), _) => Some(true),
                        (Some(false), l) => l,
                        _ => None,
                    })
                };
                let rest = Script { items: block.items.iter().filter(|x| x.key.as_deref() != Some("limit")).cloned().collect() };
                match taken {
                    Some(false) => Some(true),
                    Some(true) => eval_script(&rest, dlcs, ideas),
                    None => eval_script(&rest, dlcs, ideas).filter(|&x| x),
                }
            }
            "NOT" => match item.value.as_block() {
                Some(b) => eval_script(b, dlcs, ideas).map(|v| !v),
                None => None,
            },
            "has_dlc" => item.value.as_str().map(|d| dlcs.contains(d)),
            "has_idea" => item.value.as_str().map(|i| ideas.contains(i)),
            "always" => match item.value.as_str() {
                Some("yes") => Some(true),
                Some("no") => Some(false),
                _ => None,
            },
            _ => None,
        };
        match result {
            Some(false) => return Some(false),
            None => unknown = true,
            Some(true) => {}
        }
    }
    if unknown { None } else { Some(true) }
}

/// fixture adapter：科技解鎖用集合表達（代表「所有門檻科技已研發」）。
struct FixtureCtx {
    dlcs: BTreeSet<String>,
    ideas: BTreeSet<String>,
    unlocked_airframes: BTreeSet<String>,
    unlocked_modules: BTreeSet<String>,
    /// 設成 true 讓科技查詢回 None（未知門檻情境）。
    tech_unknown: bool,
    air_xp: Option<i64>,
    xp_rules: Option<XpRules>,
    name_taken: Option<bool>,
}

impl Default for FixtureCtx {
    fn default() -> Self {
        FixtureCtx {
            dlcs: BTreeSet::from(["Fixture DLC".to_string()]),
            ideas: BTreeSet::new(),
            unlocked_airframes: BTreeSet::from(["plane".to_string()]),
            unlocked_modules: ["gun1", "gun2", "engine1", "special1", "dlcmod", "gated"].into_iter().map(String::from).collect(),
            tech_unknown: false,
            air_xp: Some(50_000),
            xp_rules: Some(XpRules { add: 500, replace: 600, convert: 300, remove: 100 }),
            name_taken: Some(false),
        }
    }
}

impl GateContext for FixtureCtx {
    fn has_dlc(&self, name: &str) -> Option<bool> {
        Some(self.dlcs.contains(name))
    }
    fn airframe_tech_unlocked(&self, id: &str) -> Option<bool> {
        if self.tech_unknown { None } else { Some(self.unlocked_airframes.contains(id)) }
    }
    fn module_tech_unlocked(&self, id: &str) -> Option<bool> {
        if self.tech_unknown { None } else { Some(self.unlocked_modules.contains(id)) }
    }
    fn evaluate_trigger(&self, script: &Script) -> Option<bool> {
        eval_script(script, &self.dlcs, &self.ideas)
    }
    fn air_experience_hundredths(&self) -> Option<i64> {
        self.air_xp
    }
    fn xp_rules(&self) -> Option<XpRules> {
        self.xp_rules
    }
    fn design_name_taken(&self, _name: &str) -> Option<bool> {
        self.name_taken
    }
}

fn module_def(id: &str, category: &str, source: &str) -> ModuleDef {
    ModuleDef {
        id: id.to_string(),
        source: source.to_string(),
        parent: None,
        category: Some(category.to_string()),
        add_stats: BTreeMap::new(),
        multiply_stats: BTreeMap::new(),
        stats: BTreeMap::new(),
        gates: Vec::new(),
        scalar_gates: BTreeMap::new(),
        restrictions: Vec::new(),
        quoted: BTreeMap::new(),
    }
}

fn airframe_def(id: &str, source: &str) -> AirframeDef {
    AirframeDef {
        id: id.to_string(),
        source: source.to_string(),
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

fn slot(required: bool, categories: &[&str]) -> crate::aircraft_catalog::SlotDef {
    crate::aircraft_catalog::SlotDef {
        required: Some(required),
        allowed_module_categories: categories.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    }
}

fn script(text: &str) -> Script {
    let (block, warnings) = crate::pdx::parse(text);
    assert!(warnings.is_empty(), "{warnings:?}");
    Script::from_block(&block, &Default::default())
}

/// fixture 目錄：機身 plane（含 can_be_produced／allow 門檻／兩條
/// module_count_limit／成本 4／五槽位與預設）與 bare（無成本）、
/// badlimit（無法解析的 count 比較）、bad_default（錯誤預設）、
/// orphan_parent（父定義缺失）；模組含顯式 xp_cost、無 xp_cost、
/// DLC 門檻、模組門檻等。檔案層門檻：兩個 fixture 檔都要求 DLC。
fn fixture_catalog() -> AircraftCatalog {
    let mut cat = AircraftCatalog::default();
    let planes = "fixture/planes.txt";
    let modules_src = "fixture/modules.txt";

    let mut gun1 = module_def("gun1", "fighter_weapon", modules_src);
    gun1.stats.insert("xp_cost".into(), "1".into());
    gun1.add_stats.insert("air_attack".into(), "5".into());
    gun1.add_stats.insert("build_cost_ic".into(), "5".into());
    let mut gun2 = module_def("gun2", "fighter_weapon", modules_src);
    gun2.add_stats.insert("build_cost_ic".into(), "8".into());
    let mut engine1 = module_def("engine1", "engine_type", modules_src);
    engine1.stats.insert("xp_cost".into(), "2".into());
    engine1.add_stats.insert("build_cost_ic".into(), "10".into());
    let mut special1 = module_def("special1", "special_type", modules_src);
    special1.add_stats.insert("build_cost_ic".into(), "3".into());
    special1.restrictions.push(NamedScript { name: "build_cost_resources".into(), script: script("tungsten = 2") });
    let dlcmod = {
        let mut m = module_def("dlcmod", "fighter_weapon", modules_src);
        m.scalar_gates.insert("has_dlc".into(), "Fixture DLC".into());
        m
    };
    let gated = {
        let mut m = module_def("gated", "fighter_weapon", modules_src);
        m.gates.push(NamedScript { name: "limit".into(), script: script("always = no") });
        m
    };
    for m in [gun1, gun2, engine1, special1, dlcmod, gated] {
        cat.modules.insert(m.id.clone(), m);
    }

    let mut plane = airframe_def("plane", planes);
    plane.stats.insert("build_cost_ic".into(), "4".into());
    plane.gates.push(NamedScript { name: "allow".into(), script: script("has_dlc = \"Fixture DLC\"") });
    plane.restrictions.push(NamedScript { name: "can_be_produced".into(), script: script("always = yes") });
    plane.restrictions.push(NamedScript { name: "resources".into(), script: script("aluminium = 3") });
    plane.restrictions.push(NamedScript { name: "module_count_limit".into(), script: script("module = gun2\ncount < 2") });
    plane.restrictions.push(NamedScript { name: "module_count_limit".into(), script: script("category = special_type\ncount < 2") });
    plane.module_slots = SlotsSpec::Block(BTreeMap::from([
        ("w".to_string(), slot(true, &["fighter_weapon"])),
        ("e".to_string(), slot(true, &["engine_type"])),
        ("s".to_string(), slot(false, &["special_type"])),
        ("aux".to_string(), slot(false, &["fighter_weapon", "special_type"])),
    ]));
    plane.default_modules = DefaultsSpec::Block(BTreeMap::from([
        ("w".to_string(), EMPTY_MODULE.to_string()),
        ("e".to_string(), "engine1".to_string()),
        ("s".to_string(), "special1".to_string()),
    ]));
    cat.airframes.insert(plane.id.clone(), plane);

    let mut bare2 = airframe_def("bare2", planes);
    bare2.module_slots = SlotsSpec::Block(BTreeMap::from([("w".to_string(), slot(true, &["fighter_weapon"]))]));
    cat.airframes.insert("bare2".to_string(), bare2);

    let mut freemod = module_def("freemod", "fighter_weapon", modules_src);
    freemod.stats.insert("xp_cost".into(), "1".into());
    freemod.add_stats.insert("air_attack".into(), "3".into());
    cat.modules.insert("freemod".to_string(), freemod);

    let mut badlimit = airframe_def("badlimit", planes);
    badlimit.stats.insert("build_cost_ic".into(), "4".into());
    badlimit.module_slots = SlotsSpec::Block(BTreeMap::from([
        ("w".to_string(), slot(true, &["fighter_weapon"])),
        ("e".to_string(), slot(true, &["engine_type"])),
    ]));
    badlimit.restrictions.push(NamedScript { name: "module_count_limit".into(), script: script("module = gun1\ncount = 3") });
    cat.airframes.insert("badlimit".to_string(), badlimit);

    let mut bad_default = airframe_def("bad_default", planes);
    bad_default.module_slots = SlotsSpec::Block(BTreeMap::from([("w".to_string(), slot(true, &["fighter_weapon"]))]));
    bad_default.default_modules = DefaultsSpec::Block(BTreeMap::from([
        ("ghost_slot".to_string(), "gun1".to_string()),
        ("w".to_string(), "ghost_module".to_string()),
    ]));
    cat.airframes.insert("bad_default".to_string(), bad_default);

    let mut orphan = airframe_def("orphan_parent", planes);
    orphan.parent = Some("ghost_parent".to_string());
    cat.airframes.insert(orphan.id.clone(), orphan);

    for file in [planes, modules_src] {
        cat.file_gates.push(FileGate {
            file: file.to_string(),
            section: if file == planes { "equipments".into() } else { "equipment_modules".into() },
            name: "limit".into(),
            script: script("has_dlc = \"Fixture DLC\""),
        });
    }
    cat
}

fn has_blocker(preview: &SubmissionPreview, code: &str, needle: &str) -> bool {
    preview.blockers().any(|d| d.code == code && (d.subject.contains(needle) || d.detail.contains(needle)))
}

// -- fixture 情境 -------------------------------------------------------

#[test]
fn aircraft_validation_happy_path_records_gates_costs_and_payload() {
    let cat = fixture_catalog();
    let mut draft = AircraftDraft::new(&cat, "plane").unwrap();
    draft.set_module(&cat, "w", "gun1").unwrap();
    let ctx = FixtureCtx::default();

    let preview = submit_preview(&cat, &draft, &ctx);
    assert!(preview.committable, "{:?}", preview.diagnostics);
    assert_eq!(preview.readiness, DraftReadiness::StructurallyComplete);
    assert!(preview.gates.iter().all(|g| g.outcome == GateOutcome::Passed));
    // 門檻紀錄：檔案層 2 + 定義 allow 1 + can_be_produced 1 + 機身科技 1
    // ＋每個 fitted 模組的科技 3（special1／engine1／gun1）。
    assert_eq!(preview.gates.len(), 8, "{:?}", preview.gates);
    assert!(preview.gates.iter().any(|g| matches!(&g.kind, GateKind::FileGate { file, .. } if file == "fixture/modules.txt")));

    // XP：engine1 顯式 2、special1 defines add 5、gun1 顯式 1 → 8.00。
    assert_eq!(preview.xp_cost_hundredths, Some(800));
    assert_eq!(preview.xp_entries.len(), 3);
    assert!(
        preview.xp_entries.iter().any(|e| e.module == "gun1"
            && e.hundredths == 100
            && e.basis == XpBasis::ModuleXpCost { source: "fixture/modules.txt".into() })
    );
    assert!(preview.xp_entries.iter().any(|e| e.module == "special1" && e.basis == XpBasis::EngineDefinesAdd));
    // IC：4 + 5 + 10 + 3 = 22。
    assert_eq!(preview.production_cost_ic_hundredths, Some(2200));
    // 資源：機身 aluminium 3 ＋ special1 tungsten 2。
    assert_eq!(preview.resources.get("aluminium"), Some(&3));
    assert_eq!(preview.resources.get("tungsten"), Some(&2));
    assert!(preview.notes.iter().any(|n| n.contains("e")), "沿用 default 的槽位要有 notes");

    let plan = prepare_commit(&cat, &draft, &ctx, "Fixture Fighter").expect("提交計畫");
    assert_eq!(plan.airframe_id, "plane");
    assert_eq!(plan.name, "Fixture Fighter");
    assert_eq!(
        plan.config,
        BTreeMap::from([
            ("e".to_string(), "engine1".to_string()),
            ("s".to_string(), "special1".to_string()),
            ("w".to_string(), "gun1".to_string()),
        ])
    );
    assert_eq!(plan.xp_cost_hundredths, 800);
    assert_eq!(plan.ic_cost_hundredths, 2200);
    assert!(plan.gates.iter().all(|g| g.outcome == GateOutcome::Passed));
    assert!(plan.unconfirmed.iter().any(|u| u.contains("thrust")), "未確認公式清單要保留 preview 的 incomplete_features");
    assert!(plan.stat_preview.totals.contains_key("air_attack"));
}

#[test]
fn aircraft_validation_repeated_modules_charge_resources_per_slot() {
    let mut cat = fixture_catalog();
    cat.airframes.get_mut("plane").unwrap().restrictions.retain(|r| r.name != "module_count_limit");
    let mut draft = AircraftDraft::new(&cat, "plane").unwrap();
    draft.set_module(&cat, "w", "gun1").unwrap();
    draft.set_module(&cat, "aux", "special1").unwrap();
    let plan = prepare_commit(&cat, &draft, &FixtureCtx::default(), "Repeated Special").unwrap();
    assert_eq!(plan.resources.get("tungsten"), Some(&4), "default and added modules both consume resources");
    assert_eq!(plan.xp_cost_hundredths, 1300);
    assert_eq!(plan.ic_cost_hundredths, 2500);
}

#[test]
fn aircraft_validation_tech_lock_and_unlock_blocks_and_releases() {
    let cat = fixture_catalog();
    let mut draft = AircraftDraft::new(&cat, "plane").unwrap();
    draft.set_module(&cat, "w", "gun1").unwrap();
    let mut ctx = FixtureCtx::default();
    ctx.unlocked_airframes.clear();
    ctx.unlocked_modules.clear();

    // 機身科技鎖定。
    let preview = submit_preview(&cat, &draft, &ctx);
    assert!(!preview.committable);
    assert!(has_blocker(&preview, "airframe_tech_locked", "plane"));
    // 機身解鎖後，模組科技仍鎖定（gun1／engine1／special1 都無研發）。
    ctx.unlocked_airframes.insert("plane".to_string());
    let preview = submit_preview(&cat, &draft, &ctx);
    assert!(!preview.committable);
    assert!(has_blocker(&preview, "module_tech_locked", "gun1"));
    // 全部解鎖後可提交（科技解鎖來自資料查詢，不是 id 前綴）。
    for module in ["gun1", "engine1", "special1"] {
        ctx.unlocked_modules.insert(module.to_string());
    }
    assert!(submit_preview(&cat, &draft, &ctx).committable);
}

#[test]
fn aircraft_validation_unknown_tech_and_unknown_script_never_commit() {
    let cat = fixture_catalog();
    let mut draft = AircraftDraft::new(&cat, "plane").unwrap();
    draft.set_module(&cat, "w", "gun1").unwrap();

    // 科技查詢無法求值。
    let ctx = FixtureCtx { tech_unknown: true, ..Default::default() };
    let preview = submit_preview(&cat, &draft, &ctx);
    assert!(!preview.committable);
    assert!(has_blocker(&preview, "airframe_tech_unknown", "plane"));
    assert!(has_blocker(&preview, "module_tech_unknown", "gun1"));

    // 定義層腳本含未建模條件 → 未知門檻（World::trigger 回 None 的情境）。
    let mut cat2 = fixture_catalog();
    let plane = cat2.airframes.get_mut("plane").unwrap();
    plane.restrictions.insert(0, NamedScript { name: "can_be_produced".into(), script: script("some_unmodelled_trigger = yes") });
    let ctx = FixtureCtx::default();
    let preview = submit_preview(&cat2, &draft, &ctx);
    assert!(!preview.committable);
    assert!(has_blocker(&preview, "producible_unknown", "plane"));
    assert!(preview.gates.iter().any(|g| g.outcome == GateOutcome::Unknown && g.subject == "plane"));
    // prepare_commit 同樣拒絕。
    assert!(prepare_commit(&cat2, &draft, &ctx, "X").is_err());
}

#[test]
fn aircraft_validation_missing_dlc_fails_file_definition_and_module_gates() {
    let cat = fixture_catalog();
    let mut draft = AircraftDraft::new(&cat, "plane").unwrap();
    draft.set_module(&cat, "w", "gun1").unwrap();
    draft.set_module(&cat, "aux", "dlcmod").unwrap();
    let mut ctx = FixtureCtx::default();
    ctx.dlcs.clear();
    ctx.unlocked_modules.insert("gun1".into());
    ctx.unlocked_modules.insert("engine1".into());
    ctx.unlocked_modules.insert("special1".into());
    ctx.unlocked_modules.insert("dlcmod".into());

    let preview = submit_preview(&cat, &draft, &ctx);
    assert!(!preview.committable);
    assert!(has_blocker(&preview, "file_gate_failed", "fixture/planes.txt"));
    assert!(has_blocker(&preview, "file_gate_failed", "fixture/modules.txt"));
    assert!(has_blocker(&preview, "definition_gate_failed", "plane"));
    assert!(has_blocker(&preview, "module_dlc_missing", "dlcmod"));
    assert!(prepare_commit(&cat, &draft, &ctx, "X").is_err());

    // DLC 回來之後同一份草稿可提交。
    ctx.dlcs.insert("Fixture DLC".to_string());
    assert!(submit_preview(&cat, &draft, &ctx).committable);
}

#[test]
fn aircraft_validation_module_count_limit_counts_defaults_and_duplicates() {
    let cat = fixture_catalog();
    let ctx = FixtureCtx::default();

    // 預設配置：s 槽沿用 special1（分類 special_type 計 1，上限 1）→ 通過。
    let mut draft = AircraftDraft::new(&cat, "plane").unwrap();
    draft.set_module(&cat, "w", "gun1").unwrap();
    let preview = submit_preview(&cat, &draft, &ctx);
    assert!(preview.committable, "{:?}", preview.diagnostics);

    // 同分類再裝一個（aux = special1）：預設 + 顯式都計入 → 2 > 1。
    draft.set_module(&cat, "aux", "special1").unwrap();
    let preview = submit_preview(&cat, &draft, &ctx);
    assert!(!preview.committable);
    assert!(has_blocker(&preview, "module_count_limit", "special_type"));

    // 同一模組裝兩個槽位：module gun2 計 2 > 1。
    let mut draft = AircraftDraft::new(&cat, "plane").unwrap();
    draft.set_module(&cat, "w", "gun2").unwrap();
    draft.set_module(&cat, "aux", "gun2").unwrap();
    let preview = submit_preview(&cat, &draft, &ctx);
    assert!(!preview.committable);
    assert!(has_blocker(&preview, "module_count_limit", "gun2"));
    // 只裝一個 gun2 沒事。
    let mut draft = AircraftDraft::new(&cat, "plane").unwrap();
    draft.set_module(&cat, "w", "gun2").unwrap();
    assert!(submit_preview(&cat, &draft, &ctx).committable);
}

#[test]
fn aircraft_validation_unparsed_count_limit_and_module_gate_fail_closed() {
    let cat = fixture_catalog();
    let mut ctx = FixtureCtx::default();
    ctx.unlocked_modules.insert("gun1".into());
    ctx.unlocked_modules.insert("engine1".into());

    // 無法解析的 module_count_limit（count = 3）→ fail-closed。
    let mut draft = AircraftDraft::new(&cat, "badlimit").unwrap();
    draft.set_module(&cat, "w", "gun1").unwrap();
    let preview = submit_preview(&cat, &draft, &ctx);
    assert!(!preview.committable);
    assert!(has_blocker(&preview, "module_count_limit_unparsed", "badlimit"));

    // 模組定義層 limit 不成立 → 模組門檻失敗。
    ctx.unlocked_modules.insert("gated".into());
    let mut draft = AircraftDraft::new(&cat, "plane").unwrap();
    draft.set_module(&cat, "w", "gated").unwrap();
    let preview = submit_preview(&cat, &draft, &ctx);
    assert!(!preview.committable);
    assert!(has_blocker(&preview, "module_gate_failed", "gated"));
}

#[test]
fn aircraft_validation_incomplete_draft_and_missing_cost_never_commit() {
    let cat = fixture_catalog();
    let ctx = FixtureCtx::default();

    // 必填槽為空（顯式 empty）：結構不完整 → 提交拒絕。
    let mut draft = AircraftDraft::new(&cat, "plane").unwrap();
    draft.set_module(&cat, "w", "gun1").unwrap();
    draft.set_empty(&cat, "e").unwrap();
    let preview = submit_preview(&cat, &draft, &ctx);
    assert_eq!(preview.readiness, DraftReadiness::Incomplete);
    assert!(!preview.committable);
    assert!(preview.blockers().any(|d| d.code == "structure_invalid" && d.detail.contains("顯式填入 empty")));
    assert!(preview.stat_preview.is_none());

    // 缺 build_cost_ic（機身與模組都沒有成本資料）是 blocker，不是免費。
    let mut draft = AircraftDraft::new(&cat, "bare2").unwrap();
    draft.set_module(&cat, "w", "freemod").unwrap();
    let preview = submit_preview(&cat, &draft, &ctx);
    assert!(!preview.committable);
    assert!(has_blocker(&preview, "missing_cost", "bare2"));
    assert_eq!(preview.production_cost_ic_hundredths, None);
    assert_eq!(preview.xp_cost_hundredths, Some(100), "XP 費用照常列出（freemod xp_cost 1）");
}

#[test]
fn aircraft_validation_inheritance_and_default_failures_surface() {
    let cat = fixture_catalog();
    let ctx = FixtureCtx::default();

    // 機身繼承失敗（父定義缺失）：草稿建不出來；換掉 catalog 的情境用
    // 草稿跨目錄驗證捕捉。
    let mut draft = AircraftDraft::new(&cat, "plane").unwrap();
    draft.set_module(&cat, "w", "gun1").unwrap();
    let mut cat2 = fixture_catalog();
    cat2.airframes.remove("plane");
    let preview = submit_preview(&cat2, &draft, &ctx);
    assert!(!preview.committable);
    assert!(has_blocker(&preview, "airframe_unknown", "plane"));

    // 錯誤 default（指向不存在的槽位／模組）→ 結構 blocker 原樣保留。
    let draft = AircraftDraft::new(&cat, "bad_default").unwrap();
    let preview = submit_preview(&cat, &draft, &ctx);
    assert!(!preview.committable);
    assert!(preview.blockers().any(|d| d.code == "structure_invalid" && d.detail.contains("ghost_slot")));
    assert!(preview.blockers().any(|d| d.code == "structure_invalid" && d.detail.contains("ghost_module")));
    assert!(preview.stat_preview.is_none());
}

#[test]
fn aircraft_validation_xp_without_basis_or_balance_refuses() {
    let cat = fixture_catalog();
    let mut draft = AircraftDraft::new(&cat, "plane").unwrap();
    draft.set_module(&cat, "w", "gun1").unwrap();

    // 無 defines 依據：special1 無顯式 xp_cost → 拒絕，不當 0；
    // gun1／engine1 有原版 xp_cost，費用照常列出。
    let ctx = FixtureCtx { xp_rules: None, ..Default::default() };
    let preview = submit_preview(&cat, &draft, &ctx);
    assert!(!preview.committable);
    assert!(has_blocker(&preview, "xp_undetermined", "special1"));
    assert!(!preview.blockers().any(|d| d.subject == "engine1"));
    assert_eq!(preview.xp_cost_hundredths, None);
    assert!(prepare_commit(&cat, &draft, &ctx, "X").is_err());

    // XP 不足：需要 8.00，只有 1.00。
    let ctx = FixtureCtx { air_xp: Some(100), ..Default::default() };
    let preview = submit_preview(&cat, &draft, &ctx);
    assert!(!preview.committable);
    assert!(has_blocker(&preview, "insufficient_xp", "8.00"));

    // 餘額無法取得 → 未知，拒絕。
    let ctx = FixtureCtx { air_xp: None, ..Default::default() };
    let preview = submit_preview(&cat, &draft, &ctx);
    assert!(has_blocker(&preview, "xp_balance_unknown", "plane"));
}

#[test]
fn aircraft_validation_name_rules_block_commit() {
    let cat = fixture_catalog();
    let mut draft = AircraftDraft::new(&cat, "plane").unwrap();
    draft.set_module(&cat, "w", "gun1").unwrap();
    let ctx = FixtureCtx::default();

    assert!(prepare_commit(&cat, &draft, &ctx, "  ").is_err(), "空名稱");
    let ctx = FixtureCtx { name_taken: Some(true), ..Default::default() };
    let refusal = prepare_commit(&cat, &draft, &ctx, "Duplicate").unwrap_err();
    assert!(refusal.diagnostics.iter().any(|d| d.code == "name_taken" && d.subject == "Duplicate"));
    let ctx = FixtureCtx { name_taken: None, ..Default::default() };
    let refusal = prepare_commit(&cat, &draft, &ctx, "Mystery").unwrap_err();
    assert!(refusal.diagnostics.iter().any(|d| d.code == "name_check_unknown"));
}

#[test]
fn aircraft_validation_rechecks_gates_at_commit_and_leaves_draft_unchanged() {
    let cat = fixture_catalog();
    let mut draft = AircraftDraft::new(&cat, "plane").unwrap();
    draft.set_module(&cat, "w", "gun1").unwrap();
    let mut ctx = FixtureCtx::default();
    ctx.unlocked_modules.insert("gun1".into());
    ctx.unlocked_modules.insert("engine1".into());
    ctx.unlocked_modules.insert("special1".into());

    // 預覽當下可提交。
    assert!(submit_preview(&cat, &draft, &ctx).committable);
    let before = draft.clone();

    // 預覽後資格改變（科技被撤銷）：prepare_commit 重新驗證 → 拒絕，
    // 草稿保持原樣。
    ctx.unlocked_modules.remove("gun1");
    let refusal = prepare_commit(&cat, &draft, &ctx, "Later").unwrap_err();
    assert!(refusal.diagnostics.iter().any(|d| d.code == "module_tech_locked" && d.subject.contains("gun1")));
    assert_eq!(draft, before, "拒絕後草稿必須原樣");
    ctx.unlocked_modules.insert("gun1".into());

    // XP 撤回同樣只在 commit 時發現（預覽後餘額下降）。
    ctx.air_xp = Some(0);
    let refusal = prepare_commit(&cat, &draft, &ctx, "Later").unwrap_err();
    assert!(refusal.diagnostics.iter().any(|d| d.code == "insufficient_xp"));
    assert_eq!(draft, before);
    assert_eq!(draft.overrides().len(), 1);
}

#[test]
fn aircraft_validation_results_are_deterministic() {
    let cat = fixture_catalog();
    let mut draft = AircraftDraft::new(&cat, "plane").unwrap();
    draft.set_module(&cat, "aux", "gun2").unwrap();
    draft.set_module(&cat, "w", "gun1").unwrap();
    let ctx = FixtureCtx::default();

    let a = submit_preview(&cat, &draft, &ctx);
    let b = submit_preview(&cat, &draft, &ctx);
    assert_eq!(a.diagnostics, b.diagnostics, "診斷順序必須確定");
    assert_eq!(a.gates, b.gates, "門檻紀錄順序必須確定");
    assert_eq!(a.xp_entries, b.xp_entries);
    assert_eq!(a.committable, b.committable);
    assert_eq!(a.xp_cost_hundredths, b.xp_cost_hundredths);
    assert_eq!(a.production_cost_ic_hundredths, b.production_cost_ic_hundredths);
    assert_eq!(a.resources, b.resources);
    let pa = prepare_commit(&cat, &draft, &ctx, "Det").unwrap();
    let pb = prepare_commit(&cat, &draft, &ctx, "Det").unwrap();
    assert_eq!(pa.config, pb.config);
    assert_eq!(pa.xp_entries, pb.xp_entries);
    assert_eq!(pa.gates, pb.gates);
}

// -- 真實資料（缺資料必須明確失敗，不可靜默跳過） ----------------------

/// 從 common/technologies 掃出 airframe／module 的解鎖科技 id
/// （鏡射 tech.rs 的 enable_equipments／enable_equipment_modules 讀法）。
fn real_tech_index(game_dir: &std::path::Path) -> (BTreeMap<String, Vec<String>>, BTreeMap<String, Vec<String>>) {
    use crate::pdx::Value;
    let dir = game_dir.join("common/technologies");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("讀不到 {}: {e}", dir.display()))
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "txt"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "{} 內沒有科技檔", dir.display());
    let mut airframes: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut modules: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for file in files {
        let text = crate::pdx::read_text(&file).unwrap_or_else(|e| panic!("讀不到 {}: {e}", file.display()));
        let (root, _) = crate::pdx::parse(&text);
        let techs = root.get_block("technologies").unwrap_or(&root);
        for item in &techs.items {
            let Some(id) = item.key else { continue };
            if id.starts_with('@') {
                continue;
            }
            let Some(block) = item.value.as_block() else { continue };
            for entry in &block.items {
                match entry.key {
                    Some("enable_equipments") => {
                        if let Value::Block(values) = &entry.value {
                            for v in values.values().filter_map(|v| v.as_str()) {
                                airframes.entry(v.to_string()).or_default().push(id.to_string());
                            }
                        }
                    }
                    Some("enable_equipment_modules") => {
                        if let Value::Block(values) = &entry.value {
                            for v in values.values().filter_map(|v| v.as_str()) {
                                modules.entry(v.to_string()).or_default().push(id.to_string());
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    (airframes, modules)
}

/// 真實 defines 的模組 XP fallback（EQUIPMENT_MODULE_*_XP_COST）。
fn real_xp_rules(game_dir: &std::path::Path) -> XpRules {
    let path = game_dir.join("common/defines/00_defines.lua");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("讀不到 {}: {e}", path.display()));
    let get = |key: &str| -> i64 {
        let needle = format!("{key} = ");
        let pos = text.find(&needle).unwrap_or_else(|| panic!("defines 缺 {key}"));
        let rest = &text[pos + needle.len()..];
        let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(rest.len());
        ((rest[..end].parse::<f64>().expect(key)) * 100.0).round() as i64
    };
    XpRules {
        add: get("EQUIPMENT_MODULE_ADD_XP_COST"),
        replace: get("EQUIPMENT_MODULE_REPLACE_XP_COST"),
        convert: get("EQUIPMENT_MODULE_CONVERT_XP_COST"),
        remove: get("EQUIPMENT_MODULE_REMOVE_XP_COST"),
    }
}

/// 真實資料 adapter：科技以掃描索引判斷（data-driven，無前綴猜測），
/// 腳本以鏡射 World 語意的小求值器判斷（關鍵字見 eval_script）。
struct RealCtx {
    dlcs: BTreeSet<String>,
    ideas: BTreeSet<String>,
    airframe_techs: BTreeMap<String, Vec<String>>,
    module_techs: BTreeMap<String, Vec<String>>,
    researched: BTreeSet<String>,
    air_xp: Option<i64>,
    xp_rules: XpRules,
    name_taken: bool,
}

impl GateContext for RealCtx {
    fn has_dlc(&self, name: &str) -> Option<bool> {
        Some(self.dlcs.contains(name))
    }
    fn airframe_tech_unlocked(&self, id: &str) -> Option<bool> {
        Some(match self.airframe_techs.get(id) {
            // 沒有任何科技解鎖的機身＝鎖定（design_type_unlocked 語意）。
            None => false,
            Some(techs) => techs.iter().any(|t| self.researched.contains(t)),
        })
    }
    fn module_tech_unlocked(&self, id: &str) -> Option<bool> {
        Some(match self.module_techs.get(id) {
            // 無研發門檻的模組＝可用（TechData::module_unlocked 語意）。
            None => true,
            Some(techs) => techs.iter().any(|t| self.researched.contains(t)),
        })
    }
    fn evaluate_trigger(&self, script: &Script) -> Option<bool> {
        eval_script(script, &self.dlcs, &self.ideas)
    }
    fn air_experience_hundredths(&self) -> Option<i64> {
        self.air_xp
    }
    fn xp_rules(&self) -> Option<XpRules> {
        Some(self.xp_rules)
    }
    fn design_name_taken(&self, _name: &str) -> Option<bool> {
        Some(self.name_taken)
    }
}

fn real_ctx(game_dir: &std::path::Path, researched: &[&str], dlcs: &[&str], air_xp: i64) -> RealCtx {
    let (airframe_techs, module_techs) = real_tech_index(game_dir);
    RealCtx {
        dlcs: dlcs.iter().map(|s| s.to_string()).collect(),
        ideas: BTreeSet::new(),
        airframe_techs,
        module_techs,
        researched: researched.iter().map(|s| s.to_string()).collect(),
        air_xp: Some(air_xp),
        xp_rules: real_xp_rules(game_dir),
        name_taken: false,
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn aircraft_validation_real_data_small_plane_flow_to_commit_plan() {
    let Some(dir) = crate::pdx::test_game_dir() else { return };
    assert!(AircraftCatalog::real_data_available(&dir), "真實資料不存在於 {}", dir.display());
    let cat = AircraftCatalog::load(&dir).expect("真實資料應可載入");
    let rules = real_xp_rules(&dir);
    assert_eq!(rules.add, 500, "EQUIPMENT_MODULE_ADD_XP_COST = 5（原版 defines）");
    assert_eq!(rules.remove, 100);
    let ctx = real_ctx(&dir, &["basic_small_airframe", "engines_1", "aa_lmg"], &["By Blood Alone", "Arms Against Tyranny"], 50_000);

    // 草稿：small_plane_airframe_1（必填武器槽預設 empty → Incomplete）。
    let mut draft = AircraftDraft::new(&cat, "small_plane_airframe_1").expect("草稿建立");
    assert_eq!(draft.status(&cat).readiness, DraftReadiness::Incomplete);
    draft.set_module(&cat, "fixed_main_weapon_slot", "light_mg_2x").expect("light_mg_2x 與武器槽相容");

    let preview = submit_preview(&cat, &draft, &ctx);
    assert!(preview.committable, "真實小型機身＋機槍＋預設引擎應可提交: {:?}", preview.diagnostics);
    assert_eq!(preview.readiness, DraftReadiness::StructurallyComplete);
    assert!(preview.gates.iter().all(|g| g.outcome == GateOutcome::Passed));
    // 來源記錄：檔案門檻來自 00_plane_modules.txt（By Blood Alone）。
    let module_file_gate = preview
        .gates
        .iter()
        .find(|g| matches!(&g.kind, GateKind::FileGate { file, .. } if file.ends_with("00_plane_modules.txt")))
        .expect("模組檔案門檻應被評估");
    assert_eq!(module_file_gate.source, "common/units/equipment/modules/00_plane_modules.txt");
    assert!(preview.gates.iter().any(|g| matches!(&g.kind, GateKind::CanBeProduced { def } if def == "small_plane_airframe")));
    // XP：light_mg_2x 顯式 xp_cost 1（原版資料）；engine_1_1x 無顯式費用
    // → defines add 5。
    assert_eq!(preview.xp_cost_hundredths, Some(600));
    let mg = preview.xp_entries.iter().find(|e| e.module == "light_mg_2x").expect("light_mg_2x 費用");
    assert_eq!(mg.hundredths, 100);
    assert_eq!(mg.basis, XpBasis::ModuleXpCost { source: "common/units/equipment/modules/00_plane_modules.txt".into() });
    let engine = preview.xp_entries.iter().find(|e| e.module == "engine_1_1x").expect("engine_1_1x 費用");
    assert_eq!(engine.basis, XpBasis::EngineDefinesAdd);
    assert_eq!(engine.hundredths, 500);
    // 成本：機身 5 ＋ light_mg_2x 1 ＋ engine_1_1x 12 = 18 IC（草稿層既有
    // harness 的 17/18 一致）。
    assert_eq!(preview.production_cost_ic_hundredths, Some(1800));
    // 資源：機身 aluminium 3 + rubber 1（模組無 build_cost_resources）。
    assert_eq!(preview.resources.get("aluminium"), Some(&3));
    assert_eq!(preview.resources.get("rubber"), Some(&1));
    // 未確認公式照樣保留。
    assert!(preview.stat_preview.as_ref().expect("可預覽").incomplete_features.iter().any(|f| f.starts_with("thrust")));

    let plan = prepare_commit(&cat, &draft, &ctx, "BBA Fighter I").expect("提交計畫");
    assert_eq!(plan.config.len(), 2);
    assert_eq!(plan.config.get("fixed_main_weapon_slot").map(String::as_str), Some("light_mg_2x"));
    assert_eq!(plan.config.get("engine_type_slot").map(String::as_str), Some("engine_1_1x"));
    assert_eq!(plan.xp_cost_hundredths, 600);
    assert_eq!(plan.ic_cost_hundredths, 1800);
    assert!(plan.gates.iter().all(|g| g.outcome == GateOutcome::Passed));

    // 交付報告：資料至提交預覽流程的診斷與來源。
    let mut report = String::new();
    report.push_str("飛機提交驗證 — 真實資料流程（small_plane_airframe_1）\n");
    let resolved = cat.resolve_airframe("small_plane_airframe_1").unwrap();
    report.push_str(&format!("機身鏈: {}\n", resolved.chain.join(" -> ")));
    for (i, source) in resolved.sources.iter().enumerate() {
        report.push_str(&format!("  機身鏈來源 {}: {}\n", resolved.chain[i], source));
    }
    for entry in &plan.xp_entries {
        report.push_str(&format!(
            "  XP {}（槽位 {}）= {:.2}，依據 {:?}\n",
            entry.module,
            entry.slot,
            entry.hundredths as f64 / 100.0,
            entry.basis
        ));
    }
    report.push_str(&format!(
        "XP 總計 {:.2}（light_mg_2x xp_cost=1 為原版資料；engine_1_1x 無顯式費用，用 EQUIPMENT_MODULE_ADD_XP_COST=5）\n",
        plan.xp_cost_hundredths as f64 / 100.0
    ));
    report.push_str(&format!("IC 成本 {:.2}\n", plan.ic_cost_hundredths as f64 / 100.0));
    report.push_str(&format!("資源 {:?}\n", plan.resources));
    for g in &plan.gates {
        report.push_str(&format!("  gate {:?} {} {} -> {:?}\n", g.kind, g.subject, g.source, g.outcome));
    }
    report.push_str(&format!("未確認項 {:?}\n", plan.unconfirmed));
    let out_dir = std::path::Path::new("target/verification/aircraft-design-validation");
    std::fs::create_dir_all(out_dir).unwrap();
    std::fs::write(out_dir.join("report.txt"), report).unwrap();
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn aircraft_validation_real_data_tech_lock_unlock_and_dlc() {
    let Some(dir) = crate::pdx::test_game_dir() else { return };
    assert!(AircraftCatalog::real_data_available(&dir), "真實資料不存在於 {}", dir.display());
    let cat = AircraftCatalog::load(&dir).unwrap();

    // 缺 aa_lmg：light_mg_2x 科技鎖定（enable_equipment_modules 資料）。
    let ctx = real_ctx(&dir, &["basic_small_airframe", "engines_1"], &["By Blood Alone", "Arms Against Tyranny"], 50_000);
    let mut draft = AircraftDraft::new(&cat, "small_plane_airframe_1").unwrap();
    draft.set_module(&cat, "fixed_main_weapon_slot", "light_mg_2x").unwrap();
    let preview = submit_preview(&cat, &draft, &ctx);
    assert!(!preview.committable);
    assert!(has_blocker(&preview, "module_tech_locked", "light_mg_2x"));
    assert!(prepare_commit(&cat, &draft, &ctx, "X").is_err());

    // 缺 basic_small_airframe：機身科技鎖定（enable_equipments 資料）。
    let ctx = real_ctx(&dir, &["engines_1", "aa_lmg"], &["By Blood Alone", "Arms Against Tyranny"], 50_000);
    let preview = submit_preview(&cat, &draft, &ctx);
    assert!(!preview.committable);
    assert!(has_blocker(&preview, "airframe_tech_locked", "small_plane_airframe_1"));

    // 缺 By Blood Alone：模組檔案層 DLC 門檻失敗（整個
    // equipment_modules 區塊被 has_dlc 門檻擋住）。
    let ctx = real_ctx(&dir, &["basic_small_airframe", "engines_1", "aa_lmg"], &["Arms Against Tyranny"], 50_000);
    let preview = submit_preview(&cat, &draft, &ctx);
    assert!(!preview.committable);
    assert!(has_blocker(&preview, "file_gate_failed", "00_plane_modules.txt"));
    // can_be_produced 的 if/else 在無 AAT 時走 else 分支，仍可求值。
    assert!(preview.gates.iter().any(|g| matches!(&g.kind, GateKind::CanBeProduced { .. }) && g.outcome == GateOutcome::Passed));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn aircraft_validation_real_data_module_count_limit_torpedo() {
    let Some(dir) = crate::pdx::test_game_dir() else { return };
    assert!(AircraftCatalog::real_data_available(&dir), "真實資料不存在於 {}", dir.display());
    let cat = AircraftCatalog::load(&dir).unwrap();
    let ctx = real_ctx(&dir, &["basic_small_airframe", "engines_1", "air_torpedoe_1"], &["By Blood Alone", "Arms Against Tyranny"], 50_000);

    // 原型別的 module_count_limit（torpedo_mounting count < 2）及於變體：
    // 主武器槽裝一枚魚雷 → 1 ≤ 1，可提交。
    let mut draft = AircraftDraft::new(&cat, "small_plane_airframe_1").unwrap();
    draft.set_module(&cat, "fixed_main_weapon_slot", "torpedo_mounting").unwrap();
    let preview = submit_preview(&cat, &draft, &ctx);
    assert!(preview.committable, "單枚魚雷不應觸發數量上限: {:?}", preview.diagnostics);

    // 副武器槽再裝一枚（同一模組兩個槽位都計入）→ 2 > 1，拒絕。
    draft.set_module(&cat, "fixed_auxiliary_weapon_slot_1", "torpedo_mounting").expect("副武器槽接受 nav_bomber_weapon");
    let preview = submit_preview(&cat, &draft, &ctx);
    assert!(!preview.committable);
    assert!(has_blocker(&preview, "module_count_limit", "torpedo_mounting"));
    assert!(preview.blockers().find(|d| d.code == "module_count_limit").is_some_and(|d| d.detail.contains("安裝後 2 個，上限 1")));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn aircraft_validation_real_data_insufficient_xp_and_refusal_atomicity() {
    let Some(dir) = crate::pdx::test_game_dir() else { return };
    assert!(AircraftCatalog::real_data_available(&dir), "真實資料不存在於 {}", dir.display());
    let cat = AircraftCatalog::load(&dir).unwrap();
    let ctx = real_ctx(
        &dir,
        &["basic_small_airframe", "engines_1", "aa_lmg"],
        &["By Blood Alone", "Arms Against Tyranny"],
        100, // 1.00 XP < 6.00
    );
    let mut draft = AircraftDraft::new(&cat, "small_plane_airframe_1").unwrap();
    draft.set_module(&cat, "fixed_main_weapon_slot", "light_mg_2x").unwrap();
    let before = draft.clone();

    let preview = submit_preview(&cat, &draft, &ctx);
    assert!(!preview.committable);
    assert!(has_blocker(&preview, "insufficient_xp", "6.00"));
    let refusal = prepare_commit(&cat, &draft, &ctx, "Poor").unwrap_err();
    assert!(refusal.diagnostics.iter().any(|d| d.code == "insufficient_xp"));
    assert_eq!(draft, before, "拒絕不改草稿");
}
