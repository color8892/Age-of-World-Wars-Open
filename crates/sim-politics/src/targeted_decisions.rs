//! Targeted decisions in the world (`common/decisions` items with `targets`, `target_array`,
//! `state_target` or `target_trigger`): the runtime adapter (`targeted_decision_runtime`) over
//! `World`, the player's launch and manual mission completion, and the saved instances of the
//! daily lifecycle (docs/country.md#targeted-lifecycle-rule). See `docs/country.md#targeted-decisions`.
pub use aoww_world::state::targeted_decisions::TargetedUse;

use super::{Arc, Bin, NONE, PoliticsHost, Static, TargetedMissionError, World};
use crate::targeted_decision_candidates::{CandidateContext, NamedArrayIds, TargetId};
use crate::targeted_decision_runtime::{
    ResolvedCost, StateFilter, TargetScope, TargetedDuration, TargetedGate, TargetedIssue, TargetedLaunchError, TargetedLaunchPlan,
    TargetedLookupError, TargetedPreview, TargetedPreviewEntry, TargetedRuntimeView, TargetedVerdict, parse_state_filter,
    preview_targeted_decision,
};
use crate::targeted_runtime_state::{
    TargetedRuntimeInstance, cooldown_end_day, materialize_targeted_instance, sync_all_targeted_projections, sync_targeted_projection,
    targeted_definition, targeted_runtime_failure, targeted_runtime_instance, targeted_timer_number,
};
use crate::targeted_runtime_step::{
    advance_targeted_runtime, select_targeted, targeted_available_at, targeted_cancel_due, targeted_gate, targeted_visible_at,
};
use aoww_data::targeted_decision_data::{DecisionCost, TargetCandidate, TargetDescription, TargetedDecisionRecord};
use aoww_script::{Script, ScriptValue};
use aoww_types::CountryId;
use aoww_world::{state_has_core, state_holder};
use std::cell::RefCell;

/// `World` as the runtime sees it for one actor.
pub struct TargetedAdapter<'w, 'h> {
    w: RefCell<&'w mut World>,
    host: &'h dyn PoliticsHost,
    rec_idx: Option<usize>,
    allowed_ptr: Option<*const Script>,
    precomputed_allowed: Option<Option<bool>>,
    root_trigger_ptr: Option<*const Script>,
    precomputed_root_trigger: Option<Option<bool>>,
}

impl<'w, 'h> TargetedAdapter<'w, 'h> {
    pub fn new(w: &'w mut World, host: &'h dyn PoliticsHost) -> Self {
        TargetedAdapter {
            w: RefCell::new(w),
            host,
            rec_idx: None,
            allowed_ptr: None,
            precomputed_allowed: None,
            root_trigger_ptr: None,
            precomputed_root_trigger: None,
        }
    }

    fn set_precomputed_actor_gates(
        &mut self,
        rec_idx: usize,
        allowed_ptr: Option<*const Script>,
        precomputed_allowed: Option<Option<bool>>,
        root_trigger_ptr: Option<*const Script>,
        precomputed_root_trigger: Option<Option<bool>>,
    ) {
        self.rec_idx = Some(rec_idx);
        self.allowed_ptr = allowed_ptr;
        self.precomputed_allowed = precomputed_allowed;
        self.root_trigger_ptr = root_trigger_ptr;
        self.precomputed_root_trigger = precomputed_root_trigger;
    }

    /// Candidate tables are ephemeral and read the live world for every preview.
    /// Preparing one source does not require the other countries/state filters.
    fn fill_candidate_context_matching(&self, actor: u16, source: Option<&TargetCandidate>, ctx: &mut CandidateContext) {
        let _profile = self.host.profile_scope("targeted.candidate_context");
        let w = self.w.borrow();
        let st = &w.st;
        if source.is_none_or(|source| matches!(source, TargetCandidate::LiteralCountryTags { .. })) {
            ctx.country_ids = st.tags.iter().enumerate().map(|(c, tag)| (tag.clone(), aoww_types::cast::to_u16(c))).collect();
        }
        if source.is_none_or(|source| matches!(source, TargetCandidate::LiteralStateIds { .. })) {
            ctx.valid_state_ids = st.states.iter().map(|s| s.id).collect();
        }
        if source.is_none_or(|source| matches!(source, TargetCandidate::StateScope { filter: None })) {
            ctx.state_candidates = if source.is_none() { ctx.valid_state_ids.clone() } else { st.states.iter().map(|s| s.id).collect() };
        }
        let states_where = |keep: &dyn Fn(usize) -> bool| -> std::collections::BTreeSet<u32> {
            (0..st.states.len()).filter(|&i| keep(i)).filter_map(|i| st.states.get(i).map(|s| s.id)).collect()
        };
        let needs_filter = |name: &str| {
            source.is_none_or(|source| matches!(source, TargetCandidate::StateScope { filter: Some(filter) } if filter == name))
        };
        if needs_filter("any_owned_state") {
            ctx.state_filter_candidates
                .insert("any_owned_state".into(), states_where(&|i| w.state_owner.get(i).is_some_and(|o| *o == actor)));
        }
        if needs_filter("any_controlled_state") {
            ctx.state_filter_candidates.insert("any_controlled_state".into(), states_where(&|i| state_holder(&w, i) == actor));
        }
        for name in ["europe", "north_america", "south_america", "australia", "oceania", "africa", "asia", "middle_east"] {
            if needs_filter(name)
                && let Some(StateFilter::Continent(id)) = parse_state_filter(name)
            {
                let continent =
                    |i: usize| st.states.get(i).and_then(|s| st.map.defs.get(s.capital as usize)).is_some_and(|d| d.continent == id);
                ctx.state_filter_candidates.insert(name.into(), states_where(&continent));
            }
        }
        if source.is_none_or(|source| matches!(source, TargetCandidate::NamedArray { name, .. } if name == "ROOT.core_states")) {
            ctx.named_arrays
                .insert("ROOT.core_states".into(), NamedArrayIds::State(states_where(&|i| state_has_core(&w, CountryId(actor), i))));
        }
    }
}

