//! Execution backend for targeted decisions: eligibility preview,
//! launch plans and target-retaining active decisions, between the static
//! loader (`targeted_decision_data`), the candidate layer
//! (`targeted_decision_candidates`) and the simulated `World`.
//!
//! This module owns the shared preview types and read-only
//! [`TargetedRuntimeView`] adapter. World execution uses the authoritative
//! retained state/signed-timer book in `sim::targeted_runtime_state` and the
//! native callback ordering in `sim::targeted_runtime_step`. The historical
//! executor double below is test-only; its date-based model is not evidence
//! for native World lifecycle behavior. Script interpretation remains in World.
//!
//! Scope contract (vanilla, per the local `Decision modding` wiki copy):
//! - `target_root_trigger` and `allowed` see only ROOT (the actor country);
//!   `target_root_trigger` is checked before `target_trigger`.
//! - `target_trigger`, `visible`, `available` and `custom_cost_trigger` run
//!   with the default scope = ROOT (actor country) and FROM = the candidate
//!   target (a country for country targets, a state for state targets).
//! - The same FROM scope applies to `complete_effect`, `remove_effect`,
//!   `cancel_effect` and `timeout_effect`, whenever they run.
//!
//! Verdicts are three-valued. A condition the adapter cannot decide is
//! unknown and never counts as a pass: unknown gates produce
//! [`TargetedVerdict::Unknown`] and refuse a launch. Candidate completeness
//! says nothing about eligibility, and a [`ResolutionStatus::Partial`] pool
//! keeps its known candidates without ever claiming the list is complete.

use crate::targeted_decision_candidates::{CandidateContext, CandidateResolution, ResolutionStatus, TargetId, resolve_candidates};
use aoww_data::targeted_decision_data::{DecisionCost, DecisionDays, TargetDescription, TargetedDecisionData, TargetedDecisionRecord};
use aoww_script::{Script, ScriptValue};
use aoww_types::CountryId;

/// A script scope for one side of a targeted decision: the actor or target.
/// Country ids are the engine's country indexes; states are internal
/// indexes, converted from the vanilla `TargetId::State` ids through
/// [`TargetedRuntimeView::state_index`] before any script sees them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetScope {
    Country(u16),
    State(usize),
}

/// Read side of the runtime adapter. Implemented by `World` (integration)
/// and by test doubles. All lookups are the engine's own semantics.
pub trait TargetedRuntimeView {
    /// Whether the country index exists and the country is alive. Used for
    /// the actor and, for country targets, for the target too.
    fn country_valid(&self, country: CountryId) -> bool;
    /// Current day (days since 1936.1.1), for timers and cooldowns.
    fn day(&self) -> u32;
    /// Vanilla state id → internal state index, or `None` when the id is not
    /// a state of this game. Never a guess from the id's numeric value.
    fn state_index(&self, vanilla_id: u32) -> Option<usize>;
    /// Internal state index → vanilla state id (for diagnostics and saving).
    fn state_vanilla_id(&self, index: usize) -> Option<u32>;
    /// Fills the candidate lookup tables for `actor`. Dynamic sources are
    /// actor-dependent (`ROOT.core_states`, ownership filters): entries the
    /// adapter cannot provide must be left out, never filled with an empty
    /// set — an empty set would fake a complete, empty candidate pool.
    fn fill_candidate_context(&self, actor: u16, ctx: &mut CandidateContext);
    /// Fills only the tables this description can read. The default retains
    /// the complete context for existing adapters; selection must preserve
    /// unresolved sources, diagnostics and exact filter/array names.
    fn fill_candidate_context_for(&self, actor: u16, _description: &TargetDescription, ctx: &mut CandidateContext) {
        self.fill_candidate_context(actor, ctx);
    }
    /// Three-valued trigger evaluation, default scope = ROOT = `actor`
    /// country, no FROM. For `allowed` and `target_root_trigger`.
    fn trigger_actor_scope(&self, script: &Script, actor: u16) -> Option<bool>;
    /// Three-valued trigger evaluation, default scope = ROOT = `actor`
    /// country, FROM = `target`. For `target_trigger`, `visible`,
    /// `available`, `custom_cost_trigger`.
    fn trigger_target_scope(&self, script: &Script, actor: u16, target: TargetScope) -> Option<bool>;
    /// A country-scope number (variable name) in the actor's context:
    /// `None` when unknown. Unknown is never coerced to zero.
    fn country_number_value(&self, value: &ScriptValue, actor: u16) -> Option<f64>;
    /// A country-scope number from a script block (dynamic cost or day
    /// blocks). `None` when the block cannot be resolved to one number.
    fn country_number_script(&self, script: &Script, actor: u16) -> Option<f64>;
    /// Whether the (actor, decision, target) instance is currently active.
    /// Each target is its own instance of a targeted decision.
    fn has_active_targeted(&self, actor: u16, category: &str, decision: &str, target: TargetId) -> bool;
    /// Whether the fire-only-once instance (actor, decision, target) was
    /// already taken. `None` when the record is unavailable; unknown never
    /// counts as "not taken".
    fn fire_only_once_taken(&self, actor: u16, category: &str, decision: &str, target: TargetId) -> Option<bool>;
    /// The day the decision may be launched again, or `None` when it is not
    /// on cooldown. `Some(end)` with `end > day()` means blocked.
    fn cooldown_end(&self, actor: u16, category: &str, decision: &str) -> Option<u32>;
    /// Per-target cooldown; old adapters retain their legacy shared cooldown.
    fn target_cooldown_end(&self, actor: u16, category: &str, decision: &str, _target: TargetId) -> Option<u32> {
        self.cooldown_end(actor, category, decision)
    }
    /// Whether the actor can pay `cost` right now. `None` when unknown.
    fn can_pay(&self, actor: u16, cost: i32) -> Option<bool>;
}

