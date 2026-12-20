//! Visible targeted-decision offers and shared command feedback for the desktop UI.
use super::{Arc, PoliticsHost, Static, TargetedMissionError, World};
use crate::targeted_decision_ai::PreparedAiWeight;
use crate::targeted_decision_candidates::TargetId;
use crate::targeted_decision_runtime::{
    ResolvedCost, StateFilter, TargetScope, TargetedGate, TargetedIssue, TargetedLaunchError, TargetedVerdict, parse_state_filter,
};
use crate::targeted_decisions::{
    complete_targeted_mission, launch_targeted, target_scope, targeted_category_available_at_ro, targeted_category_open_at,
    targeted_category_open_at_ro, targeted_preview_at_fast, targeted_record_allowed_at, targeted_record_allowed_at_ro,
    targeted_resolve_cost_ro,
};
use crate::targeted_runtime_state::{TargetedRuntimeInstance, targeted_runtime_instance};
use aoww_data::targeted_decision_data::{TargetCandidate, TargetKind};
use aoww_script::{Script, ScriptValue};
use aoww_types::CountryId;
use aoww_world::{state_has_core, state_holder};

/// Only these literal actor gates can be rejected before resolving targets.
/// Scripted triggers and scoped/variable values stay with the shared per-target backend.
fn actor_visibility_only(script: &Script) -> bool {
    script.items.iter().all(|item| match item.key.as_deref().map(str::to_ascii_lowercase).as_deref() {
        Some("and" | "or" | "not" | "hidden_trigger") => item.value.as_block().is_some_and(actor_visibility_only),
        Some(
            "always"
            | "has_country_flag"
            | "has_completed_focus"
            | "original_tag"
            | "tag"
            | "has_idea"
            | "has_dlc"
            | "has_tech"
            | "has_government"
            | "is_subject"
            | "has_civil_war"
            | "has_war"
            | "has_capitulated",
        ) => item.value.as_str().is_some_and(|value| {
            !value.contains(':') && !value.contains('.') && !["FROM", "PREV", "THIS"].contains(&value.to_ascii_uppercase().as_str())
        }),
        _ => false,
    })
}

#[derive(Clone, Copy)]
struct CanonicalTargetedRecord {
    rec_idx: usize,
    cat_idx: usize,
    always_open: bool,
    visible_actor_only: bool,
    is_duplicate: bool,
}

struct AiActorContext {
    cat_open: Vec<std::sync::OnceLock<Option<bool>>>,
    cat_avail: Vec<std::sync::OnceLock<Option<bool>>>,
    owned_states: std::sync::OnceLock<Vec<TargetId>>,
    controlled_states: std::sync::OnceLock<Vec<TargetId>>,
    core_states: std::sync::OnceLock<Vec<TargetId>>,
}

impl AiActorContext {
    fn new(n_categories: usize) -> Self {
        Self {
            cat_open: (0..n_categories).map(|_| std::sync::OnceLock::new()).collect(),
            cat_avail: (0..n_categories).map(|_| std::sync::OnceLock::new()).collect(),
            owned_states: std::sync::OnceLock::new(),
            controlled_states: std::sync::OnceLock::new(),
            core_states: std::sync::OnceLock::new(),
        }
    }
}

const CONTINENT_NAMES: [&str; 8] = ["europe", "north_america", "south_america", "australia", "oceania", "africa", "asia", "middle_east"];

#[cfg_attr(not(feature = "test-support"), allow(dead_code))]
enum AiTargetSource {
    Empty,
    Static(Vec<TargetId>),
    AllStates,
    Continent(usize),
    OwnedStates,
    ControlledStates,
    RootCoreStates,
}

pub struct TargetedOfferIndexData {
    st: std::sync::Weak<Static>,
    canonical_all: Vec<CanonicalTargetedRecord>,
    canonical_ai: Vec<CanonicalTargetedRecord>,
    ai_targets: Vec<AiTargetSource>,
    /// Indexed like `records`; Some only for canonical records with an `ai_will_do` block.
    ai_weight_plans: Vec<Option<PreparedAiWeight>>,
    all_states: Vec<TargetId>,
    continent_states: [Vec<TargetId>; 8],
    n_categories: usize,
}

