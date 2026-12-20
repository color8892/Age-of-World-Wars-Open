//! Aircraft-designer data catalog, configuration validation and a pure stat
//! preview (the first layer of the air designer).
//!
//! Independent of the simulation: no `World`, no XP, no stockpile, no save
//! fields. It reads only the vanilla files this task names —
//! `common/units/equipment/plane_airframes.txt`, `x_plane_airframes.txt` and
//! `modules/00_plane_modules.txt`, plus the native fixed transport file when present — with the existing `pdx` parser, and keeps
//! everything it cannot interpret as diagnostics instead of guessing:
//!
//! - **A** `AircraftCatalog::load`: every airframe/module definition with raw
//!   values (String maps; missing field ≠ explicit 0), `module_slots` three
//!   states (missing / `inherit` / explicit block), `default_modules` two
//!   states (missing / block, an empty block is not missing), top-level and
//!   per-definition `limit`/`allow` gates kept as owned `pdx::Script`
//!   (constants substituted, never evaluated), `duplicate_archetypes`
//!   retained separately; declared numbered families and literal per-model sets materialize, duplicate ids diagnosed
//!   and dropped (no override guessing), parse warnings kept as issues.
//! - **B** `resolve_airframe` / `resolve_module` (parent chain with a visited
//!   set: cycles and missing parents are errors, never unbounded recursion;
//!   per-key child-over-parent, the rule `aircraft_data` uses) and
//!   `validate_fit` (typed errors; static configuration only —
//!   `gates_not_evaluated` is always true because technology / DLC / country
//!   gates are not evaluated).
//! - **C** Module `preview`: `(base + Σ add) × (1 + Σ multiply)` per stat key, the
//!   one formula `aircraft_data` documents; the same module fitted in two
//!   slots counts twice; negative multiplies are kept (no clamping);
//!   non-finite data is rejected with the offending field. Full physical and
//!   mission rules are applied by `semantics` on top of this shared preview.
//! - **D** `semantics` applies source-declared roles, mission loadouts and the
//!   public excess-thrust agility rule to newly committed models. Unverified
//!   executable ordering and averaging remain documented in `docs/air.md`.
//!
//! Tank and ship modules stay out. The optional quad-engine file supplies
//! explicitly defined fixed transport models; commented legacy aircraft remain absent.

use crate::pdx::Script;
use std::collections::BTreeMap;

pub const SCHEMA_VERSION: u32 = 1;
/// The literal module name that means "this slot carries nothing".
pub const EMPTY_MODULE: &str = "empty";
/// Parent/inheritance chains longer than this are treated as cycles
/// (same cap as `aircraft_data::MAX_CHAIN`).
const MAX_CHAIN: usize = 32;

/// game-data 相對來源；本任務指定的三個檔案，按排序讀取。
const AIRFRAME_FILES: [&str; 2] = ["common/units/equipment/plane_airframes.txt", "common/units/equipment/x_plane_airframes.txt"];
const TRANSPORT_FILE: &str = "common/units/equipment/quad_engine_airframe.txt";
const MODULE_FILES: [&str; 1] = ["common/units/equipment/modules/00_plane_modules.txt"];

/// Preserve the historical preview schema. New forward semantics explicitly
/// adds these fields using the public define and per-mission loadouts.
const UNFORMULA_STATS: [&str; 2] = ["thrust", "weight"];

#[path = "aircraft_semantics.rs"]
mod semantics;
pub use semantics::AircraftSemantics;

// ---------------------------------------------------------------------------
// Errors and diagnostics
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogError {
    MissingDir { path: String },
    MissingFile { path: String },
    ReadFile { path: String, detail: String },
}

impl std::fmt::Display for CatalogError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CatalogError::MissingDir { path } => write!(f, "找不到目錄: {path}"),
            CatalogError::MissingFile { path } => write!(f, "找不到來源檔: {path}"),
            CatalogError::ReadFile { path, detail } => write!(f, "無法讀取 {path}: {detail}"),
        }
    }
}

/// One load-time diagnostic. `kind` values are stable strings so callers can
/// filter: `parse_warning`, `bad_constant`, `unresolved_constant`,
/// `duplicate_airframe_id`, `duplicate_module_id`,
/// `duplicate_duplicate_archetype_id`, `unexpected_top_level`,
/// `unexpected_item`, `unexpected_op`, `unexpected_module_slots`,
/// `unexpected_default_value`, `unexpected_category`, `unexpected_slot_item`,
/// `bad_year`, `bad_bool`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogIssue {
    pub kind: &'static str,
    /// game-data 相對來源路徑（重複 id 時為多個來源以 ", " 連接）。
    pub source: String,
    pub detail: String,
}

impl std::fmt::Display for CatalogIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}: {}", self.kind, self.source, self.detail)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile {
    /// game-data 相對路徑。
    pub path: String,
    pub sha256: String,
}

// ---------------------------------------------------------------------------
// A: the catalog
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct AircraftCatalog {
    pub schema_version: u32,
    /// 機身與固定型號定義（`equipments` 區塊），依 id 排序。
    pub airframes: BTreeMap<String, AirframeDef>,
    /// 飛機模組（`equipment_modules` 區塊），依 id 排序。
    pub modules: BTreeMap<String, ModuleDef>,
    /// Native duplicate declarations, retained beside their generated airframe families.
    pub duplicate_archetypes: BTreeMap<String, DuplicateArchetype>,
    /// Explicit source/declaration provenance for generated family members.
    pub duplicate_origins: BTreeMap<String, duplicates::DuplicateAirframeOrigin>,
    /// 區塊層（equipments／equipment_modules 內）的 limit／allow 門檻。
    pub file_gates: Vec<FileGate>,
    /// 載入診斷（排序後保存）。
    pub issues: Vec<CatalogIssue>,
    /// 讀過的來源檔與輸入 SHA256（排序後保存）。
    pub source_files: Vec<SourceFile>,
}

