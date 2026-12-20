//! The daily targeted decision lifecycle (engine rule, docs/country.md#targeted-lifecycle-rule):
//! available -> active -> cooldown, timers in whole days, callbacks in one fixed order.
//! The daily update visits countries in index order and, within a country, the instances
//! that existed when the update began, in creation order. Each call is one day.
use super::{Arc, PoliticsHost, World};
use crate::targeted_decision_candidates::TargetId;
use crate::targeted_decision_runtime::TargetedFinishKind;
use crate::targeted_decisions::target_scope;
use crate::targeted_runtime_state::{
    TargetedRuntimeInstance, sync_targeted_projection, targeted_runtime_at, targeted_runtime_failure, targeted_timer_number,
};
use aoww_data::targeted_decision_data::TargetedDecisionRecord;
use aoww_script::Script;
use aoww_types::CountryId;

const AVAILABLE: u8 = TargetedRuntimeInstance::AVAILABLE;
const ACTIVE: u8 = TargetedRuntimeInstance::ACTIVE;
const COOLDOWN: u8 = TargetedRuntimeInstance::COOLDOWN;

pub fn targeted_gate(
    w: &mut World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    target: TargetId,
    script: &Option<Script>,
    absent: bool,
) -> Result<bool, String> {
    let Some(script) = script else {
        return Ok(absent);
    };
    let scope = target_scope(w, target).ok_or("invalid retained targeted scope")?;
    host.targeted_invocation_trigger(w, script, owner, Some(scope)).ok_or_else(|| "unresolved targeted lifecycle condition".into())
}

pub fn targeted_visible_at(
    w: &mut World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    target: TargetId,
    record: &TargetedDecisionRecord,
    cat_idx: usize,
) -> Result<bool, String> {
    let st = Arc::clone(&w.st);
    if let Some(cat_visible) = st.decision_data.categories.get(cat_idx).and_then(|row| row.visible.as_ref()) {
        let scope = target_scope(w, target).ok_or("invalid retained targeted scope")?;
        let ok = host
            .targeted_invocation_trigger(w, cat_visible, owner, Some(scope))
            .ok_or_else(|| "unresolved targeted lifecycle condition".to_string())?;
        if !ok {
            return Ok(false);
        }
    }
    targeted_gate(w, host, owner, target, &record.visible, true)
}

pub fn targeted_visible(
    w: &mut World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    target: TargetId,
    record: &TargetedDecisionRecord,
) -> Result<bool, String> {
    let cat_idx = w.st.decision_data.categories.iter().position(|row| row.id == record.category_id).unwrap_or(usize::MAX);
    targeted_visible_at(w, host, owner, target, record, cat_idx)
}

pub fn targeted_available_at(
    w: &mut World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    target: TargetId,
    record: &TargetedDecisionRecord,
    cat_idx: usize,
) -> Result<bool, String> {
    let st = Arc::clone(&w.st);
    if let Some(category) = st.decision_data.categories.get(cat_idx).and_then(|row| row.available.as_ref()) {
        let allowed = host.targeted_invocation_trigger(w, category, owner, None).ok_or("unresolved category available")?;
        if !allowed {
            return Ok(false);
        }
    }
    targeted_gate(w, host, owner, target, &record.available, true)
}

pub fn targeted_available(
    w: &mut World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    target: TargetId,
    record: &TargetedDecisionRecord,
) -> Result<bool, String> {
    let cat_idx = w.st.decision_data.categories.iter().position(|row| row.id == record.category_id).unwrap_or(usize::MAX);
    targeted_available_at(w, host, owner, target, record, cat_idx)
}

/// Cancellation: `cancel_if_not_visible` is checked before `cancel_trigger`.
pub fn targeted_cancel_due(
    w: &mut World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    target: TargetId,
    record: &TargetedDecisionRecord,
) -> Result<bool, String> {
    if record.cancel_if_not_visible && !targeted_visible(w, host, owner, target, record)? {
        return Ok(true);
    }
    targeted_gate(w, host, owner, target, &record.cancel_trigger, false)
}

