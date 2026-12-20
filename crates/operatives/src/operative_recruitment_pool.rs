//! Operative recruitment pool and candidate identity preservation layer.
//!
//! Provides candidate specification parsing from `create_operative_leader` scripts,
//! country-partitioned recruitment candidate pools with monotonically increasing IDs,
//! preview and consumption recruitment plans, and snapshot/restore verification.
//!
//! Design constraints:
//! - Pure intermediate layer independent of `World`, `Agency`, and binary save format;
//! - Preserves raw script values, traits IDs, portraits, and unhandled body AST;
//! - Strict differentiation between missing fields, empty fields, and invalid formats;
//! - No guessing of character types, trait modifiers, random generation, or pool refresh rules.

use crate::pdx::{self, Block, Script, ScriptValue};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

#[cfg(test)]
#[path = "operative_recruitment_pool_tests.rs"]
mod operative_recruitment_pool_tests;

// ---------------------------------------------------------------------------
// Candidate Identifiers & Field Values
// ---------------------------------------------------------------------------

/// Unique identifier for an operative candidate in the recruitment pool.
/// Monotonically increasing across the lifetime of the pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CandidateId(pub u64);

impl fmt::Display for CandidateId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.0)
    }
}

/// Generic container differentiating missing keys, empty values, valid values, and invalid formats.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldValue<T> {
    /// Field key was absent from the script block.
    Missing,
    /// Field key was present, but value was empty (e.g. empty string `""` or empty block `{}`).
    Empty,
    /// Field key was present with a valid parsed value.
    Present(T),
    /// Field key was present but value had an unexpected type or format.
    Invalid(String),
}

impl<T> FieldValue<T> {
    pub fn is_missing(&self) -> bool {
        matches!(self, FieldValue::Missing)
    }

    pub fn is_empty(&self) -> bool {
        matches!(self, FieldValue::Empty)
    }

    #[cfg(test)]
    pub fn is_invalid(&self) -> bool {
        matches!(self, FieldValue::Invalid(_))
    }

    pub fn as_ref(&self) -> Option<&T> {
        match self {
            FieldValue::Present(v) => Some(v),
            _ => None,
        }
    }
}

/// Representation of the `bypass_recruitment = yes | no` field in `create_operative_leader`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BypassRecruitment {
    /// `bypass_recruitment = yes`: bypasses recruitment pool; recruited immediately into agency.
    Yes,
    /// `bypass_recruitment = no`: enters recruitment pool for standard agency recruitment.
    No,
    /// `bypass_recruitment` field was not present in the script.
    Missing,
    /// `bypass_recruitment` had an unrecognised value (not "yes" or "no").
    Unknown(String),
}

impl BypassRecruitment {
    pub fn is_yes(&self) -> bool {
        matches!(self, BypassRecruitment::Yes)
    }

    pub fn is_no(&self) -> bool {
        matches!(self, BypassRecruitment::No)
    }
}

/// Operative gender, parsed from `gender = male|female` or `female = yes|no`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperativeGender {
    Male,
    Female,
}

/// Raw unhandled script item preserved for body retention.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnhandledScriptItem {
    pub key: Option<String>,
    pub raw_value: String,
}

/// Owned, ordered script data retained independently of the parsed field views.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreservedScriptItem {
    pub key: Option<String>,
    pub op: pdx::Op,
    pub value: PreservedScriptValue,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreservedScriptValue {
    Scalar(String),
    Block(Vec<PreservedScriptItem>),
}