#[cfg(any(test, feature = "test-support"))]
impl TargetedOfferIndexData {
    pub fn canonical_all_len(&self) -> usize {
        self.canonical_all.len()
    }
    pub fn canonical_ai_len(&self) -> usize {
        self.canonical_ai.len()
    }
    pub fn ai_targets_len(&self) -> usize {
        self.ai_targets.len()
    }
    pub fn ai_weight_plans_len(&self) -> usize {
        self.ai_weight_plans.len()
    }
    pub fn all_states_len(&self) -> usize {
        self.all_states.len()
    }
    pub fn n_categories(&self) -> usize {
        self.n_categories
    }
}

impl TargetedOfferIndexData {
    fn build(st: &Arc<Static>) -> Self {
        let cat_map: std::collections::HashMap<&str, (usize, bool)> = st
            .decision_data
            .categories
            .iter()
            .enumerate()
            .map(|(idx, c)| (c.id.as_str(), (idx, c.allowed.is_none() && c.visible.is_none())))
            .collect();
        let mut first_idx: std::collections::HashMap<(&str, &str), usize> =
            std::collections::HashMap::with_capacity(st.targeted_decisions.records.len());
        let mut canonical_all = Vec::with_capacity(st.targeted_decisions.records.len());
        for (rec_idx, r) in st.targeted_decisions.records.iter().enumerate() {
            // Match the shared backend's canonical first record for duplicate IDs.
            match first_idx.entry((r.category_id.as_str(), r.decision_id.as_str())) {
                std::collections::hash_map::Entry::Vacant(slot) => {
                    slot.insert(canonical_all.len());
                    let (cat_idx, always_open) = cat_map.get(r.category_id.as_str()).copied().unwrap_or((usize::MAX, true));
                    canonical_all.push(CanonicalTargetedRecord {
                        rec_idx,
                        cat_idx,
                        always_open,
                        visible_actor_only: r.visible.as_ref().is_some_and(actor_visibility_only),
                        is_duplicate: false,
                    });
                }
                std::collections::hash_map::Entry::Occupied(slot) => {
                    if let Some(entry) = canonical_all.get_mut(*slot.get()) {
                        entry.is_duplicate = true;
                    }
                }
            }
        }
        let canonical_ai: Vec<CanonicalTargetedRecord> = canonical_all
            .iter()
            .copied()
            .filter(|e| {
                st.targeted_decisions
                    .records
                    .get(e.rec_idx)
                    .and_then(|r| r.raw_body.get("ai_will_do"))
                    .and_then(ScriptValue::as_block)
                    .is_some()
            })
            .collect();

        let mut ai_weight_plans: Vec<Option<PreparedAiWeight>> = (0..st.targeted_decisions.records.len()).map(|_| None).collect();
        for e in &canonical_ai {
            if let Some(script) = st
                .targeted_decisions
                .records
                .get(e.rec_idx)
                .and_then(|record| record.raw_body.get("ai_will_do"))
                .and_then(ScriptValue::as_block)
                && let Some(slot) = ai_weight_plans.get_mut(e.rec_idx)
            {
                *slot = Some(PreparedAiWeight::build(script));
            }
        }

        let country_ids: std::collections::HashMap<&str, u16> =
            st.tags.iter().enumerate().map(|(c, tag)| (tag.as_str(), aoww_types::cast::to_u16(c))).collect();
        let valid_state_ids: std::collections::HashSet<u32> = st.states.iter().map(|s| s.id).collect();
        let mut all_states: Vec<TargetId> = st.states.iter().map(|s| TargetId::State(s.id)).collect();
        all_states.sort_unstable();
        all_states.dedup();

        let continent_ids: [Option<u16>; 8] = CONTINENT_NAMES.map(|name| match parse_state_filter(name) {
            Some(StateFilter::Continent(id)) => Some(id),
            _ => None,
        });
        let mut continent_states: [Vec<TargetId>; 8] = std::array::from_fn(|_| Vec::new());
        for state in &st.states {
            if let Some(def) = st.map.defs.get(state.capital as usize) {
                for (slot, cid) in continent_ids.iter().enumerate() {
                    if *cid == Some(def.continent)
                        && let Some(bucket) = continent_states.get_mut(slot)
                    {
                        bucket.push(TargetId::State(state.id));
                    }
                }
            }
        }
        for list in &mut continent_states {
            list.sort_unstable();
            list.dedup();
        }

        let ai_targets = canonical_ai
            .iter()
            .map(|e| {
                let Some(record) = st.targeted_decisions.records.get(e.rec_idx) else {
                    return AiTargetSource::Empty;
                };
                let desc = record.describe_targets();
                match &desc.candidate {
                    TargetCandidate::LiteralCountryTags { tags, .. } => {
                        let mut out: Vec<TargetId> =
                            tags.iter().filter_map(|t| country_ids.get(t.as_str()).copied().map(TargetId::Country)).collect();
                        out.sort_unstable();
                        out.dedup();
                        AiTargetSource::Static(out)
                    }
                    TargetCandidate::LiteralStateIds { state_ids, .. } => {
                        let mut out: Vec<TargetId> =
                            state_ids.iter().copied().filter(|id| valid_state_ids.contains(id)).map(TargetId::State).collect();
                        out.sort_unstable();
                        out.dedup();
                        AiTargetSource::Static(out)
                    }
                    TargetCandidate::StateScope { filter: None } => AiTargetSource::AllStates,
                    TargetCandidate::StateScope { filter: Some(filter) } => match filter.as_str() {
                        "any_owned_state" => AiTargetSource::OwnedStates,
                        "any_controlled_state" => AiTargetSource::ControlledStates,
                        other => {
                            CONTINENT_NAMES.iter().position(|&name| name == other).map_or(AiTargetSource::Empty, AiTargetSource::Continent)
                        }
                    },
                    TargetCandidate::NamedArray { name, target_kind }
                        if name == "ROOT.core_states" && *target_kind != TargetKind::Country =>
                    {
                        AiTargetSource::RootCoreStates
                    }
                    _ => AiTargetSource::Empty,
                }
            })
            .collect();

        Self {
            st: Arc::downgrade(st),
            canonical_all,
            canonical_ai,
            ai_targets,
            ai_weight_plans,
            all_states,
            continent_states,
            n_categories: st.decision_data.categories.len(),
        }
    }
}

