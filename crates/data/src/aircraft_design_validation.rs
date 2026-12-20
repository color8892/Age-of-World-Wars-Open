//! Aircraft-design submission validation and commit planning (the air
//! designer's submission layer), on top of the accepted `aircraft_catalog` and
//! `aircraft_design_draft` layers.
//!
//! Independent of the simulation like its input modules: gate evaluation goes
//! through the [`GateContext`] adapter so a `World`-backed implementation can
//! be registered at integration time without this module depending on `sim`.
//! Product rules this layer implements (docs/air.md#aircraft-validation):
//!
//! - **Three-valued gates, fail-closed.** Every technology / DLC / country /
//!   limit / allow gate is answered `Some(true)`, `Some(false)` or `None`
//!   (unknown) in the existing `World::trigger` semantics; unknown and failed
//!   gates both block submission. Technology answers come from data
//!   (`enable_equipments` for airframes, `enable_equipment_modules` for
//!   modules), never from id prefixes.
//! - **Whole-configuration structural constraints.** `module_count_limit`
//!   (module and category targets) is collected along the resolved airframe
//!   chain (per target child-over-parent, the catalog's stat rule) and checked
//!   against the final fitted configuration — default modules and the same
//!   module fitted twice count every time. Slot-level limit/allow gates and
//!   file/definition-level gates are evaluated as well.
//! - **Read-only submission preview.** [`submit_preview`] lists structure,
//!   gates, costs and unconfirmed-formula diagnostics without mutating
//!   anything. A structurally complete draft is not a committable design:
//!   `committable` requires every gate passed and every cost determined. A
//!   missing production cost is a blocker, never zero.
//! - **XP costs must have a basis.** A module's explicit vanilla `xp_cost`
//!   (inherited child-over-parent along the module chain) or the existing
//!   engine fallback (the `design_module_xp(None, …)` rule backed by
//!   `EQUIPMENT_MODULE_ADD_XP_COST`: every non-empty module of a new variant
//!   is an add) — anything else is an explicit refusal with a diagnostic,
//!   never a zero or a guess.
//! - **Re-validated commit plan.** [`prepare_commit`] re-runs the whole
//!   evaluation and only then returns the stable model-configuration payload
//!   (airframe id, name, final slot→module map, IC cost, resources, XP entries
//!   and per-gate records). It is pure: on refusal nothing changes — no XP
//!   deduction, no model creation, no draft change. Official ids and save
//!   writes belong to the integration layer
//!   (docs/air.md#aircraft-validation).
//! - **Deterministic.** All collections are ordered (BTreeMap / sorted
//!   iteration); the same input always produces the same diagnostics in the
//!   same order.

use crate::aircraft_catalog::AircraftCatalog;
use crate::aircraft_design_draft::{AircraftDraft, DraftReadiness};
use crate::pdx::Script;
use std::collections::BTreeMap;

// ---------------------------------------------------------------------------
// Gate evaluation environment (adapter)
// ---------------------------------------------------------------------------

/// 模組 XP 費用 fallback（百分之一經驗；來自 `EQUIPMENT_MODULE_*_XP_COST`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XpRules {
    pub add: i64,
    pub replace: i64,
    pub convert: i64,
    pub remove: i64,
}

/// 門檻評估環境（adapter）。整合層以 `World` 實作（見
/// docs/air.md#aircraft-validation 的 `AircraftGateAdapter` 規格）；測試以
/// fixture 實作。所有回傳 `Option` 的方法：`None`＝無法求值（未知），求值層
/// 一律拒絕提交，絕不視為通過。
pub trait GateContext {
    /// Existing variant configuration; unchanged slots are free. Legacy
    /// validation adapters omit this and retain the original new-model rule.
    fn parent_modules(&self) -> Option<&BTreeMap<String, String>> {
        None
    }
    /// New-design rules. Absence reconstructs the pre-v138 preview explicitly.
    fn aircraft_semantics_rules(&self) -> Option<(f64, bool)> {
        None
    }
    /// `has_dlc`。World 介面：`world.st.installed_dlcs.contains(name)`。
    fn has_dlc(&self, name: &str) -> Option<bool>;
    /// 機身研發解鎖。World 介面：`World::design_type_unlocked(owner, id)`
    /// （有已研發科技的 `enable_equipments` 含此機身；不用 id 前綴猜測）。
    fn airframe_tech_unlocked(&self, airframe_id: &str) -> Option<bool>;
    /// 模組研發解鎖。World 介面：
    /// `TechData::module_unlocked(&world.researched[owner], module)`
    /// （無研發門檻的模組＝`Some(true)`）。
    fn module_tech_unlocked(&self, module_id: &str) -> Option<bool>;
    /// 國家範圍腳本求值。World 介面：`World::trigger(script, owner)`；
    /// 三值語意：`None`＝腳本含引擎未建模條件。
    fn evaluate_trigger(&self, script: &Script) -> Option<bool>;
    /// 空軍經驗（百分之一）。World 介面：`world.air_experience[c]`。
    fn air_experience_hundredths(&self) -> Option<i64>;
    /// 模組 XP 費用 fallback 定義。World 介面：`world.st.defines` 的
    /// `module_add_xp` 等欄位；未載入 defines 時回 `None`。
    fn xp_rules(&self) -> Option<XpRules>;
    /// 提交名稱是否已被該國既有型號使用（不重名規則，與坦克設計器相同）。
    /// World 介面：查該國型號清單；整合層尚未建立型號清單時回 `None`。
    fn design_name_taken(&self, name: &str) -> Option<bool>;
}

