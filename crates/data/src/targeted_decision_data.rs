//! Data loader and static target description for targeted decisions.
//!
//! Decisions in `common/decisions/*.txt` can be either untargeted or targeted.
//! Targeted decisions specify their targets via:
//! - `targets = { ... }` (country tags or state IDs)
//! - `target_array = ...` (named country or state array)
//! - `state_target = yes | <filter>` (state-targeted decision)
//! - `target_trigger = { ... }` (dynamic condition evaluated for candidates)
//! - `target_root_trigger = { ... }` (condition on the actor country)
//!
//! This module provides high-fidelity data loading without dependencies on
//! `World`, rayon, or `src/decisions.rs`, preserving variables, raw script ASTs,
//! full unclassified keys, and providing static target candidate descriptions.
use aoww_types::cast;

use crate::pdx::{self, Block, Script, Value};
use std::collections::HashMap;
use std::path::Path;

mod target_describe;
pub use target_describe::{describe_targets, is_dynamic_or_unresolved};

#[cfg(test)]
#[path = "targeted_decision_data_tests.rs"]
mod tests;

/// The target domain: country, state, or unknown/dynamic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TargetKind {
    Country,
    State,
    Unknown,
}

/// Representation of the `targets = ...` field in Clausewitz script.
#[derive(Clone, Debug)]
pub enum TargetsValue {
    None,
    Scalar(String),
    List(Vec<String>),
    Script(Script),
    Invalid(String),
}

impl PartialEq for TargetsValue {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (TargetsValue::None, TargetsValue::None) => true,
            (TargetsValue::Scalar(a), TargetsValue::Scalar(b)) => a == b,
            (TargetsValue::List(a), TargetsValue::List(b)) => a == b,
            (TargetsValue::Invalid(a), TargetsValue::Invalid(b)) => a == b,
            _ => false,
        }
    }
}

/// Representation of the `state_target = ...` field in Clausewitz script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StateTargetKind {
    None,
    Yes,
    No,
    Filter(String),
    Invalid(String),
}

/// Distinguishes standard decisions from timed missions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecisionItemType {
    Decision,
    Mission,
}

/// Decision political power cost, preserving variables without coercing to 0.
#[derive(Clone, Debug)]
pub enum DecisionCost {
    None,
    Points(i32),
    Variable(String),
    Script(Script),
}

impl PartialEq for DecisionCost {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (DecisionCost::None, DecisionCost::None) => true,
            (DecisionCost::Points(a), DecisionCost::Points(b)) => a == b,
            (DecisionCost::Variable(a), DecisionCost::Variable(b)) => a == b,
            _ => false,
        }
    }
}

impl DecisionCost {
    pub fn points(&self) -> Option<i32> {
        match self {
            DecisionCost::Points(p) => Some(*p),
            _ => None,
        }
    }

    pub fn variable(&self) -> Option<&str> {
        match self {
            DecisionCost::Variable(v) => Some(v.as_str()),
            _ => None,
        }
    }
}

/// Duration or delay days, preserving variables and infinite flags (-1).
#[derive(Clone, Debug)]
pub enum DecisionDays {
    None,
    Days(u32),
    Infinite,
    Variable(String),
    Script(Script),
}

impl PartialEq for DecisionDays {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (DecisionDays::None, DecisionDays::None) => true,
            (DecisionDays::Days(a), DecisionDays::Days(b)) => a == b,
            (DecisionDays::Infinite, DecisionDays::Infinite) => true,
            (DecisionDays::Variable(a), DecisionDays::Variable(b)) => a == b,
            _ => false,
        }
    }
}

impl DecisionDays {
    pub fn days(&self) -> Option<u32> {
        match self {
            DecisionDays::Days(d) => Some(*d),
            _ => None,
        }
    }

    pub fn variable(&self) -> Option<&str> {
        match self {
            DecisionDays::Variable(v) => Some(v.as_str()),
            _ => None,
        }
    }

    pub fn is_infinite(&self) -> bool {
        matches!(self, DecisionDays::Infinite)
    }
}

/// Diagnostic kinds recorded during loading and static analysis.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiagnosticKind {
    ParseWarning,
    ReadError,
    DuplicateDefinition,
    IllegalStateTarget,
    IllegalTarget,
    TargetConflict,
    UnclassifiedKey,
}

