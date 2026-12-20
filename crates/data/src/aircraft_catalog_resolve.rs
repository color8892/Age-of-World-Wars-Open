use super::*;
use std::collections::{BTreeMap, BTreeSet};

// ---------------------------------------------------------------------------
// B: inheritance resolution
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveError {
    Unknown { id: String },
    Cycle { id: String, chain: Vec<String> },
    MissingParent { id: String, parent: String, chain: Vec<String> },
}

impl ResolveError {
    pub(super) fn reason(&self) -> String {
        match self {
            ResolveError::Unknown { id } => format!("{id} 不在目錄（可能因重複定義被剔除）"),
            ResolveError::Cycle { id, .. } => format!("{id} 的繼承鏈有循環"),
            ResolveError::MissingParent { parent, .. } => format!("父定義 {parent} 不在目錄"),
        }
    }
}

impl std::fmt::Display for ResolveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.reason())
    }
}

#[derive(Debug, Clone)]
pub struct ResolvedAirframe {
    pub id: String,
    /// self → parents → （self 聲明的）archetype，供診斷。
    pub chain: Vec<String>,
    /// 與 chain 平行的來源檔。
    pub sources: Vec<String>,
    /// 本定義自己的 year（無繼承證據）。
    pub year: Option<u32>,
    /// 繼承鏈上第一個有 type 的定義。
    pub types: Vec<String>,
    pub is_archetype: Option<bool>,
    /// 每鍵 child-over-parent 後的原始字串。
    pub stats: BTreeMap<String, String>,
    /// 每鍵提供者的來源檔。
    pub stat_sources: BTreeMap<String, String>,
    pub module_slots: ResolvedSlots,
    pub default_modules: DefaultsSpec,
    /// 無法確認的語義（archetype 缺、slots unresolved…）。
    pub incomplete: Vec<String>,
}

#[derive(Debug, Clone)]
pub enum ResolvedSlots {
    /// 整條繼承鏈都沒有 module_slots（固定型號）。
    Missing,
    /// 有 `inherit` 但鏈上找不到顯式區塊。
    Unresolved { reason: String },
    /// 第一個顯式區塊（整塊覆蓋，不逐槽合併——aircraft_data 的既有規則）。
    Block(BTreeMap<String, SlotDef>),
}

#[derive(Debug, Clone)]
pub struct ResolvedModule {
    pub id: String,
    pub chain: Vec<String>,
    pub sources: Vec<String>,
    /// 繼承鏈上第一個 category。
    pub category: Option<String>,
    pub add_stats: BTreeMap<String, String>,
    pub multiply_stats: BTreeMap<String, String>,
    pub add_sources: BTreeMap<String, String>,
    pub multiply_sources: BTreeMap<String, String>,
    /// 直接 scalar 欄位（xp_cost、dismantle_cost_ic…）的每鍵
    /// child-over-parent 合成（提交驗證層依此取得 xp_cost 依據）。
    pub stats: BTreeMap<String, String>,
    /// 與 stats 平行的提供者來源檔。
    pub stat_sources: BTreeMap<String, String>,
    pub incomplete: Vec<String>,
}