// ---------------------------------------------------------------------------
// Diagnostics
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// 阻止提交；`committable` 為 false。
    Blocker,
    /// 記錄但不阻止（機制依據、未套用公式等）。
    Note,
}

/// 一條診斷。`code` 是穩定字串，呼叫方可過濾；`subject` 是機身／槽位／模組
/// id 或名稱；`detail` 為人讀說明。建構順序即陣列順序（確定）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: &'static str,
    pub subject: String,
    pub detail: String,
}

impl Diagnostic {
    fn blocker(code: &'static str, subject: impl Into<String>, detail: impl Into<String>) -> Self {
        Diagnostic { severity: Severity::Blocker, code, subject: subject.into(), detail: detail.into() }
    }
}

impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{:?}] {}: {}", self.severity, self.code, self.subject)?;
        if !self.detail.is_empty() {
            write!(f, ": {}", self.detail)?;
        }
        Ok(())
    }
}

/// 已評估的門檻種類。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateKind {
    /// 檔案層 limit／allow（`equipments`／`equipment_modules` 區塊門檻）。
    FileGate { file: String, section: String },
    /// 機身定義層 limit／allow。
    DefinitionGate { def: String, name: String },
    /// 機身定義層 scalar `has_dlc`。
    DefinitionDlc { def: String },
    /// 機身定義層 `can_be_produced`。
    CanBeProduced { def: String },
    /// 槽位層 limit／allow。
    SlotGate { slot: String, name: String },
    /// 機身研發解鎖（`enable_equipments`）。
    AirframeTech,
    /// 模組研發解鎖（`enable_equipment_modules`）。
    ModuleTech { module: String },
    /// 模組定義層 limit／allow。
    ModuleGate { module: String, name: String },
    /// 模組定義層 scalar `has_dlc`。
    ModuleDlc { module: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateOutcome {
    Passed,
    Failed,
    /// 無法求值；一律視為阻止提交（fail-closed）。
    Unknown,
}

/// 一筆門檻評估紀錄（含通過者，供 GUI 顯示與驗收記錄）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateRecord {
    pub kind: GateKind,
    pub subject: String,
    /// 腳本／定義的 game-data 相對來源；World 端科技查詢為空字串。
    pub source: String,
    pub outcome: GateOutcome,
}

impl GateRecord {
    fn diag(&self) -> Option<Diagnostic> {
        let code = match (&self.kind, self.outcome) {
            (GateKind::FileGate { .. }, GateOutcome::Failed) => "file_gate_failed",
            (GateKind::FileGate { .. }, GateOutcome::Unknown) => "file_gate_unknown",
            (GateKind::DefinitionGate { .. }, GateOutcome::Failed) => "definition_gate_failed",
            (GateKind::DefinitionGate { .. }, GateOutcome::Unknown) => "definition_gate_unknown",
            (GateKind::DefinitionDlc { .. }, GateOutcome::Failed) => "dlc_missing",
            (GateKind::DefinitionDlc { .. }, GateOutcome::Unknown) => "dlc_unknown",
            (GateKind::CanBeProduced { .. }, GateOutcome::Failed) => "not_producible",
            (GateKind::CanBeProduced { .. }, GateOutcome::Unknown) => "producible_unknown",
            (GateKind::SlotGate { .. }, GateOutcome::Failed) => "slot_gate_failed",
            (GateKind::SlotGate { .. }, GateOutcome::Unknown) => "slot_gate_unknown",
            (GateKind::AirframeTech, GateOutcome::Failed) => "airframe_tech_locked",
            (GateKind::AirframeTech, GateOutcome::Unknown) => "airframe_tech_unknown",
            (GateKind::ModuleTech { .. }, GateOutcome::Failed) => "module_tech_locked",
            (GateKind::ModuleTech { .. }, GateOutcome::Unknown) => "module_tech_unknown",
            (GateKind::ModuleGate { .. }, GateOutcome::Failed) => "module_gate_failed",
            (GateKind::ModuleGate { .. }, GateOutcome::Unknown) => "module_gate_unknown",
            (GateKind::ModuleDlc { .. }, GateOutcome::Failed) => "module_dlc_missing",
            (GateKind::ModuleDlc { .. }, GateOutcome::Unknown) => "module_dlc_unknown",
            (_, GateOutcome::Passed) => return None,
        };
        let detail = match self.outcome {
            GateOutcome::Failed => "門檻不成立".to_string(),
            GateOutcome::Unknown => "門檻無法求值（未知結果不可提交）".to_string(),
            GateOutcome::Passed => String::new(),
        };
        Some(Diagnostic::blocker(code, self.subject.clone(), detail))
    }
}

