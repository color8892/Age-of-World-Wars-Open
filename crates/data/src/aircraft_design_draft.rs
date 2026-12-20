//! Aircraft-design draft layer on top of the accepted `aircraft_catalog`
//! (the air designer's draft layer).
//!
//! An independent editing layer for a future GUI: it holds one explicit
//! slot→module configuration and answers status, preview and candidate
//! questions with reasons. It adds no formulas, spends no XP, produces
//! nothing and writes no save fields; it only reads the catalog.
//!
//! Product rules this layer implements (see docs/air.md#aircraft-validation):
//!
//! - **Explicit config only.** `AircraftDraft` stores the airframe id and a
//!   `BTreeMap<slot, module>` of explicit overrides. An empty map means "use
//!   the airframe's `default_modules`", not "every slot is empty"; an explicit
//!   `empty` (the catalog's [`EMPTY_MODULE`] sentinel) is written via
//!   `set_empty` and means "this slot carries nothing".
//! - **Three edit operations, checked before mutating.** `set_module` /
//!   `set_empty` / `clear_override` validate slot existence (and, for
//!   `set_module`, module resolvability plus resolved-category compatibility)
//!   with read-only lookups first; a rejected edit leaves the draft unchanged.
//!   `clear_override` restores the default (idempotent when nothing is
//!   overridden); `set_empty` does not — it is a real "carry nothing" choice.
//! - **Drafts may be incomplete.** Editing any valid slot is accepted even
//!   when *other* required slots are unfilled. A required slot explicitly set
//!   to `empty` is accepted as an edit too, but the status then reports
//!   [`DraftReadiness::Incomplete`] (the catalog's
//!   `RequiredSlotExplicitlyEmpty` error is preserved, never swallowed) and
//!   preview fails with that reason — an incomplete draft is never a
//!   completable design.
//! - **`switch_airframe` is explicit.** [`SwitchStrategy::Reset`] drops every
//!   override; [`SwitchStrategy::PreserveCompatible`] keeps an override only
//!   if the new airframe has a slot with the same name and (for real modules)
//!   the module resolves and its resolved category fits the new slot —
//!   explicit `empty` choices carry over when the slot itself exists. Both
//!   strategies return every discarded entry with a reason; nothing illegal
//!   survives silently, and a failed switch leaves the draft untouched.
//! - **Candidates are structural, not unlocked.** `eligible_modules` lists
//!   modules whose *resolved* category (never an id-prefix guess) fits the
//!   slot's `allowed_module_categories`, sorted by id, with
//!   `gates_not_evaluated: true` — technology / DLC / country gates are never
//!   evaluated here.
//! - **Status and preview reuse the catalog.** `status` is
//!   `catalog.validate_fit` over the draft's overrides plus a readiness
//!   classification; `preview` is the catalog's `preview` unchanged,
//!   preserving `errors`, `unresolved`, `gates_not_evaluated` and
//!   `incomplete_features`. A failing preview returns the catalog's error —
//!   never a zero-cost or empty success. There is no unconditional "can
//!   commit": even a structurally complete draft stays `GateUnknown`; build
//!   eligibility belongs to World-side evaluation (tech, DLC, country
//!   restrictions) that this layer does not do.

use crate::aircraft_catalog::{
    AircraftCatalog, EMPTY_MODULE, FitCheck, FitError, PreviewError, ResolveError, ResolvedSlots, SlotDef, StatPreview,
};
use std::collections::BTreeMap;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// 草稿層的操作失敗。所有變更型操作先檢查後修改，任何 Err 都保證草稿原樣。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftError {
    /// 機身 id 不在目錄（含因重複定義被剔除者）。
    UnknownAirframe { id: String },
    /// 機身繼承鏈無法解析（缺父定義或循環）。
    UnresolvedAirframe { id: String, reason: String },
    /// 機身沒有可設計的 module_slots（固定型號、`module_slots = none` 或空區塊）。
    NoSlots { id: String },
    /// `module_slots = inherit` 但繼承鏈上沒有顯式區塊。
    SlotsUnresolved { id: String, reason: String },
    /// 槽位不在機身的 module_slots 中。
    UnknownSlot { slot: String },
    /// 模組不在目錄或無法解析繼承。
    UnknownModule { slot: String, module: String },
    /// 模組 resolved category 不在槽位允許清單。
    CategoryMismatch { slot: String, module: String, module_category: Option<String>, allowed: Vec<String> },
    /// 以 `set_module` 裝入 "empty"：兩者語義不同，請改用 `set_empty`。
    EmptyViaSetModule { slot: String },
}