fn preserve_script(script: &Script) -> Vec<PreservedScriptItem> {
    script
        .items
        .iter()
        .map(|item| PreservedScriptItem {
            key: item.key.clone(),
            op: item.op,
            value: match &item.value {
                ScriptValue::Scalar(value) | ScriptValue::OriginalScalar(value) => PreservedScriptValue::Scalar(value.clone()),
                ScriptValue::Block(block) => PreservedScriptValue::Block(preserve_script(block)),
            },
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Candidate Specification
// ---------------------------------------------------------------------------

/// High-fidelity representation of an operative candidate as specified in
/// `create_operative_leader = { ... }`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperativeCandidateSpec {
    /// Complete input body, including duplicate fields, operators and unknown blocks.
    pub raw_items: Vec<PreservedScriptItem>,
    /// Operative name (e.g. `"Nancy Wake"`, `"GER_nikolaus_ritter"`).
    pub name: FieldValue<String>,
    /// Portrait GFX identifier (e.g. `"GFX_portrait_nancy_wake"`).
    pub gfx: FieldValue<String>,
    /// Portrait tag override (e.g. `"FROM.OWNER"`).
    pub portrait_tag_override: FieldValue<String>,
    /// Raw trait identifiers (e.g. `["operative_escape_artist"]`).
    pub traits: FieldValue<Vec<String>>,
    /// Nationality tokens (e.g. `["ENG", "GER"]`).
    pub nationalities: FieldValue<Vec<String>>,
    /// Operative gender parsed from `gender` or `female`.
    pub gender: FieldValue<OperativeGender>,
    /// Whether operative is available to spy master (`available_to_spy_master = yes|no`).
    pub available_to_spy_master: FieldValue<bool>,
    /// Bypass recruitment specification.
    pub bypass_recruitment: BypassRecruitment,
    /// Unrecognised or auxiliary body items preserved without data loss.
    pub unhandled_items: Vec<UnhandledScriptItem>,
    /// Originating script source info (file, event id, or focus id).
    pub source: Option<String>,
    /// Diagnostics and warnings generated during specification parsing.
    pub diagnostics: Vec<String>,
}

impl Default for OperativeCandidateSpec {
    fn default() -> Self {
        Self {
            raw_items: Vec::new(),
            name: FieldValue::Missing,
            gfx: FieldValue::Missing,
            portrait_tag_override: FieldValue::Missing,
            traits: FieldValue::Missing,
            nationalities: FieldValue::Missing,
            gender: FieldValue::Missing,
            available_to_spy_master: FieldValue::Missing,
            bypass_recruitment: BypassRecruitment::Missing,
            unhandled_items: Vec::new(),
            source: None,
            diagnostics: Vec::new(),
        }
    }
}

impl OperativeCandidateSpec {
    /// Parses an `OperativeCandidateSpec` from an owned `pdx::Script`.
    pub fn from_script(script: &Script, source: Option<&str>) -> Self {
        let mut spec =
            OperativeCandidateSpec { raw_items: preserve_script(script), source: source.map(str::to_owned), ..Default::default() };

        for item in &script.items {
            let key = match &item.key {
                Some(k) => k.as_str(),
                None => {
                    spec.diagnostics.push("anonymous item in create_operative_leader body".to_string());
                    spec.unhandled_items.push(UnhandledScriptItem { key: None, raw_value: format!("{:?}", item.value) });
                    continue;
                }
            };

            match key {
                "name" => {
                    spec.name = match &item.value {
                        ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => {
                            let trimmed = s.trim();
                            if trimmed.is_empty() { FieldValue::Empty } else { FieldValue::Present(trimmed.to_string()) }
                        }
                        ScriptValue::Block(_) => {
                            spec.diagnostics.push("name field cannot be a block".to_string());
                            FieldValue::Invalid("block unexpected for name".to_string())
                        }
                    };
                }
                "GFX" | "gfx" => {
                    spec.gfx = match &item.value {
                        ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => {
                            let trimmed = s.trim();
                            if trimmed.is_empty() { FieldValue::Empty } else { FieldValue::Present(trimmed.to_string()) }
                        }
                        ScriptValue::Block(_) => {
                            spec.diagnostics.push(format!("{} field cannot be a block", key));
                            FieldValue::Invalid(format!("block unexpected for {}", key))
                        }
                    };
                }
                "portrait_tag_override" => {
                    spec.portrait_tag_override = match &item.value {
                        ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => {
                            let trimmed = s.trim();
                            if trimmed.is_empty() { FieldValue::Empty } else { FieldValue::Present(trimmed.to_string()) }
                        }
                        ScriptValue::Block(_) => {
                            spec.diagnostics.push("portrait_tag_override field cannot be a block".to_string());
                            FieldValue::Invalid("block unexpected for portrait_tag_override".to_string())
                        }
                    };
                }
                "traits" => {
                    spec.traits = match &item.value {
                        ScriptValue::Block(b) => match extract_string_list(b) {
                            Ok(list) if list.is_empty() => FieldValue::Empty,
                            Ok(list) => FieldValue::Present(list),
                            Err(reason) => {
                                spec.diagnostics.push(format!("{key}: {reason}"));
                                FieldValue::Invalid(reason)
                            }
                        },
                        ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => {
                            let trimmed = s.trim();
                            if trimmed.is_empty() {
                                FieldValue::Empty
                            } else {
                                spec.diagnostics.push("traits field expected to be a block { ... }".to_string());
                                FieldValue::Invalid(format!("expected block for traits, got scalar '{}'", s))
                            }
                        }
                    };
                }
                "nationalities" => {
                    spec.nationalities = match &item.value {
                        ScriptValue::Block(b) => match extract_string_list(b) {
                            Ok(list) if list.is_empty() => FieldValue::Empty,
                            Ok(list) => FieldValue::Present(list),
                            Err(reason) => {
                                spec.diagnostics.push(format!("{key}: {reason}"));
                                FieldValue::Invalid(reason)
                            }
                        },
                        ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => {
                            let trimmed = s.trim();
                            if trimmed.is_empty() {
                                FieldValue::Empty
                            } else {
                                spec.diagnostics.push("nationalities field expected to be a block { ... }".to_string());
                                FieldValue::Invalid(format!("expected block for nationalities, got scalar '{}'", s))
                            }
                        }
                    };
                }
                "gender" => {
                    spec.gender = match &item.value {
                        ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => {
                            let lower = s.trim().to_ascii_lowercase();
                            if lower.is_empty() {
                                FieldValue::Empty
                            } else if lower == "male" {
                                FieldValue::Present(OperativeGender::Male)
                            } else if lower == "female" {
                                FieldValue::Present(OperativeGender::Female)
                            } else {
                                spec.diagnostics.push(format!("unknown gender scalar '{}'", s));
                                FieldValue::Invalid(s.clone())
                            }
                        }
                        ScriptValue::Block(_) => {
                            spec.diagnostics.push("gender field cannot be a block".to_string());
                            FieldValue::Invalid("block unexpected for gender".to_string())
                        }
                    };
                }
                "female" => {
                    let parsed = match &item.value {
                        ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => {
                            let lower = s.trim().to_ascii_lowercase();
                            if lower.is_empty() {
                                FieldValue::Empty
                            } else if lower == "yes" {
                                FieldValue::Present(OperativeGender::Female)
                            } else if lower == "no" {
                                FieldValue::Present(OperativeGender::Male)
                            } else {
                                spec.diagnostics.push(format!("unknown female boolean scalar '{}'", s));
                                FieldValue::Invalid(s.clone())
                            }
                        }
                        ScriptValue::Block(_) => {
                            spec.diagnostics.push("female field cannot be a block".to_string());
                            FieldValue::Invalid("block unexpected for female".to_string())
                        }
                    };
                    if spec.gender.is_missing() {
                        spec.gender = parsed;
                    } else if let (FieldValue::Present(g1), FieldValue::Present(g2)) = (&spec.gender, &parsed)
                        && g1 != g2
                    {
                        spec.diagnostics.push(format!("conflicting gender definitions: {:?} vs {:?}", g1, g2));
                    }
                }
                "available_to_spy_master" => {
                    spec.available_to_spy_master = match &item.value {
                        ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => {
                            let lower = s.trim().to_ascii_lowercase();
                            if lower.is_empty() {
                                FieldValue::Empty
                            } else if lower == "yes" {
                                FieldValue::Present(true)
                            } else if lower == "no" {
                                FieldValue::Present(false)
                            } else {
                                spec.diagnostics.push(format!("unknown available_to_spy_master scalar '{}'", s));
                                FieldValue::Invalid(s.clone())
                            }
                        }
                        ScriptValue::Block(_) => {
                            spec.diagnostics.push("available_to_spy_master field cannot be a block".to_string());
                            FieldValue::Invalid("block unexpected for available_to_spy_master".to_string())
                        }
                    };
                }
                "bypass_recruitment" => {
                    spec.bypass_recruitment = match &item.value {
                        ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => {
                            let lower = s.trim().to_ascii_lowercase();
                            if lower == "yes" {
                                BypassRecruitment::Yes
                            } else if lower == "no" {
                                BypassRecruitment::No
                            } else {
                                spec.diagnostics.push(format!("unknown bypass_recruitment value '{}'", s));
                                BypassRecruitment::Unknown(s.clone())
                            }
                        }
                        ScriptValue::Block(_) => {
                            spec.diagnostics.push("bypass_recruitment field cannot be a block".to_string());
                            BypassRecruitment::Unknown("{block}".to_string())
                        }
                    };
                }
                _ => {
                    spec.diagnostics.push(format!("unhandled key '{}' in create_operative_leader", key));
                    let raw_val = match &item.value {
                        ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => s.clone(),
                        ScriptValue::Block(_) => "{...}".to_string(),
                    };
                    spec.unhandled_items.push(UnhandledScriptItem { key: Some(key.to_string()), raw_value: raw_val });
                }
            }
        }

        spec
    }

    /// Convenience helper to parse directly from a borrowed `pdx::Block`.
    pub fn from_block(block: &Block, source: Option<&str>) -> Self {
        let script = Script::from_block(block, &std::collections::HashMap::new());
        Self::from_script(&script, source)
    }
}

fn extract_string_list(script: &Script) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for item in &script.items {
        if item.key.is_some() || item.op != pdx::Op::None {
            return Err("list must contain bare scalar identifiers".into());
        }
        match &item.value {
            ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) if !s.trim().is_empty() => out.push(s.clone()),
            _ => return Err("list contains an empty identifier or nested block".into()),
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Candidate Representation in Pool
// ---------------------------------------------------------------------------

/// An operative candidate stored within a country's recruitment pool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperativeCandidate {
    /// Monotonically increasing candidate ID.
    pub id: CandidateId,
    /// Country ID owning this recruitment pool entry.
    pub country: u16,
    /// Complete parsed candidate specification.
    pub spec: OperativeCandidateSpec,
}

// ---------------------------------------------------------------------------
// Contexts & Plans
// ---------------------------------------------------------------------------

/// External context provided by the caller (sim / World / GUI) for candidate validation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CandidateValidationContext {
    /// Upper limit of country IDs (valid range is `0..max_countries`).
    pub max_countries: Option<u16>,
    /// Known valid operative trait IDs.
    pub valid_traits: Option<BTreeSet<String>>,
}

/// External context provided by the caller (Agency / World) to evaluate recruitment availability.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecruitmentContext {
    /// Whether the intelligence agency exists and has finished creation (`agency.created == true`).
    pub agency_created: bool,
    /// Operative slot capacity (base slot + upgrade bonuses).
    pub slot_capacity: u8,
    /// Currently occupied operative slots (indices in `0..=u8::MAX`).
    pub occupied_slots: BTreeSet<u8>,
    /// Number of recruitment waiting days (vanilla `NOperatives.AGENCY_OPERATIVE_RECRUITMENT_TIME` = 30).
    pub recruitment_days: u16,
}