// ---------------------------------------------------------------------------
// Submission preview
// ---------------------------------------------------------------------------

/// 只讀提交預覽：結構、門檻、成本與不完整公式的完整診斷。`committable`
/// 若為 false，`diagnostics` 中的 Blocker 逐項說明原因；草稿完整不代表
/// committable。
#[derive(Debug, Clone)]
pub struct SubmissionPreview {
    pub airframe: String,
    pub readiness: DraftReadiness,
    pub committable: bool,
    /// 每筆已評估門檻（含 Passed；建構順序確定）。
    pub gates: Vec<GateRecord>,
    /// Blocker 與 Note 診斷（建構順序：結構 → 門檻 → 數量上限 → 成本 → XP
    /// → 資源）。
    pub diagnostics: Vec<Diagnostic>,
    /// validate_fit 的 notes（例：哪個槽位沿用 default 模組）。
    pub notes: Vec<String>,
    /// 結構完整時的純數值預覽（catalog 同一公式；未確認項在
    /// incomplete_features）。
    pub stat_preview: Option<crate::aircraft_catalog::StatPreview>,
    /// `build_cost_ic` 的百分之一整數值；None＝缺資料或預覽失敗（不是 0）。
    pub production_cost_ic_hundredths: Option<i64>,
    /// 每個非空模組的 XP 費用與依據（槽位排序）。
    pub xp_entries: Vec<XpCostEntry>,
    /// XP 總費用；None＝至少一項無依據（不是 0）。
    pub xp_cost_hundredths: Option<i64>,
    /// 機身 + 模組資源合計（原版 `resources`／`build_cost_resources`）。
    pub resources: BTreeMap<String, i64>,
}

impl SubmissionPreview {
    pub fn blockers(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics.iter().filter(|d| d.severity == Severity::Blocker)
    }
}

/// `submit_preview`：草稿版入口（唯讀，不改草稿）。
pub fn submit_preview(catalog: &AircraftCatalog, draft: &AircraftDraft, ctx: &dyn GateContext) -> SubmissionPreview {
    evaluate_submission(catalog, draft.airframe_id(), draft.overrides(), ctx)
}

// ---------------------------------------------------------------------------
// Commit plan
// ---------------------------------------------------------------------------

/// 穩定型號配置 payload。不含正式 id（由整合層分配）、不含存檔寫入。
#[derive(Debug, Clone)]
pub struct CommitPlan {
    pub airframe_id: String,
    pub name: String,
    /// 最終配置（default ∪ 顯式覆蓋，不含 empty），槽位排序；整合層持久化
    /// 此 payload（v110 規格見交付文件）。
    pub config: BTreeMap<String, String>,
    /// 結構完整時的純數值預覽（totals 值可用依據見交付文件表格）。
    pub stat_preview: crate::aircraft_catalog::StatPreview,
    /// `build_cost_ic` 百分之一整數（> 0）。
    pub ic_cost_hundredths: i64,
    /// 機身 + 模組資源合計。
    pub resources: BTreeMap<String, i64>,
    /// XP 總費用（百分之一空軍經驗）。
    pub xp_cost_hundredths: i64,
    /// 每個模組的費用與依據（槽位排序）。
    pub xp_entries: Vec<XpCostEntry>,
    /// 送審時通過的門檻紀錄（全 Passed）。
    pub gates: Vec<GateRecord>,
    /// validate_fit notes（沿用 default 的槽位）。
    pub notes: Vec<String>,
    /// 仍未確認的公式與機制（stat_preview.incomplete_features ＋本層補充）。
    pub unconfirmed: Vec<String>,
}