/// Write side of the adapter: the state changes of a successful launch or
/// finished active decision. Only called after every check has passed.
#[cfg(any(test, feature = "test-support"))]
pub trait TargetedRuntimeExecutor: TargetedRuntimeView {
    /// Deducts the cost. The adapter owns the treasury; failures must be
    /// prevented by [`TargetedRuntimeView::can_pay`], not handled here.
    fn pay(&mut self, actor: u16, cost: i32);
    /// Records the instance as taken, for `fire_only_once`.
    fn record_taken_once(&mut self, actor: u16, category: &str, decision: &str, target: TargetId);
    /// Adds an active targeted decision (with its retained target).
    fn add_active_targeted(&mut self, record: ActiveTargetedDecision);
    /// Starts a cooldown ending at `end_day` (absolute day).
    fn start_cooldown(&mut self, actor: u16, category: &str, decision: &str, end_day: u32);
    fn start_target_cooldown(&mut self, actor: u16, category: &str, decision: &str, _target: TargetId, end_day: u32) {
        self.start_cooldown(actor, category, decision, end_day);
    }
    /// Removes the active instance (the timer stops here).
    fn remove_active_targeted(&mut self, actor: u16, category: &str, decision: &str, target: TargetId);
    /// Runs one of the decision's effect scripts: default scope = ROOT =
    /// actor country, FROM = `target`. Effect evaluation is the engine's.
    fn run_targeted_effect(&mut self, script: &Script, actor: u16, target: TargetScope);
}

/// One active targeted decision with its retained target. This is the
/// persistent record: vanilla ids only, no indexes that a later load could
/// reinterpret.
pub use aoww_world::state::targeted_decision_runtime::ActiveTargetedDecision;

pub use aoww_types::outcomes::{TargetedDuration, TargetedGate, TargetedIssue, TargetedVerdict};

/// Per-target preview row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetedPreviewEntry {
    pub target: TargetId,
    pub verdict: TargetedVerdict,
    /// All reasons, definitive failures and unknowns alike.
    pub issues: Vec<TargetedIssue>,
    /// `visible` per target (FROM checked alongside ROOT). `None` = unknown.
    pub visible: Option<bool>,
    /// `available` per target. `None` = unknown.
    pub available: Option<bool>,
    /// `target_trigger` per target. `None` = unknown.
    pub target_trigger: Option<bool>,
}

impl TargetedPreviewEntry {
    /// True when the entry is launchable as far as this preview can tell.
    /// A launch re-validates everything; this is only the preview.
    pub fn is_allowed(&self) -> bool {
        self.verdict == TargetedVerdict::Allowed
    }
}

pub use aoww_types::outcomes::ResolvedCost;