/// An immutable recruitment plan produced by `preview_recruit`, `take_for_recruit`,
/// or `plan_immediate_recruit`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecruitmentPlan {
    /// Candidate ID (for pool recruitments) or zero/unassigned (for immediate recruitments).
    pub candidate_id: CandidateId,
    /// Target country ID.
    pub country: u16,
    /// Complete candidate specification.
    pub spec: OperativeCandidateSpec,
    /// Allocated operative slot.
    pub slot: u8,
    /// Remaining waiting days until operative becomes ready (`recruitment_days` or `0`).
    pub days_left: u16,
    /// Whether operative is immediately ready (`true` if `days_left == 0`).
    pub ready: bool,
}

// ---------------------------------------------------------------------------
// Error Types
// ---------------------------------------------------------------------------

/// Errors when inserting a candidate into the recruitment pool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CandidateInsertionError {
    /// Candidate has `bypass_recruitment = yes`; it must be recruited directly, not pooled.
    BypassYesNotAllowedInPool,
    /// `bypass_recruitment` field is missing; cannot automatically determine pooling behavior.
    BypassMissing,
    /// `bypass_recruitment` has an unrecognised value.
    BypassUnknown(String),
    /// Country ID is out of range for the configured country count.
    CountryOutOfRange { country: u16, limit: u16 },
    /// Candidate ID generator sequence overflowed `u64::MAX`.
    IdOverflow,
}