impl std::fmt::Display for DraftError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DraftError::UnknownAirframe { id } => write!(f, "未知機身 {id}，無法建立草稿"),
            DraftError::UnresolvedAirframe { id, reason } => {
                write!(f, "機身 {id} 繼承未解，無法建立草稿: {reason}")
            }
            DraftError::NoSlots { id } => {
                write!(f, "機身 {id} 沒有 module_slots（固定型號），沒有可編輯槽位")
            }
            DraftError::SlotsUnresolved { id, reason } => {
                write!(f, "機身 {id} 槽位定義無法解析: {reason}")
            }
            DraftError::UnknownSlot { slot } => write!(f, "未知槽位 {slot}"),
            DraftError::UnknownModule { slot, module } => {
                write!(f, "槽位 {slot} 的模組 {module} 不在目錄或無法解析")
            }
            DraftError::CategoryMismatch { slot, module, module_category, allowed } => {
                write!(f, "模組 {module}（category {module_category:?}）不能裝進槽位 {slot}（允許 {allowed:?}）")
            }
            DraftError::EmptyViaSetModule { slot } => write!(f, "槽位 {slot}: set_module 不接受 \"empty\"（語義不同），請改用 set_empty"),
        }
    }
}

// ---------------------------------------------------------------------------
// Draft
// ---------------------------------------------------------------------------

/// 一份飛機設計草稿：機身 id ＋ 顯式 slot→module 覆蓋。
///
/// 空 `overrides` 代表完全沿用機身的 `default_modules`；值為
/// [`EMPTY_MODULE`]（"empty"）代表該槽位顯式清空。同一 slot 不會出現兩次
/// （BTreeMap）；不產生新具名裝備 id，不複製 catalog。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AircraftDraft {
    airframe_id: String,
    overrides: BTreeMap<String, String>,
}

/// `eligible_modules` 的回傳：結構相容候選，非「已解鎖」。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleCandidates {
    pub slot: String,
    /// 依模組 id 排序（catalog `modules` 為 BTreeMap）；不含 "empty" 佔位。
    /// 繼承無法解析的模組不會出現（它們也過不了 `set_module`）。
    pub candidates: Vec<String>,
    /// 恆為 true：科技／DLC／國家門檻未評估，候選 ≠ 已解鎖。
    pub gates_not_evaluated: bool,
}

impl AircraftDraft {
    /// 為機身建立空白草稿（空 override＝沿用 default）。
    ///
    /// 機身不存在、繼承未解或沒有 module_slots 直接 Err。
    pub fn new(catalog: &AircraftCatalog, airframe_id: &str) -> Result<AircraftDraft, DraftError> {
        resolved_slot_map(catalog, airframe_id)?;
        Ok(AircraftDraft { airframe_id: airframe_id.to_string(), overrides: BTreeMap::new() })
    }

    pub fn airframe_id(&self) -> &str {
        &self.airframe_id
    }

    /// 顯式覆蓋（slot → module id 或 "empty"）；空 map＝沿用預設。
    pub fn overrides(&self) -> &BTreeMap<String, String> {
        &self.overrides
    }

    /// 該槽位的覆蓋是否為顯式 empty。
    #[cfg(test)]
    pub fn is_empty_override(&self, slot: &str) -> bool {
        self.overrides.get(slot).map(String::as_str) == Some(EMPTY_MODULE)
    }