/// 提交拒絕：逐項 blocker；呼叫端不扣 XP、不新增型號、不改草稿。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitRefusal {
    pub diagnostics: Vec<Diagnostic>,
}

impl std::fmt::Display for CommitRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "提交被拒絕（{} 項）：", self.diagnostics.len())?;
        for (i, d) in self.diagnostics.iter().enumerate() {
            if i > 0 {
                write!(f, "; ")?;
            }
            write!(f, "{d}")?;
        }
        Ok(())
    }
}

/// 建立提交計畫：重新執行完整驗證（不信任任何先前預覽），任何 blocker
/// 即拒絕。純函式：不改草稿、不扣 XP、不新增型號。
pub fn prepare_commit(
    catalog: &AircraftCatalog,
    draft: &AircraftDraft,
    ctx: &dyn GateContext,
    name: &str,
) -> Result<CommitPlan, CommitRefusal> {
    let mut extra: Vec<Diagnostic> = Vec::new();
    if name.trim().is_empty() {
        extra.push(Diagnostic::blocker("name_invalid", name.to_string(), "型號名稱不可為空（沿用引擎 create_player_design 規則）"));
    } else {
        match ctx.design_name_taken(name) {
            Some(false) => {}
            Some(true) => extra.push(Diagnostic::blocker("name_taken", name.to_string(), "該國已有同名型號（沿用引擎不重名規則）")),
            None => extra.push(Diagnostic::blocker("name_check_unknown", name.to_string(), "無法確認名稱是否重複；未知結果不可提交")),
        }
    }

    let preview = submit_preview(catalog, draft, ctx);
    let mut diagnostics = preview.diagnostics.clone();
    diagnostics.extend(extra);
    let blockers: Vec<Diagnostic> = diagnostics.iter().filter(|d| d.severity == Severity::Blocker).cloned().collect();
    if !blockers.is_empty() {
        return Err(CommitRefusal { diagnostics: blockers });
    }

    let Some(stat_preview) = preview.stat_preview.clone() else {
        return Err(CommitRefusal {
            diagnostics: vec![Diagnostic::blocker("missing_stat_preview", draft.airframe_id(), "預覽未產出數值預覽")],
        });
    };
    // module_count_limit 已由本層強制，catalog 預覽的固定清單不再適用；
    // 其餘未確認項原樣保留。
    let mut unconfirmed: Vec<String> =
        stat_preview.incomplete_features.iter().filter(|f| !f.starts_with("module_count_limits")).cloned().collect();
    unconfirmed
        .push("module_count_limit 已由提交驗證層對安裝後整份配置強制（含預設與重複）；slot／定義／檔案層 limit／allow 已評估".to_string());
    unconfirmed.extend([
        "經驗費用：新型號沿用引擎 design_module_xp(None, …) 的 add 規則；派生／同根轉換（replace／convert／remove）尚未提供".to_string(),
        "資源合計沿用引擎坦克設計路徑（機身 resources ＋ Σ 模組 build_cost_resources）；原版飛機生產的逐項資源核對未完成".to_string(),
        "can_convert_from、dismantle_costs、module_role_changes、allow_mission_type 變體尚未評估".to_string(),
    ]);
    Ok(CommitPlan {
        airframe_id: draft.airframe_id().to_string(),
        name: name.trim().to_string(),
        config: {
            let mut config = BTreeMap::new();
            for (slot, module) in &stat_preview.fitted {
                config.insert(slot.clone(), module.clone());
            }
            config
        },
        stat_preview,
        ic_cost_hundredths: preview.production_cost_ic_hundredths.unwrap_or_default(),
        resources: preview.resources.clone(),
        xp_cost_hundredths: preview.xp_cost_hundredths.unwrap_or_default(),
        xp_entries: preview.xp_entries.clone(),
        gates: preview.gates.iter().filter(|g| g.outcome == GateOutcome::Passed).cloned().collect(),
        notes: preview.notes.clone(),
        unconfirmed,
    })
}

#[path = "aircraft_design_validation_costs.rs"]
mod costs;
#[path = "aircraft_design_validation_eval.rs"]
mod eval;

pub use costs::{CountLimit, CountTarget, XpBasis, XpCostEntry, resources_for_config};
use costs::{airframe_resources, collect_count_limits, module_resources, xp_entries};
use eval::evaluate_submission;

#[cfg(test)]
#[path = "aircraft_design_validation_tests.rs"]
mod tests;
