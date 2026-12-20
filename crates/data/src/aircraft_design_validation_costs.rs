use super::*;
use crate::aircraft_catalog::{AircraftCatalog, EMPTY_MODULE, ResolvedModule};
use crate::pdx::{Op, Script, ScriptValue};
use aoww_types::cast;
use std::collections::{BTreeMap, BTreeSet};

/// `module_count_limit` 的計數對象。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum CountTarget {
    Module(String),
    Category(String),
}

/// 一條 `module_count_limit = { module|category = X  count (<|<=) N }`。
/// `max` 為允許上限：`count < N` → `N-1`，`count <= N` → `N`；`None`＝
/// 無法解析（比較子不支援或欄位缺失），fail-closed 阻止提交。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CountLimit {
    pub target: CountTarget,
    pub max: Option<u32>,
    pub source: String,
}

/// 解析單條 module_count_limit 腳本；結構不合預期時回 Err（由呼叫方記診斷）。
fn parse_count_limit(script: &Script) -> Result<(CountTarget, Option<u32>), String> {
    let mut target: Option<CountTarget> = None;
    for item in &script.items {
        let Some(key) = item.key.as_deref() else { continue };
        match key {
            "module" => match &item.value {
                ScriptValue::Scalar(id) | ScriptValue::OriginalScalar(id) => {
                    target = Some(CountTarget::Module(id.clone()));
                }
                _ => return Err("module 不是名稱".into()),
            },
            "category" => match &item.value {
                ScriptValue::Scalar(c) | ScriptValue::OriginalScalar(c) => {
                    target = Some(CountTarget::Category(c.clone()));
                }
                _ => return Err("category 不是名稱".into()),
            },
            _ => {}
        }
    }
    let Some(target) = target else {
        return Err("缺 module 或 category".into());
    };
    for item in &script.items {
        if item.key.as_deref() == Some("count") {
            let n = item.value.as_str().and_then(|s| s.parse::<u32>().ok());
            return match (item.op, n) {
                (Op::Lt, Some(n)) => Ok((target, n.checked_sub(1))),
                (Op::Le, Some(n)) => Ok((target, Some(n))),
                (op, _) => Err(format!("不支援的 count 比較 {op:?}")),
            };
        }
    }
    Err("缺 count 比較".into())
}

/// 沿機身繼承鏈收集 module_count_limit：每個 (對象) 鍵 child-over-parent
/// （與 catalog stats 同規則；原版資料只有原型別宣告，兩種解讀一致）。
/// 無法解析的條目原樣回報，呼叫方記 blocker。
pub(super) fn collect_count_limits(cat: &AircraftCatalog, chain: &[String]) -> (BTreeMap<CountTarget, CountLimit>, Vec<(String, String)>) {
    let mut map: BTreeMap<CountTarget, CountLimit> = BTreeMap::new();
    let mut unparsed: Vec<(String, String)> = Vec::new();
    for name in chain {
        let Some(def) = cat.airframes.get(name) else { continue };
        for named in &def.restrictions {
            if named.name != "module_count_limit" {
                continue;
            }
            match parse_count_limit(&named.script) {
                Ok((target, max)) => {
                    map.entry(target.clone()).or_insert_with(|| CountLimit { target, max, source: def.source.clone() });
                }
                Err(reason) => {
                    let detail = format!("{reason}（來源 {}）", def.source);
                    if !unparsed.iter().any(|(_, d)| *d == detail) {
                        unparsed.push((def.id.clone(), detail));
                    }
                }
            }
        }
    }
    (map, unparsed)
}

// ---------------------------------------------------------------------------
// XP cost
// ---------------------------------------------------------------------------

/// 單一模組的經驗費用及其依據。沒有依據的模組不會出現在此（它們產生
/// `xp_undetermined` blocker）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XpCostEntry {
    pub slot: String,
    pub module: String,
    pub hundredths: i64,
    pub basis: XpBasis,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XpBasis {
    /// 原版模組 `xp_cost`（沿模組父鏈 child-over-parent），附來源檔。
    ModuleXpCost {
        source: String,
    },
    /// 現有引擎 fallback：`design_module_xp(None, …)` 的 add 規則
    /// （`EQUIPMENT_MODULE_ADD_XP_COST`）。
    EngineDefinesAdd,
    EngineDefinesReplace,
    EngineDefinesConvert,
    EngineDefinesRemove,
}

/// 模組顯式 xp_cost：回 (百分之一, 來源檔)。缺鍵回 Ok(None)（呼叫方再用
/// defines fallback）；鍵存在但無法解讀回 Err（fail-closed）。
fn explicit_xp_cost(resolved: &ResolvedModule) -> Result<Option<(i64, String)>, String> {
    let Some(text) = resolved.stats.get("xp_cost") else {
        return Ok(None);
    };
    let source = resolved.stat_sources.get("xp_cost").cloned().unwrap_or_default();
    let parsed = text
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .map(|v| (v * 100.0).round())
        .filter(|v| v.is_finite() && *v < i64::MAX as f64);
    match parsed {
        Some(v) => Ok(Some((cast::f64_to_i64(v), source))),
        None => Err(format!("xp_cost = {text:?} 不是非負數值（來源 {source}）")),
    }
}