/// The whole preview for one decision and actor.
#[derive(Clone, Debug)]
pub struct TargetedPreview {
    pub category_id: String,
    pub decision_id: String,
    pub actor: u16,
    /// The candidate pool from the candidate layer, reused as-is: its
    /// status, unresolved tokens and diagnostics are the pool's truth.
    /// `Complete` says the candidate list is whole — it never says any
    /// target is eligible.
    pub pool: CandidateResolution,
    pub cost: ResolvedCost,
    /// Decision: `days_remove`; mission: `days_mission_timeout`.
    pub duration: TargetedDuration,
    /// Decision: `days_re_enable` (0 when absent). Mission: 0.
    pub cooldown_days: Option<u32>,
    /// Root-level issues (actor gates, numbers, pool), shared by all rows.
    pub root_issues: Vec<TargetedIssue>,
    /// One row per resolved candidate, ordered by id.
    pub entries: Vec<TargetedPreviewEntry>,
    pub mission: bool,
}

impl TargetedPreview {
    /// The rows that may be launched, in id order. A Partial pool keeps its
    /// known candidates here without claiming the list is complete.
    #[cfg(any(test, feature = "test-support"))]
    pub fn allowed_targets(&self) -> Vec<TargetId> {
        self.entries.iter().filter(|e| e.is_allowed()).map(|e| e.target).collect()
    }
}

/// Lookup failures of the preview entry point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TargetedLookupError {
    /// The (category, decision) pair is not in the loaded data.
    UnknownDecision,
    /// The actor does not exist or is not alive.
    InvalidActor,
}

impl std::fmt::Display for TargetedLookupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TargetedLookupError::UnknownDecision => write!(f, "decision not found in targeted data"),
            TargetedLookupError::InvalidActor => write!(f, "actor country does not exist or is not alive"),
        }
    }
}

impl std::error::Error for TargetedLookupError {}

/// Preflight refusals leave the world unchanged. `CommittedUnknown` instead
/// reports a paid/applied prefix whose remaining input could not be resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TargetedLaunchError {
    UnknownDecision,
    InvalidActor,
    /// The requested target does not map to a game object (e.g. a state id
    /// that is not in this game).
    InvalidTarget,
    /// The target is not among the resolved candidates.
    TargetNotInCandidates,
    /// Re-validation failed: definitive reasons.
    Rejected(Vec<TargetedIssue>),
    /// Re-validation failed: unknowns (unknown never counts as a pass).
    Unknown(Vec<TargetedIssue>),
    /// A callback/selection prefix already committed; never advertise rollback.
    CommittedUnknown(String),
}

impl std::fmt::Display for TargetedLaunchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TargetedLaunchError::CommittedUnknown(reason) => {
                write!(f, "targeted selection committed but its remaining input is unresolved: {reason}")
            }
            TargetedLaunchError::UnknownDecision => write!(f, "decision not found in targeted data"),
            TargetedLaunchError::InvalidActor => write!(f, "actor country does not exist or is not alive"),
            TargetedLaunchError::InvalidTarget => write!(f, "target does not name a country or state of this game"),
            TargetedLaunchError::TargetNotInCandidates => write!(f, "target is not among the resolved candidates"),
            TargetedLaunchError::Rejected(issues) => {
                write!(f, "launch rejected:")?;
                for i in issues {
                    write!(f, " {i};")?;
                }
                Ok(())
            }
            TargetedLaunchError::Unknown(issues) => {
                write!(f, "launch unknown:")?;
                for i in issues {
                    write!(f, " {i};")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for TargetedLaunchError {}

/// What was (or would be) launched: actor, ids, target, cost and time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetedLaunchPlan {
    pub actor: u16,
    pub category_id: String,
    pub decision_id: String,
    pub target: TargetId,
    /// The target in script scopes: the state already converted to the
    /// internal index (country ids are their own index domain).
    pub target_scope: TargetScope,
    pub cost: i32,
    pub duration: TargetedDuration,
    pub cooldown_days: u32,
    pub mission: bool,
    /// Day of the launch; `end_day` is `day + days` (`u32::MAX` permanent).
    pub day: u32,
    pub end_day: u32,
}

/// How an active instance ends. Cancel wins over remove when both fall due
/// on the same day — the daily tick's ordering, kept by the caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetedFinishKind {
    /// Mission completion (selectable missions) — `complete_effect`.
    Complete,
    /// Cancelled — `cancel_effect`.
    Cancel,
    /// Removed early or when its timer ends — `remove_effect`.
    Remove,
    /// Mission timed out uncompleted — `timeout_effect`.
    Timeout,
}

