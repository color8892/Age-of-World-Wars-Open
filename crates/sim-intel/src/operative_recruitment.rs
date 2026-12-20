//! Named operative recruitment in the world: `create_operative_leader` candidates, the player's
//! recruit from the pool, daily delivery into the agency and the identities kept for each
//! delivered operative (`OperativeRecruitmentRuntime`, see `docs/country.md#operative-recruitment`).

use crate::IntelHost;
use crate::intel_networks::forget_network_operative;
use crate::intel_preparation::finish_intel_preparation;
use crate::intelligence_coordination::spymaster_extra_slots;
use crate::operative_events::{detach_operative_actor, operative_locked_slots};
use crate::operative_lifecycle::{generated_operative_candidate, operative_traits, remove_operative_progress};
use crate::operative_missions::clear_operative_mission;
use aoww_intel::data::{OperationDef, operative_modifier_prefix, operative_modifier_supported};
use aoww_operatives::operative_recruitment_pool::{
    CandidateId, CandidateValidationContext, OperativeCandidate, OperativeCandidateSpec, PoolSnapshot, PreservedScriptItem,
    PreservedScriptValue, RecruitmentContext, SnapshotEntry,
};
use aoww_operatives::operative_recruitment_runtime::{
    DeliveredEntry, DeliveredIdentity, InFlightEntry, OperativeId, OperativeRecruitmentRuntime, PlayerRecruitError, RecruitInProgress,
    RegistrationOutcome, RuntimeSnapshot, ScriptRegistrationError,
};
use aoww_save::Bin;
use aoww_script::{Op, Script, ScriptItem, ScriptValue};
use aoww_types::CountryId;
use aoww_world::World;
use aoww_world::types::{Operative, RunningOperation};
use std::sync::Arc;

/// Operative slots a country's agency has: the base slot plus every finished upgrade
/// level's `new_operative_slot_bonus`. Zero without an agency.
pub fn operative_slot_capacity(w: &World, c: u16) -> usize {
    let Some(a) = w.people.agency.get(c as usize).and_then(Option::as_ref) else { return 0 };
    let country_extra = aoww_types::cast::f32_to_usize(w.countries.country_mods.get(c as usize).map_or(0.0, |m| m.operative_slot).max(0.0));
    (1 + spymaster_extra_slots(w, CountryId(c))
        + a.upgrades
            .iter()
            .map(|(id, level)| {
                w.st.intel_data.upgrades.get(*id as usize).map_or(0, |u| aoww_types::cast::to_usize(u.slots_after(*level as usize).max(0)))
            })
            .sum::<usize>()
        + country_extra)
        .min(w.st.intel_data.lifecycle_rules.max_recruited as usize)
}

/// What the recruitment runtime needs to know about a country's agency: whether it is
/// created, its slot capacity, the slots its operatives fill and the recruitment days
/// (`NOperatives.AGENCY_OPERATIVE_RECRUITMENT_TIME`). The runtime adds its own in-flight
/// slots to `occupied_slots`.
pub fn recruitment_context(w: &World, c: u16) -> RecruitmentContext {
    let a = w.people.agency.get(c as usize).and_then(Option::as_ref);
    RecruitmentContext {
        agency_created: w.alive.get(c as usize).copied().unwrap_or(false) && a.is_some_and(|a| a.created && a.building.is_none()),
        slot_capacity: aoww_types::cast::to_u8(operative_slot_capacity(w, c).min(u8::MAX as usize)),
        occupied_slots: a
            .map(|a| a.operatives.iter().map(|o| o.slot).collect::<Vec<_>>())
            .unwrap_or_default()
            .into_iter()
            .chain(operative_locked_slots(w, CountryId(c)))
            .collect(),
        recruitment_days: w.st.defines.operative_recruitment_days,
    }
}

/// `create_operative_leader = { ... }` for `country`. `bypass_recruitment = no` enters the
/// country's recruitment pool; `yes` joins the agency at once as a ready operative in the
/// lowest free slot, also beyond the slots its upgrades give, as a scripted operative does.
/// A missing or unknown `bypass_recruitment` does nothing (the game leaves it undefined).
pub fn create_operative_leader(w: &mut World, country: CountryId, script: &Script) -> Result<(), ScriptRegistrationError> {
    let spec = OperativeCandidateSpec::from_script(script, None);
    let vctx = CandidateValidationContext { max_countries: Some(aoww_types::cast::to_u16(w.st.n_countries)), valid_traits: None };
    let mut ctx = recruitment_context(w, country.raw());
    if spec.bypass_recruitment.is_yes() {
        ctx.slot_capacity = u8::MAX;
        // Scripted immediate delivery has no training to pause during an upgrade.
        ctx.agency_created = w.alive.get(country.index()).copied().unwrap_or(false)
            && w.people.agency.get(country.index()).and_then(Option::as_ref).is_some_and(|a| a.created);
    }
    match w.intel.recruitment.register_script_candidate(country.raw(), spec, Some(&vctx), &ctx)? {
        RegistrationOutcome::Pooled { .. } => {}
        RegistrationOutcome::Delivered(identity) => join_agency(w, country, &identity),
    }
    Ok(())
}