pub fn targeted_callback(
    world: &mut World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    target: TargetId,
    record: &TargetedDecisionRecord,
    kind: TargetedFinishKind,
) -> Result<(), String> {
    let script = match kind {
        TargetedFinishKind::Complete => &record.complete_effect,
        TargetedFinishKind::Remove => &record.remove_effect,
        TargetedFinishKind::Cancel => &record.cancel_effect,
        TargetedFinishKind::Timeout => &record.timeout_effect,
    };
    if let Some(script) = script {
        let scope = target_scope(world, target).ok_or("missing retained targeted callback scope")?;
        host.with_targeted_invocation(world, owner, Some(scope), &mut |w| {
            host.observe_targeted_callback(w, owner, target, record, kind);
            host.run_effects(w, script, owner);
        })?;
    }
    Ok(())
}

fn instance_at(w: &World, owner: CountryId, definition: u32, target: TargetId) -> Result<usize, String> {
    targeted_runtime_at(w, owner, definition, target).ok_or_else(|| "targeted instance removed by callback".into())
}

fn set_targeted_state(w: &mut World, owner: CountryId, definition: u32, target: TargetId, state: u8) -> Result<(), String> {
    let at = instance_at(w, owner, definition, target)?;
    let day = w.day;
    let row = w
        .statecraft
        .targeted
        .runtime
        .get_mut(owner.index())
        .and_then(|rows| rows.get_mut(at))
        .ok_or("targeted instance removed by callback")?;
    row.state = state;
    row.unresolved = None;
    if state == ACTIVE {
        row.started_day = day;
    }
    sync_targeted_projection(w, owner);
    Ok(())
}

fn set_targeted_timer(w: &mut World, owner: CountryId, definition: u32, target: TargetId, timer: i32) -> Result<(), String> {
    let at = instance_at(w, owner, definition, target)?;
    let row = w
        .statecraft
        .targeted
        .runtime
        .get_mut(owner.index())
        .and_then(|rows| rows.get_mut(at))
        .ok_or("targeted instance removed by callback")?;
    row.timer = Some(timer);
    sync_targeted_projection(w, owner);
    Ok(())
}

fn current_state(w: &World, owner: CountryId, definition: u32, target: TargetId) -> Result<u8, String> {
    let at = instance_at(w, owner, definition, target)?;
    let row =
        w.statecraft.targeted.runtime.get(owner.index()).and_then(|rows| rows.get(at)).ok_or("targeted instance removed by callback")?;
    Ok(row.state)
}

/// Days of an active phase: `days_remove`, or `fallback` when the definition has none.
/// Zero is raised to the one-day minimum; a negative count means no end.
fn active_days(w: &World, owner: CountryId, record: &TargetedDecisionRecord, fallback: Option<i32>) -> Result<i32, String> {
    let days = match fallback {
        Some(days) if record.native_timer_source("days_remove").is_none() => days,
        _ => targeted_timer_number(w, owner, record, false, "days_remove")?,
    };
    Ok(if days == 0 { 1 } else { days })
}

/// Enter cooldown for `days_re_enable` days and refresh the owner's modifiers.
fn enter_cooldown(
    w: &mut World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    definition: u32,
    target: TargetId,
    record: &TargetedDecisionRecord,
) -> Result<(), String> {
    set_targeted_state(w, owner, definition, target, COOLDOWN)?;
    let timer = targeted_timer_number(w, owner, record, false, "days_re_enable")?;
    set_targeted_timer(w, owner, definition, target, timer)?;
    host.refresh_country_mods_of(w, owner.raw());
    Ok(())
}

