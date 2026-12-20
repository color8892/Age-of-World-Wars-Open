//! Targeted decision instances and their daily lifecycle state (engine rule,
//! docs/country.md#targeted-lifecycle-rule). State and day timer are authoritative;
//! `targeted_active` / `taken` / `cooldowns` are front-end projections, never decoded back.
use super::{PoliticsHost, World};
use crate::targeted_decision_candidates::TargetId;
use crate::targeted_decisions::target_scope;
use aoww_data::modifiers::{ordinary_constant_raw, whole_units};
use aoww_data::targeted_decision_data::TargetedDecisionRecord;
use aoww_types::CountryId;
use aoww_world::state::targeted_decision_runtime::ActiveTargetedDecision;
use aoww_world::variable_store::VariableStore;

pub use aoww_world::state::targeted_runtime_state::TargetedRuntimeInstance;

/// The first day on which a cooldown with `timer` days left no longer blocks: the daily
/// update ends it when the timer reaches zero, and a timer of zero or less at the next update.
pub fn cooldown_end_day(day: u32, timer: Option<i32>) -> u32 {
    day.saturating_add(aoww_types::cast::to_u32(timer.unwrap_or(0).max(1)))
}

pub fn targeted_runtime_instance<'a>(
    w: &'a World,
    owner: CountryId,
    category: &str,
    decision: &str,
    target: TargetId,
) -> Option<&'a TargetedRuntimeInstance> {
    w.statecraft
        .targeted
        .runtime
        .get(owner.index())?
        .iter()
        .find(|row| row.category_id == category && row.decision_id == decision && row.target == target)
}

pub fn targeted_definition(w: &World, category: &str, decision: &str) -> Result<(u32, TargetedDecisionRecord), String> {
    let mut records =
        w.st.targeted_decisions.records.iter().enumerate().filter(|(_, row)| row.category_id == category && row.decision_id == decision);
    let (at, record) = records.next().ok_or("unknown targeted definition")?;
    if records.next().is_some() {
        return Err("ambiguous targeted definition publication".into());
    }
    if let Some(error) = &record.native_lifecycle_error {
        return Err(error.clone());
    }
    Ok((aoww_types::cast::to_u32(at), record.clone()))
}

/// `activate_targeted_decision`: a missing instance is created available; an instance
/// in cooldown restarts as available with a fresh timer (the timeout for a timed
/// instance, 0 otherwise), which also clears an unknown cooldown timer. An available or
/// active instance is left as it is.
pub fn reenable_targeted_instance(w: &mut World, owner: CountryId, category: &str, decision: &str, target: TargetId) -> Result<(), String> {
    let (definition, record) = targeted_definition(w, category, decision)?;
    let Some(at) = targeted_runtime_at(w, owner, definition, target) else {
        return materialize_targeted_instance(w, owner, category, decision, target);
    };
    if w.statecraft
        .targeted
        .runtime
        .get(owner.index())
        .and_then(|rows| rows.get(at))
        .is_none_or(|row| row.state != TargetedRuntimeInstance::COOLDOWN)
    {
        return Ok(());
    }
    let timer = if record.native_timerful { targeted_timer_number(w, owner, &record, true, "timeout")? } else { 0 };
    let day = w.day;
    if let Some(row) = w.statecraft.targeted.runtime.get_mut(owner.index()).and_then(|rows| rows.get_mut(at)) {
        row.timer = Some(timer);
        row.state = TargetedRuntimeInstance::AVAILABLE;
        row.unresolved = None;
        row.started_day = day;
    }
    sync_targeted_projection(w, owner);
    Ok(())
}

pub fn sync_all_targeted_projections(w: &mut World) {
    for owner in 0..aoww_types::cast::to_u16(w.st.n_countries) {
        sync_targeted_projection(w, CountryId(owner));
    }
}

/// Creates an available instance. Selection itself only finds an existing instance; the
/// candidate check that admits a target belongs to the caller (launch or activation).
pub fn materialize_targeted_instance(
    w: &mut World,
    owner: CountryId,
    category: &str,
    decision: &str,
    target: TargetId,
) -> Result<(), String> {
    if owner.index() >= w.st.n_countries || target_scope(w, target).is_none() {
        return Err("invalid targeted instance identity".into());
    }
    let (definition, record) = targeted_definition(w, category, decision)?;
    if targeted_runtime_at(w, owner, definition, target).is_some() {
        return Ok(());
    }
    let timer = if record.native_timerful { targeted_timer_number(w, owner, &record, true, "timeout")? } else { 0 };
    if let Some(rows) = w.statecraft.targeted.runtime.get_mut(owner.index()) {
        rows.push(TargetedRuntimeInstance {
            definition,
            source_file: record.source_file,
            category_id: category.into(),
            decision_id: decision.into(),
            target,
            timed: record.native_timerful,
            state: TargetedRuntimeInstance::AVAILABLE,
            timer: Some(timer),
            unresolved: None,
            started_day: w.day,
        });
    }
    sync_targeted_projection(w, owner);
    Ok(())
}