/// Why an active instance could not be finished.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TargetedFinishError {
    UnknownDecision,
    InvalidActor,
    /// No such active instance (wrong target, or already finished).
    NotActive,
    /// A non-mission decision cannot be "completed": its complete_effect
    /// ran at launch. Only missions are completed after the fact.
    NotCompletable,
}

impl std::fmt::Display for TargetedFinishError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TargetedFinishError::UnknownDecision => write!(f, "decision not found in targeted data"),
            TargetedFinishError::InvalidActor => write!(f, "actor country does not exist or is not alive"),
            TargetedFinishError::NotActive => write!(f, "no active targeted decision for this target"),
            TargetedFinishError::NotCompletable => write!(f, "non-mission decisions complete at launch; nothing to complete"),
        }
    }
}

impl std::error::Error for TargetedFinishError {}

// ----------------------------------------------------------------------
// Numbers
// ----------------------------------------------------------------------

/// `DecisionCost` for one actor: static points, or the current value of a
/// variable/block. Negative costs clamp to 0 (engine parity); a value the
/// adapter cannot resolve stays unknown and blocks the launch.
fn resolve_cost(view: &dyn TargetedRuntimeView, record: &TargetedDecisionRecord, actor: u16) -> ResolvedCost {
    match &record.cost {
        DecisionCost::None => ResolvedCost::None,
        DecisionCost::Points(p) => ResolvedCost::Points((*p).max(0)),
        DecisionCost::Variable(name) => resolve_number(view, &ScriptValue::Scalar(name.clone()), actor)
            .map(|v| ResolvedCost::Points(clamp_non_negative(v)))
            .unwrap_or(ResolvedCost::Unknown),
        DecisionCost::Script(script) => resolve_number(view, &ScriptValue::Block(script.clone()), actor)
            .map(|v| ResolvedCost::Points(clamp_non_negative(v)))
            .unwrap_or(ResolvedCost::Unknown),
    }
}

/// `DecisionDays` for one actor. `None` is a real zero (the field is
/// absent), `-1` a permanent timer, negatives clamp to zero (engine parity:
/// `decision_numbers` clamps cooldowns the same way).
fn resolve_days(view: &dyn TargetedRuntimeView, days: &DecisionDays, actor: u16) -> Option<TargetedDuration> {
    match days {
        DecisionDays::None => Some(TargetedDuration::Immediate),
        DecisionDays::Infinite => Some(TargetedDuration::Permanent),
        DecisionDays::Days(d) => Some(days_duration(*d)),
        DecisionDays::Variable(name) => resolve_number(view, &ScriptValue::Scalar(name.clone()), actor).map(days_from_value),
        DecisionDays::Script(script) => resolve_number(view, &ScriptValue::Block(script.clone()), actor).map(days_from_value),
    }
}

fn days_from_value(v: f64) -> TargetedDuration {
    if v == -1.0 { TargetedDuration::Permanent } else { days_duration(aoww_types::cast::f64_to_u32(v.max(0.0))) }
}

fn days_duration(d: u32) -> TargetedDuration {
    if d == 0 { TargetedDuration::Immediate } else { TargetedDuration::Days(d) }
}

/// `days_re_enable` for one actor, in plain days: `None` (absent) is 0,
/// variables resolve through the adapter, negatives clamp to 0 — the
/// engine's `decision_numbers` reads cooldowns exactly that way, so `-1`
/// is not a permanent cooldown here. `None` result = unknown.
fn resolve_cooldown_days(view: &dyn TargetedRuntimeView, record: &TargetedDecisionRecord, actor: u16) -> Option<u32> {
    let days = &record.days_re_enable;
    Some(match days {
        DecisionDays::None => 0,
        DecisionDays::Days(d) => *d,
        DecisionDays::Infinite => 0,
        DecisionDays::Variable(name) => {
            aoww_types::cast::f64_to_u32(resolve_number(view, &ScriptValue::Scalar(name.clone()), actor)?.max(0.0))
        }
        DecisionDays::Script(script) => {
            aoww_types::cast::f64_to_u32(resolve_number(view, &ScriptValue::Block(script.clone()), actor)?.max(0.0))
        }
    })
}

fn clamp_non_negative(v: f64) -> i32 {
    aoww_types::cast::f64_to_i32(v.max(0.0))
}