mod allowed_cache {
    use super::Arc;
    use super::Static;
    use std::cell::RefCell;

    struct TargetedAllowedCache {
        st: std::sync::Weak<Static>,
        n_countries: usize,
        n_categories: usize,
        n_records: usize,
        cat_allowed: Vec<u8>,
        rec_allowed: Vec<u8>,
    }

    thread_local! {
        static CACHE: RefCell<Option<TargetedAllowedCache>> = const { RefCell::new(None) };
    }

    fn encode(v: Option<bool>) -> u8 {
        match v {
            Some(false) => 1,
            Some(true) => 2,
            None => 3,
        }
    }

    fn decode(b: u8) -> Option<Option<bool>> {
        match b {
            1 => Some(Some(false)),
            2 => Some(Some(true)),
            3 => Some(None),
            _ => None,
        }
    }

    fn ensure_valid<'a>(slot: &'a mut Option<TargetedAllowedCache>, st: &Arc<Static>) -> &'a mut TargetedAllowedCache {
        let valid = slot.as_ref().is_some_and(|c| c.st.strong_count() > 0 && std::ptr::eq(c.st.as_ptr(), Arc::as_ptr(st)));
        if !valid {
            *slot = None;
        }
        slot.get_or_insert_with(|| TargetedAllowedCache {
            st: Arc::downgrade(st),
            n_countries: st.n_countries,
            n_categories: st.decision_data.categories.len(),
            n_records: st.targeted_decisions.records.len(),
            cat_allowed: vec![0; st.n_countries * st.decision_data.categories.len()],
            rec_allowed: vec![0; st.n_countries * st.targeted_decisions.records.len()],
        })
    }

    pub(super) fn get_cat(st: &Arc<Static>, actor: u16, cat_idx: usize) -> Option<Option<bool>> {
        CACHE.with(|cell| {
            let slot = cell.borrow();
            let cache = slot.as_ref()?;
            if cache.st.strong_count() == 0 || !std::ptr::eq(cache.st.as_ptr(), Arc::as_ptr(st)) {
                return None;
            }
            if (actor as usize) >= cache.n_countries || cat_idx >= cache.n_categories {
                return None;
            }
            cache.cat_allowed.get(actor as usize * cache.n_categories + cat_idx).copied().and_then(decode)
        })
    }

    pub(super) fn set_cat(st: &Arc<Static>, actor: u16, cat_idx: usize, val: Option<bool>) {
        CACHE.with(|cell| {
            let mut slot = cell.borrow_mut();
            let cache = ensure_valid(&mut slot, st);
            if (actor as usize) < cache.n_countries
                && cat_idx < cache.n_categories
                && let Some(entry) = cache.cat_allowed.get_mut(actor as usize * cache.n_categories + cat_idx)
            {
                *entry = encode(val);
            }
        });
    }

    pub(super) fn get_rec(st: &Arc<Static>, actor: u16, rec_idx: usize) -> Option<Option<bool>> {
        CACHE.with(|cell| {
            let slot = cell.borrow();
            let cache = slot.as_ref()?;
            if cache.st.strong_count() == 0 || !std::ptr::eq(cache.st.as_ptr(), Arc::as_ptr(st)) {
                return None;
            }
            if (actor as usize) >= cache.n_countries || rec_idx >= cache.n_records {
                return None;
            }
            cache.rec_allowed.get(actor as usize * cache.n_records + rec_idx).copied().and_then(decode)
        })
    }

    pub(super) fn set_rec(st: &Arc<Static>, actor: u16, rec_idx: usize, val: Option<bool>) {
        CACHE.with(|cell| {
            let mut slot = cell.borrow_mut();
            let cache = ensure_valid(&mut slot, st);
            if (actor as usize) < cache.n_countries
                && rec_idx < cache.n_records
                && let Some(entry) = cache.rec_allowed.get_mut(actor as usize * cache.n_records + rec_idx)
            {
                *entry = encode(val);
            }
        });
    }
}