thread_local! {
    static TARGETED_OFFER_INDEX: std::cell::RefCell<(Option<Arc<TargetedOfferIndexData>>, Vec<Option<Option<bool>>>)> =
        const { std::cell::RefCell::new((None, Vec::new())) };
}

pub fn targeted_offer_index(st: &Arc<Static>, host: &dyn PoliticsHost) -> Arc<TargetedOfferIndexData> {
    if host.cache_bypassed() {
        return Arc::new(TargetedOfferIndexData::build(st));
    }
    TARGETED_OFFER_INDEX.with(|cell| {
        let mut slot = cell.borrow_mut();
        let valid = slot.0.as_ref().is_some_and(|idx| std::ptr::eq(idx.st.as_ptr(), Arc::as_ptr(st)));
        if !valid {
            slot.0 = None;
        }
        Arc::clone(slot.0.get_or_insert_with(|| Arc::new(TargetedOfferIndexData::build(st))))
    })
}

fn targeted_offer_index_and_scratch(st: &Arc<Static>, host: &dyn PoliticsHost) -> (Arc<TargetedOfferIndexData>, Vec<Option<Option<bool>>>) {
    let idx = targeted_offer_index(st, host);
    TARGETED_OFFER_INDEX.with(|cell| {
        let mut slot = cell.borrow_mut();
        let mut scratch = std::mem::take(&mut slot.1);
        scratch.resize(idx.n_categories, None);
        scratch.fill(None);
        (idx, scratch)
    })
}

pub use aoww_types::outcomes::TargetedOffer;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TargetedFeedback {
    Started(i32),
    Completed,
    Rejected,
    Unknown,
    PartiallyApplied,
}

/// Only confirmed actor/category visibility and valid, visible targets cross the UI boundary.
/// Available/custom-cost failures remain visible as qualifications; hidden target gates do not.
pub fn targeted_offers(w: &mut World, host: &dyn PoliticsHost, actor: u16) -> Vec<TargetedOffer> {
    targeted_offers_filtered(w, host, actor, false)
}