/// The display name of an operative's identity, if it has one.
pub fn operative_name<'a>(w: &'a World, country: CountryId, operative: &Operative) -> Option<&'a str> {
    let id = OperativeId(operative.identity?);
    w.intel.recruitment.get_delivered(country.raw(), id)?.spec.name.as_ref().map(String::as_str)
}

/// Mean of participating operatives' additive modifiers, including anonymous
/// operatives as zero. Duplicate traits contribute once. This aggregation is an
/// explicit approximation; base operation probabilities remain unchanged without traits.
pub fn operative_operation_chances(w: &World, country: CountryId, op: &RunningOperation, def: &OperationDef) -> (f32, f32) {
    let prefix = operative_modifier_prefix(&def.id);
    if op.operatives.is_empty() {
        return (def.risk_chance, def.extra_chance);
    }
    let mut risk = 0.0;
    let mut outcome = 0.0;
    let risk_key = prefix.map(|prefix| format!("{prefix}_risk"));
    let outcome_key = prefix.map(|prefix| format!("{prefix}_outcome"));
    for slot in &op.operatives {
        outcome += operative_skill_modifier(w, country, *slot, "operation_outcome");
        for id in operative_traits(w, country, *slot) {
            if let Some(t) = w.st.intel_data.operative_traits.get(&id) {
                risk += risk_key.as_ref().and_then(|key| t.modifiers.get(key)).copied().unwrap_or(0.0) as f64;
                outcome += outcome_key.as_ref().and_then(|key| t.modifiers.get(key)).copied().unwrap_or(0.0) as f64;
            }
        }
    }
    let people = op.operatives.len() as f64;
    (
        aoww_types::cast::f64_to_f32((def.risk_chance as f64 * (1.0 + risk / people)).clamp(0.0, 1.0)),
        aoww_types::cast::f64_to_f32((def.extra_chance as f64 * (1.0 + outcome / people)).clamp(0.0, 1.0)),
    )
}

/// Starts at level one, consuming the next level's native cost as other leaders do.
/// Experience is already saved by operative identity; no duplicate level state.
pub fn operative_skill_level(w: &World, country: CountryId, slot: u8) -> Option<u8> {
    let operative = w.people.agency.get(country.index())?.as_ref()?.operatives.iter().find(|o| o.slot == slot)?;
    let mut xp = w
        .intel
        .operative_lifecycle
        .progress
        .iter()
        .find(|p| p.owner == country && p.slot == slot && p.identity == operative.identity)
        .map_or(0, |p| p.xp_milli);
    let mut level = 1u8;
    while let Some(next) = level.checked_add(1).and_then(|n| w.st.intel_data.operative_skills.get(&n)) {
        let cost = aoww_types::cast::f64_to_u64((next.cost * 1000.0).round());
        if xp < cost {
            break;
        }
        xp -= cost;
        level += 1;
    }
    Some(level)
}

/// Derived from the existing saved agency link. Removed is an archive with no live
/// operative; it deliberately does not assert a cause of death or retirement.
pub fn operative_identity_status(w: &World, country: CountryId, id: u64) -> Option<OperativeIdentityStatus> {
    w.intel.recruitment.get_delivered(country.raw(), OperativeId(id))?;
    let operative =
        w.people.agency.get(country.index()).and_then(Option::as_ref).and_then(|a| a.operatives.iter().find(|o| o.identity == Some(id)));
    Some(match operative {
        None => OperativeIdentityStatus::Removed,
        Some(o) => match o.captured {
            Some(captor) => OperativeIdentityStatus::Captured(captor),
            None if o.ready => OperativeIdentityStatus::Ready,
            None => OperativeIdentityStatus::Training,
        },
    })
}