/// `actor`'s active targeted decisions and missions as the decision panel shows them. A
/// selectable mission carries the result of its completion check.
pub fn targeted_rows(w: &mut World, host: &dyn PoliticsHost, actor: u16) -> Vec<aoww_types::TargetedRow> {
    sync_targeted_projection(w, CountryId(actor));
    let st = Arc::clone(&w.st);
    let active = w.statecraft.targeted.active.get(actor as usize).cloned().unwrap_or_default();
    active
        .into_iter()
        .map(|a| {
            let selectable =
                a.mission && st.targeted_decisions.find_record(&a.category_id, &a.decision_id).is_some_and(|r| r.selectable_mission);
            let completion = selectable.then(|| targeted_mission_eligibility(w, host, actor, &a.category_id, &a.decision_id, a.target));
            let days_left = targeted_runtime_instance(w, CountryId(actor), &a.category_id, &a.decision_id, a.target)
                .and_then(|row| row.timer.filter(|timer| *timer >= 0).map(aoww_types::cast::to_u32));
            aoww_types::TargetedRow {
                category: a.category_id,
                decision: a.decision_id,
                target_key: match a.target {
                    TargetId::Country(c) => st.tags.get(c as usize).cloned().unwrap_or_default(),
                    TargetId::State(id) => format!("STATE_{id}"),
                },
                target: a.target,
                days_left,
                mission: a.mission,
                completion,
            }
        })
        .collect()
}

/// The daily targeted decision update (docs/country.md#targeted-lifecycle-rule): every
/// instance advances one day in country order, then the per-day launch records of earlier
/// days are dropped. One call is one day; new games and loaded saves run the same update.
pub fn tick_targeted_decisions(w: &mut World, host: &dyn PoliticsHost) {
    advance_targeted_runtime(w, host);
    for list in &mut w.statecraft.targeted.uses {
        list.retain(|row| row.launched_day == w.day);
    }
}

/// The eligibility preview of one targeted decision for `actor`: every candidate target
/// with its verdict (see `preview_targeted_decision`).
pub fn targeted_preview(
    w: &mut World,
    host: &dyn PoliticsHost,
    actor: u16,
    category: &str,
    decision: &str,
) -> Result<TargetedPreview, TargetedLookupError> {
    let st = Arc::clone(&w.st);
    let mut preview = {
        let adapter = TargetedAdapter::new(w, host);
        preview_targeted_decision(&adapter, &st.targeted_decisions, actor, category, decision)?
    };
    let definition = targeted_definition(w, category, decision);
    let definition_ref = definition.as_ref().map(|(_, record)| record).map_err(Clone::clone);
    finish_targeted_preview(w, host, &st, actor, category, decision, None, &definition_ref, &mut preview);
    Ok(preview)
}

/// The take command: validate the candidate pool and the target's verdict, create the
/// instance if it is missing, charge the cost, then select it.
pub fn launch_targeted(
    w: &mut World,
    host: &dyn PoliticsHost,
    actor: u16,
    category: &str,
    decision: &str,
    target: TargetId,
) -> Result<TargetedLaunchPlan, TargetedLaunchError> {
    if actor as usize >= w.st.n_countries || w.alive.get(actor as usize) != Some(&true) {
        return Err(TargetedLaunchError::InvalidActor);
    }
    let scope = target_scope(w, target).ok_or(TargetedLaunchError::InvalidTarget)?;
    let (definition, record) = targeted_definition(w, category, decision)
        .map_err(|error| TargetedLaunchError::Unknown(vec![TargetedIssue::RuntimeUnknown(error)]))?;
    let preview = targeted_preview(w, host, actor, category, decision).map_err(|_| TargetedLaunchError::UnknownDecision)?;
    let entry = preview.entries.iter().find(|entry| entry.target == target).ok_or(TargetedLaunchError::TargetNotInCandidates)?;
    match entry.verdict {
        TargetedVerdict::Allowed => {}
        TargetedVerdict::Rejected => return Err(TargetedLaunchError::Rejected(entry.issues.clone())),
        TargetedVerdict::Unknown => return Err(TargetedLaunchError::Unknown(entry.issues.clone())),
    }
    let cost = match preview.cost {
        ResolvedCost::None => 0,
        ResolvedCost::Points(value) => value,
        ResolvedCost::Unknown => return Err(TargetedLaunchError::Unknown(vec![TargetedIssue::CostUnknown])),
    };
    materialize_targeted_instance(w, CountryId(actor), category, decision, target)
        .map_err(|error| TargetedLaunchError::Unknown(vec![TargetedIssue::RuntimeUnknown(error)]))?;
    if let Some(pp) = w.politics.political_power.get_mut(actor as usize) {
        *pp -= cost * 100;
    }
    if let Some(uses) = w.statecraft.targeted.uses.get_mut(actor as usize) {
        uses.retain(|row| !(row.category == category && row.decision == decision && row.target == target));
        uses.push(TargetedUse { category: category.into(), decision: decision.into(), target, launched_day: w.day, ready_day: w.day });
    }
    let timer = match select_targeted(w, host, CountryId(actor), definition, target, &record) {
        Ok(timer) => timer,
        Err(error) => {
            return Err(TargetedLaunchError::CommittedUnknown(targeted_runtime_failure(
                w,
                host,
                CountryId(actor),
                definition,
                target,
                error,
            )));
        }
    };
    Ok(TargetedLaunchPlan {
        actor,
        category_id: category.into(),
        decision_id: decision.into(),
        target,
        target_scope: scope,
        cost,
        duration: if timer < 0 { TargetedDuration::Permanent } else { TargetedDuration::Days(aoww_types::cast::to_u32(timer)) },
        cooldown_days: 0,
        mission: record.native_mission,
        day: w.day,
        end_day: if timer < 0 { u32::MAX } else { w.day.saturating_add(aoww_types::cast::to_u32(timer)) },
    })
}