impl AircraftCatalog {
    pub fn resolve_airframe(&self, id: &str) -> Result<ResolvedAirframe, ResolveError> {
        let mut chain: Vec<String> = Vec::new();
        let mut defs = Vec::new();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut cur = Some(id.to_string());
        while let Some(n) = cur {
            if !seen.insert(n.clone()) || chain.len() >= MAX_CHAIN {
                return Err(ResolveError::Cycle { id: id.to_string(), chain });
            }
            let Some(def) = self.airframes.get(&n) else {
                return match chain.last().cloned() {
                    None => Err(ResolveError::Unknown { id: n }),
                    Some(last) => Err(ResolveError::MissingParent { id: last, parent: n, chain }),
                };
            };
            chain.push(n);
            defs.push(def);
            cur = def.parent.clone();
        }
        // The walk starts at `id`, so a successful walk always holds its definition first.
        let Some(&root) = defs.first() else {
            return Err(ResolveError::Unknown { id: id.to_string() });
        };
        // aircraft_data::chain 的規則：self 聲明的 archetype 補在鏈尾。
        let mut incomplete = Vec::new();
        if let Some(a) = root.archetype.clone()
            && seen.insert(a.clone())
        {
            if let Some(def) = self.airframes.get(&a) {
                chain.push(a);
                defs.push(def);
            } else {
                incomplete.push(format!("archetype {a} 不在目錄，繼承鏈不含它"));
            }
        }

        let sources: Vec<String> = defs.iter().map(|def| def.source.clone()).collect();
        let mut stats = BTreeMap::new();
        let mut stat_sources = BTreeMap::new();
        for (name, def) in chain.iter().zip(&defs) {
            for (k, v) in &def.stats {
                if !stats.contains_key(k) {
                    stats.insert(k.clone(), v.clone());
                    let source = self
                        .duplicate_origins
                        .get(name)
                        .filter(|o| o.overridden_stats.contains(k))
                        .map_or(&def.source, |o| &o.declaration_source);
                    stat_sources.insert(k.clone(), source.clone());
                }
            }
        }
        let types = defs
            .iter()
            .find_map(|def| {
                let t = &def.types;
                (!t.is_empty()).then(|| t.clone())
            })
            .unwrap_or_default();
        let is_archetype = defs.iter().find_map(|def| def.is_archetype);

        let mut module_slots = ResolvedSlots::Missing;
        let mut saw_inherit = false;
        for def in &defs {
            match &def.module_slots {
                SlotsSpec::Block(map) => {
                    module_slots = ResolvedSlots::Block(map.clone());
                    break;
                }
                SlotsSpec::Inherit => saw_inherit = true,
                SlotsSpec::Missing => {}
            }
        }
        if saw_inherit && matches!(module_slots, ResolvedSlots::Missing) {
            let reason = "module_slots = inherit 但繼承鏈上沒有顯式區塊".to_string();
            incomplete.push(reason.clone());
            module_slots = ResolvedSlots::Unresolved { reason };
        }

        let default_modules = defs
            .iter()
            .find_map(|def| match &def.default_modules {
                DefaultsSpec::Block(m) => Some(DefaultsSpec::Block(m.clone())),
                DefaultsSpec::Missing => None,
            })
            .unwrap_or(DefaultsSpec::Missing);

        Ok(ResolvedAirframe {
            id: id.to_string(),
            chain,
            sources,
            year: root.year,
            types,
            is_archetype,
            stats,
            stat_sources,
            module_slots,
            default_modules,
            incomplete,
        })
    }

    pub fn resolve_module(&self, id: &str) -> Result<ResolvedModule, ResolveError> {
        let mut chain: Vec<String> = Vec::new();
        let mut defs = Vec::new();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut cur = Some(id.to_string());
        while let Some(n) = cur {
            if !seen.insert(n.clone()) || chain.len() >= MAX_CHAIN {
                return Err(ResolveError::Cycle { id: id.to_string(), chain });
            }
            let Some(def) = self.modules.get(&n) else {
                return match chain.last().cloned() {
                    None => Err(ResolveError::Unknown { id: n }),
                    Some(last) => Err(ResolveError::MissingParent { id: last, parent: n, chain }),
                };
            };
            chain.push(n);
            defs.push(def);
            cur = def.parent.clone();
        }
        let sources = defs.iter().map(|def| def.source.clone()).collect();
        let mut add = BTreeMap::new();
        let mut multiply = BTreeMap::new();
        let mut add_sources = BTreeMap::new();
        let mut multiply_sources = BTreeMap::new();
        let mut stats = BTreeMap::new();
        let mut stat_sources = BTreeMap::new();
        for def in &defs {
            for (k, v) in &def.add_stats {
                if !add.contains_key(k) {
                    add.insert(k.clone(), v.clone());
                    add_sources.insert(k.clone(), def.source.clone());
                }
            }
            for (k, v) in &def.multiply_stats {
                if !multiply.contains_key(k) {
                    multiply.insert(k.clone(), v.clone());
                    multiply_sources.insert(k.clone(), def.source.clone());
                }
            }
            for (k, v) in &def.stats {
                if !stats.contains_key(k) {
                    stats.insert(k.clone(), v.clone());
                    stat_sources.insert(k.clone(), def.source.clone());
                }
            }
        }
        let category = defs.iter().find_map(|def| def.category.clone());
        Ok(ResolvedModule {
            id: id.to_string(),
            chain,
            sources,
            category,
            add_stats: add,
            multiply_stats: multiply,
            add_sources,
            multiply_sources,
            stats,
            stat_sources,
            incomplete: Vec::new(),
        })
    }
}