pub fn targeted_runtime_at(w: &World, owner: CountryId, definition: u32, target: TargetId) -> Option<usize> {
    w.statecraft.targeted.runtime.get(owner.index())?.iter().position(|row| row.definition == definition && row.target == target)
}

/// Timer operands are script numbers (docs/scripting.md#script-numbers); computed expressions
/// without a known value stay unresolved.
/// Engine rule: a timer variable written only through the float view (start-date history,
/// `add_to_variable`) is read when it is an exact multiple of the raw unit, such as a whole
/// number of days; anything else stays unresolved. Without this a history value like China's
/// `CHI_accelerate_rural_tutelage_decision_removal_time = 35` left the decision unresolved and,
/// with it, every national modifier of the country.
fn exact_legacy_raw(vars: &VariableStore, token: &str) -> Option<i64> {
    let value = vars.iter().find(|(name, _)| name.eq_ignore_ascii_case(token)).map(|(_, v)| *v)?;
    let raw = value * 100_000.0;
    (raw.is_finite() && raw.abs() < 9.0e18 && (raw - raw.round()).abs() < 1e-6).then(|| aoww_types::cast::f64_to_i64(raw.round()))
}

pub fn targeted_timer_number(
    w: &World,
    owner: CountryId,
    record: &TargetedDecisionRecord,
    timeout: bool,
    key: &str,
) -> Result<i32, String> {
    let source = if timeout { record.native_timeout_source() } else { record.native_timer_source(key) };
    let Some(source) = source else {
        return Ok(0);
    };
    if let Some(error) = &source.error {
        return Err(error.clone());
    }
    let token = source.value.original_scalar().ok_or("targeted timer expression is not a represented raw scalar")?;
    let token = if token.starts_with('@') {
        source.constants.get(token).map(String::as_str).ok_or("unresolved targeted timer file constant")?
    } else {
        token
    };
    let raw = ordinary_constant_raw(token)
        .or_else(|| {
            VariableStore::is_custom_name(token)
                .then(|| {
                    let vars = w.script_vars.country_vars.get(owner.index())?;
                    vars.known_raw(token).or_else(|| exact_legacy_raw(vars, token))
                })
                .flatten()
        })
        .ok_or_else(|| format!("unresolved targeted timer raw operand: {key}/{token}"))?;
    // Engine rule (docs/scripting.md#script-numbers): whole days, truncated toward zero; a value
    // outside the day range is an error rather than a wrapped number.
    whole_units(raw).ok_or_else(|| format!("targeted timer out of range: {key}/{token}"))
}

pub use aoww_world::shared_reads::selected_targeted_instances;

pub fn targeted_runtime_failure(
    w: &mut World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    definition: u32,
    target: TargetId,
    error: String,
) -> String {
    if let Some(at) = targeted_runtime_at(w, owner, definition, target)
        && let Some(row) = w.statecraft.targeted.runtime.get_mut(owner.index()).and_then(|rows| rows.get_mut(at))
    {
        row.unresolved = Some(error.clone());
        row.timer = None;
    }
    host.note_reward_failure(w, owner, "targeted_runtime_unresolved");
    sync_targeted_projection(w, owner);
    host.refresh_country_mods_of(w, owner.raw());
    error
}

pub fn sync_targeted_projection(w: &mut World, owner: CountryId) {
    let Some(rows) = w.statecraft.targeted.runtime.get(owner.index()) else {
        return;
    };
    let mut active = Vec::new();
    let mut taken = Vec::new();
    let mut cooldowns = Vec::new();
    for row in rows {
        if let Some(record) = w.st.targeted_decisions.records.get(row.definition as usize) {
            if record.fire_only_once && row.state != TargetedRuntimeInstance::AVAILABLE {
                taken.push((row.category_id.clone(), row.decision_id.clone(), row.target));
            }
            if row.state == TargetedRuntimeInstance::COOLDOWN {
                cooldowns.push((row.category_id.clone(), row.decision_id.clone(), cooldown_end_day(w.day, row.timer)));
            }
        }
        // A timed instance shows while its timeout runs; any instance shows while active.
        let waiting = row.timed && row.state == TargetedRuntimeInstance::AVAILABLE;
        if row.state != TargetedRuntimeInstance::ACTIVE && !waiting {
            continue;
        }
        let end_day = match row.timer {
            Some(timer) if timer < 0 && row.state == TargetedRuntimeInstance::ACTIVE => u32::MAX,
            Some(timer) => w.day.saturating_add(aoww_types::cast::to_u32(timer.max(1))),
            None => u32::MAX,
        };
        active.push(ActiveTargetedDecision {
            category_id: row.category_id.clone(),
            decision_id: row.decision_id.clone(),
            target: row.target,
            started_day: row.started_day,
            end_day,
            mission: waiting,
        });
    }
    if let Some(slot) = w.statecraft.targeted.active.get_mut(owner.index()) {
        *slot = active;
    }
    // Legacy front-end lists are projections too, not replay ledgers.
    if let Some(slot) = w.statecraft.targeted.taken.get_mut(owner.index()) {
        *slot = taken;
    }
    if let Some(slot) = w.statecraft.targeted.cooldowns.get_mut(owner.index()) {
        *slot = cooldowns;
    }
}