pub fn targeted_mission_eligibility(
    w: &mut World,
    host: &dyn PoliticsHost,
    actor: u16,
    category: &str,
    decision: &str,
    target: TargetId,
) -> Result<(), TargetedMissionError> {
    let (_, record) = targeted_definition(w, category, decision).map_err(|_| TargetedMissionError::Unknown)?;
    if !record.native_timerful || !record.selectable_mission {
        return Err(TargetedMissionError::NotSelectable);
    }
    let row = targeted_runtime_instance(w, CountryId(actor), category, decision, target).ok_or(TargetedMissionError::NotActive)?;
    if row.unresolved.is_some() {
        return Err(TargetedMissionError::Unknown);
    }
    if row.state != TargetedRuntimeInstance::AVAILABLE {
        return Err(TargetedMissionError::NotActive);
    }
    let cancel = targeted_cancel_due(w, host, CountryId(actor), target, &record).map_err(|_| TargetedMissionError::Unknown)?;
    if cancel {
        return Err(TargetedMissionError::Cancelled);
    }
    let preview = targeted_preview(w, host, actor, category, decision).map_err(|_| TargetedMissionError::Unknown)?;
    match preview.entries.iter().find(|entry| entry.target == target).map(|entry| entry.verdict) {
        Some(TargetedVerdict::Allowed) => Ok(()),
        Some(TargetedVerdict::Rejected) => Err(TargetedMissionError::Unavailable),
        _ => Err(TargetedMissionError::Unknown),
    }
}

pub fn complete_targeted_mission(
    w: &mut World,
    host: &dyn PoliticsHost,
    actor: u16,
    category: &str,
    decision: &str,
    target: TargetId,
) -> Result<(), TargetedMissionError> {
    targeted_mission_eligibility(w, host, actor, category, decision, target)?;
    launch_targeted(w, host, actor, category, decision, target).map(|_| ()).map_err(|_| TargetedMissionError::Unknown)
}

/// Runs `f` with `FROM` bound to `target` (a country, a state or none), then restores it.
pub(crate) fn with_from<R>(w: &mut World, target: Option<TargetScope>, f: impl FnOnce(&mut World) -> R) -> R {
    let previous = (w.event_queue.script_from, w.event_queue.script_from_state);
    (w.event_queue.script_from, w.event_queue.script_from_state) = match target {
        Some(TargetScope::Country(c)) => (c, usize::MAX),
        Some(TargetScope::State(i)) => (NONE, i),
        None => (NONE, usize::MAX),
    };
    let r = f(w);
    (w.event_queue.script_from, w.event_queue.script_from_state) = previous;
    r
}

pub fn targeted_category_allowed_at(w: &mut World, host: &dyn PoliticsHost, actor: u16, cat_idx: usize) -> Option<bool> {
    targeted_category_allowed_at_ro(w, host, actor, cat_idx)
}

pub fn targeted_category_allowed_at_ro(w: &World, host: &dyn PoliticsHost, actor: u16, cat_idx: usize) -> Option<bool> {
    let st = &w.st;
    let Some(cat) = st.decision_data.categories.get(cat_idx) else { return Some(true) };
    let Some(script) = cat.allowed.as_ref() else { return Some(true) };
    if !host.cache_bypassed()
        && let Some(cached) = allowed_cache::get_cat(st, actor, cat_idx)
    {
        return cached;
    }
    let val = host.targeted_invocation_trigger(w, script, CountryId(actor), None);
    if !host.cache_bypassed() {
        allowed_cache::set_cat(st, actor, cat_idx, val);
    }
    val
}