    /// 裝入模組：槽位存在、模組可解析且 resolved category 相容才寫入。
    /// 不因「其他必填槽位未填」拒絕本槽位的有效編輯。
    pub fn set_module(&mut self, catalog: &AircraftCatalog, slot: &str, module: &str) -> Result<(), DraftError> {
        if module == EMPTY_MODULE {
            return Err(DraftError::EmptyViaSetModule { slot: slot.to_string() });
        }
        let slot_def = self.slot_def(catalog, slot)?;
        let resolved_module =
            catalog.resolve_module(module).map_err(|_| DraftError::UnknownModule { slot: slot.to_string(), module: module.to_string() })?;
        let category = resolved_module.category;
        if !category_fits(category.as_deref(), &slot_def) {
            return Err(DraftError::CategoryMismatch {
                slot: slot.to_string(),
                module: module.to_string(),
                module_category: category,
                allowed: slot_def.allowed_module_categories,
            });
        }
        self.overrides.insert(slot.to_string(), module.to_string());
        Ok(())
    }

    /// 顯式清空槽位（寫入 "empty" 佔位）。required 槽也接受此編輯，但
    /// status 會顯示 Incomplete（見模組層文件）。
    pub fn set_empty(&mut self, catalog: &AircraftCatalog, slot: &str) -> Result<(), DraftError> {
        self.slot_def(catalog, slot)?;
        self.overrides.insert(slot.to_string(), EMPTY_MODULE.to_string());
        Ok(())
    }

    /// 移除顯式值，恢復 default（沒有覆蓋時為冪等成功）。未知槽位 Err。
    #[cfg(test)]
    pub fn clear_override(&mut self, catalog: &AircraftCatalog, slot: &str) -> Result<(), DraftError> {
        self.slot_def(catalog, slot)?;
        self.overrides.remove(slot);
        Ok(())
    }

    /// 切換機身。先完整解析新機身，失敗則 Err 且草稿原樣；成功時依策略
    /// 處理既有 override，並回傳保留／丟棄清單（槽位排序，來自 BTreeMap）。
    #[cfg(test)]
    pub fn switch_airframe(
        &mut self,
        catalog: &AircraftCatalog,
        new_airframe_id: &str,
        strategy: SwitchStrategy,
    ) -> Result<SwitchReport, DraftError> {
        let new_slots = resolved_slot_map(catalog, new_airframe_id)?;
        let mut kept: Vec<(String, String)> = Vec::new();
        let mut discarded: Vec<DiscardedOverride> = Vec::new();
        match strategy {
            SwitchStrategy::Reset => {
                for (slot, value) in &self.overrides {
                    discarded.push(DiscardedOverride { slot: slot.clone(), value: value.clone(), reason: DiscardReason::StrategyReset });
                }
            }
            SwitchStrategy::PreserveCompatible => {
                for (slot, value) in &self.overrides {
                    let Some(slot_def) = new_slots.get(slot) else {
                        discarded.push(DiscardedOverride { slot: slot.clone(), value: value.clone(), reason: DiscardReason::SlotMissing });
                        continue;
                    };
                    // "empty" 佔位只要求槽位存在；真模組才檢查存在與分類。
                    if value == EMPTY_MODULE {
                        kept.push((slot.clone(), value.clone()));
                        continue;
                    }
                    match catalog.resolve_module(value) {
                        Ok(rm) => {
                            let category = rm.category;
                            if category_fits(category.as_deref(), slot_def) {
                                kept.push((slot.clone(), value.clone()));
                            } else {
                                discarded.push(DiscardedOverride {
                                    slot: slot.clone(),
                                    value: value.clone(),
                                    reason: DiscardReason::CategoryMismatch {
                                        module_category: category,
                                        allowed: slot_def.allowed_module_categories.clone(),
                                    },
                                });
                            }
                        }
                        Err(_) => discarded.push(DiscardedOverride {
                            slot: slot.clone(),
                            value: value.clone(),
                            reason: DiscardReason::ModuleUnknown,
                        }),
                    }
                }
            }
        }
        let report = SwitchReport {
            from_airframe: self.airframe_id.clone(),
            to_airframe: new_airframe_id.to_string(),
            kept: kept.clone(),
            discarded,
        };
        self.airframe_id = new_airframe_id.to_string();
        self.overrides = kept.into_iter().collect();
        Ok(report)
    }