/// Evaluates a script value as a country number through the adapter.
/// Non-finite results are unknown, not zero.
fn resolve_number(view: &dyn TargetedRuntimeView, value: &ScriptValue, actor: u16) -> Option<f64> {
    let n = match value {
        ScriptValue::Scalar(_) | ScriptValue::OriginalScalar(_) => view.country_number_value(value, actor)?,
        ScriptValue::Block(b) => view.country_number_script(b, actor)?,
    };
    n.is_finite().then_some(n)
}

// ----------------------------------------------------------------------
// Preview
// ----------------------------------------------------------------------

/// Builds the eligibility preview of one targeted decision for `actor`:
/// candidate resolution, root gates, per-target gates, cost and duration.
/// Pure: the adapter is only read.
pub fn preview_targeted_decision(
    view: &dyn TargetedRuntimeView,
    data: &TargetedDecisionData,
    actor: u16,
    category: &str,
    decision: &str,
) -> Result<TargetedPreview, TargetedLookupError> {
    if !view.country_valid(CountryId(actor)) {
        return Err(TargetedLookupError::InvalidActor);
    }
    let record = data.find_record(category, decision).ok_or(TargetedLookupError::UnknownDecision)?;

    let description = record.describe_targets();
    let mut ctx = CandidateContext::default();
    view.fill_candidate_context_for(actor, &description, &mut ctx);
    let pool = resolve_candidates(&description, &ctx);

    let cost = resolve_cost(view, record, actor);
    let duration_days = if record.is_mission() {
        resolve_days(view, &record.days_mission_timeout, actor)
    } else {
        resolve_days(view, &record.days_remove, actor)
    };
    let duration = match duration_days {
        // A mission is always active for at least a day so it can complete or time out
        // (`World::activate_mission` keeps the same floor); a 0 timeout is not "done at once".
        Some(TargetedDuration::Immediate) if record.is_mission() => TargetedDuration::Days(1),
        Some(d) => d,
        None => TargetedDuration::Unknown,
    };
    // Missions have no re-enable. For decisions, negative re-enable days
    // clamp to zero like the engine's `decision_numbers` (`-1` there is not
    // a permanent cooldown); only `days_remove = -1` is a permanent timer.
    let cooldown_days = if record.is_mission() { Some(0) } else { resolve_cooldown_days(view, record, actor) };

    let mut root_issues = Vec::new();
    // Actor gates. `allowed` is a start-time/reload gate but re-checked here
    // so a preview never offers a decision its own data forbids. A missing
    // gate is a pass; an explicit false or an unknown is reported.
    check_actor_gate(view, record.allowed.as_ref(), actor, TargetedGate::Allowed, &mut root_issues);
    check_actor_gate(view, record.target_root_trigger.as_ref(), actor, TargetedGate::TargetRootTrigger, &mut root_issues);
    match cost {
        ResolvedCost::Unknown => root_issues.push(TargetedIssue::CostUnknown),
        ResolvedCost::Points(p) if p > 0 => match view.can_pay(actor, p) {
            Some(false) => root_issues.push(TargetedIssue::InsufficientPower),
            None => root_issues.push(TargetedIssue::PowerUnknown),
            Some(true) => {}
        },
        _ => {}
    }
    if duration == TargetedDuration::Unknown {
        root_issues.push(TargetedIssue::DurationUnknown);
    }
    if cooldown_days.is_none() {
        root_issues.push(TargetedIssue::CooldownUnknown);
    }
    // Duplicate/cooldown/fire-only-once are per target, checked per entry.

    let mut entries = Vec::new();
    for &target in &pool.candidates {
        let mut issues = root_issues.clone();
        // The target must map to a game object; an unmappable pool candidate
        // (an adapter whose tables and index disagree) is definitively out.
        let valid = match target {
            TargetId::Country(c) => view.country_valid(CountryId(c)),
            TargetId::State(_) => true,
        };
        let Some(scope) = target_scope_of(view, target).filter(|_| valid) else {
            issues.push(TargetedIssue::InvalidTarget);
            entries.push(TargetedPreviewEntry {
                target,
                verdict: verdict_of(&issues),
                issues,
                visible: None,
                available: None,
                target_trigger: None,
            });
            continue;
        };
        let target_gate = |script: Option<&Script>, gate: TargetedGate, issues: &mut Vec<TargetedIssue>| -> Option<bool> {
            match script {
                None => Some(true),
                Some(s) => match view.trigger_target_scope(s, actor, scope) {
                    Some(true) => Some(true),
                    Some(false) => {
                        issues.push(TargetedIssue::GateFailed(gate));
                        Some(false)
                    }
                    None => {
                        issues.push(TargetedIssue::GateUnknown(gate));
                        None
                    }
                },
            }
        };
        let target_trigger = target_gate(record.target_trigger.as_ref(), TargetedGate::TargetTrigger, &mut issues);
        let visible = target_gate(record.visible.as_ref(), TargetedGate::Visible, &mut issues);
        let available = target_gate(record.available.as_ref(), TargetedGate::Available, &mut issues);
        target_gate(record.custom_cost_trigger.as_ref(), TargetedGate::CustomCostTrigger, &mut issues);

        if view.has_active_targeted(actor, category, decision, target) {
            issues.push(TargetedIssue::AlreadyActive);
        }
        if record.fire_only_once {
            match view.fire_only_once_taken(actor, category, decision, target) {
                Some(true) => issues.push(TargetedIssue::FireOnlyOnceTaken),
                None => issues.push(TargetedIssue::TakenUnknown),
                Some(false) => {}
            }
        }
        if let Some(end) = view.target_cooldown_end(actor, category, decision, target)
            && end > view.day()
        {
            issues.push(TargetedIssue::CooldownActive { end_day: end });
        }

        let verdict = verdict_of(&issues);
        entries.push(TargetedPreviewEntry { target, verdict, issues, visible, available, target_trigger });
    }

    if pool.status != ResolutionStatus::Complete {
        root_issues.push(TargetedIssue::PoolIncomplete {
            status: pool.status,
            message: pool.diagnostics.first().map(|d| d.message.clone()).unwrap_or_else(|| "candidate pool is not complete".to_string()),
        });
    }

    Ok(TargetedPreview {
        category_id: record.category_id.clone(),
        decision_id: record.decision_id.clone(),
        actor,
        pool,
        cost,
        duration,
        cooldown_days,
        root_issues,
        entries,
        mission: record.is_mission(),
    })
}