pub fn targeted_record_allowed_at(w: &mut World, host: &dyn PoliticsHost, actor: u16, rec_idx: usize) -> Option<bool> {
    targeted_record_allowed_at_ro(w, host, actor, rec_idx)
}

pub fn targeted_record_allowed_at_ro(w: &World, host: &dyn PoliticsHost, actor: u16, rec_idx: usize) -> Option<bool> {
    let st = &w.st;
    let Some(rec) = st.targeted_decisions.records.get(rec_idx) else { return Some(true) };
    let Some(script) = rec.allowed.as_ref() else { return Some(true) };
    if !host.cache_bypassed()
        && let Some(cached) = allowed_cache::get_rec(st, actor, rec_idx)
    {
        return cached;
    }
    let val = host.targeted_invocation_trigger(w, script, CountryId(actor), None);
    if !host.cache_bypassed() {
        allowed_cache::set_rec(st, actor, rec_idx, val);
    }
    val
}

#[cfg(any(test, feature = "test-support"))]
pub fn targeted_category_open(w: &mut World, host: &dyn PoliticsHost, actor: u16, category: &str) -> Option<bool> {
    let cat_idx = w.st.decision_data.categories.iter().position(|c| c.id == category).unwrap_or(usize::MAX);
    targeted_category_open_at_ro(w, host, actor, cat_idx)
}

pub(crate) fn targeted_category_open_at(w: &mut World, host: &dyn PoliticsHost, actor: u16, cat_idx: usize) -> Option<bool> {
    targeted_category_open_at_ro(w, host, actor, cat_idx)
}

pub(crate) fn targeted_category_open_at_ro(w: &World, host: &dyn PoliticsHost, actor: u16, cat_idx: usize) -> Option<bool> {
    let allowed = targeted_category_allowed_at_ro(w, host, actor, cat_idx);
    if allowed == Some(false) {
        return Some(false);
    }
    let Some(cat) = w.st.decision_data.categories.get(cat_idx) else { return Some(true) };
    let visible = cat.visible.as_ref().map_or(Some(true), |s| host.targeted_invocation_trigger(w, s, CountryId(actor), None));
    match (allowed, visible) {
        (Some(true), Some(true)) => Some(true),
        (_, Some(false)) => Some(false),
        _ => None,
    }
}

pub(crate) fn targeted_category_available_at_ro(w: &World, host: &dyn PoliticsHost, actor: u16, cat_idx: usize) -> Option<bool> {
    let Some(cat) = w.st.decision_data.categories.get(cat_idx) else { return Some(true) };
    cat.available.as_ref().map_or(Some(true), |s| host.targeted_invocation_trigger(w, s, CountryId(actor), None))
}

pub(crate) fn targeted_resolve_cost_ro(w: &World, host: &dyn PoliticsHost, record: &TargetedDecisionRecord, actor: u16) -> ResolvedCost {
    match &record.cost {
        DecisionCost::None => ResolvedCost::None,
        DecisionCost::Points(p) => ResolvedCost::Points((*p).max(0)),
        DecisionCost::Variable(name) => host
            .country_script_number(w, &ScriptValue::Scalar(name.clone()), CountryId(actor))
            .filter(|v| v.is_finite())
            .map(|v| ResolvedCost::Points(aoww_types::cast::f64_to_i32(v.max(0.0))))
            .unwrap_or(ResolvedCost::Unknown),
        DecisionCost::Script(script) => host
            .country_script_number(w, &ScriptValue::Block(script.clone()), CountryId(actor))
            .filter(|v| v.is_finite())
            .map(|v| ResolvedCost::Points(aoww_types::cast::f64_to_i32(v.max(0.0))))
            .unwrap_or(ResolvedCost::Unknown),
    }
}