impl fmt::Display for CandidateInsertionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BypassYesNotAllowedInPool => write!(f, "bypass_recruitment=yes candidates must not be placed in recruitment pool"),
            Self::BypassMissing => write!(f, "bypass_recruitment field is missing from candidate specification"),
            Self::BypassUnknown(v) => write!(f, "bypass_recruitment has unknown value '{}'", v),
            Self::CountryOutOfRange { country, limit } => write!(f, "country {} exceeds limit {}", country, limit),
            Self::IdOverflow => write!(f, "candidate ID sequence overflowed"),
        }
    }
}

impl std::error::Error for CandidateInsertionError {}

/// Errors when evaluating or executing standard candidate recruitment from the pool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecruitmentError {
    /// Country intelligence agency is not yet created.
    AgencyNotCreated,
    /// Candidate ID not found in this country's recruitment pool.
    CandidateNotFound(CandidateId),
    /// No free operative slots available in this agency.
    NoAvailableSlot { capacity: u8, occupied_count: usize },
}

impl fmt::Display for RecruitmentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AgencyNotCreated => write!(f, "intelligence agency is not created"),
            Self::CandidateNotFound(id) => write!(f, "candidate {} not found in recruitment pool", id),
            Self::NoAvailableSlot { capacity, occupied_count } => {
                write!(f, "no available operative slot (capacity: {}, occupied: {})", capacity, occupied_count)
            }
        }
    }
}