    /// 槽位的結構相容模組候選（依 resolved category 判定，不猜 id 前綴）。
    pub fn eligible_modules(&self, catalog: &AircraftCatalog, slot: &str) -> Result<ModuleCandidates, DraftError> {
        let slot_def = self.slot_def(catalog, slot)?;
        let mut candidates = Vec::new();
        for id in catalog.modules.keys() {
            let Ok(rm) = catalog.resolve_module(id) else {
                continue;
            };
            if category_fits(rm.category.as_deref(), &slot_def) {
                candidates.push(id.clone());
            }
        }
        Ok(ModuleCandidates { slot: slot.to_string(), candidates, gates_not_evaluated: true })
    }

    /// 靜態狀態：重用 `catalog.validate_fit`（本層不改寫規則），加上
    /// readiness 分類與機身層 unresolved 診斷。
    pub fn status(&self, catalog: &AircraftCatalog) -> DraftStatus {
        let check = catalog.validate_fit(&self.airframe_id, &self.overrides);
        let readiness = classify_readiness(&check);
        let airframe_incomplete = match catalog.resolve_airframe(&self.airframe_id) {
            Ok(resolved) => resolved.incomplete,
            Err(_) => Vec::new(),
        };
        DraftStatus {
            airframe: self.airframe_id.clone(),
            readiness,
            errors: check.errors,
            notes: check.notes,
            unresolved: check.unresolved,
            gates_not_evaluated: check.gates_not_evaluated,
            airframe_incomplete,
        }
    }

    /// 純數值預覽：直接重用 `catalog.preview`（同一公式，不做第二份實作）。
    /// 配置無效／未完整時回傳 Err，絕不回傳零成本或空成功值。
    pub fn preview(&self, catalog: &AircraftCatalog) -> Result<StatPreview, PreviewError> {
        catalog.preview(&self.airframe_id, &self.overrides)
    }

    /// 重新解析機身並取槽位定義（草稿只存 id＋override，每次操作對 catalog
    /// 現場解析，避免保存第二份狀態）。所有檢查都是唯讀的，檢查全過後才
    /// 動到 override map，因此拒絕時草稿必然不變。
    fn slot_def(&self, catalog: &AircraftCatalog, slot: &str) -> Result<SlotDef, DraftError> {
        resolved_slot_map(catalog, &self.airframe_id)?.remove(slot).ok_or_else(|| DraftError::UnknownSlot { slot: slot.to_string() })
    }
}

/// 建立草稿／切換機身／編輯共用的解析：未知、繼承未解、無槽位、槽位未解
/// 都拒絕；回傳機身 resolved 的顯式槽位定義。
fn resolved_slot_map(catalog: &AircraftCatalog, airframe_id: &str) -> Result<BTreeMap<String, SlotDef>, DraftError> {
    let resolved = match catalog.resolve_airframe(airframe_id) {
        Ok(r) => r,
        Err(ResolveError::Unknown { id }) => return Err(DraftError::UnknownAirframe { id }),
        Err(e) => {
            return Err(DraftError::UnresolvedAirframe { id: airframe_id.to_string(), reason: e.to_string() });
        }
    };
    match resolved.module_slots {
        ResolvedSlots::Block(map) if !map.is_empty() => Ok(map),
        ResolvedSlots::Block(_) | ResolvedSlots::Missing => Err(DraftError::NoSlots { id: airframe_id.to_string() }),
        ResolvedSlots::Unresolved { reason } => Err(DraftError::SlotsUnresolved { id: airframe_id.to_string(), reason }),
    }
}

/// resolved category 是否在槽位允許清單（分類完全來自資料，不猜前綴）。
fn category_fits(category: Option<&str>, slot_def: &SlotDef) -> bool {
    category.is_some_and(|c| slot_def.allowed_module_categories.iter().any(|a| a == c))
}

// ---------------------------------------------------------------------------
// Switch
// ---------------------------------------------------------------------------