// ---------------------------------------------------------------------------
// B: fit validation (static configuration only)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum FitError {
    UnknownAirframe(String),
    UnresolvedAirframe {
        id: String,
        reason: String,
    },
    UnknownSlot {
        slot: String,
    },
    UnknownModule {
        slot: String,
        module: String,
        via_default: bool,
    },
    CategoryMismatch {
        slot: String,
        module: String,
        module_category: Option<String>,
        allowed: Vec<String>,
        via_default: bool,
    },
    /// required slot 最終沒有模組：未提供且（無 default 或 default 為 empty）。
    RequiredSlotNotFilled {
        slot: String,
        detail: String,
    },
    /// 使用者顯式填 "empty" 的 required slot。
    RequiredSlotExplicitlyEmpty {
        slot: String,
    },
    /// slot 定義無法解析時無法驗證顯式輸入。
    SlotsUnresolved {
        reason: String,
    },
}

impl std::fmt::Display for FitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FitError::UnknownAirframe(id) => write!(f, "未知機身 {id}"),
            FitError::UnresolvedAirframe { id, reason } => {
                write!(f, "機身 {id} 無法解析: {reason}")
            }
            FitError::UnknownSlot { slot } => write!(f, "未知槽位 {slot}"),
            FitError::UnknownModule { slot, module, via_default } => {
                write!(f, "未知模組 {module}（槽位 {slot}{}）", if *via_default { "，來自 default_modules" } else { "" })
            }
            FitError::CategoryMismatch { slot, module, module_category, allowed, via_default } => {
                write!(
                    f,
                    "模組 {module}（category {module_category:?}）不能裝進槽位 {slot}（允許 {allowed:?}）{}",
                    if *via_default { "，來自 default_modules" } else { "" }
                )
            }
            FitError::RequiredSlotNotFilled { slot, detail } => {
                write!(f, "必填槽位 {slot} 沒有模組（{detail}）")
            }
            FitError::RequiredSlotExplicitlyEmpty { slot } => {
                write!(f, "必填槽位 {slot} 被顯式填入 empty")
            }
            FitError::SlotsUnresolved { reason } => write!(f, "槽位定義無法解析: {reason}"),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct FitCheck {
    pub ok: bool,
    pub errors: Vec<FitError>,
    /// 例：哪個槽位沿用了 default 模組。
    pub notes: Vec<String>,
    /// 無法驗證的面向（slots unresolved 等）。
    pub unresolved: Vec<String>,
    /// 科技／DLC／國家限制未評估——本模組恆為 true。
    pub gates_not_evaluated: bool,
}