/// Mean additive trait factor in the existing operation reward model.
/// Numeric keys outside supported coverage do not silently acquire effects.
pub fn operative_operation_reward_factor(w: &World, country: CountryId, op: &RunningOperation, key: &str) -> f64 {
    if op.operatives.is_empty() || !operative_modifier_supported(key) {
        return 1.0;
    }
    let total: f64 = op.operatives.iter().map(|slot| operative_modifier(w, country, *slot, key)).sum();
    (1.0 + total / op.operatives.len() as f64).max(0.0)
}

pub fn operative_modifier(w: &World, country: CountryId, slot: u8, key: &str) -> f64 {
    operative_traits(w, country, slot)
        .iter()
        .filter_map(|id| w.st.intel_data.operative_traits.get(id))
        .filter(|def| !def.unsupported.iter().any(|k| k == key))
        .map(|def| def.modifiers.get(key).copied().unwrap_or(0.0) as f64)
        .sum::<f64>()
        + operative_skill_modifier(w, country, slot, key)
}

/// The start-date named operatives (`create_operative_leader` in the country histories)
/// whose `if` limits hold, in country order: a new game's candidates, and the candidates a
/// save from before v110 gets (`pooled_only`: those never did anything, so none can have
/// been recruited, while a `bypass_recruitment = yes` one already joined the old agency).
pub fn add_history_operatives(host: &dyn IntelHost, w: &mut World, pooled_only: bool) {
    let st = Arc::clone(&w.st);
    for (c, ops) in st.history_operatives.iter().enumerate().take(st.n_countries) {
        for op in ops {
            if pooled_only && !OperativeCandidateSpec::from_script(&op.leader, None).bypass_recruitment.is_no() {
                continue;
            }
            if op.limits.iter().all(|l| host.script_trigger(w, l, CountryId(aoww_types::cast::to_u16(c))) == Some(true)) {
                let _ = create_operative_leader(w, CountryId(aoww_types::cast::to_u16(c)), &op.leader);
            }
        }
    }
}

/// The player recruits `candidate` from `owner`'s pool: it fills the lowest free slot as a
/// recruit in progress and joins the agency after the recruitment days. Refusals change
/// nothing.
pub fn recruit_candidate(w: &mut World, owner: CountryId, candidate: u64) -> Result<(), PlayerRecruitError> {
    let mut ctx = recruitment_context(w, owner.raw());
    let generated = generated_operative_candidate(w, owner, candidate);
    if generated {
        ctx.recruitment_days = 0;
    }
    w.intel.recruitment.begin_player_recruit(owner.raw(), CandidateId(candidate), &ctx)?;
    if generated {
        w.intel.operative_lifecycle.generated.retain(|r| r.candidate != candidate);
        for identity in w.intel.recruitment.deliver_ready_country(owner.raw()) {
            join_agency(w, owner, &identity);
        }
    }
    Ok(())
}

/// One day of recruitment for `country`: recruits whose days are done join the agency.
pub fn deliver_recruits(w: &mut World, country: CountryId) {
    for identity in w.intel.recruitment.advance_country(country.raw()) {
        join_agency(w, country, &identity);
    }
}

/// A delivered identity joins the agency as a ready operative in its slot.
fn join_agency(w: &mut World, country: CountryId, identity: &DeliveredIdentity) {
    if let Some(Some(a)) = w.people.agency.get_mut(country.index()) {
        a.operatives.push(Operative {
            slot: identity.slot,
            days_left: 0,
            ready: true,
            captured: None,
            identity: Some(identity.operative_id.0),
        });
    }
}

/// All callers that remove an operative also cancel preparations that need it and
/// detach it from networks. The delivered identity remains an immutable archive.
pub fn remove_operative(host: &dyn IntelHost, w: &mut World, country: CountryId, slot: u8) -> bool {
    detach_operative_actor(w, country, slot);
    let Some(a) = w.people.agency.get_mut(country.index()).and_then(Option::as_mut) else { return false };
    if !a.operatives.iter().any(|o| o.slot == slot) {
        return false;
    }
    a.operatives.retain(|o| o.slot != slot);
    let cancelled = a
        .operations
        .iter()
        .filter(|op| op.def != u16::MAX && op.operatives.contains(&slot))
        .map(|op| (op.def, op.target))
        .collect::<Vec<_>>();
    a.operations.retain_mut(|op| {
        if op.def == u16::MAX {
            op.operatives.retain(|s| *s != slot);
            !op.operatives.is_empty()
        } else {
            !op.operatives.contains(&slot)
        }
    });
    for (def, target) in cancelled {
        finish_intel_preparation(host, w, country, def, target, false);
    }
    remove_operative_progress(w, country, slot);
    forget_network_operative(w, country, slot);
    clear_operative_mission(w, country, slot);
    true
}