pub(crate) fn targeted_preview_at_fast(
    w: &mut World,
    host: &dyn PoliticsHost,
    actor: u16,
    rec_idx: usize,
    cat_idx: Option<usize>,
    is_duplicate: Option<bool>,
    precomputed_allowed: Option<Option<bool>>,
    precomputed_root_trigger: Option<Option<bool>>,
) -> Result<TargetedPreview, TargetedLookupError> {
    let st = Arc::clone(&w.st);
    let Some(record) = st.targeted_decisions.records.get(rec_idx) else {
        return if w.alive.get(actor as usize) != Some(&true) {
            Err(TargetedLookupError::InvalidActor)
        } else {
            Err(TargetedLookupError::UnknownDecision)
        };
    };
    let mut preview = {
        let mut adapter = TargetedAdapter::new(w, host);
        adapter.set_precomputed_actor_gates(
            rec_idx,
            record.allowed.as_ref().map(|s| s as *const Script),
            precomputed_allowed,
            record.target_root_trigger.as_ref().map(|s| s as *const Script),
            precomputed_root_trigger,
        );
        preview_targeted_decision(&adapter, &st.targeted_decisions, actor, &record.category_id, &record.decision_id)?
    };
    let duplicate = is_duplicate.unwrap_or_else(|| {
        st.targeted_decisions
            .records
            .iter()
            .enumerate()
            .any(|(i, row)| i != rec_idx && row.category_id == record.category_id && row.decision_id == record.decision_id)
    });
    let definition = if duplicate {
        Err("ambiguous targeted definition publication".into())
    } else if let Some(error) = &record.native_lifecycle_error {
        Err(error.clone())
    } else {
        Ok(record)
    };
    finish_targeted_preview(w, host, &st, actor, &record.category_id, &record.decision_id, cat_idx, &definition, &mut preview);
    Ok(preview)
}

fn finish_targeted_preview(
    w: &mut World,
    host: &dyn PoliticsHost,
    st: &Static,
    actor: u16,
    category: &str,
    decision: &str,
    cat_idx: Option<usize>,
    definition: &Result<&TargetedDecisionRecord, String>,
    preview: &mut TargetedPreview,
) {
    for row in w
        .statecraft
        .targeted
        .runtime
        .get(actor as usize)
        .into_iter()
        .flatten()
        .filter(|row| row.category_id == category && row.decision_id == decision)
    {
        if !preview.entries.iter().any(|entry| entry.target == row.target) {
            preview.entries.push(TargetedPreviewEntry {
                target: row.target,
                verdict: TargetedVerdict::Unknown,
                issues: Vec::new(),
                visible: None,
                available: None,
                target_trigger: None,
            });
        }
    }
    let cat_idx = cat_idx.unwrap_or_else(|| st.decision_data.categories.iter().position(|row| row.id == category).unwrap_or(usize::MAX));
    let mut category_allowed: Option<Option<bool>> = None;
    preview.root_issues.retain(|issue| !matches!(issue, TargetedIssue::DurationUnknown | TargetedIssue::CooldownUnknown));
    for entry in &mut preview.entries {
        entry.issues.retain(|issue| !matches!(issue, TargetedIssue::DurationUnknown | TargetedIssue::CooldownUnknown));
        let retained = targeted_runtime_instance(w, CountryId(actor), category, decision, entry.target)
            .map(|row| (row.state, row.timer, row.unresolved.clone()));
        if let Some((state, timer, _)) = &retained {
            entry.issues.clear();
            if *state == TargetedRuntimeInstance::COOLDOWN {
                entry.issues.push(TargetedIssue::CooldownActive { end_day: cooldown_end_day(w.day, *timer) });
            } else if *state != TargetedRuntimeInstance::AVAILABLE {
                entry.issues.push(TargetedIssue::AlreadyActive);
            }
            match preview.cost {
                ResolvedCost::Unknown => entry.issues.push(TargetedIssue::CostUnknown),
                ResolvedCost::Points(cost)
                    if i64::from(w.politics.political_power.get(actor as usize).copied().unwrap_or(0)) < cost as i64 * 100 =>
                {
                    entry.issues.push(TargetedIssue::InsufficientPower)
                }
                _ => {}
            }
        } else {
            let allowed = *category_allowed.get_or_insert_with(|| targeted_category_allowed_at(w, host, actor, cat_idx));
            match allowed {
                Some(true) => {}
                Some(false) => entry.issues.push(TargetedIssue::GateFailed(TargetedGate::Allowed)),
                None => entry.issues.push(TargetedIssue::GateUnknown(TargetedGate::Allowed)),
            }
        }
        match definition {
            Err(error) => entry.issues.push(TargetedIssue::RuntimeUnknown(error.clone())),
            Ok(record) => {
                for (gate, result) in [
                    (TargetedGate::Visible, targeted_visible_at(w, host, CountryId(actor), entry.target, record, cat_idx)),
                    (TargetedGate::Available, targeted_available_at(w, host, CountryId(actor), entry.target, record, cat_idx)),
                    (
                        TargetedGate::CustomCostTrigger,
                        targeted_gate(w, host, CountryId(actor), entry.target, &record.custom_cost_trigger, true),
                    ),
                ] {
                    if gate == TargetedGate::Visible {
                        entry.visible = result.as_ref().ok().copied();
                    }
                    if gate == TargetedGate::Available {
                        entry.available = result.as_ref().ok().copied();
                    }
                    match result {
                        Ok(true) => {}
                        Ok(false) => {
                            let issue = TargetedIssue::GateFailed(gate);
                            if !entry.issues.contains(&issue) {
                                entry.issues.push(issue);
                            }
                        }
                        Err(_) => {
                            let issue = TargetedIssue::GateUnknown(gate);
                            if !entry.issues.contains(&issue) {
                                entry.issues.push(issue);
                            }
                        }
                    }
                }
                if record.native_timerful && !record.selectable_mission {
                    entry.issues.push(TargetedIssue::NotSelectable);
                }
                if let Some((_, _, Some(error))) = &retained {
                    entry.issues.push(TargetedIssue::RuntimeUnknown(error.clone()));
                }
            }
        }
        entry.verdict = if entry.issues.iter().any(TargetedIssue::is_definitive) {
            TargetedVerdict::Rejected
        } else if entry.issues.is_empty() {
            TargetedVerdict::Allowed
        } else {
            TargetedVerdict::Unknown
        };
    }
    if let Ok(record) = definition {
        preview.duration = targeted_timer_number(w, CountryId(actor), record, false, "days_remove")
            .map(
                |timer| {
                    if timer < 0 { TargetedDuration::Permanent } else { TargetedDuration::Days(aoww_types::cast::to_u32(timer.max(1))) }
                },
            )
            .unwrap_or(TargetedDuration::Unknown);
        preview.cooldown_days = targeted_timer_number(w, CountryId(actor), record, false, "days_re_enable")
            .ok()
            .map(|timer| aoww_types::cast::to_u32(timer.max(0)));
    }
}