fn check_actor_gate(
    view: &dyn TargetedRuntimeView,
    script: Option<&Script>,
    actor: u16,
    gate: TargetedGate,
    issues: &mut Vec<TargetedIssue>,
) {
    match script {
        None => {}
        Some(s) => match view.trigger_actor_scope(s, actor) {
            Some(true) => {}
            Some(false) => issues.push(TargetedIssue::GateFailed(gate)),
            None => issues.push(TargetedIssue::GateUnknown(gate)),
        },
    }
}

/// Definitive failures win over unknowns; only an all-clear is Allowed.
fn verdict_of(issues: &[TargetedIssue]) -> TargetedVerdict {
    if issues.iter().any(TargetedIssue::is_definitive) {
        TargetedVerdict::Rejected
    } else if issues.is_empty() {
        TargetedVerdict::Allowed
    } else {
        TargetedVerdict::Unknown
    }
}

/// Converts a [`TargetId`] into the script scope. Country ids are used as
/// they are; states go through the adapter's vanilla-id → index mapping.
/// `None` when the target names no object of this adapter.
fn target_scope_of(view: &dyn TargetedRuntimeView, target: TargetId) -> Option<TargetScope> {
    match target {
        TargetId::Country(c) => Some(TargetScope::Country(c)),
        TargetId::State(id) => view.state_index(id).map(TargetScope::State),
    }
}

// ----------------------------------------------------------------------
// Launch
// ----------------------------------------------------------------------

