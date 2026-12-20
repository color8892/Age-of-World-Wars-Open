use super::*;
use crate::fingerprint::sha256_hex;
use crate::pdx::{self, Block, Op, Script, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

// ---------------------------------------------------------------------------
// Loading
// ---------------------------------------------------------------------------

impl AircraftCatalog {
    /// 讀取 game_dir 下的三個指定來源檔。目錄或檔案缺少是錯誤；parse
    /// warning、常數、重複 id 等是 issues，載入繼續。
    pub fn load(game_dir: &Path) -> Result<AircraftCatalog, CatalogError> {
        let equipment = game_dir.join("common/units/equipment");
        if !equipment.is_dir() {
            return Err(CatalogError::MissingDir { path: equipment.display().to_string() });
        }
        if !equipment.join("modules").is_dir() {
            return Err(CatalogError::MissingDir { path: equipment.join("modules").display().to_string() });
        }

        let mut cat = AircraftCatalog { schema_version: SCHEMA_VERSION, ..Default::default() };
        let mut airframe_defs: Vec<(String, AirframeDef)> = Vec::new();
        let mut module_defs: Vec<(String, ModuleDef)> = Vec::new();
        let mut dup_defs: Vec<(String, DuplicateArchetype)> = Vec::new();

        for rel in AIRFRAME_FILES.into_iter().chain(MODULE_FILES).chain(std::iter::once(TRANSPORT_FILE)) {
            let path = game_dir.join(rel);
            if !path.is_file() {
                if rel == TRANSPORT_FILE {
                    continue;
                }
                return Err(CatalogError::MissingFile { path: rel.to_string() });
            }
            let raw = std::fs::read(&path).map_err(|e| CatalogError::ReadFile { path: rel.to_string(), detail: e.to_string() })?;
            let sha = sha256_hex(&raw);
            cat.source_files.push(SourceFile { path: rel.to_string(), sha256: sha });
            let src = pdx::read_text(&path).map_err(|e| CatalogError::ReadFile { path: rel.to_string(), detail: e.to_string() })?;
            let (root, warnings) = pdx::parse(&src);
            for w in warnings {
                cat.issues.push(CatalogIssue {
                    kind: "parse_warning",
                    source: rel.to_string(),
                    detail: format!("line {}: {}", w.line, w.msg),
                });
            }
            // 頂層 @ 常數（鍵含 @ 前綴）；無法解析的常數記 issue，不當 0。
            let mut consts: HashMap<&str, f64> = HashMap::new();
            for item in &root.items {
                let Some(key) = item.key else {
                    cat.issues.push(CatalogIssue {
                        kind: "unexpected_top_level",
                        source: rel.to_string(),
                        detail: "檔案頂層有裸值".into(),
                    });
                    continue;
                };
                if key.starts_with('@') {
                    match item.value.as_str().and_then(|s| s.parse::<f64>().ok()) {
                        Some(v) => {
                            consts.insert(key, v);
                        }
                        None => cat.issues.push(CatalogIssue {
                            kind: "bad_constant",
                            source: rel.to_string(),
                            detail: format!("{key} 不是可解析的數值常數"),
                        }),
                    }
                    continue;
                }
                let Some(section) = item.value.as_block() else {
                    cat.issues.push(CatalogIssue {
                        kind: "unexpected_top_level",
                        source: rel.to_string(),
                        detail: format!("頂層 {key} 不是區塊，未納入目錄"),
                    });
                    continue;
                };
                match key {
                    "equipments" => read_equipments(section, rel, &consts, &mut cat, &mut airframe_defs),
                    "duplicate_archetypes" => read_duplicate_archetypes(section, rel, &consts, &mut cat, &mut dup_defs),
                    "equipment_modules" => read_equipment_modules(section, rel, &consts, &mut cat, &mut module_defs),
                    other => cat.issues.push(CatalogIssue {
                        kind: "unexpected_top_level",
                        source: rel.to_string(),
                        detail: format!("頂層區塊 {other} 未納入目錄"),
                    }),
                }
            }
        }

        // 重複 id 是診斷：全部剔除，不猜載入覆蓋順序。
        let airframe_defs = dedupe(airframe_defs, "duplicate_airframe_id", &mut cat);
        let module_defs = dedupe(module_defs, "duplicate_module_id", &mut cat);
        let dup_defs = dedupe(dup_defs, "duplicate_duplicate_archetype_id", &mut cat);
        for (id, def) in airframe_defs {
            cat.airframes.insert(id, def);
        }
        for (id, def) in module_defs {
            cat.modules.insert(id, def);
        }
        for (id, def) in dup_defs {
            cat.duplicate_archetypes.insert(id, def);
        }

        cat.materialize_duplicate_archetypes();

        cat.source_files.sort_by(|a, b| a.path.cmp(&b.path));
        cat.file_gates.sort_by(|a, b| (&a.file, &a.section, &a.name).cmp(&(&b.file, &b.section, &b.name)));
        cat.issues.sort_by(|a, b| (&a.source, a.kind, &a.detail).cmp(&(&b.source, b.kind, &b.detail)));
        Ok(cat)
    }

    /// 三個指定來源檔是否都在（真實資料測試的明確前置檢查）。
    pub fn real_data_available(game_dir: &Path) -> bool {
        AIRFRAME_FILES.into_iter().chain(MODULE_FILES).all(|rel| game_dir.join(rel).is_file())
    }
}

trait Sourced {
    fn source(&self) -> &str;
}
impl Sourced for AirframeDef {
    fn source(&self) -> &str {
        &self.source
    }
}
impl Sourced for ModuleDef {
    fn source(&self) -> &str {
        &self.source
    }
}
impl Sourced for DuplicateArchetype {
    fn source(&self) -> &str {
        &self.source
    }
}

/// 重複 id 的處理：列出全部來源、記 issue、全部剔除。
fn dedupe<T: Sourced>(defs: Vec<(String, T)>, kind: &'static str, cat: &mut AircraftCatalog) -> Vec<(String, T)> {
    let mut counts: BTreeMap<&String, usize> = BTreeMap::new();
    for (id, _) in &defs {
        *counts.entry(id).or_default() += 1;
    }
    let dupes: BTreeSet<String> = counts.into_iter().filter(|(_, n)| *n > 1).map(|(id, _)| id.clone()).collect();
    for id in &dupes {
        let sources: Vec<String> = defs.iter().filter(|(i, _)| i == id).map(|(_, d)| d.source().to_string()).collect();
        cat.issues.push(CatalogIssue {
            kind,
            source: sources.join(", "),
            detail: format!("id {id} 重複定義 {} 次，全部剔除，不猜覆蓋順序", sources.len()),
        });
    }
    defs.into_iter().filter(|(id, _)| !dupes.contains(id)).collect()
}

fn read_equipments(
    section: &Block,
    rel: &str,
    consts: &HashMap<&str, f64>,
    cat: &mut AircraftCatalog,
    out: &mut Vec<(String, AirframeDef)>,
) {
    for item in &section.items {
        let Some(name) = item.key else {
            cat.issues.push(CatalogIssue { kind: "unexpected_item", source: rel.to_string(), detail: "equipments 內有裸值".into() });
            continue;
        };
        match &item.value {
            Value::Block(b) if name == "limit" || name == "allow" => cat.file_gates.push(FileGate {
                file: rel.to_string(),
                section: "equipments".into(),
                name: name.to_string(),
                script: Script::from_block(b, consts),
            }),
            Value::Block(b) => out.push((name.to_string(), parse_airframe(name, b, rel, consts, cat))),
            _ => cat.issues.push(CatalogIssue {
                kind: "unexpected_item",
                source: rel.to_string(),
                detail: format!("equipments 內的 {name} 不是區塊"),
            }),
        }
    }
}

fn read_equipment_modules(
    section: &Block,
    rel: &str,
    consts: &HashMap<&str, f64>,
    cat: &mut AircraftCatalog,
    out: &mut Vec<(String, ModuleDef)>,
) {
    for item in &section.items {
        let Some(name) = item.key else {
            cat.issues
                .push(CatalogIssue { kind: "unexpected_item", source: rel.to_string(), detail: "equipment_modules 內有裸值".into() });
            continue;
        };
        match &item.value {
            Value::Block(b) if name == "limit" || name == "allow" => cat.file_gates.push(FileGate {
                file: rel.to_string(),
                section: "equipment_modules".into(),
                name: name.to_string(),
                script: Script::from_block(b, consts),
            }),
            Value::Block(b) => out.push((name.to_string(), parse_module(name, b, rel, consts, cat))),
            _ => cat.issues.push(CatalogIssue {
                kind: "unexpected_item",
                source: rel.to_string(),
                detail: format!("equipment_modules 內的 {name} 不是區塊"),
            }),
        }
    }
}

fn read_duplicate_archetypes(
    section: &Block,
    rel: &str,
    consts: &HashMap<&str, f64>,
    cat: &mut AircraftCatalog,
    out: &mut Vec<(String, DuplicateArchetype)>,
) {
    for item in &section.items {
        let (Some(name), Value::Block(b)) = (item.key, &item.value) else {
            cat.issues.push(CatalogIssue {
                kind: "unexpected_item",
                source: rel.to_string(),
                detail: "duplicate_archetypes 內有非定義項".into(),
            });
            continue;
        };
        let mut dup = DuplicateArchetype {
            id: name.to_string(),
            source: rel.to_string(),
            archetype: b.get_str("archetype").map(str::to_owned),
            types: Vec::new(),
            raw_blocks: Vec::new(),
            quoted: BTreeMap::new(),
            scalars: BTreeMap::new(),
        };
        for item in &b.items {
            let Some(key) = item.key else {
                cat.issues.push(CatalogIssue { kind: "unexpected_item", source: rel.to_string(), detail: format!("{name} 內有裸值") });
                continue;
            };
            if item.op != Op::Eq {
                cat.issues.push(CatalogIssue {
                    kind: "unexpected_op",
                    source: rel.to_string(),
                    detail: format!("{name}.{key} 不是 = 賦值，忽略"),
                });
                continue;
            }
            match &item.value {
                Value::Block(inner) if key == "type" => {
                    dup.types = inner.values().filter_map(|v| v.as_str().map(str::to_owned)).collect();
                }
                Value::Block(inner) => {
                    dup.raw_blocks.push(NamedScript { name: key.to_string(), script: Script::from_block(inner, consts) })
                }
                Value::Scalar(s) | Value::Quoted(s) => {
                    if key == "type" {
                        dup.types.push(s.to_string());
                    } else if dup.archetype.as_deref() != Some(s) || key != "archetype" {
                        dup.scalars.entry(key.to_string()).or_insert_with(|| substitute(s, consts, rel, cat));
                    }
                }
                Value::Tagged(_, _) => cat.issues.push(CatalogIssue {
                    kind: "unexpected_item",
                    source: rel.to_string(),
                    detail: format!("{name}.{key} 是色彩標籤，未解讀"),
                }),
            }
        }
        out.push((name.to_string(), dup));
    }
}

/// `@常數` 替換：可解析 → 數值字串；不可解析 → 保留原樣並記 issue（不當 0）。
fn substitute(text: &str, consts: &HashMap<&str, f64>, rel: &str, cat: &mut AircraftCatalog) -> String {
    if text.starts_with('@') {
        return match consts.get(text) {
            Some(v) => v.to_string(),
            None => {
                cat.issues.push(CatalogIssue {
                    kind: "unresolved_constant",
                    source: rel.to_string(),
                    detail: format!("{text} 未在本檔頂層定義或不可解析，數值保留原樣"),
                });
                text.to_string()
            }
        };
    }
    text.to_string()
}

fn parse_airframe(name: &str, b: &Block, rel: &str, consts: &HashMap<&str, f64>, cat: &mut AircraftCatalog) -> AirframeDef {
    let mut def = AirframeDef {
        id: name.to_string(),
        source: rel.to_string(),
        parent: b.get_str("parent").map(str::to_owned),
        archetype: b.get_str("archetype").map(str::to_owned),
        year: None,
        types: Vec::new(),
        is_archetype: None,
        stats: BTreeMap::new(),
        module_slots: SlotsSpec::Missing,
        default_modules: DefaultsSpec::Missing,
        gates: Vec::new(),
        scalar_gates: BTreeMap::new(),
        restrictions: Vec::new(),
        quoted: BTreeMap::new(),
    };
    def.types = read_types(b);
    if let Some(v) = b.get("year") {
        match v.as_str().and_then(|s| s.parse::<u32>().ok()) {
            Some(y) => def.year = Some(y),
            None => {
                cat.issues
                    .push(CatalogIssue { kind: "bad_year", source: rel.to_string(), detail: format!("{name} 的 year 不是非負整數") })
            }
        }
    }
    match b.get("is_archetype") {
        Some(Value::Scalar(s)) => match *s {
            "yes" => def.is_archetype = Some(true),
            "no" => def.is_archetype = Some(false),
            other => {
                cat.issues.push(CatalogIssue {
                    kind: "bad_bool",
                    source: rel.to_string(),
                    detail: format!("{name} 的 is_archetype = {other} 不是 yes/no"),
                });
                def.stats.insert("is_archetype".into(), other.into());
            }
        },
        Some(_) => cat.issues.push(CatalogIssue {
            kind: "bad_bool",
            source: rel.to_string(),
            detail: format!("{name} 的 is_archetype 不是 scalar"),
        }),
        None => {}
    }
    match b.get("module_slots") {
        Some(Value::Block(slots)) => {
            let mut map = BTreeMap::new();
            for item in &slots.items {
                let (Some(slot), Value::Block(sb)) = (item.key, &item.value) else {
                    cat.issues.push(CatalogIssue {
                        kind: "unexpected_slot_item",
                        source: rel.to_string(),
                        detail: format!("{name} 的 module_slots 內有非槽位項"),
                    });
                    continue;
                };
                map.insert(slot.to_string(), parse_slot(sb, rel, consts, cat, name, slot));
            }
            def.module_slots = SlotsSpec::Block(map);
        }
        Some(Value::Scalar("inherit")) => def.module_slots = SlotsSpec::Inherit,
        // An explicit absence stops the parent/archetype slot search.
        Some(Value::Scalar("none")) => def.module_slots = SlotsSpec::Block(BTreeMap::new()),
        Some(Value::Scalar(other)) => cat.issues.push(CatalogIssue {
            kind: "unexpected_module_slots",
            source: rel.to_string(),
            detail: format!("{name} 的 module_slots = {other} 不是 inherit 或區塊，當缺省"),
        }),
        Some(_) => cat.issues.push(CatalogIssue {
            kind: "unexpected_module_slots",
            source: rel.to_string(),
            detail: format!("{name} 的 module_slots 形態不明，當缺省"),
        }),
        None => {}
    }
    if let Some(Value::Block(dm)) = b.get("default_modules") {
        let mut map = BTreeMap::new();
        for item in &dm.items {
            match (item.key, &item.value) {
                (Some(slot), Value::Scalar(m) | Value::Quoted(m)) => {
                    map.insert(slot.to_string(), substitute(m, consts, rel, cat));
                }
                (Some(slot), _) => cat.issues.push(CatalogIssue {
                    kind: "unexpected_default_value",
                    source: rel.to_string(),
                    detail: format!("{name} 的 default_modules.{slot} 不是模組名，略過"),
                }),
                (None, _) => cat.issues.push(CatalogIssue {
                    kind: "unexpected_item",
                    source: rel.to_string(),
                    detail: format!("{name} 的 default_modules 內有裸值"),
                }),
            }
        }
        def.default_modules = DefaultsSpec::Block(map);
    }

    const HANDLED: [&str; 7] = ["parent", "archetype", "year", "type", "is_archetype", "module_slots", "default_modules"];
    for item in &b.items {
        let Some(key) = item.key else {
            cat.issues.push(CatalogIssue { kind: "unexpected_item", source: rel.to_string(), detail: format!("{name} 內有裸值") });
            continue;
        };
        if HANDLED.contains(&key) {
            continue;
        }
        if item.op != Op::Eq {
            cat.issues.push(CatalogIssue {
                kind: "unexpected_op",
                source: rel.to_string(),
                detail: format!("{name}.{key} 不是 = 賦值，忽略"),
            });
            continue;
        }
        match &item.value {
            Value::Block(inner) => match key {
                "limit" | "allow" => def.gates.push(NamedScript { name: key.to_string(), script: Script::from_block(inner, consts) }),
                _ => def.restrictions.push(NamedScript { name: key.to_string(), script: Script::from_block(inner, consts) }),
            },
            Value::Quoted(text) => {
                if key == "has_dlc" {
                    def.scalar_gates.entry(key.to_string()).or_insert_with(|| text.to_string());
                } else {
                    def.quoted.entry(key.to_string()).or_insert_with(|| text.to_string());
                }
            }
            Value::Scalar(text) => {
                let value = substitute(text, consts, rel, cat);
                if key == "has_dlc" {
                    def.scalar_gates.entry(key.to_string()).or_insert(value);
                } else {
                    def.stats.entry(key.to_string()).or_insert(value);
                }
            }
            Value::Tagged(_, _) => cat.issues.push(CatalogIssue {
                kind: "unexpected_item",
                source: rel.to_string(),
                detail: format!("{name}.{key} 是色彩標籤，未解讀"),
            }),
        }
    }
    def
}

fn parse_slot(sb: &Block, rel: &str, consts: &HashMap<&str, f64>, cat: &mut AircraftCatalog, def_name: &str, slot_name: &str) -> SlotDef {
    let mut slot = SlotDef::default();
    for item in &sb.items {
        let Some(key) = item.key else {
            cat.issues.push(CatalogIssue {
                kind: "unexpected_slot_item",
                source: rel.to_string(),
                detail: format!("{def_name}.{slot_name} 內有裸值"),
            });
            continue;
        };
        if item.op != Op::Eq {
            cat.issues.push(CatalogIssue {
                kind: "unexpected_op",
                source: rel.to_string(),
                detail: format!("{def_name}.{slot_name}.{key} 不是 = 賦值"),
            });
            continue;
        }
        match (key, &item.value) {
            ("required", Value::Scalar(s)) => match *s {
                "yes" => slot.required = Some(true),
                "no" => slot.required = Some(false),
                other => cat.issues.push(CatalogIssue {
                    kind: "bad_bool",
                    source: rel.to_string(),
                    detail: format!("{def_name}.{slot_name}.required = {other} 不是 yes/no"),
                }),
            },
            ("allowed_module_categories", Value::Block(cats)) => {
                for v in cats.values() {
                    if let Some(s) = v.as_str() {
                        slot.allowed_module_categories.push(s.to_string());
                    } else {
                        cat.issues.push(CatalogIssue {
                            kind: "unexpected_slot_item",
                            source: rel.to_string(),
                            detail: format!("{def_name}.{slot_name}.allowed_module_categories 有非名稱項"),
                        });
                    }
                }
            }
            ("limit" | "allow", Value::Block(inner)) => {
                slot.gates.push(NamedScript { name: key.to_string(), script: Script::from_block(inner, consts) })
            }
            (_, Value::Block(_inner)) => cat.issues.push(CatalogIssue {
                kind: "unexpected_slot_item",
                source: rel.to_string(),
                detail: format!("{def_name}.{slot_name}.{key} 是未預期的區塊，未保存"),
            }),
            (_, Value::Quoted(text)) => {
                slot.unknown_scalars.entry(key.to_string()).or_insert_with(|| text.to_string());
            }
            (_, Value::Scalar(text)) => {
                slot.unknown_scalars.entry(key.to_string()).or_insert_with(|| substitute(text, consts, rel, cat));
            }
            (_, Value::Tagged(_, _)) => cat.issues.push(CatalogIssue {
                kind: "unexpected_slot_item",
                source: rel.to_string(),
                detail: format!("{def_name}.{slot_name}.{key} 是色彩標籤"),
            }),
        }
    }
    slot
}

fn parse_module(name: &str, b: &Block, rel: &str, consts: &HashMap<&str, f64>, cat: &mut AircraftCatalog) -> ModuleDef {
    let mut def = ModuleDef {
        id: name.to_string(),
        source: rel.to_string(),
        parent: b.get_str("parent").map(str::to_owned),
        category: b.get_str("category").map(str::to_owned),
        add_stats: BTreeMap::new(),
        multiply_stats: BTreeMap::new(),
        stats: BTreeMap::new(),
        gates: Vec::new(),
        scalar_gates: BTreeMap::new(),
        restrictions: Vec::new(),
        quoted: BTreeMap::new(),
    };
    if let Some(Value::Block(_)) = b.get("category") {
        cat.issues.push(CatalogIssue {
            kind: "unexpected_category",
            source: rel.to_string(),
            detail: format!("{name} 的 category 是區塊而非名稱"),
        });
        def.category = None;
    }
    for (key, target) in [("add_stats", &mut def.add_stats), ("multiply_stats", &mut def.multiply_stats)] {
        if let Some(Value::Block(stats)) = b.get(key) {
            for item in &stats.items {
                match (item.key, &item.value) {
                    (Some(k), Value::Scalar(v) | Value::Quoted(v)) => {
                        target.entry(k.to_string()).or_insert(substitute(v, consts, rel, cat));
                    }
                    (Some(k), _) => cat.issues.push(CatalogIssue {
                        kind: "unexpected_item",
                        source: rel.to_string(),
                        detail: format!("{name}.{key}.{k} 不是數值，略過"),
                    }),
                    (None, _) => cat.issues.push(CatalogIssue {
                        kind: "unexpected_item",
                        source: rel.to_string(),
                        detail: format!("{name}.{key} 內有裸值"),
                    }),
                }
            }
        }
    }
    for item in &b.items {
        let Some(key) = item.key else {
            cat.issues.push(CatalogIssue { kind: "unexpected_item", source: rel.to_string(), detail: format!("{name} 內有裸值") });
            continue;
        };
        if matches!(key, "parent" | "category" | "add_stats" | "multiply_stats") {
            continue;
        }
        if item.op != Op::Eq {
            cat.issues.push(CatalogIssue {
                kind: "unexpected_op",
                source: rel.to_string(),
                detail: format!("{name}.{key} 不是 = 賦值，忽略"),
            });
            continue;
        }
        match &item.value {
            Value::Block(inner) => match key {
                "limit" | "allow" => def.gates.push(NamedScript { name: key.to_string(), script: Script::from_block(inner, consts) }),
                _ => def.restrictions.push(NamedScript { name: key.to_string(), script: Script::from_block(inner, consts) }),
            },
            Value::Quoted(text) => {
                if key == "has_dlc" {
                    def.scalar_gates.entry(key.to_string()).or_insert_with(|| text.to_string());
                } else {
                    def.quoted.entry(key.to_string()).or_insert_with(|| text.to_string());
                }
            }
            Value::Scalar(text) => {
                let value = substitute(text, consts, rel, cat);
                if key == "has_dlc" {
                    def.scalar_gates.entry(key.to_string()).or_insert(value);
                } else {
                    def.stats.entry(key.to_string()).or_insert(value);
                }
            }
            Value::Tagged(_, _) => cat.issues.push(CatalogIssue {
                kind: "unexpected_item",
                source: rel.to_string(),
                detail: format!("{name}.{key} 是色彩標籤，未解讀"),
            }),
        }
    }
    def
}

fn read_types(b: &Block) -> Vec<String> {
    match b.get("type") {
        Some(Value::Scalar(s) | Value::Quoted(s)) => vec![s.to_string()],
        Some(Value::Block(t)) => t.values().filter_map(|v| v.as_str().map(str::to_owned)).collect(),
        _ => Vec::new(),
    }
}