/// 定義層／槽位層保留的腳本（owned，`@常數` 已替換；本模組不評估）。
#[derive(Debug, Clone)]
pub struct NamedScript {
    pub name: String,
    pub script: Script,
}

#[derive(Debug, Clone)]
pub struct FileGate {
    pub file: String,
    /// "equipments" 或 "equipment_modules"。
    pub section: String,
    pub name: String,
    pub script: Script,
}

/// `module_slots` 的三態：缺省、`inherit`、顯式區塊。
#[derive(Debug, Clone, Default)]
pub enum SlotsSpec {
    #[default]
    Missing,
    Inherit,
    Block(BTreeMap<String, SlotDef>),
}

#[derive(Debug, Clone, Default)]
pub struct SlotDef {
    /// `required = yes/no`；未寫為 None。
    pub required: Option<bool>,
    /// `allowed_module_categories` 裸值列表（保序）。
    pub allowed_module_categories: Vec<String>,
    /// slot 層 `limit`／`allow` 門檻（原版 slot 有 4 處 limit）。
    pub gates: Vec<NamedScript>,
    /// 其餘 scalar 欄位，原樣保存。
    pub unknown_scalars: BTreeMap<String, String>,
}

/// `default_modules` 兩態：缺省、區塊；空區塊與缺省不同。
#[derive(Debug, Clone, Default)]
pub enum DefaultsSpec {
    #[default]
    Missing,
    Block(BTreeMap<String, String>),
}

#[derive(Debug, Clone)]
pub struct AirframeDef {
    pub id: String,
    /// game-data 相對來源路徑。
    pub source: String,
    pub parent: Option<String>,
    pub archetype: Option<String>,
    /// 本定義自己的 year（aircraft_data 只讀本定義的 year，無繼承證據）。
    pub year: Option<u32>,
    /// `type` 的 scalar 或全部裸值（保序）。
    pub types: Vec<String>,
    pub is_archetype: Option<bool>,
    /// 直接「非引號 scalar」欄位的原始字串。`@常數` 已替換；無法替換時保留
    /// `@名稱` 原樣並記 issue。缺鍵 ≠ 顯式 0。含 air_attack 等數值鍵與
    /// priority 等屬性鍵——數值解讀只在 preview 進行。
    pub stats: BTreeMap<String, String>,
    pub module_slots: SlotsSpec,
    pub default_modules: DefaultsSpec,
    /// 定義層 `limit`／`allow` 區塊（owned Script）。
    pub gates: Vec<NamedScript>,
    /// 定義層 scalar 形態的門檻（如 has_dlc）。
    pub scalar_gates: BTreeMap<String, String>,
    /// 其餘區塊欄位原樣保存（resources、can_be_produced、module_count_limit…）。
    pub restrictions: Vec<NamedScript>,
    /// 引號 scalar 欄位（abbreviation、picture…）。
    pub quoted: BTreeMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct ModuleDef {
    pub id: String,
    pub source: String,
    pub parent: Option<String>,
    pub category: Option<String>,
    /// 原始 add_stats（常數替換後字串；缺鍵 ≠ 顯式 0）。
    pub add_stats: BTreeMap<String, String>,
    pub multiply_stats: BTreeMap<String, String>,
    /// 直接 scalar 欄位（xp_cost、dismantle_cost_ic 等），原樣保存。
    pub stats: BTreeMap<String, String>,
    pub gates: Vec<NamedScript>,
    /// 定義層 scalar 形態的門檻（如 has_dlc）。
    pub scalar_gates: BTreeMap<String, String>,
    /// can_convert_from、mission_type_stats、add_average_stats、forbid_* 等
    /// 非數值限制／其他區塊，原樣保存。
    pub restrictions: Vec<NamedScript>,
    pub quoted: BTreeMap<String, String>,
}

/// `duplicate_archetypes` 條目（原型別名，如 small_plane_cas_airframe）。
/// Declarations generate the root and numbered source models; unsupported operators stay diagnosed.
#[derive(Debug, Clone)]
pub struct DuplicateArchetype {
    pub id: String,
    pub source: String,
    pub archetype: Option<String>,
    pub types: Vec<String>,
    /// 其餘區塊欄位（variant_name 等）原樣保存。
    pub raw_blocks: Vec<NamedScript>,
    pub quoted: BTreeMap<String, String>,
    pub scalars: BTreeMap<String, String>,
}

#[path = "aircraft_catalog_load.rs"]
mod load;
#[path = "aircraft_catalog_preview.rs"]
mod preview;
#[path = "aircraft_catalog_resolve.rs"]
mod resolve;

pub use preview::{PreviewError, RawStat, StatPreview};
pub use resolve::{FitCheck, FitError, ResolveError, ResolvedAirframe, ResolvedModule, ResolvedSlots};

#[cfg(test)]
#[path = "aircraft_catalog_tests.rs"]
mod tests;

#[path = "aircraft_catalog_duplicates.rs"]
pub mod duplicates;