/// A diagnostic entry recording source file, category, decision, and diagnostic message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetedDecisionDiagnostic {
    pub source_file: String,
    pub category_id: Option<String>,
    pub decision_id: Option<String>,
    pub kind: DiagnosticKind,
    pub message: String,
}

/// Information about duplicate decision definitions across files.
#[derive(Clone, Debug, PartialEq)]
pub struct DuplicateDefinitionInfo {
    pub category_id: String,
    pub decision_id: String,
    pub sources: Vec<DuplicateSourceEntry>,
}

/// Source location and gate for duplicate decision tracking.
#[derive(Clone, Debug)]
pub struct DuplicateSourceEntry {
    pub source_file: String,
    pub gate: Option<Script>,
}

impl PartialEq for DuplicateSourceEntry {
    fn eq(&self, other: &Self) -> bool {
        self.source_file == other.source_file && self.gate.is_some() == other.gate.is_some()
    }
}

/// Error type returned by `TargetedDecisionData::load`.
#[derive(Debug)]
pub enum LoadError {
    Io(std::io::Error),
    InvalidPath(String),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::Io(e) => write!(f, "I/O error loading targeted decisions: {e}"),
            LoadError::InvalidPath(p) => write!(f, "Invalid path: {p}"),
        }
    }
}

impl std::error::Error for LoadError {}

impl From<std::io::Error> for LoadError {
    fn from(e: std::io::Error) -> Self {
        LoadError::Io(e)
    }
}

/// One native timer assignment before constant substitution or floating point
/// conversion. Runtime evaluators must check the operator and expression shape.
#[derive(Clone, Debug)]
pub struct NativeDecisionTimerSource {
    pub field: String,
    /// Ordinal among all direct definition items, not just timer assignments.
    pub ordinal: u32,
    pub op: pdx::Op,
    pub value: pdx::ScriptValue,
    pub constants: HashMap<String, String>,
    /// Tagged values cannot survive Script's block normalization faithfully.
    /// Unsupported source shape/operators must be rejected before evaluation.
    pub error: Option<String>,
}

/// Record representing a single loaded targeted decision definition.
#[derive(Clone, Debug)]
pub struct TargetedDecisionRecord {
    pub category_id: String,
    pub decision_id: String,
    pub source_file: String,
    pub item_type: DecisionItemType,
    pub target_kind: TargetKind,
    pub targets: TargetsValue,
    pub target_array: Option<String>,
    pub state_target: StateTargetKind,
    pub target_trigger: Option<Script>,
    pub target_root_trigger: Option<Script>,

    // Fields corresponding to Decision / Mission
    pub icon: Option<String>,
    pub cost: DecisionCost,
    pub fire_only_once: bool,
    pub days_remove: DecisionDays,
    pub days_re_enable: DecisionDays,
    pub days_mission_timeout: DecisionDays,
    pub days_decision_timeout: DecisionDays,
    pub selectable_mission: bool,
    pub cancel_if_not_visible: bool,
    pub is_good: bool,
    /// Either timeout field was supplied: a timed instance counts its timeout down while
    /// available (docs/country.md#targeted-lifecycle-rule).
    pub native_timerful: bool,
    /// `days_mission_timeout` was supplied, whichever timeout key gives the count: the
    /// active outcome of such a mission cannot be cancelled.
    pub native_mission: bool,
    pub native_timer_sources: Vec<NativeDecisionTimerSource>,
    /// Invalid lifecycle booleans must not be admitted as valid defaults.
    pub native_lifecycle_error: Option<String>,

    // Triggers and effects
    pub allowed: Option<Script>,
    pub visible: Option<Script>,
    pub available: Option<Script>,
    pub activation: Option<Script>,
    pub custom_cost_trigger: Option<Script>,
    pub cancel_trigger: Option<Script>,
    pub remove_trigger: Option<Script>,
    pub complete_effect: Option<Script>,
    pub remove_effect: Option<Script>,
    pub timeout_effect: Option<Script>,
    pub cancel_effect: Option<Script>,

    pub on_map_mode: Option<String>,