pub fn apply_take_targeted_feedback(
    w: &mut World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    category: &str,
    decision: &str,
    target: TargetId,
) -> TargetedFeedback {
    match launch_targeted(w, host, owner.raw(), category, decision, target) {
        Ok(plan) => TargetedFeedback::Started(plan.cost),
        Err(TargetedLaunchError::Unknown(_)) => TargetedFeedback::Unknown,
        Err(TargetedLaunchError::CommittedUnknown(_)) => TargetedFeedback::PartiallyApplied,
        Err(_) => TargetedFeedback::Rejected,
    }
}

pub fn apply_complete_targeted_feedback(
    w: &mut World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    category: &str,
    decision: &str,
    target: TargetId,
) -> TargetedFeedback {
    match complete_targeted_mission(w, host, owner.raw(), category, decision, target) {
        Ok(()) => TargetedFeedback::Completed,
        Err(TargetedMissionError::Unknown) => {
            if targeted_runtime_instance(w, owner, category, decision, target).is_some_and(|row| row.unresolved.is_some()) {
                TargetedFeedback::PartiallyApplied
            } else {
                TargetedFeedback::Unknown
            }
        }
        Err(_) => TargetedFeedback::Rejected,
    }
}

pub(crate) fn par_best_targeted_ai_candidate(
    w: &World,
    host: &dyn PoliticsHost,
    actor: u16,
    eval_weight: impl Fn(usize, TargetId, &PreparedAiWeight) -> Result<f64, ()>,
) -> (Option<(f64, usize, TargetId)>, Vec<(usize, TargetId)>) {
    if w.alive.get(actor as usize) != Some(&true) {
        return (None, Vec::new());
    }
    let index = targeted_offer_index(&w.st, host);
    let actor_ctx = AiActorContext::new(index.n_categories);
    let st = &*w.st;
    let beats = |cand: (f64, usize, TargetId), current: Option<(f64, usize, TargetId)>| -> bool {
        match current {
            None => true,
            Some((best_w, best_idx, best_target)) => {
                cand.0 > best_w
                    || (cand.0 == best_w && {
                        if let (Some(record), Some(best_rec)) =
                            (st.targeted_decisions.records.get(cand.1), st.targeted_decisions.records.get(best_idx))
                        {
                            (&record.category_id, &record.decision_id, cand.2) < (&best_rec.category_id, &best_rec.decision_id, best_target)
                        } else {
                            false
                        }
                    })
            }
        }
    };
    let mut local_best = None::<(f64, usize, TargetId)>;
    let mut fallbacks = Vec::<(usize, TargetId)>::new();
    for ai_pos in 0..index.canonical_ai.len() {
        eval_record_ai_candidates_ro(w, host, actor, &index, &actor_ctx, ai_pos, |rec_idx, target| {
            let Some(plan) = index.ai_weight_plans.get(rec_idx).and_then(Option::as_ref) else { return };
            match eval_weight(rec_idx, target, plan) {
                Ok(weight) if weight > 0.0 => {
                    let cand = (weight, rec_idx, target);
                    if beats(cand, local_best) {
                        local_best = Some(cand);
                    }
                }
                Ok(_) => {}
                Err(()) => fallbacks.push((rec_idx, target)),
            }
        });
    }
    (local_best, fallbacks)
}