impl std::error::Error for RecruitmentError {}

/// Errors when planning an immediate recruitment (`bypass_recruitment = yes`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImmediateRecruitError {
    /// Intelligence agency is not created.
    AgencyNotCreated,
    /// Candidate spec does not specify `bypass_recruitment = yes`.
    BypassNotYes,
    /// Candidate spec has unknown bypass value.
    UnknownBypass(String),
    /// No free operative slots available.
    NoAvailableSlot { capacity: u8, occupied_count: usize },
}

impl fmt::Display for ImmediateRecruitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AgencyNotCreated => write!(f, "intelligence agency is not created"),
            Self::BypassNotYes => write!(f, "candidate does not specify bypass_recruitment = yes"),
            Self::UnknownBypass(s) => write!(f, "bypass_recruitment has unknown value '{}'", s),
            Self::NoAvailableSlot { capacity, occupied_count } => {
                write!(f, "no available operative slot (capacity: {}, occupied: {})", capacity, occupied_count)
            }
        }
    }
}

impl std::error::Error for ImmediateRecruitError {}

/// Errors when restoring pool state from a snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RestoreError {
    ReservedCandidateId,
    /// Duplicate candidate ID discovered in snapshot.
    DuplicateCandidateId(CandidateId),
    /// Country index out of range for the configured limit.
    CountryOutOfRange {
        country: u16,
        limit: u16,
    },
    /// Entry country and candidate country mismatch.
    CountryMismatch {
        entry_country: u16,
        candidate_country: u16,
    },
    /// `candidate.id >= next_candidate_id` indicates rolled-back or corrupted ID generator.
    NextIdRollback {
        candidate_id: CandidateId,
        next_id: u64,
    },
    /// `next_candidate_id` overflowed or is `u64::MAX`.
    NextIdOverflow,
}