    // Full preservation
    pub raw_body: Script,
    /// Native numeric source before @constant substitution. Script still
    /// normalizes tagged blocks; future typed consumers must reject unsupported
    /// syntax rather than treating this AST as lossless for every grammar.
    pub native_body: Script,
    pub native_constants: HashMap<String, String>,
    /// Ordered native targeted rows before the gameplay AST substitutes @tokens
    /// through f64. Each source retains original numeric tokens/file constants.
    pub targeted_modifiers: Vec<crate::ideas_data::TargetedModifierSource>,
    /// Malformed rows cannot be mistaken for an empty numeric source family.
    pub targeted_modifier_error: Option<String>,
    /// Raw modifier acceptance inputs before Script constant normalization.
    /// None denotes a legacy/synthetic record without source metadata.
    /// Legacy field name: also retains raw starting_compliance inputs.
    pub ideology_acceptance: Option<crate::modifiers::FixedModifiers>,
    pub unclassified_keys: Vec<String>,
}

impl TargetedDecisionRecord {
    pub fn native_timer_source(&self, key: &str) -> Option<&NativeDecisionTimerSource> {
        self.native_timer_sources.iter().rfind(|source| source.field == key)
    }

    /// Both native timeout keywords write the same B08 expression, in source
    /// order. B02 remains set even if days_decision_timeout writes last.
    pub fn native_timeout_source(&self) -> Option<&NativeDecisionTimerSource> {
        self.native_timer_sources.iter().rfind(|source| matches!(source.field.as_str(), "days_mission_timeout" | "days_decision_timeout"))
    }

    pub fn native_targeted_modifiers(&self) -> Result<&[crate::ideas_data::TargetedModifierSource], &str> {
        match self.targeted_modifier_error.as_deref() {
            Some(error) => Err(error),
            None => Ok(&self.targeted_modifiers),
        }
    }

    /// Describes candidate targets statically without simulation state.
    pub fn describe_targets(&self) -> TargetDescription {
        describe_targets(self)
    }

    /// Whether this record represents a mission rather than a regular decision.
    pub fn is_mission(&self) -> bool {
        self.item_type == DecisionItemType::Mission
    }
}

/// Static description candidate for a targeted decision.
#[derive(Clone, Debug, PartialEq)]
pub enum TargetCandidate {
    /// Static list of literal country tags (e.g. `targets = { GER FRA ENG }`).
    LiteralCountryTags { tags: Vec<String>, unresolved: Vec<String> },
    /// Static list of literal state IDs (e.g. `targets = { 442 987 988 }`).
    LiteralStateIds { state_ids: Vec<u32>, unresolved: Vec<String> },
    /// Named array of targets (e.g. `target_array = ROOT.core_states`).
    NamedArray { name: String, target_kind: TargetKind },
    /// State targeting with optional region filter (e.g. `state_target = yes` or `state_target = asia`).
    StateScope { filter: Option<String> },
    /// Target candidate is dynamic or unknown (e.g. `ROOT`, `event_target`, or purely trigger-driven).
    DynamicOrUnknown { reason: String, unresolved: Vec<String> },
    /// Multiple conflicting target sources without clear precedence.
    Conflict { sources: Vec<String>, diagnostics: Vec<String> },
}

/// Target description result returned by `describe_targets`.
#[derive(Clone, Debug, PartialEq)]
pub struct TargetDescription {
    pub candidate: TargetCandidate,
    pub target_kind: TargetKind,
    pub unresolved: Vec<String>,
    pub has_conflict: bool,
    pub dynamic_trigger_requires_runtime_scope: bool,
    pub notes: Vec<String>,
}

/// High-level summary of loaded targeted decisions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TargetedDecisionSummary {
    pub total_targeted: usize,
    pub country_targeted: usize,
    pub state_targeted: usize,
    pub unknown_targeted: usize,
    pub missions_count: usize,
    pub decisions_count: usize,
    pub scanned_untargeted: usize,
    pub unresolved_targets_count: usize,
    pub duplicates_count: usize,
    pub diagnostics_count: usize,
}

/// Container for all loaded targeted decision data.
#[derive(Clone, Debug, Default)]
pub struct TargetedDecisionData {
    pub records: Vec<TargetedDecisionRecord>,
    pub scanned_untargeted_count: usize,
    pub duplicates: Vec<DuplicateDefinitionInfo>,
    pub diagnostics: Vec<TargetedDecisionDiagnostic>,
}

