//! Candidate resolution layer for targeted-decision targets.
//!
//! Converts the static [`TargetDescription`] produced by
//! `targeted_decision_data::describe_targets` into concrete [`TargetId`]
//! candidates, using lookup tables supplied by the caller
//! ([`CandidateContext`]). The layer is a pure middle layer:
//!
//! - no file I/O, no `World` dependency, no trigger evaluation;
//! - it only interprets what the loader already classified, preserving the
//!   loader's Unknown and Conflict verdicts instead of re-classifying raw
//!   strings;
//! - a partially resolved description keeps its resolved candidates and is
//!   reported as [`ResolutionStatus::Partial`], never silently dropped;
//! - an empty but valid source (empty named array, empty state universe)
//!   resolves to [`ResolutionStatus::Complete`] with zero candidates, which
//!   is different from unknown;
//! - `TargetId::State` always carries the vanilla state id (as parsed from
//!   `history/states`), never a `World` state index; mapping ids to World
//!   indices is the integrator's job.
//!
//! `target_trigger` / `target_root_trigger` are not evaluated here. Every
//! resolution carries `requires_runtime_validation`; even a complete,
//! static candidate list never implies that a decision is available in the
//! simulation.

use aoww_data::targeted_decision_data::{TargetCandidate, TargetDescription, TargetKind};
use std::collections::{BTreeMap, BTreeSet};

pub use aoww_types::TargetId;

/// Explicitly typed contents of a named array provided by the caller.
/// The variant is the array's element type; there is no string-typed array.
/// A provided but empty array keeps its type with an empty set, which
/// resolves to `Complete` with zero candidates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NamedArrayIds {
    Country(BTreeSet<u16>),
    State(BTreeSet<u32>),
}

/// Caller-provided lookup tables for candidate resolution. All lookups are
/// exact (BTreeMap/BTreeSet) so results are reproducible regardless of the
/// order in which the caller inserted entries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CandidateContext {
    /// Country tag → vanilla country id. Exact, case-sensitive tag match;
    /// arbitrary three-letter strings are not accepted as countries.
    pub country_ids: BTreeMap<String, u16>,
    /// Valid vanilla state ids (e.g. parsed from `history/states`).
    pub valid_state_ids: BTreeSet<u32>,
    /// Candidate universe used by unfiltered `StateScope` descriptions.
    pub state_candidates: BTreeSet<u32>,
    /// Explicit candidate sets for filtered `StateScope` descriptions,
    /// keyed by the exact filter name. Filters without an entry stay
    /// Unknown; the universe is never returned as if a filter had run.
    pub state_filter_candidates: BTreeMap<String, BTreeSet<u32>>,
    /// Resolved named arrays keyed by the exact `target_array` string
    /// (including any `SCOPE.` prefix; this layer never splits it).
    pub named_arrays: BTreeMap<String, NamedArrayIds>,
}

pub use aoww_types::outcomes::ResolutionStatus;

/// One explanation about a single token or about the source as a whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolutionDiagnostic {
    /// The offending token, when the diagnostic is about one token.
    pub token: Option<String>,
    pub message: String,
}

/// Result of resolving one target description.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateResolution {
    /// Determined candidates, deduplicated and ordered by id.
    pub candidates: BTreeSet<TargetId>,
    pub status: ResolutionStatus,
    /// Tokens that could not be turned into candidates: dynamic scopes
    /// reported by the loader plus literal tags with no table entry.
    pub unresolved: Vec<String>,
    /// Explanations for failures and preserved loader verdicts.
    pub diagnostics: Vec<ResolutionDiagnostic>,
    /// True when the loader recorded `target_trigger` /
    /// `target_root_trigger`, i.e. the candidate list is a pool whose final
    /// selection needs runtime scope evaluation. This layer never claims
    /// that a decision is available.
    pub requires_runtime_validation: bool,
}