/// Validates and launches a targeted decision in one atomic step.
///
/// Everything is re-validated here against the live adapter: a preview made
/// earlier is never an input, so a change after a preview cannot slip a
/// launch through. On any refusal the world is untouched — no cost, no
/// active decision, no effect. On success the order mirrors the engine's
/// `take_decision`: pay, record, start the timer (or cooldown), then run
/// `complete_effect` with the target retained as FROM.
#[cfg(any(test, feature = "test-support"))]
pub fn execute_targeted_launch(
    exec: &mut dyn TargetedRuntimeExecutor,
    data: &TargetedDecisionData,
    actor: u16,
    category: &str,
    decision: &str,
    target: TargetId,
) -> Result<TargetedLaunchPlan, TargetedLaunchError> {
    if !exec.country_valid(CountryId(actor)) {
        return Err(TargetedLaunchError::InvalidActor);
    }
    let record = data.find_record(category, decision).ok_or(TargetedLaunchError::UnknownDecision)?;

    // The target must name a real game object before anything else.
    let target_scope = match target {
        TargetId::Country(c) => {
            if !exec.country_valid(CountryId(c)) {
                return Err(TargetedLaunchError::InvalidTarget);
            }
            TargetScope::Country(c)
        }
        TargetId::State(id) => {
            let Some(index) = exec.state_index(id) else {
                return Err(TargetedLaunchError::InvalidTarget);
            };
            TargetScope::State(index)
        }
    };

    // Fresh candidates and eligibility: the launch's own validation.
    let preview = preview_targeted_decision(exec, data, actor, category, decision).map_err(|e| match e {
        TargetedLookupError::UnknownDecision => TargetedLaunchError::UnknownDecision,
        TargetedLookupError::InvalidActor => TargetedLaunchError::InvalidActor,
    })?;
    if !preview.pool.candidates.contains(&target) {
        return Err(TargetedLaunchError::TargetNotInCandidates);
    }
    let Some(entry) = preview.entries.iter().find(|e| e.target == target) else {
        return Err(TargetedLaunchError::TargetNotInCandidates);
    };
    match entry.verdict {
        TargetedVerdict::Allowed => {}
        TargetedVerdict::Rejected => return Err(TargetedLaunchError::Rejected(entry.issues.clone())),
        TargetedVerdict::Unknown => return Err(TargetedLaunchError::Unknown(entry.issues.clone())),
    }

    // Numbers: unknown never becomes zero, but no cost is genuinely free.
    // Affordability was part of the fresh preview (InsufficientPower /
    // PowerUnknown would have failed the verdict above).
    let cost = match preview.cost {
        ResolvedCost::Points(p) => p,
        ResolvedCost::None => 0,
        ResolvedCost::Unknown => return Err(TargetedLaunchError::Unknown(vec![TargetedIssue::CostUnknown])),
    };
    let duration = preview.duration;
    let cooldown_days = preview.cooldown_days.unwrap_or(0);
    if duration == TargetedDuration::Unknown {
        return Err(TargetedLaunchError::Unknown(vec![TargetedIssue::DurationUnknown]));
    }
    let day = exec.day();
    let end_day = match duration {
        TargetedDuration::Days(d) => day.saturating_add(d),
        TargetedDuration::Permanent => u32::MAX,
        TargetedDuration::Immediate => day,
        TargetedDuration::Unknown => unreachable!("checked above"),
    };

    // All checks passed: the state changes, in the engine's order.
    exec.pay(actor, cost);
    exec.record_taken_once(actor, category, decision, target);
    let mission = record.is_mission();
    // An immediate decision is done at once: no active period, a cooldown
    // instead (the engine's take_decision does the same).
    if duration != TargetedDuration::Immediate {
        exec.add_active_targeted(ActiveTargetedDecision {
            category_id: category.to_string(),
            decision_id: decision.to_string(),
            target,
            started_day: day,
            end_day,
            mission,
        });
    }
    if duration == TargetedDuration::Immediate && cooldown_days > 0 {
        exec.start_target_cooldown(actor, category, decision, target, day.saturating_add(cooldown_days));
    }
    // Missions earn their completion effect only when successfully completed.
    // Ordinary decisions apply it when taken, before their active period ends.
    if !mission && let Some(effect) = record.complete_effect.as_ref() {
        exec.run_targeted_effect(effect, actor, target_scope);
    }

    Ok(TargetedLaunchPlan {
        actor,
        category_id: category.to_string(),
        decision_id: decision.to_string(),
        target,
        target_scope,
        cost,
        duration,
        cooldown_days,
        mission,
        day,
        end_day,
    })
}

// ----------------------------------------------------------------------
// Finishing: completion, cancellation, removal, timeout
// ----------------------------------------------------------------------