fn eval_record_ai_candidates_ro(
    w: &World,
    host: &dyn PoliticsHost,
    actor: u16,
    index: &TargetedOfferIndexData,
    actor_ctx: &AiActorContext,
    ai_pos: usize,
    mut on_target: impl FnMut(usize, TargetId),
) {
    let Some(&entry) = index.canonical_ai.get(ai_pos) else {
        return;
    };
    if entry.is_duplicate {
        return;
    }
    let rec_idx = entry.rec_idx;
    let Some(r) = w.st.targeted_decisions.records.get(rec_idx) else {
        return;
    };
    if r.native_lifecycle_error.is_some() || (r.native_timerful && !r.selectable_mission) {
        return;
    }
    let runtime_rows = w.statecraft.targeted.runtime.get(actor as usize).map(Vec::as_slice).unwrap_or(&[]);
    let retained_definition =
        !runtime_rows.is_empty() && runtime_rows.iter().any(|row| row.category_id == r.category_id && row.decision_id == r.decision_id);

    let open = if entry.always_open {
        Some(true)
    } else {
        actor_ctx
            .cat_open
            .get(entry.cat_idx)
            .and_then(|cell| *cell.get_or_init(|| targeted_category_open_at_ro(w, host, actor, entry.cat_idx)))
    };
    let mut creation_open = open == Some(true);
    if creation_open {
        creation_open = targeted_record_allowed_at_ro(w, host, actor, rec_idx) == Some(true)
            && r.target_root_trigger.as_ref().map_or(Some(true), |s| host.targeted_invocation_trigger(w, s, CountryId(actor), None))
                == Some(true);
    }
    if !creation_open && !retained_definition {
        return;
    }
    let cat_avail = if entry.cat_idx < index.n_categories {
        actor_ctx
            .cat_avail
            .get(entry.cat_idx)
            .and_then(|cell| *cell.get_or_init(|| targeted_category_available_at_ro(w, host, actor, entry.cat_idx)))
    } else {
        Some(true)
    };
    if cat_avail != Some(true) {
        return;
    }
    if entry.visible_actor_only
        && let Some(visible) = &r.visible
        && host.targeted_invocation_trigger(w, visible, CountryId(actor), None) != Some(true)
    {
        return;
    }
    let cost = targeted_resolve_cost_ro(w, host, r, actor);
    let pp = i64::from(w.politics.political_power.get(actor as usize).copied().unwrap_or(0));
    match cost {
        ResolvedCost::Unknown => return,
        ResolvedCost::Points(p) if p > 0 && pp < p as i64 * 100 => return,
        _ => {}
    }

    let Some(ai_target) = index.ai_targets.get(ai_pos) else {
        return;
    };
    let pool: &[TargetId] = match ai_target {
        AiTargetSource::Empty => &[],
        AiTargetSource::Static(v) => v.as_slice(),
        AiTargetSource::AllStates => index.all_states.as_slice(),
        AiTargetSource::Continent(c) => index.continent_states.get(*c).map_or(&[], Vec::as_slice),
        AiTargetSource::OwnedStates => actor_ctx
            .owned_states
            .get_or_init(|| {
                let mut v: Vec<TargetId> =
                    w.st.states
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| w.state_owner.get(*i).is_some_and(|o| *o == actor))
                        .map(|(_, s)| TargetId::State(s.id))
                        .collect();
                v.sort_unstable();
                v.dedup();
                v
            })
            .as_slice(),
        AiTargetSource::ControlledStates => actor_ctx
            .controlled_states
            .get_or_init(|| {
                let mut v: Vec<TargetId> =
                    w.st.states
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| state_holder(w, *i) == actor)
                        .map(|(_, s)| TargetId::State(s.id))
                        .collect();
                v.sort_unstable();
                v.dedup();
                v
            })
            .as_slice(),
        AiTargetSource::RootCoreStates => actor_ctx
            .core_states
            .get_or_init(|| {
                let mut v: Vec<TargetId> =
                    w.st.states
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| state_has_core(w, CountryId(actor), *i))
                        .map(|(_, s)| TargetId::State(s.id))
                        .collect();
                v.sort_unstable();
                v.dedup();
                v
            })
            .as_slice(),
    };

    let cat_visible = w.st.decision_data.categories.get(entry.cat_idx).and_then(|c| c.visible.as_ref());
    let eval_target = |target: TargetId, in_pool: bool, retained_row: Option<&TargetedRuntimeInstance>| -> bool {
        let is_retained = if let Some(row) = retained_row {
            if row.state != 0 || row.unresolved.is_some() {
                return false;
            }
            if matches!(cost, ResolvedCost::Points(p) if pp < p as i64 * 100) {
                return false;
            }
            true
        } else {
            if !creation_open {
                return false;
            }
            false
        };

        let scope = if in_pool {
            match target {
                TargetId::Country(c) => {
                    if (c as usize) >= w.st.n_countries || w.alive.get(c as usize) != Some(&true) {
                        return false;
                    }
                    Some(TargetScope::Country(c))
                }
                TargetId::State(id) => {
                    let Some(idx) = aoww_world::inspection::state_by_id(w, id) else {
                        return false;
                    };
                    Some(TargetScope::State(idx))
                }
            }
        } else {
            None
        };

        let check_gate = |script: &Script, cached_scope: &mut Option<TargetScope>| -> bool {
            let sc = match *cached_scope {
                Some(sc) => sc,
                None => {
                    let Some(sc) = target_scope(w, target) else {
                        return false;
                    };
                    *cached_scope = Some(sc);
                    sc
                }
            };
            host.targeted_invocation_trigger(w, script, CountryId(actor), Some(sc)) == Some(true)
        };

        let mut cached_scope = scope;
        if !is_retained
            && let Some(s) = &r.target_trigger
            && !check_gate(s, &mut cached_scope)
        {
            return false;
        }
        if let Some(s) = cat_visible
            && !check_gate(s, &mut cached_scope)
        {
            return false;
        }
        if let Some(s) = &r.visible
            && !check_gate(s, &mut cached_scope)
        {
            return false;
        }
        if let Some(s) = &r.available
            && !check_gate(s, &mut cached_scope)
        {
            return false;
        }
        if let Some(s) = &r.custom_cost_trigger
            && !check_gate(s, &mut cached_scope)
        {
            return false;
        }
        true
    };

    for &target in pool {
        let retained_row = if retained_definition {
            runtime_rows.iter().find(|row| row.category_id == r.category_id && row.decision_id == r.decision_id && row.target == target)
        } else {
            None
        };
        if eval_target(target, true, retained_row) {
            on_target(rec_idx, target);
        }
    }
    if retained_definition {
        for row in runtime_rows {
            if row.category_id == r.category_id
                && row.decision_id == r.decision_id
                && pool.binary_search(&row.target).is_err()
                && eval_target(row.target, false, Some(row))
            {
                on_target(rec_idx, row.target);
            }
        }
    }
}