impl fmt::Display for RestoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReservedCandidateId => write!(f, "candidate ID zero is reserved for immediate recruitment"),
            Self::DuplicateCandidateId(id) => write!(f, "duplicate candidate ID {} in snapshot", id),
            Self::CountryOutOfRange { country, limit } => write!(f, "country {} exceeds limit {}", country, limit),
            Self::CountryMismatch { entry_country, candidate_country } => {
                write!(f, "country mismatch: entry={} candidate={}", entry_country, candidate_country)
            }
            Self::NextIdRollback { candidate_id, next_id } => {
                write!(f, "candidate {} >= next_id {}, generator rolled back", candidate_id, next_id)
            }
            Self::NextIdOverflow => write!(f, "next_candidate_id overflowed"),
        }
    }
}

impl std::error::Error for RestoreError {}

// ---------------------------------------------------------------------------
// Snapshot Representation
// ---------------------------------------------------------------------------

/// Snapshot entry representing an operative candidate in a country pool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotEntry {
    pub country: u16,
    pub candidate: OperativeCandidate,
}

/// An ordered snapshot of the operative recruitment pool for testing round-trip persistence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoolSnapshot {
    pub next_candidate_id: u64,
    pub entries: Vec<SnapshotEntry>,
}

// ---------------------------------------------------------------------------
// Recruitment Pool Core
// ---------------------------------------------------------------------------

/// Country-partitioned operative recruitment candidate pool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperativeRecruitmentPool {
    /// Monotonically increasing candidate ID generator.
    next_id: u64,
    /// Candidates partitioned by country: Country ID -> CandidateId -> OperativeCandidate.
    by_country: BTreeMap<u16, BTreeMap<CandidateId, OperativeCandidate>>,
}

impl Default for OperativeRecruitmentPool {
    fn default() -> Self {
        Self { next_id: 1, by_country: BTreeMap::new() }
    }
}

impl OperativeRecruitmentPool {
    /// Creates a new empty recruitment pool.
    pub fn new() -> Self {
        Self::default()
    }

    /// Next candidate ID that will be assigned.
    pub fn next_candidate_id(&self) -> CandidateId {
        CandidateId(self.next_id)
    }

    /// Inserts an operative candidate into a country's recruitment pool.
    ///
    /// Validates `bypass_recruitment == BypassRecruitment::No`. Candidates with `bypass=yes`
    /// or unknown/missing bypass are rejected and do not enter the pool.
    /// Deduplication by name is NOT performed; two identical specs receive distinct candidate IDs.
    pub fn insert_candidate(
        &mut self,
        country: u16,
        mut spec: OperativeCandidateSpec,
        vctx: Option<&CandidateValidationContext>,
    ) -> Result<CandidateId, CandidateInsertionError> {
        // Validate bypass_recruitment requirement
        match &spec.bypass_recruitment {
            BypassRecruitment::Yes => return Err(CandidateInsertionError::BypassYesNotAllowedInPool),
            BypassRecruitment::Missing => return Err(CandidateInsertionError::BypassMissing),
            BypassRecruitment::Unknown(s) => return Err(CandidateInsertionError::BypassUnknown(s.clone())),
            BypassRecruitment::No => {}
        }

        // Validate country limit if provided
        if let Some(ctx) = vctx {
            if let Some(limit) = ctx.max_countries
                && country >= limit
            {
                return Err(CandidateInsertionError::CountryOutOfRange { country, limit });
            }

            // Unknown traits are recorded as diagnostics without guessing effects or rejecting
            if let Some(valid_traits) = &ctx.valid_traits
                && let FieldValue::Present(traits) = &spec.traits
            {
                for t in traits {
                    if !valid_traits.contains(t) {
                        spec.diagnostics.push(format!("unrecognised trait identifier: {}", t));
                    }
                }
            }
        }

        if self.next_id == u64::MAX {
            return Err(CandidateInsertionError::IdOverflow);
        }

        let id = CandidateId(self.next_id);
        self.next_id += 1;

        let candidate = OperativeCandidate { id, country, spec };
        self.by_country.entry(country).or_default().insert(id, candidate);

        Ok(id)
    }