/// 切換機身的 override 處理策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchStrategy {
    /// 預設：重設所有 override。
    Reset,
    /// 只有新機身同名槽位（真模組另需存在且 category 相容）才保留。
    PreserveCompatible,
}

/// 切換結果；兩個清單都依槽位排序（BTreeMap 迭代順序）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchReport {
    pub from_airframe: String,
    pub to_airframe: String,
    /// 保留的 override（slot, module id 或 "empty"）。
    pub kept: Vec<(String, String)>,
    pub discarded: Vec<DiscardedOverride>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscardedOverride {
    pub slot: String,
    /// module id 或 "empty"。
    pub value: String,
    pub reason: DiscardReason,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiscardReason {
    /// Reset 策略：與相容性無關的全部重設。
    StrategyReset,
    /// 新機身沒有同名槽位。
    SlotMissing,
    /// 模組在目錄中不存在或無法解析。
    ModuleUnknown,
    /// 模組 resolved category 不在新槽位允許清單。
    CategoryMismatch { module_category: Option<String>, allowed: Vec<String> },
}

// ---------------------------------------------------------------------------
// Status
// ---------------------------------------------------------------------------

/// 草稿的靜態就緒度。完整 ≠ 可投入遊戲：即使 StructurallyComplete，
/// 科技／DLC／國家門檻仍未評估（`gates_not_evaluated` 恆 true），本層
/// 沒有、也不該有無條件的 can_commit。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftReadiness {
    /// 有真實結構錯誤（未知槽位／模組、分類不相容、槽位無法解析等）。
    /// 錯誤來自 catalog.validate_fit，逐項保留。
    StructurallyInvalid,
    /// 沒有結構錯誤，但必填槽位尚未填（未提供、無 default，或 default 與
    /// 顯式輸入為 empty）。草稿允許停留在此狀態，但不能視為可完成設計。
    Incomplete,
    /// 靜態結構完整；門檻未知（GateUnknown），建造資格由 World 評估。
    StructurallyComplete,
}

/// `status` 的回傳：validate_fit 全量診斷＋readiness 分類。
#[derive(Debug, Clone, PartialEq)]
pub struct DraftStatus {
    pub airframe: String,
    pub readiness: DraftReadiness,
    /// catalog.validate_fit 的完整錯誤清單（不吞、不改寫）。
    pub errors: Vec<FitError>,
    /// validate_fit 的 notes（例：哪個槽位沿用 default 模組）。
    pub notes: Vec<String>,
    /// validate_fit 無法驗證的面向。
    pub unresolved: Vec<String>,
    /// 恆為 true：科技／DLC／國家限制未評估。
    pub gates_not_evaluated: bool,
    /// 機身層無法確認的語義（例：archetype 不在目錄），來自
    /// resolve_airframe 的 incomplete 診斷。
    pub airframe_incomplete: Vec<String>,
}

/// 分類規則：「必填槽位沒有模組」類錯誤（含顯式 empty）代表未完整而非
/// 結構錯誤；其餘任何錯誤都是 StructurallyInvalid。
fn classify_readiness(check: &FitCheck) -> DraftReadiness {
    let mut unfilled = false;
    for error in &check.errors {
        match error {
            FitError::RequiredSlotNotFilled { .. } | FitError::RequiredSlotExplicitlyEmpty { .. } => {
                unfilled = true;
            }
            _ => return DraftReadiness::StructurallyInvalid,
        }
    }
    if unfilled || !check.unresolved.is_empty() { DraftReadiness::Incomplete } else { DraftReadiness::StructurallyComplete }
}

// 上輪驗收要求「default_modules 引用的槽位／模組必須存在」的診斷由
// catalog.validate_fit 產生（UnknownSlot／UnknownModule with via_default），
// 本層經 status 原樣保留，不做二次判斷也不吞掉。

// ---------------------------------------------------------------------------
// Tests（harness 以 `tests.exe aircraft_draft` 過濾執行；測試名都含前綴）
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "aircraft_design_draft_unit_tests.rs"]
mod tests;