impl AircraftCatalog {
    /// 驗證靜態配置。`slots` 是 slot → module id（或 `empty`）；BTreeMap
    /// 本身無法表達同一 slot 填兩次，未來若接受 list 輸入需另做重複檢查。
    /// category 完全取自資料，不用 module id 字首猜。
    pub fn validate_fit(&self, airframe_id: &str, slots: &BTreeMap<String, String>) -> FitCheck {
        let mut check = FitCheck { gates_not_evaluated: true, ..Default::default() };
        let resolved = match self.resolve_airframe(airframe_id) {
            Ok(r) => r,
            Err(ResolveError::Unknown { id }) => {
                check.errors.push(FitError::UnknownAirframe(id));
                return check;
            }
            Err(e) => {
                check.errors.push(FitError::UnresolvedAirframe { id: airframe_id.to_string(), reason: e.reason() });
                return check;
            }
        };

        let slots_unresolved = matches!(resolved.module_slots, ResolvedSlots::Unresolved { .. });
        let slot_defs: Option<&BTreeMap<String, SlotDef>> = match &resolved.module_slots {
            ResolvedSlots::Block(map) => Some(map),
            ResolvedSlots::Missing => None,
            ResolvedSlots::Unresolved { reason } => {
                check.unresolved.push(reason.clone());
                None
            }
        };
        let defaults: BTreeMap<String, String> = match &resolved.default_modules {
            DefaultsSpec::Block(m) => m.clone(),
            DefaultsSpec::Missing => BTreeMap::new(),
        };
        if let Some(map) = slot_defs {
            for slot in defaults.keys().filter(|slot| !map.contains_key(*slot)) {
                check.errors.push(FitError::UnknownSlot { slot: slot.clone() });
            }
        } else if !defaults.is_empty() && !slots_unresolved {
            check.unresolved.push("default modules have no resolved slot definitions".into());
        }

        // 顯式輸入。
        for (slot, module) in slots {
            let Some(sd) = slot_defs.and_then(|m| m.get(slot)) else {
                if slots_unresolved {
                    check.errors.push(FitError::SlotsUnresolved { reason: check.unresolved.join("; ") });
                } else {
                    check.errors.push(FitError::UnknownSlot { slot: slot.clone() });
                }
                continue;
            };
            if module == EMPTY_MODULE {
                if sd.required == Some(true) {
                    check.errors.push(FitError::RequiredSlotExplicitlyEmpty { slot: slot.clone() });
                }
                continue;
            }
            self.check_module_in_slot(slot, module, sd, false, &mut check);
        }

        // 未提供的槽位沿用已確認的 default；required 槽最後必須有模組。
        if let Some(map) = slot_defs {
            for (slot, sd) in map {
                if slots.contains_key(slot) {
                    continue;
                }
                let required = sd.required == Some(true);
                match defaults.get(slot) {
                    Some(m) if m != EMPTY_MODULE => {
                        self.check_module_in_slot(slot, m, sd, true, &mut check);
                        check.notes.push(format!("槽位 {slot} 沿用 default 模組 {m}"));
                    }
                    Some(_) if required => {
                        check.errors.push(FitError::RequiredSlotNotFilled { slot: slot.clone(), detail: "default 為 empty".into() })
                    }
                    None if required => {
                        check.errors.push(FitError::RequiredSlotNotFilled { slot: slot.clone(), detail: "未提供且無 default".into() })
                    }
                    _ => {}
                }
            }
        }
        check.ok = check.errors.is_empty() && check.unresolved.is_empty();
        check
    }

    fn check_module_in_slot(&self, slot: &str, module: &str, sd: &SlotDef, via_default: bool, check: &mut FitCheck) {
        let resolved_module = match self.resolve_module(module) {
            Ok(m) => m,
            Err(ResolveError::Unknown { id }) => {
                check.errors.push(FitError::UnknownModule { slot: slot.to_string(), module: id, via_default });
                return;
            }
            Err(e) => {
                check.unresolved.push(format!("模組 {module}: {}", e.reason()));
                return;
            }
        };
        let cat = resolved_module.category.clone();
        let allowed = &sd.allowed_module_categories;
        let fits = cat.as_deref().is_some_and(|c| allowed.iter().any(|a| a == c));
        if !fits {
            check.errors.push(FitError::CategoryMismatch {
                slot: slot.to_string(),
                module: module.to_string(),
                module_category: cat,
                allowed: allowed.clone(),
                via_default,
            });
        }
    }
}