/// A target as a script scope: a living country, or a state of this game.
pub fn target_scope(w: &World, target: TargetId) -> Option<TargetScope> {
    match target {
        TargetId::Country(c) => ((c as usize) < w.st.n_countries).then_some(TargetScope::Country(c)),
        TargetId::State(id) => aoww_world::inspection::state_by_id(w, id).map(TargetScope::State),
    }
}

impl TargetedRuntimeView for TargetedAdapter<'_, '_> {
    fn country_valid(&self, country: CountryId) -> bool {
        let w = self.w.borrow();
        country.index() < w.st.n_countries && w.alive.get(country.index()).copied().unwrap_or(false)
    }

    fn day(&self) -> u32 {
        self.w.borrow().day
    }

    fn state_index(&self, vanilla_id: u32) -> Option<usize> {
        aoww_world::inspection::state_by_id(*self.w.borrow(), vanilla_id)
    }

    fn state_vanilla_id(&self, index: usize) -> Option<u32> {
        self.w.borrow().st.states.get(index).map(|s| s.id)
    }

    fn fill_candidate_context(&self, actor: u16, ctx: &mut CandidateContext) {
        self.fill_candidate_context_matching(actor, None, ctx);
    }

    fn fill_candidate_context_for(&self, actor: u16, description: &TargetDescription, ctx: &mut CandidateContext) {
        self.fill_candidate_context_matching(actor, Some(&description.candidate), ctx);
    }

    fn trigger_actor_scope(&self, script: &Script, actor: u16) -> Option<bool> {
        let ptr = script as *const Script;
        if self.allowed_ptr == Some(ptr) {
            if let Some(val) = self.precomputed_allowed {
                return val;
            }
            if let Some(rec_idx) = self.rec_idx {
                let mut w = self.w.borrow_mut();
                return targeted_record_allowed_at(&mut w, self.host, actor, rec_idx);
            }
        }
        if self.root_trigger_ptr == Some(ptr)
            && let Some(val) = self.precomputed_root_trigger
        {
            return val;
        }
        let w = self.w.borrow_mut();
        self.host.targeted_invocation_trigger(&w, script, CountryId(actor), None)
    }

    fn trigger_target_scope(&self, script: &Script, actor: u16, target: TargetScope) -> Option<bool> {
        let w = self.w.borrow_mut();
        self.host.targeted_invocation_trigger(&w, script, CountryId(actor), Some(target))
    }

    fn country_number_value(&self, value: &ScriptValue, actor: u16) -> Option<f64> {
        self.host.country_script_number(&self.w.borrow(), value, CountryId(actor)).filter(|v| v.is_finite())
    }

    fn country_number_script(&self, script: &Script, actor: u16) -> Option<f64> {
        self.host.country_script_number(&self.w.borrow(), &ScriptValue::Block(script.clone()), CountryId(actor)).filter(|v| v.is_finite())
    }

    fn has_active_targeted(&self, actor: u16, category: &str, decision: &str, target: TargetId) -> bool {
        targeted_runtime_instance(&self.w.borrow(), CountryId(actor), category, decision, target)
            .is_some_and(|row| row.state == TargetedRuntimeInstance::ACTIVE)
    }

    fn fire_only_once_taken(&self, actor: u16, category: &str, decision: &str, target: TargetId) -> Option<bool> {
        let w = self.w.borrow();
        Some(
            targeted_runtime_instance(&w, CountryId(actor), category, decision, target)
                .is_some_and(|row| row.state != TargetedRuntimeInstance::AVAILABLE),
        )
    }