/// Manual selection (the take command): `complete_effect` runs while the instance is still
/// available with its old timer; then the instance becomes active and `days_remove` is read,
/// after the callback, so the callback can set the duration.
pub fn select_targeted(
    w: &mut World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    definition: u32,
    target: TargetId,
    record: &TargetedDecisionRecord,
) -> Result<i32, String> {
    let at = targeted_runtime_at(w, owner, definition, target).ok_or("targeted runtime has not been materialized")?;
    let row = w
        .statecraft
        .targeted
        .runtime
        .get(owner.index())
        .and_then(|rows| rows.get(at))
        .ok_or("targeted runtime has not been materialized")?;
    if row.state != AVAILABLE || row.unresolved.is_some() {
        return Err("targeted runtime is not available".into());
    }
    if record.native_timerful && !record.selectable_mission {
        return Err("timed nonselectable runtime has no manual selection route".into());
    }
    targeted_callback(w, host, owner, target, record, TargetedFinishKind::Complete)?;
    set_targeted_state(w, owner, definition, target, ACTIVE)?;
    host.refresh_country_mods_of(w, owner.raw());
    let timer = active_days(w, owner, record, None)?;
    set_targeted_timer(w, owner, definition, target, timer)?;
    Ok(timer)
}

/// A mission's outcome. The unfavourable one (a good mission timing out, a bad one
/// completing) becomes active for `days_remove` days, or `MISSION_REMOVE_FROM_INTERFACE_DEFAULT`
/// days without one; the favourable one goes straight to cooldown. The state is written
/// before the callback runs, the timer after it.
fn mission_outcome(
    w: &mut World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    definition: u32,
    target: TargetId,
    record: &TargetedDecisionRecord,
    kind: TargetedFinishKind,
) -> Result<(), String> {
    let unfavourable = (kind == TargetedFinishKind::Timeout) == record.is_good;
    let state = if unfavourable { ACTIVE } else { COOLDOWN };
    set_targeted_state(w, owner, definition, target, state)?;
    targeted_callback(w, host, owner, target, record, kind)?;
    // The callback may have restarted the instance (activation of a cooldown): it stays so.
    let state = current_state(w, owner, definition, target)?;
    let timer = match state {
        // The interface default is read only when the definition has no `days_remove`.
        ACTIVE if record.native_timer_source("days_remove").is_some() => active_days(w, owner, record, None)?,
        ACTIVE => active_days(
            w,
            owner,
            record,
            Some(w.st.defines.decision_runtime.interface_days.ok_or("unresolved mission interface-days define")?),
        )?,
        COOLDOWN => targeted_timer_number(w, owner, record, false, "days_re_enable")?,
        _ => return Ok(()),
    };
    set_targeted_timer(w, owner, definition, target, timer)?;
    host.refresh_country_mods_of(w, owner.raw());
    Ok(())
}

/// One day of a cooldown: it ends on the update where its timer reaches zero (at once when
/// it is zero or less) and the instance is available again with a fresh timer.
/// `fire_only_once` instances never leave cooldown on their own.
fn cooldown_day(
    w: &mut World,
    owner: CountryId,
    definition: u32,
    target: TargetId,
    record: &TargetedDecisionRecord,
    timer: i32,
) -> Result<(), String> {
    if record.fire_only_once {
        return Ok(());
    }
    if timer > 1 {
        return set_targeted_timer(w, owner, definition, target, timer - 1);
    }
    let fresh = if record.native_timerful { targeted_timer_number(w, owner, record, true, "timeout")? } else { 0 };
    set_targeted_timer(w, owner, definition, target, fresh)?;
    set_targeted_state(w, owner, definition, target, AVAILABLE)
}