/// Resolves the candidates of one static target description.
///
/// `desc` should come from `TargetedDecisionRecord::describe_targets`;
/// neither `desc` nor `ctx` is modified.
pub fn resolve_candidates(desc: &TargetDescription, ctx: &CandidateContext) -> CandidateResolution {
    let mut out = CandidateResolution {
        candidates: BTreeSet::new(),
        status: ResolutionStatus::Unknown,
        unresolved: desc.unresolved.clone(),
        diagnostics: Vec::new(),
        requires_runtime_validation: desc.dynamic_trigger_requires_runtime_scope,
    };
    match &desc.candidate {
        TargetCandidate::LiteralCountryTags { tags, .. } => {
            let mut resolved = 0usize;
            let mut failed = 0usize;
            for tag in tags {
                match ctx.country_ids.get(tag.as_str()) {
                    Some(id) => {
                        out.candidates.insert(TargetId::Country(*id));
                        resolved += 1;
                    }
                    None => {
                        failed += 1;
                        out.unresolved.push(tag.clone());
                        out.diagnostics
                            .push(ResolutionDiagnostic { token: Some(tag.clone()), message: format!("unknown country tag '{tag}'") });
                    }
                }
            }
            out.status = status_for(resolved, failed, desc.unresolved.len());
        }
        TargetCandidate::LiteralStateIds { state_ids, .. } => {
            let mut resolved = 0usize;
            let mut failed = 0usize;
            for state_id in state_ids {
                if ctx.valid_state_ids.contains(state_id) {
                    out.candidates.insert(TargetId::State(*state_id));
                    resolved += 1;
                } else {
                    failed += 1;
                    out.diagnostics.push(ResolutionDiagnostic {
                        token: Some(state_id.to_string()),
                        message: format!("state id {state_id} is not in the valid state id set"),
                    });
                }
            }
            out.status = status_for(resolved, failed, desc.unresolved.len());
        }
        TargetCandidate::NamedArray { name, target_kind } => match ctx.named_arrays.get(name.as_str()) {
            None => {
                out.diagnostics.push(ResolutionDiagnostic {
                    token: Some(name.clone()),
                    message: format!(
                        "named array '{name}' not provided by caller; \
                             its type is not guessed from the name"
                    ),
                });
            }
            Some(NamedArrayIds::Country(ids)) => {
                if *target_kind == TargetKind::State {
                    out.diagnostics.push(ResolutionDiagnostic {
                        token: Some(name.clone()),
                        message: format!(
                            "named array '{name}' provides Country ids but \
                                 the decision targets states; array rejected, \
                                 no coercion"
                        ),
                    });
                } else {
                    for id in ids {
                        out.candidates.insert(TargetId::Country(*id));
                    }
                    out.status = ResolutionStatus::Complete;
                }
            }
            Some(NamedArrayIds::State(ids)) => {
                if *target_kind == TargetKind::Country {
                    out.diagnostics.push(ResolutionDiagnostic {
                        token: Some(name.clone()),
                        message: format!(
                            "named array '{name}' provides State ids but \
                                 the decision targets countries; array rejected, \
                                 no coercion"
                        ),
                    });
                } else {
                    for id in ids {
                        out.candidates.insert(TargetId::State(*id));
                    }
                    out.status = ResolutionStatus::Complete;
                }
            }
        },
        TargetCandidate::StateScope { filter } => match filter {
            None => {
                for id in &ctx.state_candidates {
                    out.candidates.insert(TargetId::State(*id));
                }
                out.status = ResolutionStatus::Complete;
            }
            Some(filter) => match ctx.state_filter_candidates.get(filter.as_str()) {
                Some(ids) => {
                    for id in ids {
                        out.candidates.insert(TargetId::State(*id));
                    }
                    out.status = ResolutionStatus::Complete;
                }
                None => {
                    out.diagnostics.push(ResolutionDiagnostic {
                        token: Some(filter.clone()),
                        message: format!(
                            "no explicit candidate set for state filter \
                             '{filter}'; refusing to return all states"
                        ),
                    });
                }
            },
        },
        TargetCandidate::DynamicOrUnknown { reason, .. } => {
            out.diagnostics.push(ResolutionDiagnostic { token: None, message: reason.clone() });
        }
        TargetCandidate::Conflict { sources, diagnostics } => {
            out.status = ResolutionStatus::Conflict;
            out.diagnostics
                .push(ResolutionDiagnostic { token: None, message: format!("conflicting target sources: {}", sources.join(", ")) });
            for message in diagnostics {
                out.diagnostics.push(ResolutionDiagnostic { token: None, message: message.clone() });
            }
        }
    }
    // Caller-resolved arrays/filters must not erase unresolved source tokens.
    if out.status == ResolutionStatus::Complete && !out.unresolved.is_empty() {
        out.status = if out.candidates.is_empty() { ResolutionStatus::Unknown } else { ResolutionStatus::Partial };
    }
    out
}

/// Completeness from per-token outcome. `pre_unresolved` counts the dynamic
/// tokens the loader kept on the description itself: nothing failed but
/// tokens remain unresolved, so the result is Partial. An empty source with
/// no failures is Complete with zero candidates; when nothing at all
/// resolved, the status is Unknown with the failures in `diagnostics`.
fn status_for(resolved: usize, failed: usize, pre_unresolved: usize) -> ResolutionStatus {
    if failed == 0 && pre_unresolved == 0 {
        ResolutionStatus::Complete
    } else if resolved == 0 {
        ResolutionStatus::Unknown
    } else {
        ResolutionStatus::Partial
    }
}

#[cfg(test)]
#[path = "targeted_decision_candidates_codex_completeness_tests.rs"]
mod codex_completeness_tests;