    /// Lists all candidates currently available for a given country in deterministic ID order.
    pub fn list_candidates(&self, country: u16) -> Vec<&OperativeCandidate> {
        self.by_country.get(&country).map(|m| m.values().collect()).unwrap_or_default()
    }

    /// Gets a specific candidate in a country's pool by ID.
    pub fn get_candidate(&self, country: u16, id: CandidateId) -> Option<&OperativeCandidate> {
        self.by_country.get(&country).and_then(|m| m.get(&id))
    }

    /// Returns the number of candidates in a specific country's pool.
    pub fn candidate_count(&self, country: u16) -> usize {
        self.by_country.get(&country).map(|m| m.len()).unwrap_or(0)
    }

    /// Returns the total number of candidates across all countries.
    #[cfg(test)]
    pub fn total_candidate_count(&self) -> usize {
        self.by_country.values().map(|m| m.len()).sum()
    }

    /// Previews recruiting a candidate without modifying the pool.
    ///
    /// Validates agency creation, candidate presence, and free operative slots.
    pub fn preview_recruit(&self, country: u16, id: CandidateId, ctx: &RecruitmentContext) -> Result<RecruitmentPlan, RecruitmentError> {
        if !ctx.agency_created {
            return Err(RecruitmentError::AgencyNotCreated);
        }

        let cand = self.get_candidate(country, id).ok_or(RecruitmentError::CandidateNotFound(id))?;

        let slot = (0..ctx.slot_capacity)
            .find(|s| !ctx.occupied_slots.contains(s))
            .ok_or(RecruitmentError::NoAvailableSlot { capacity: ctx.slot_capacity, occupied_count: ctx.occupied_slots.len() })?;

        Ok(RecruitmentPlan {
            candidate_id: id,
            country,
            spec: cand.spec.clone(),
            slot,
            days_left: ctx.recruitment_days,
            ready: ctx.recruitment_days == 0,
        })
    }

    /// Recruits a candidate from the pool, removing them upon success.
    ///
    /// If any check fails (e.g. no agency, candidate not found, no slot), the pool remains
    /// completely untouched.
    pub fn take_for_recruit(
        &mut self,
        country: u16,
        id: CandidateId,
        ctx: &RecruitmentContext,
    ) -> Result<RecruitmentPlan, RecruitmentError> {
        // Pre-validate through preview (zero mutations)
        let plan = self.preview_recruit(country, id, ctx)?;

        // Only on confirmed success remove from pool
        if let Some(country_map) = self.by_country.get_mut(&country) {
            country_map.remove(&id);
            // An emptied country partition is dropped, so an equal candidate set
            // always has an equal map shape (snapshot/restore round trips compare
            // pool state directly).
            if country_map.is_empty() {
                self.by_country.remove(&country);
            }
        }

        Ok(plan)
    }