/// Direct keys that qualify a decision as targeted.
pub const TARGETED_KEYS: &[&str] = &["target_trigger", "targets", "target_array", "state_target", "target_root_trigger"];

/// Known keys on decision blocks classified into typed fields.
const CLASSIFIED_DECISION_KEYS: &[&str] = &[
    "target_trigger",
    "targets",
    "target_array",
    "state_target",
    "target_root_trigger",
    "target_non_existing",
    "icon",
    "cost",
    "fire_only_once",
    "days_remove",
    "days_re_enable",
    "days_mission_timeout",
    "days_decision_timeout",
    "selectable_mission",
    "allowed",
    "visible",
    "available",
    "activation",
    "custom_cost_trigger",
    "cancel_trigger",
    "remove_trigger",
    "complete_effect",
    "remove_effect",
    "timeout_effect",
    "cancel_effect",
    "cancel_if_not_visible",
    "on_map_mode",
    "ai_will_do",
    "modifier",
    "priority",
    "highlight_state_targets",
    "highlight_states",
    "name",
    "text",
    "is_good",
    "fixed_random_seed",
    "war",
];

impl TargetedDecisionData {
    /// Loads targeted decisions from `common/decisions/*.txt` under `game_dir`.
    pub fn load(game_dir: &Path) -> Result<Self, LoadError> {
        let decisions_dir = game_dir.join("common/decisions");
        if !decisions_dir.is_dir() {
            return Err(LoadError::InvalidPath(format!("Decisions directory not found at '{}'", game_dir.display())));
        }

        let rd = std::fs::read_dir(&decisions_dir)?;
        let mut file_paths = Vec::new();
        for entry in rd.flatten() {
            let path = entry.path();
            if path.is_file() && path.extension().is_some_and(|ext| ext == "txt") {
                file_paths.push(path);
            }
        }
        file_paths.sort();

        let mut data = TargetedDecisionData::default();
        let mut duplicate_tracker: std::collections::BTreeMap<(String, String), Vec<DuplicateSourceEntry>> =
            std::collections::BTreeMap::new();

        for path in file_paths {
            let rel_path = normalize_relative_path(game_dir, &path);
            let src = match pdx::read_text(&path) {
                Ok(s) => s,
                Err(e) => {
                    data.diagnostics.push(TargetedDecisionDiagnostic {
                        source_file: rel_path,
                        category_id: None,
                        decision_id: None,
                        kind: DiagnosticKind::ReadError,
                        message: format!("I/O error reading file: {e}"),
                    });
                    continue;
                }
            };

            data.parse_decision_file_into(&rel_path, &src, &mut duplicate_tracker);
        }

        // Finalize duplicates
        for ((cat_id, dec_id), entries) in duplicate_tracker {
            if let [first, _, ..] = entries.as_slice() {
                let sources_str = entries.iter().map(|e| e.source_file.as_str()).collect::<Vec<_>>().join(", ");
                data.diagnostics.push(TargetedDecisionDiagnostic {
                    source_file: first.source_file.clone(),
                    category_id: Some(cat_id.clone()),
                    decision_id: Some(dec_id.clone()),
                    kind: DiagnosticKind::DuplicateDefinition,
                    message: format!(
                        "Decision '{}/{}' defined in multiple locations ({} times): {}",
                        cat_id,
                        dec_id,
                        entries.len(),
                        sources_str
                    ),
                });
                data.duplicates.push(DuplicateDefinitionInfo { category_id: cat_id, decision_id: dec_id, sources: entries });
            }
        }

        // Sort records deterministically: source_file, category_id, decision_id
        data.records
            .sort_by(|a, b| (&a.source_file, &a.category_id, &a.decision_id).cmp(&(&b.source_file, &b.category_id, &b.decision_id)));
        data.duplicates.sort_by(|a, b| (&a.category_id, &a.decision_id).cmp(&(&b.category_id, &b.decision_id)));

        Ok(data)
    }