fn for_each_targeted_offer_record(
    w: &mut World,
    host: &dyn PoliticsHost,
    actor: u16,
    ai_only: bool,
    mut on_preview: impl FnMut(&mut World, usize, bool, bool, crate::targeted_decision_runtime::TargetedPreview),
) {
    if w.alive.get(actor as usize) != Some(&true) {
        return;
    }
    let st = Arc::clone(&w.st);
    let (index, mut category_open) = targeted_offer_index_and_scratch(&st, host);
    let records = if ai_only { &index.canonical_ai } else { &index.canonical_all };
    for &entry in records {
        let rec_idx = entry.rec_idx;
        let Some(r) = st.targeted_decisions.records.get(rec_idx) else {
            continue;
        };
        let t_records = host.profile_scope("targeted offers: records with ai_will_do");
        drop(t_records);
        let runtime_rows = w.statecraft.targeted.runtime.get(actor as usize).map(Vec::as_slice).unwrap_or(&[]);
        let retained_definition =
            !runtime_rows.is_empty() && runtime_rows.iter().any(|row| row.category_id == r.category_id && row.decision_id == r.decision_id);
        let open = if entry.always_open {
            Some(true)
        } else if let Some(slot) = category_open.get_mut(entry.cat_idx) {
            match *slot {
                Some(open) => {
                    #[cfg(any(test, feature = "test-support"))]
                    {
                        let _profile = host.profile_scope("targeted_offers.category_cache_check");
                        assert_eq!(
                            open,
                            crate::targeted_decisions::targeted_category_open(w, host, actor, &r.category_id),
                            "category openness must not change while offers are listed"
                        );
                    }
                    open
                }
                None => {
                    let _t = host.profile_scope("targeted offers: category open");
                    let open = targeted_category_open_at(w, host, actor, entry.cat_idx);
                    *slot = Some(open);
                    open
                }
            }
        } else {
            None
        };
        let mut precomputed_allowed: Option<Option<bool>> = None;
        let mut precomputed_root_trigger: Option<Option<bool>> = None;
        let mut creation_open = open == Some(true);
        let t_gates = host.profile_scope("targeted offers: allowed/root triggers");
        if creation_open {
            let allowed = targeted_record_allowed_at(w, host, actor, rec_idx);
            precomputed_allowed = Some(allowed);
            if allowed == Some(true) {
                let root =
                    r.target_root_trigger.as_ref().map_or(Some(true), |s| host.targeted_invocation_trigger(w, s, CountryId(actor), None));
                precomputed_root_trigger = Some(root);
                creation_open = root == Some(true);
            } else {
                creation_open = false;
            }
        }
        drop(t_gates);
        if !creation_open && !retained_definition {
            continue;
        }
        if entry.visible_actor_only
            && let Some(visible) = &r.visible
            && host.targeted_invocation_trigger(w, visible, CountryId(actor), None) != Some(true)
        {
            continue;
        }
        let t_preview = host.profile_scope("targeted offers: targeted_preview");
        let Ok(preview) = targeted_preview_at_fast(
            w,
            host,
            actor,
            rec_idx,
            Some(entry.cat_idx),
            Some(entry.is_duplicate),
            precomputed_allowed,
            precomputed_root_trigger,
        ) else {
            continue;
        };
        drop(t_preview);
        creation_open &= !preview.root_issues.iter().any(|i| {
            matches!(
                i,
                TargetedIssue::GateFailed(TargetedGate::Allowed | TargetedGate::TargetRootTrigger)
                    | TargetedIssue::GateUnknown(TargetedGate::Allowed | TargetedGate::TargetRootTrigger)
            )
        });
        on_preview(w, rec_idx, retained_definition, creation_open, preview);
    }
    TARGETED_OFFER_INDEX.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.1.capacity() < category_open.capacity() {
            slot.1 = category_open;
        }
    });
}