/// Charge only changed slots. Without a parent every fitted slot is an add;
/// parent variants distinguish add, replace, related conversion and removal.
/// Explicit module XP overrides the corresponding define, never a missing fee.
pub(super) fn xp_entries(
    fitted: &BTreeMap<String, String>,
    module_resolved: &BTreeMap<String, ResolvedModule>,
    ctx: &dyn GateContext,
) -> (Vec<XpCostEntry>, Vec<Diagnostic>) {
    let mut entries = Vec::new();
    let mut blockers = Vec::new();
    let rules = ctx.xp_rules();
    let empty = BTreeMap::new();
    let old = ctx.parent_modules().unwrap_or(&empty);
    let slots: BTreeSet<_> = old.keys().chain(fitted.keys()).collect();
    for slot in slots {
        let before = old.get(slot).filter(|m| m.as_str() != EMPTY_MODULE);
        let after = fitted.get(slot);
        if before == after {
            continue;
        }
        let Some(module) = after else {
            match rules {
                Some(r) if r.remove >= 0 => entries.push(XpCostEntry {
                    slot: slot.clone(),
                    module: before.cloned().unwrap_or_default(),
                    hundredths: r.remove,
                    basis: XpBasis::EngineDefinesRemove,
                }),
                _ => blockers.push(Diagnostic::blocker("xp_undetermined", slot.clone(), "missing remove XP rule")),
            }
            continue;
        };
        // 解析失敗的模組已由 module_unresolved blocker 涵蓋，這裡略過。
        let Some(resolved) = module_resolved.get(module) else { continue };
        match explicit_xp_cost(resolved) {
            Ok(Some((hundredths, source))) => entries.push(XpCostEntry {
                slot: slot.clone(),
                module: module.clone(),
                hundredths,
                basis: XpBasis::ModuleXpCost { source },
            }),
            Ok(None) => match rules {
                Some(r) => {
                    let related = before
                        .is_some_and(|previous| module_resolved.get(previous).is_some_and(|p| p.chain.last() == resolved.chain.last()));
                    let (hundredths, basis) = if before.is_none() {
                        (r.add, XpBasis::EngineDefinesAdd)
                    } else if related {
                        (r.convert, XpBasis::EngineDefinesConvert)
                    } else {
                        (r.replace, XpBasis::EngineDefinesReplace)
                    };
                    if hundredths < 0 {
                        blockers.push(Diagnostic::blocker("xp_undetermined", module.clone(), "negative module XP rule"));
                        continue;
                    }
                    entries.push(XpCostEntry { slot: slot.clone(), module: module.clone(), hundredths, basis });
                }
                _ => blockers.push(Diagnostic::blocker(
                    "xp_undetermined",
                    module.clone(),
                    format!("模組無顯式 xp_cost 且無 EQUIPMENT_MODULE_ADD_XP_COST 依據（槽位 {slot}）；費用無依據時拒絕提交"),
                )),
            },
            Err(reason) => blockers.push(Diagnostic::blocker("xp_undetermined", module.clone(), reason)),
        }
    }
    (entries, blockers)
}

// ---------------------------------------------------------------------------
// Resources payload
// ---------------------------------------------------------------------------

/// 從 restrictions 中名為 `name` 的區塊解析資源 scalar（鍵＝資源名）。
/// 區塊內含非可解讀項時回 Err（fail-closed）。
fn parse_resource_block(script: &Script, signed: bool) -> Result<BTreeMap<String, i64>, String> {
    let mut map = BTreeMap::new();
    for item in &script.items {
        let Some(key) = item.key.as_deref() else {
            return Err("區塊內有裸值".into());
        };
        let value = item
            .value
            .as_str()
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite() && (signed || *v >= 0.0) && v.abs() <= i32::MAX as f64);
        match value {
            Some(v) => {
                map.insert(key.to_string(), cast::f64_to_i64(v.round()));
            }
            None => return Err(format!("資源 {key} 不是非負數值")),
        }
    }
    Ok(map)
}

/// 機身資源：沿繼承鏈每鍵 child-over-parent（原版 `resources` 區塊）。
pub(super) fn airframe_resources(cat: &AircraftCatalog, chain: &[String]) -> Result<BTreeMap<String, i64>, String> {
    let mut map: BTreeMap<String, i64> = BTreeMap::new();
    for name in chain {
        let Some(def) = cat.airframes.get(name) else { continue };
        for named in &def.restrictions {
            if named.name == "resources" {
                for (k, v) in parse_resource_block(&named.script, false)? {
                    map.entry(k).or_insert(v);
                }
            }
        }
    }
    Ok(map)
}

/// 模組資源：`build_cost_resources` 每鍵 child-over-parent 後加總
/// （沿用引擎坦克設計路徑 base + Σ modules 的既有機制）。
pub(super) fn module_resources(module: &ResolvedModule, cat: &AircraftCatalog) -> Result<BTreeMap<String, i64>, String> {
    let mut map: BTreeMap<String, i64> = BTreeMap::new();
    for name in &module.chain {
        let Some(def) = cat.modules.get(name) else { continue };
        for named in &def.restrictions {
            if named.name == "build_cost_resources" {
                for (k, v) in parse_resource_block(&named.script, true)? {
                    map.entry(k).or_insert(v);
                }
            }
        }
    }
    Ok(map)
}

/// Source reconstruction for save validation, independent of live gates/XP.
pub fn resources_for_config(
    cat: &AircraftCatalog,
    airframe: &str,
    fitted: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, i64>, String> {
    let a = cat.resolve_airframe(airframe).map_err(|e| e.to_string())?;
    let mut out = airframe_resources(cat, &a.chain)?;
    for module in fitted.values() {
        let m = cat.resolve_module(module).map_err(|e| e.to_string())?;
        for (key, n) in module_resources(&m, cat)? {
            *out.entry(key).or_default() += n;
        }
    }
    for n in out.values_mut() {
        *n = (*n).max(0);
    }
    Ok(out)
}