/// One day of an active instance: cancellation (not for `days_mission_timeout` missions,
/// whose outcome is final), then `remove_trigger`, then the countdown. A negative timer
/// never runs out. Natural expiry runs `remove_effect` for a decision; a timed instance
/// ends quietly.
fn active_day(
    w: &mut World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    definition: u32,
    target: TargetId,
    record: &TargetedDecisionRecord,
    timer: i32,
) -> Result<(), String> {
    let kind = if !record.native_mission && targeted_cancel_due(w, host, owner, target, record)? {
        Some(TargetedFinishKind::Cancel)
    } else if targeted_gate(w, host, owner, target, &record.remove_trigger, false)? {
        Some(TargetedFinishKind::Remove)
    } else if timer < 0 {
        return Ok(());
    } else {
        let left = timer.saturating_sub(1).max(0);
        set_targeted_timer(w, owner, definition, target, left)?;
        if left > 0 {
            return Ok(());
        }
        (!record.native_timerful).then_some(TargetedFinishKind::Remove)
    };
    if let Some(kind) = kind {
        targeted_callback(w, host, owner, target, record, kind)?;
    }
    enter_cooldown(w, host, owner, definition, target, record)
}

/// One day of an available timed instance (a mission or timed decision): cancellation,
/// then automatic completion when it is not selectable and `available` holds, then the
/// timeout countdown, which times out on the update where it reaches zero. An available
/// instance without a timeout waits for the take command.
fn available_day(
    w: &mut World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    definition: u32,
    target: TargetId,
    record: &TargetedDecisionRecord,
    timer: i32,
) -> Result<(), String> {
    if !record.native_timerful {
        return Ok(());
    }
    if targeted_cancel_due(w, host, owner, target, record)? {
        targeted_callback(w, host, owner, target, record, TargetedFinishKind::Cancel)?;
        return enter_cooldown(w, host, owner, definition, target, record);
    }
    if !record.selectable_mission && targeted_available(w, host, owner, target, record)? {
        return mission_outcome(w, host, owner, definition, target, record, TargetedFinishKind::Complete);
    }
    let left = timer.saturating_sub(1).max(0);
    set_targeted_timer(w, owner, definition, target, left)?;
    if left > 0 {
        return Ok(());
    }
    mission_outcome(w, host, owner, definition, target, record, TargetedFinishKind::Timeout)
}

fn advance_targeted_instance(
    w: &mut World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    definition: u32,
    target: TargetId,
) -> Result<(), String> {
    let at = targeted_runtime_at(w, owner, definition, target).ok_or("missing targeted runtime")?;
    let row = w.statecraft.targeted.runtime.get(owner.index()).and_then(|rows| rows.get(at)).cloned().ok_or("missing targeted runtime")?;
    if let Some(error) = row.unresolved {
        return Err(error);
    }
    let record = w.st.targeted_decisions.records.get(definition as usize).cloned().ok_or("missing targeted definition")?;
    let timer = row.timer.ok_or("unresolved targeted day timer")?;
    match row.state {
        COOLDOWN => cooldown_day(w, owner, definition, target, &record, timer),
        ACTIVE => active_day(w, host, owner, definition, target, &record, timer),
        AVAILABLE => available_day(w, host, owner, definition, target, &record, timer),
        _ => Err("invalid retained targeted state".into()),
    }
}

/// The daily update. The instances to visit are fixed when the update begins: an instance
/// a callback creates is first updated the next day, in whichever country it belongs to.
/// An instance whose update meets an unknown keeps its committed prefix and stays unresolved.
pub fn advance_targeted_runtime(w: &mut World, host: &dyn PoliticsHost) {
    let visits: Vec<Vec<(u32, TargetId)>> =
        w.statecraft.targeted.runtime.iter().map(|rows| rows.iter().map(|row| (row.definition, row.target)).collect()).collect();
    for (owner, rows) in visits.into_iter().enumerate() {
        let owner = CountryId(aoww_types::cast::to_u16(owner));
        for (definition, target) in rows {
            if targeted_runtime_at(w, owner, definition, target).is_none() {
                continue;
            }
            if let Err(error) = advance_targeted_instance(w, host, owner, definition, target) {
                targeted_runtime_failure(w, host, owner, definition, target, error);
            }
        }
        sync_targeted_projection(w, owner);
    }
}