    /// Parses targeted decisions from a raw string with an assigned source file path.
    pub fn from_str(source_file: &str, content: &str) -> Self {
        let mut data = TargetedDecisionData::default();
        let mut duplicate_tracker: std::collections::BTreeMap<(String, String), Vec<DuplicateSourceEntry>> =
            std::collections::BTreeMap::new();
        data.parse_decision_file_into(source_file, content, &mut duplicate_tracker);

        for ((cat_id, dec_id), entries) in duplicate_tracker {
            if let [first, _, ..] = entries.as_slice() {
                let sources_str = entries.iter().map(|e| e.source_file.as_str()).collect::<Vec<_>>().join(", ");
                data.diagnostics.push(TargetedDecisionDiagnostic {
                    source_file: first.source_file.clone(),
                    category_id: Some(cat_id.clone()),
                    decision_id: Some(dec_id.clone()),
                    kind: DiagnosticKind::DuplicateDefinition,
                    message: format!(
                        "Decision '{}/{}' defined in multiple locations ({} times): {}",
                        cat_id,
                        dec_id,
                        entries.len(),
                        sources_str
                    ),
                });
                data.duplicates.push(DuplicateDefinitionInfo { category_id: cat_id, decision_id: dec_id, sources: entries });
            }
        }

        data.records
            .sort_by(|a, b| (&a.source_file, &a.category_id, &a.decision_id).cmp(&(&b.source_file, &b.category_id, &b.decision_id)));
        data.duplicates.sort_by(|a, b| (&a.category_id, &a.decision_id).cmp(&(&b.category_id, &b.decision_id)));

        data
    }

    fn parse_decision_file_into(
        &mut self,
        source_file: &str,
        content: &str,
        duplicate_tracker: &mut std::collections::BTreeMap<(String, String), Vec<DuplicateSourceEntry>>,
    ) {
        let (root, warnings) = pdx::parse(content);
        for w in warnings {
            self.diagnostics.push(TargetedDecisionDiagnostic {
                source_file: source_file.to_string(),
                category_id: None,
                decision_id: None,
                kind: DiagnosticKind::ParseWarning,
                message: format!("PDX parse warning on line {}: {}", w.line, w.msg),
            });
        }

        let raw_constants = crate::modifiers::FixedModifiers::constants_from_block(&root);
        let consts: HashMap<&str, f64> = root
            .items
            .iter()
            .filter_map(|i| {
                let k = i.key?;
                k.starts_with('@').then(|| i.value.as_str().and_then(|v| v.parse().ok()).map(|v| (k, v)))?
            })
            .collect();

        for cat_item in &root.items {
            let (Some(cat_id), Some(cat_block)) = (cat_item.key, cat_item.value.as_block()) else {
                continue;
            };
            if cat_id.starts_with('@') {
                continue;
            }

            for dec_item in &cat_block.items {
                let (Some(dec_id), Some(dec_block)) = (dec_item.key, dec_item.value.as_block()) else {
                    continue;
                };
                if dec_id.starts_with('@') {
                    continue;
                }

                // Check direct children for targeted keys
                let is_targeted = dec_block.items.iter().any(|di| di.key.is_some_and(|k| TARGETED_KEYS.contains(&k)));

                if !is_targeted {
                    self.scanned_untargeted_count += 1;
                    continue;
                }

                let record = parse_targeted_record(cat_id, dec_id, source_file, dec_block, &consts, &raw_constants, &mut self.diagnostics);

                duplicate_tracker
                    .entry((cat_id.to_string(), dec_id.to_string()))
                    .or_default()
                    .push(DuplicateSourceEntry { source_file: source_file.to_string(), gate: record.allowed.clone() });

                self.records.push(record);
            }
        }
    }

    /// Finds a single record matching category_id and decision_id.
    pub fn find_record(&self, category_id: &str, decision_id: &str) -> Option<&TargetedDecisionRecord> {
        self.records.iter().find(|r| r.category_id == category_id && r.decision_id == decision_id)
    }

    /// Returns high-level summary statistics.
    pub fn summary_statistics(&self) -> TargetedDecisionSummary {
        let mut country_count = 0;
        let mut state_count = 0;
        let mut unknown_count = 0;
        let mut missions_count = 0;
        let mut decisions_count = 0;
        let mut unresolved_targets_count = 0;

        for r in &self.records {
            match r.target_kind {
                TargetKind::Country => country_count += 1,
                TargetKind::State => state_count += 1,
                TargetKind::Unknown => unknown_count += 1,
            }

            if r.is_mission() {
                missions_count += 1;
            } else {
                decisions_count += 1;
            }

            let desc = r.describe_targets();
            if !desc.unresolved.is_empty() {
                unresolved_targets_count += 1;
            }
        }

        TargetedDecisionSummary {
            total_targeted: self.records.len(),
            country_targeted: country_count,
            state_targeted: state_count,
            unknown_targeted: unknown_count,
            missions_count,
            decisions_count,
            scanned_untargeted: self.scanned_untargeted_count,
            unresolved_targets_count,
            duplicates_count: self.duplicates.len(),
            diagnostics_count: self.diagnostics.len(),
        }
    }
}