    fn cooldown_end(&self, _actor: u16, _category: &str, _decision: &str) -> Option<u32> {
        None
    }

    fn target_cooldown_end(&self, actor: u16, category: &str, decision: &str, target: TargetId) -> Option<u32> {
        let w = self.w.borrow();
        let row = targeted_runtime_instance(&w, CountryId(actor), category, decision, target)?;
        (row.state == TargetedRuntimeInstance::COOLDOWN).then(|| cooldown_end_day(w.day, row.timer))
    }

    fn can_pay(&self, actor: u16, cost: i32) -> Option<bool> {
        let w = self.w.borrow();
        let pp = *w.politics.political_power.get(actor as usize)?;
        Some(pp as i64 >= cost as i64 * 100)
    }
}

/// A target: 0 and a country index, or 1 and a vanilla state id.
fn target_state(b: &mut Bin, t: &mut TargetId) {
    let mut kind = matches!(t, TargetId::State(_)) as u8;
    b.num(&mut kind);
    match kind {
        0 => {
            let mut c = if let TargetId::Country(c) = t { *c } else { 0 };
            b.num(&mut c);
            *t = TargetId::Country(c);
        }
        1 => {
            let mut id = if let TargetId::State(id) = t { *id } else { 0 };
            b.num(&mut id);
            *t = TargetId::State(id);
        }
        _ => b.fail("invalid targeted decision target"),
    }
}

/// Each country's targeted uses, active targeted decisions, its `fire_only_once` record
/// and its targeted cooldowns.
pub fn state_targeted_decisions(w: &mut World, b: &mut Bin) {
    let nc = w.st.n_countries;
    b.list_len(&mut w.statecraft.targeted.uses, nc, Vec::new, |b, list| {
        b.list(
            list,
            || TargetedUse {
                category: String::new(),
                decision: String::new(),
                target: TargetId::Country(0),
                launched_day: 0,
                ready_day: 0,
            },
            |b, u| {
                b.string(&mut u.category);
                b.string(&mut u.decision);
                target_state(b, &mut u.target);
                b.num(&mut u.launched_day);
                b.num(&mut u.ready_day);
            },
        );
    });
    let blank = || TargetedRuntimeInstance {
        definition: 0,
        source_file: String::new(),
        category_id: String::new(),
        decision_id: String::new(),
        target: TargetId::Country(0),
        timed: false,
        state: 0,
        timer: Some(0),
        unresolved: None,
        started_day: 0,
    };
    b.list_len(&mut w.statecraft.targeted.runtime, nc, Vec::new, |b, list| {
        b.list(list, blank, |b, row| {
            b.num(&mut row.definition);
            b.string(&mut row.source_file);
            b.string(&mut row.category_id);
            b.string(&mut row.decision_id);
            target_state(b, &mut row.target);
            b.boolean(&mut row.timed);
            b.num(&mut row.state);
            b.item(&mut row.timer);
            b.item(&mut row.unresolved);
            b.num(&mut row.started_day);
        });
    });
    if b.is_err() {
        return;
    }
    let valid = |target: TargetId| match target {
        TargetId::Country(c) => (c as usize) < nc,
        TargetId::State(id) => aoww_world::inspection::state_by_id(w, id).is_some(),
    };
    let rows_ok = w.statecraft.targeted.runtime.iter().all(|rows| {
        rows.iter().enumerate().all(|(at, row)| {
            w.st.targeted_decisions.records.get(row.definition as usize).is_some_and(|record| {
                record.source_file == row.source_file
                    && record.category_id == row.category_id
                    && record.decision_id == row.decision_id
                    && record.native_timerful == row.timed
            }) && valid(row.target)
                && row.state <= TargetedRuntimeInstance::COOLDOWN
                && row.started_day <= w.day
                && (row.timer.is_some() || row.unresolved.is_some())
                && row.unresolved.as_ref().is_none_or(|reason| !reason.is_empty())
                && !rows
                    .get(..at)
                    .is_some_and(|prefix| prefix.iter().any(|other| other.definition == row.definition && other.target == row.target))
        })
    });
    let uses_ok = w.statecraft.targeted.uses.iter().all(|rows| {
        rows.iter().enumerate().all(|(at, row)| {
            w.st.targeted_decisions.find_record(&row.category, &row.decision).is_some()
                && valid(row.target)
                && row.launched_day <= w.day
                && row.ready_day >= row.launched_day
                && !rows.get(..at).is_some_and(|prefix| {
                    prefix
                        .iter()
                        .any(|other| other.category == row.category && other.decision == row.decision && other.target == row.target)
                })
        })
    });
    if !rows_ok || !uses_ok {
        b.fail("invalid retained targeted runtime");
    }
    if !b.writing() && !b.is_err() {
        sync_all_targeted_projections(w);
    }
}