/// Finishes an active instance, running its end effect with the retained
/// target as FROM. The target stays bound to the very end — cancel, remove
/// and timeout effects see the same FROM the launch's complete effect saw.
///
/// The cooldown starts at the adapter's current day (engine v107 rule).
/// This is an internal lifecycle executor: callers must check cancellation,
/// expiry and completion eligibility before choosing the finish kind.
#[cfg(any(test, feature = "test-support"))]
pub fn finish_active_targeted(
    exec: &mut dyn TargetedRuntimeExecutor,
    data: &TargetedDecisionData,
    actor: u16,
    category: &str,
    decision: &str,
    target: TargetId,
    kind: TargetedFinishKind,
) -> Result<(), TargetedFinishError> {
    if !exec.country_valid(CountryId(actor)) {
        return Err(TargetedFinishError::InvalidActor);
    }
    let record = data.find_record(category, decision).ok_or(TargetedFinishError::UnknownDecision)?;
    if !exec.has_active_targeted(actor, category, decision, target) {
        return Err(TargetedFinishError::NotActive);
    }
    if kind == TargetedFinishKind::Complete && !record.is_mission() {
        return Err(TargetedFinishError::NotCompletable);
    }

    // A state target that no longer maps to a state still ends: the record is removed and the
    // cooldown starts, but no end effect runs without a FROM to bind.
    let scope = target_scope_of(exec, target);
    exec.remove_active_targeted(actor, category, decision, target);

    // Cooldown from the actual end day, matching the lifecycle rules. Missions have no
    // re-enable, as the preview reports.
    let cooldown_days = if record.is_mission() { 0 } else { resolve_cooldown_days(exec, record, actor).unwrap_or(0) };
    if cooldown_days > 0 {
        exec.start_target_cooldown(actor, category, decision, target, exec.day().saturating_add(cooldown_days));
    }

    let effect = match kind {
        TargetedFinishKind::Complete => record.complete_effect.as_ref(),
        TargetedFinishKind::Cancel => record.cancel_effect.as_ref(),
        TargetedFinishKind::Remove => record.remove_effect.as_ref(),
        TargetedFinishKind::Timeout => record.timeout_effect.as_ref(),
    };
    if let (Some(effect), Some(scope)) = (effect, scope) {
        exec.run_targeted_effect(effect, actor, scope);
    }
    Ok(())
}

// ----------------------------------------------------------------------
// Candidate helpers for integrators
// ----------------------------------------------------------------------

/// Builds a [`CandidateContext`] from the engine's static tables: country
/// tags, every valid vanilla state id, and a state universe. Filters and
/// named arrays must come from the world state (they are dynamic); this
/// helper only covers the static part.
#[cfg(any(test, feature = "test-support"))]
pub fn static_candidate_context(
    country_ids: impl IntoIterator<Item = (String, u16)>,
    valid_state_ids: impl IntoIterator<Item = u32>,
) -> CandidateContext {
    let mut ctx = CandidateContext::default();
    for (tag, id) in country_ids {
        ctx.country_ids.insert(tag, id);
    }
    ctx.valid_state_ids = valid_state_ids.into_iter().collect();
    // The unfiltered state universe is every valid state; ownership filters
    // (`any_owned_state`, …) belong to the adapter, not here.
    ctx.state_candidates = ctx.valid_state_ids.clone();
    ctx
}

/// The vanilla meaning of a `state_target` filter name, for the adapter:
/// which pre-filter to apply before `target_trigger`. Unknown names return
/// `None` and must stay Unknown — never the whole universe.
pub enum StateFilter {
    /// Every state (`state_target = yes` / `any`).
    Any,
    /// States owned by the actor (`any_owned_state`).
    OwnedByActor,
    /// States controlled by the actor (`any_controlled_state`).
    ControlledByActor,
    /// States of one continent (`europe`, `africa`, …).
    Continent(u16),
}

/// Resolves a filter name to its vanilla meaning. Continent ids follow the
/// engine's `continent_id` numbering (1 europe … 7 middle_east).
pub fn parse_state_filter(name: &str) -> Option<StateFilter> {
    match name.to_ascii_lowercase().as_str() {
        "yes" | "any" => Some(StateFilter::Any),
        "any_owned_state" => Some(StateFilter::OwnedByActor),
        "any_controlled_state" => Some(StateFilter::ControlledByActor),
        "europe" => Some(StateFilter::Continent(1)),
        "north_america" => Some(StateFilter::Continent(2)),
        "south_america" => Some(StateFilter::Continent(3)),
        "australia" | "oceania" => Some(StateFilter::Continent(4)),
        "africa" => Some(StateFilter::Continent(5)),
        "asia" => Some(StateFilter::Continent(6)),
        "middle_east" => Some(StateFilter::Continent(7)),
        _ => None,
    }
}

#[cfg(test)]
#[path = "targeted_decision_runtime_tests.rs"]
mod tests;