fn parse_targeted_record(
    cat_id: &str,
    dec_id: &str,
    source_file: &str,
    b: &Block,
    consts: &HashMap<&str, f64>,
    raw_constants: &HashMap<&str, &str>,
    diagnostics: &mut Vec<TargetedDecisionDiagnostic>,
) -> TargetedDecisionRecord {
    let script_block = |k: &str| b.get_block(k).map(|x| Script::from_block(x, consts));

    // Parse state_target
    let state_target = match b.get("state_target") {
        None => StateTargetKind::None,
        Some(Value::Scalar(s)) | Some(Value::Quoted(s)) => {
            let lower = s.to_ascii_lowercase();
            match lower.as_str() {
                "yes" => StateTargetKind::Yes,
                "no" => StateTargetKind::No,
                filter => StateTargetKind::Filter(filter.to_string()),
            }
        }
        Some(Value::Block(_)) | Some(Value::Tagged(_, _)) => {
            let err = "Illegal state_target value: expected scalar (yes/no/filter), found block".to_string();
            diagnostics.push(TargetedDecisionDiagnostic {
                source_file: source_file.to_string(),
                category_id: Some(cat_id.to_string()),
                decision_id: Some(dec_id.to_string()),
                kind: DiagnosticKind::IllegalStateTarget,
                message: err.clone(),
            });
            StateTargetKind::Invalid(err)
        }
    };

    // Parse targets
    let targets = match b.get("targets") {
        None => TargetsValue::None,
        Some(Value::Scalar(s)) | Some(Value::Quoted(s)) => {
            let val = consts.get(s).map(|v| v.to_string()).unwrap_or_else(|| (*s).to_string());
            TargetsValue::Scalar(val)
        }
        Some(Value::Block(tb)) => {
            let is_bare_list = tb.items.iter().all(|i| i.key.is_none());
            if is_bare_list {
                let items: Vec<String> = tb
                    .items
                    .iter()
                    .filter_map(|i| i.value.as_str())
                    .map(|s| consts.get(s).map(|v| v.to_string()).unwrap_or_else(|| s.to_string()))
                    .collect();
                TargetsValue::List(items)
            } else {
                TargetsValue::Script(Script::from_block(tb, consts))
            }
        }
        Some(Value::Tagged(_, _)) => {
            let err = "Unexpected tagged block in targets".to_string();
            diagnostics.push(TargetedDecisionDiagnostic {
                source_file: source_file.to_string(),
                category_id: Some(cat_id.to_string()),
                decision_id: Some(dec_id.to_string()),
                kind: DiagnosticKind::IllegalTarget,
                message: err.clone(),
            });
            TargetsValue::Invalid(err)
        }
    };

    // Parse target_array
    let target_array = match b.get("target_array") {
        None => None,
        Some(Value::Scalar(s)) | Some(Value::Quoted(s)) => Some((*s).to_string()),
        Some(Value::Block(_)) | Some(Value::Tagged(_, _)) => {
            diagnostics.push(TargetedDecisionDiagnostic {
                source_file: source_file.to_string(),
                category_id: Some(cat_id.to_string()),
                decision_id: Some(dec_id.to_string()),
                kind: DiagnosticKind::IllegalTarget,
                message: "Illegal target_array: expected string identifier, found block".to_string(),
            });
            None
        }
    };

    // Parse target triggers
    let target_trigger = script_block("target_trigger");
    let target_root_trigger = script_block("target_root_trigger");

    // Decision vs Mission
    let is_mission = b.get("days_mission_timeout").is_some();
    let item_type = if is_mission { DecisionItemType::Mission } else { DecisionItemType::Decision };

    // Cost parsing (preserving variables and complex blocks)
    let cost = match b.get("cost") {
        None => DecisionCost::None,
        Some(Value::Scalar(s)) | Some(Value::Quoted(s)) => {
            if let Ok(num) = s.parse::<f64>() {
                DecisionCost::Points(cast::f64_to_i32(num))
            } else if let Some(&c) = consts.get(s) {
                DecisionCost::Points(cast::f64_to_i32(c))
            } else {
                DecisionCost::Variable((*s).to_string())
            }
        }
        Some(Value::Block(cb)) => DecisionCost::Script(Script::from_block(cb, consts)),
        Some(Value::Tagged(_, _)) => DecisionCost::None,
    };

    // Days remove
    let days_remove = parse_days(b.get("days_remove"), consts);
    let days_re_enable = parse_days(b.get("days_re_enable"), consts);
    // These legacy/UI projections are not native timer authority. The raw
    // assignments below preserve signed values and their full original domain.
    let last_value = |key| b.items.iter().rfind(|item| item.key == Some(key)).map(|item| &item.value);
    let days_mission_timeout = parse_days(last_value("days_mission_timeout"), consts);
    let days_decision_timeout = parse_days(last_value("days_decision_timeout"), consts);

    let original = Script::from_block(b, &HashMap::new());
    let native_timer_sources = original
        .items
        .iter()
        .zip(&b.items)
        .enumerate()
        .filter_map(|(ordinal, (item, raw_item))| {
            let key = item.key.as_deref()?;
            if !matches!(key, "days_remove" | "days_re_enable" | "days_mission_timeout" | "days_decision_timeout") {
                return None;
            }
            Some(NativeDecisionTimerSource {
                field: key.to_owned(),
                ordinal: aoww_types::cast::to_u32(ordinal),
                op: item.op,
                value: item.value.clone(),
                constants: raw_constants.iter().map(|(&key, &value)| (key.to_owned(), value.to_owned())).collect(),
                error: if item.op != pdx::Op::Eq {
                    Some(format!("unsupported timer source operator: {key}/{ordinal}"))
                } else {
                    timer_tagged_value(&raw_item.value).map(|tag| format!("unsupported tagged timer source: {key}/{ordinal}/{tag}"))
                },
            })
        })
        .collect::<Vec<_>>();
    let native_mission = native_timer_sources.iter().any(|source| source.field == "days_mission_timeout");
    let native_timerful = native_mission || native_timer_sources.iter().any(|source| source.field == "days_decision_timeout");

    // The native parser writes each boolean as encountered; Block::get returns
    // the first occurrence and cannot represent this lifecycle contract.
    let (mut fire_only_once, mut selectable_mission, mut cancel_if_not_visible, mut is_good) = (false, false, false, true);
    let mut native_lifecycle_error = None;
    for (ordinal, item) in b.items.iter().enumerate() {
        let Some(key) = item.key else { continue };
        let slot = match key {
            "fire_only_once" => &mut fire_only_once,
            "selectable_mission" => &mut selectable_mission,
            "cancel_if_not_visible" => &mut cancel_if_not_visible,
            "is_good" => &mut is_good,
            _ => continue,
        };
        match (item.op, item.value.as_str()) {
            (pdx::Op::Eq, Some("yes")) => *slot = true,
            (pdx::Op::Eq, Some("no")) => *slot = false,
            _ => {
                native_lifecycle_error.get_or_insert_with(|| format!("invalid lifecycle boolean: {cat_id}/{dec_id}/{key}/{ordinal}"));
            }
        }
    }

    // Standard scripts
    let allowed = script_block("allowed");
    let visible = script_block("visible");
    let available = script_block("available");
    let activation = script_block("activation");
    let custom_cost_trigger = script_block("custom_cost_trigger");
    let cancel_trigger = script_block("cancel_trigger");
    let remove_trigger = script_block("remove_trigger");
    let complete_effect = script_block("complete_effect");
    let remove_effect = script_block("remove_effect");
    let timeout_effect = script_block("timeout_effect");
    let cancel_effect = script_block("cancel_effect");

    let on_map_mode = b.get_str("on_map_mode").map(str::to_owned);

    // Unclassified keys
    let mut unclassified_keys = Vec::new();
    for di in &b.items {
        if let Some(k) = di.key
            && !CLASSIFIED_DECISION_KEYS.contains(&k)
            && !unclassified_keys.contains(&k.to_string())
        {
            unclassified_keys.push(k.to_string());
        }
    }

    let raw_body = Script::from_block(b, consts);
    let mut targeted_modifiers = Vec::new();
    let mut targeted_modifier_error = None;
    let source_id = format!("{cat_id}/{dec_id}");
    for (ordinal, item) in b.items.iter().filter(|item| item.key == Some("targeted_modifier")).enumerate() {
        match item.value.as_block() {
            Some(block) if item.op == pdx::Op::Eq => targeted_modifiers.push(crate::ideas_data::TargetedModifierSource::from_block(
                &source_id,
                source_file,
                ordinal,
                block,
                raw_constants,
            )),
            _ => {
                targeted_modifier_error.get_or_insert_with(|| format!("invalid targeted modifier row: {source_id}/{ordinal}"));
            }
        }
    }

    // Infer target_kind
    let mut record = TargetedDecisionRecord {
        category_id: cat_id.to_string(),
        decision_id: dec_id.to_string(),
        source_file: source_file.to_string(),
        item_type,
        target_kind: TargetKind::Unknown,
        targets,
        target_array,
        state_target,
        target_trigger,
        target_root_trigger,
        icon: b.get_str("icon").map(str::to_owned),
        cost,
        fire_only_once,
        days_remove,
        days_re_enable,
        days_mission_timeout,
        days_decision_timeout,
        selectable_mission,
        cancel_if_not_visible,
        is_good,
        native_timerful,
        native_mission,
        native_timer_sources,
        native_lifecycle_error,
        allowed,
        visible,
        available,
        activation,
        custom_cost_trigger,
        cancel_trigger,
        remove_trigger,
        complete_effect,
        remove_effect,
        timeout_effect,
        cancel_effect,
        on_map_mode,
        raw_body,
        native_body: original,
        native_constants: raw_constants.iter().map(|(&key, &value)| (key.to_owned(), value.to_owned())).collect(),
        targeted_modifiers,
        targeted_modifier_error,
        ideology_acceptance: Some(
            b.get_block("modifier")
                .map(|block| crate::modifiers::FixedModifiers::native_from_block(block, raw_constants))
                .unwrap_or_default(),
        ),
        unclassified_keys,
    };

    let desc = describe_targets(&record);
    record.target_kind = desc.target_kind;

    if desc.has_conflict {
        diagnostics.push(TargetedDecisionDiagnostic {
            source_file: source_file.to_string(),
            category_id: Some(cat_id.to_string()),
            decision_id: Some(dec_id.to_string()),
            kind: DiagnosticKind::TargetConflict,
            message: format!("Conflicting target sources in '{}/{}'", cat_id, dec_id),
        });
    }

    record
}