fn targeted_offers_filtered(world: &mut World, host: &dyn PoliticsHost, actor: u16, ai_only: bool) -> Vec<TargetedOffer> {
    let st = Arc::clone(&world.st);
    let mut offers = Vec::new();
    for_each_targeted_offer_record(world, host, actor, ai_only, |w, rec_idx, retained_definition, creation_open, preview| {
        let Some(r) = st.targeted_decisions.records.get(rec_idx) else {
            return;
        };
        let start = offers.len();
        for e in &preview.entries {
            // Explicit activation has already materialized this target.
            // Creation gates/pools do not hide its retained control, but
            // live visibility and the backend verdict still apply.
            let retained =
                retained_definition && targeted_runtime_instance(w, CountryId(actor), &r.category_id, &r.decision_id, e.target).is_some();
            if e.visible != Some(true)
                || (!retained && (!creation_open || e.target_trigger != Some(true)))
                || e.issues.contains(&TargetedIssue::InvalidTarget)
            {
                continue;
            }
            offers.push(TargetedOffer {
                category: r.category_id.clone(),
                decision: r.decision_id.clone(),
                day: w.day,
                target: Some(e.target),
                target_key: match e.target {
                    TargetId::Country(c) => st.tags.get(c as usize).cloned().unwrap_or_default(),
                    TargetId::State(id) => format!("STATE_{id}"),
                },
                cost: preview.cost,
                duration: preview.duration,
                cooldown_days: preview.cooldown_days,
                pool: preview.pool.status,
                verdict: e.verdict,
                issues: e.issues.clone(),
            });
        }
        // A FROM-dependent or unknown visibility must never reveal a decision with no visible targets.
        if offers.len() == start
            && creation_open
            && r.visible.as_ref().map_or(Some(true), |s| host.targeted_invocation_trigger(w, s, CountryId(actor), None)) == Some(true)
        {
            offers.push(TargetedOffer {
                category: r.category_id.clone(),
                decision: r.decision_id.clone(),
                day: w.day,
                target: None,
                target_key: String::new(),
                cost: preview.cost,
                duration: preview.duration,
                cooldown_days: preview.cooldown_days,
                pool: preview.pool.status,
                verdict: TargetedVerdict::Rejected,
                issues: Vec::new(),
            });
        }
    });
    offers.sort_by(|a, b| (&a.category, &a.decision, a.target).cmp(&(&b.category, &b.decision, b.target)));
    offers
}