    /// Plans an immediate recruitment for a script with `bypass_recruitment = yes`.
    ///
    /// This bypasses the recruitment pool, but still validates agency existence and allocates
    /// an available slot from the context.
    pub fn plan_immediate_recruit(
        spec: &OperativeCandidateSpec,
        country: u16,
        ctx: &RecruitmentContext,
    ) -> Result<RecruitmentPlan, ImmediateRecruitError> {
        if !ctx.agency_created {
            return Err(ImmediateRecruitError::AgencyNotCreated);
        }

        match &spec.bypass_recruitment {
            BypassRecruitment::Yes => {}
            BypassRecruitment::Unknown(s) => return Err(ImmediateRecruitError::UnknownBypass(s.clone())),
            _ => return Err(ImmediateRecruitError::BypassNotYes),
        }

        let slot = (0..ctx.slot_capacity)
            .find(|s| !ctx.occupied_slots.contains(s))
            .ok_or(ImmediateRecruitError::NoAvailableSlot { capacity: ctx.slot_capacity, occupied_count: ctx.occupied_slots.len() })?;

        Ok(RecruitmentPlan { candidate_id: CandidateId(0), country, spec: spec.clone(), slot, days_left: 0, ready: true })
    }

    /// Takes an ordered snapshot of all candidates across all countries.
    pub fn snapshot(&self) -> PoolSnapshot {
        let mut entries = Vec::new();
        for (&country, candidates) in &self.by_country {
            for cand in candidates.values() {
                entries.push(SnapshotEntry { country, candidate: cand.clone() });
            }
        }
        PoolSnapshot { next_candidate_id: self.next_id, entries }
    }

    /// Restores recruitment pool state from an ordered snapshot.
    ///
    /// Validates candidate ID uniqueness, country ranges, and monotonic ID generator consistency.
    /// Restore is atomic: if any validation fails, no partial loading occurs.
    pub fn restore(snapshot: PoolSnapshot, max_countries: Option<u16>) -> Result<Self, RestoreError> {
        if snapshot.next_candidate_id == 0 {
            return Err(RestoreError::ReservedCandidateId);
        }
        if snapshot.next_candidate_id == u64::MAX {
            return Err(RestoreError::NextIdOverflow);
        }

        let mut seen_ids = BTreeSet::new();
        let mut by_country: BTreeMap<u16, BTreeMap<CandidateId, OperativeCandidate>> = BTreeMap::new();

        for entry in snapshot.entries {
            if entry.candidate.id.0 == 0 {
                return Err(RestoreError::ReservedCandidateId);
            }
            if entry.candidate.country != entry.country {
                return Err(RestoreError::CountryMismatch { entry_country: entry.country, candidate_country: entry.candidate.country });
            }

            if let Some(limit) = max_countries
                && entry.country >= limit
            {
                return Err(RestoreError::CountryOutOfRange { country: entry.country, limit });
            }

            if !seen_ids.insert(entry.candidate.id) {
                return Err(RestoreError::DuplicateCandidateId(entry.candidate.id));
            }

            if entry.candidate.id.0 >= snapshot.next_candidate_id {
                return Err(RestoreError::NextIdRollback { candidate_id: entry.candidate.id, next_id: snapshot.next_candidate_id });
            }

            by_country.entry(entry.country).or_default().insert(entry.candidate.id, entry.candidate);
        }

        Ok(Self { next_id: snapshot.next_candidate_id, by_country })
    }
}

// ---------------------------------------------------------------------------
// Real Data Scanner Utility
// ---------------------------------------------------------------------------

/// Recursively scans a `pdx::Block` for all `create_operative_leader = { ... }` subblocks.
pub fn find_create_operative_leader_blocks<'a>(block: &'a Block<'a>, out: &mut Vec<&'a Block<'a>>) {
    for item in &block.items {
        if item.key == Some("create_operative_leader")
            && let Some(child) = item.value.as_block()
        {
            out.push(child);
        }
        if let Some(child) = item.value.as_block() {
            find_create_operative_leader_blocks(child, out);
        }
    }
}