fn timer_tagged_value<'a>(value: &'a Value<'_>) -> Option<&'a str> {
    match value {
        Value::Tagged(tag, _) => Some(tag),
        Value::Block(block) => block.items.iter().find_map(|item| timer_tagged_value(&item.value)),
        _ => None,
    }
}

fn parse_days(val: Option<&Value>, consts: &HashMap<&str, f64>) -> DecisionDays {
    match val {
        None => DecisionDays::None,
        Some(Value::Scalar(s)) | Some(Value::Quoted(s)) => {
            if let Ok(num) = s.parse::<f64>() {
                if num == -1.0 { DecisionDays::Infinite } else { DecisionDays::Days(cast::f64_to_u32(num.max(0.0))) }
            } else if let Some(&c) = consts.get(s) {
                if c == -1.0 { DecisionDays::Infinite } else { DecisionDays::Days(cast::f64_to_u32(c.max(0.0))) }
            } else {
                DecisionDays::Variable((*s).to_string())
            }
        }
        Some(Value::Block(db)) => {
            // A base value does not make modifiers or other dynamic fields irrelevant.
            DecisionDays::Script(Script::from_block(db, consts))
        }
        Some(Value::Tagged(_, _)) => DecisionDays::None,
    }
}

/// Normalizes relative source path using forward slashes.
fn normalize_relative_path(base: &Path, file: &Path) -> String {
    if let Ok(rel) = file.strip_prefix(base) {
        rel.to_string_lossy().replace('\\', "/")
    } else {
        file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "unknown.txt".into())
    }
}