pub fn operative_skill_modifier(w: &World, country: CountryId, slot: u8, key: &str) -> f64 {
    operative_skill_level(w, country, slot)
        .and_then(|level| w.st.intel_data.operative_skills.get(&level))
        .and_then(|s| s.modifiers.get(key))
        .copied()
        .unwrap_or(0.0) as f64
}

/// Captured/training/missing operatives cannot continue a network or preparation.
pub fn clean_operative_assignments(host: &dyn IntelHost, w: &mut World, country: CountryId) {
    let Some(a) = w.people.agency.get_mut(country.index()).and_then(Option::as_mut) else { return };
    let ready: Vec<u8> = a.operatives.iter().filter(|o| o.ready && o.captured.is_none()).map(|o| o.slot).collect();
    let mut cancelled = Vec::new();
    a.operations.retain_mut(|op| {
        if !w.alive.get(op.target as usize).copied().unwrap_or(false) || op.target == country {
            if op.def != u16::MAX {
                cancelled.push((op.def, op.target));
            }
            return false;
        }
        if op.def == u16::MAX {
            op.operatives.retain(|slot| ready.contains(slot));
            !op.operatives.is_empty()
        } else {
            let keep = !op.operatives.is_empty() && op.operatives.iter().all(|slot| ready.contains(slot));
            if !keep {
                cancelled.push((op.def, op.target));
            }
            keep
        }
    });
    for (def, target) in cancelled {
        finish_intel_preparation(host, w, country, def, target, false);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperativeIdentityStatus {
    Training,
    Ready,
    Captured(u16),
    Removed,
}

/// Deepest script nesting a saved candidate may have; a deeper one is a corrupt file.
const MAX_SCRIPT_DEPTH: u32 = 64;

fn op_code(op: Op) -> u8 {
    use Op::{Eq, EqEq, Ge, Gt, Le, Lt, Ne, None};
    match op {
        None => 0,
        Eq => 1,
        EqEq => 2,
        Ne => 3,
        Lt => 4,
        Gt => 5,
        Le => 6,
        Ge => 7,
    }
}

fn op_of(code: u8) -> Option<Op> {
    use Op::{Eq, EqEq, Ge, Gt, Le, Lt, Ne, None};
    [None, Eq, EqEq, Ne, Lt, Gt, Le, Ge].get(code as usize).copied()
}

/// A candidate's script body, item by item (key, operator, scalar or nested block).
fn items_state(b: &mut Bin, items: &mut Vec<PreservedScriptItem>, depth: u32) {
    if depth > MAX_SCRIPT_DEPTH {
        b.fail("operative candidate script nests too deep");
        return;
    }
    let blank = || PreservedScriptItem { key: None, op: Op::None, value: PreservedScriptValue::Scalar(String::new()) };
    b.list(items, blank, |b, item| {
        b.item(&mut item.key);
        let mut op = op_code(item.op);
        b.num(&mut op);
        match op_of(op) {
            Some(op) => item.op = op,
            None => b.fail("invalid operator in an operative candidate"),
        }
        let mut block = matches!(item.value, PreservedScriptValue::Block(_));
        b.boolean(&mut block);
        if !b.writing() {
            item.value = if block { PreservedScriptValue::Block(Vec::new()) } else { PreservedScriptValue::Scalar(String::new()) };
        }
        match &mut item.value {
            PreservedScriptValue::Scalar(text) => b.string(text),
            PreservedScriptValue::Block(inner) => items_state(b, inner, depth + 1),
        }
    });
}

fn script_of(items: &[PreservedScriptItem]) -> Script {
    Script {
        items: items
            .iter()
            .map(|item| ScriptItem {
                key: item.key.clone(),
                op: item.op,
                value: match &item.value {
                    PreservedScriptValue::Scalar(text) => ScriptValue::Scalar(text.clone()),
                    PreservedScriptValue::Block(inner) => ScriptValue::Block(script_of(inner)),
                },
            })
            .collect(),
    }
}

/// A candidate specification is saved as the script it was parsed from, its source and its
/// diagnostics; loading parses the script again, which rebuilds every other field.
fn spec_state(b: &mut Bin, spec: &mut OperativeCandidateSpec) {
    items_state(b, &mut spec.raw_items, 0);
    b.item(&mut spec.source);
    b.vec(&mut spec.diagnostics);
    if !b.writing() && !b.is_err() {
        let diagnostics = std::mem::take(&mut spec.diagnostics);
        *spec = OperativeCandidateSpec::from_script(&script_of(&spec.raw_items), spec.source.as_deref());
        spec.diagnostics = diagnostics;
    }
}

/// The recruitment pool, recruits in progress and delivered identities.
pub fn state_operative_recruitment(w: &mut World, b: &mut Bin) {
    let mut snap = if b.writing() {
        w.intel.recruitment.snapshot()
    } else {
        RuntimeSnapshot {
            pool: PoolSnapshot { next_candidate_id: 1, entries: Vec::new() },
            next_operative_id: 1,
            in_flight: Vec::new(),
            delivered: Vec::new(),
        }
    };
    let spec = OperativeCandidateSpec::default;
    b.num(&mut snap.pool.next_candidate_id);
    b.list(
        &mut snap.pool.entries,
        || SnapshotEntry { country: 0, candidate: OperativeCandidate { id: CandidateId(0), country: 0, spec: spec() } },
        |b, e| {
            b.num(&mut e.country);
            b.num(&mut e.candidate.id.0);
            e.candidate.country = e.country;
            spec_state(b, &mut e.candidate.spec);
        },
    );
    b.num(&mut snap.next_operative_id);
    let record = || RecruitInProgress { candidate_id: CandidateId(0), country: 0, spec: spec(), slot: 0, days_left: 0 };
    b.list(
        &mut snap.in_flight,
        || InFlightEntry { country: 0, record: record() },
        |b, e| {
            b.num(&mut e.country);
            e.record.country = e.country;
            b.num(&mut e.record.candidate_id.0);
            b.num(&mut e.record.slot);
            b.num(&mut e.record.days_left);
            spec_state(b, &mut e.record.spec);
        },
    );
    let identity = || DeliveredIdentity { operative_id: OperativeId(0), candidate_id: CandidateId(0), country: 0, spec: spec(), slot: 0 };
    b.list(
        &mut snap.delivered,
        || DeliveredEntry { country: 0, identity: identity() },
        |b, e| {
            b.num(&mut e.country);
            e.identity.country = e.country;
            b.num(&mut e.identity.operative_id.0);
            b.num(&mut e.identity.candidate_id.0);
            b.num(&mut e.identity.slot);
            spec_state(b, &mut e.identity.spec);
        },
    );
    if b.writing() || b.is_err() {
        return;
    }
    match OperativeRecruitmentRuntime::restore(snap, Some(aoww_types::cast::to_u16(w.st.n_countries))) {
        Ok(runtime) => w.intel.recruitment = runtime,
        Err(e) => {
            b.fail(&format!("invalid operative recruitment: {e}"));
            return;
        }
    }
    // An agency operative names a delivered identity of its own country, at most once.
    for (c, a) in w.people.agency.iter().enumerate() {
        let Some(a) = a else {
            if w.intel.recruitment.in_flight_count(aoww_types::cast::to_u16(c)) > 0 {
                b.fail("an operative recruit has no agency");
                return;
            }
            continue;
        };
        let ids: Vec<u64> = a.operatives.iter().filter_map(|o| o.identity).collect();
        let unknown = ids.iter().any(|&id| w.intel.recruitment.get_delivered(aoww_types::cast::to_u16(c), OperativeId(id)).is_none());
        let repeated = ids.iter().enumerate().any(|(i, id)| ids.get(..i).is_some_and(|prefix| prefix.contains(id)));
        if unknown || repeated {
            b.fail("an operative names an identity its country never received");
            return;
        }
        let slots: Vec<u8> = a.operatives.iter().map(|o| o.slot).collect();
        let recruiting = w.intel.recruitment.in_flight_slots(aoww_types::cast::to_u16(c));
        if slots.iter().enumerate().any(|(i, slot)| slots.get(..i).is_some_and(|prefix| prefix.contains(slot)) || recruiting.contains(slot))
        {
            b.fail("operative slots overlap live operatives or recruits");
            return;
        }
        for o in &a.operatives {
            if o.identity
                .and_then(|id| w.intel.recruitment.get_delivered(aoww_types::cast::to_u16(c), OperativeId(id)))
                .is_some_and(|identity| identity.slot != o.slot)
            {
                b.fail("operative identity and live slot disagree");
                return;
            }
            if o.captured.is_some_and(|t| o.ready || t == aoww_types::cast::to_u16(c) || t as usize >= w.st.n_countries) {
                b.fail("invalid captured operative state");
                return;
            }
        }
    }
}
