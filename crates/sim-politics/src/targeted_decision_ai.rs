//! Deterministic targeted-decision AI: supported ai_will_do weights, live gates, one launch/day.
use super::{Arc, PoliticsHost, World};
use crate::targeted_decision_candidates::TargetId;
use crate::targeted_decision_frontend::par_best_targeted_ai_candidate;
use crate::targeted_decision_runtime::TargetScope;
use crate::targeted_decisions::{target_scope, with_from};
use aoww_script::{Op, Script, ScriptItem, ScriptValue};
use aoww_types::CountryId;

#[derive(Clone, Debug, PartialEq)]
pub enum TargetedAiWeight {
    Weight(f64),
    /// Unsupported script structure/numbers or undecidable conditions: never a positive weight.
    Unsupported(String),
    Absent,
}

/// Evaluates the already-loaded raw ai_will_do AST in ROOT/FROM scope.
/// Supports base factor, ordered modifier factor/add, existing known triggers and numbers.
pub fn targeted_ai_weight(
    w: &mut World,
    host: &dyn PoliticsHost,
    actor: u16,
    category: &str,
    decision: &str,
    target: TargetId,
) -> TargetedAiWeight {
    let st = Arc::clone(&w.st);
    let Some(record) = st.targeted_decisions.find_record(category, decision) else {
        return TargetedAiWeight::Absent;
    };
    let Some(value) = record.raw_body.get("ai_will_do") else {
        return TargetedAiWeight::Absent;
    };
    targeted_ai_weight_value(w, host, actor, value, target)
}

/// Stable country/decision/target order; highest positive weight wins (ties keep first).
/// Eligibility is rebuilt for each country and launch rechecks resources after earlier effects.
pub fn ai_targeted_decisions(w: &mut World, host: &dyn PoliticsHost) {
    for actor in 0..aoww_types::cast::to_u16(w.st.n_countries) {
        if w.session.human_country == Some(actor)
            || !w.alive.get(actor as usize).copied().unwrap_or(false)
            || w.statecraft.targeted.uses.get(actor as usize).is_some_and(|uses| uses.iter().any(|u| u.launched_day == w.day))
        {
            continue;
        }
        let st = Arc::clone(&w.st);
        let (mut best, fallbacks) = {
            let _profile = host.profile_scope("targeted_ai.offers");
            par_best_targeted_ai_candidate(w, host, actor, |rec_idx, target, plan| {
                targeted_ai_weight_at_ro(w, host, actor, rec_idx, target, plan)
            })
        };
        for (rec_idx, target) in fallbacks {
            if let TargetedAiWeight::Weight(weight) = {
                let _profile = host.profile_scope("targeted_ai.weights");
                targeted_ai_weight_at(w, host, actor, rec_idx, target)
            } && weight > 0.0
            {
                let beats = match best {
                    None => true,
                    Some((best_w, best_idx, best_target)) => {
                        weight > best_w
                            || (weight == best_w && {
                                if let (Some(record), Some(best_rec)) =
                                    (st.targeted_decisions.records.get(rec_idx), st.targeted_decisions.records.get(best_idx))
                                {
                                    (&record.category_id, &record.decision_id, target)
                                        < (&best_rec.category_id, &best_rec.decision_id, best_target)
                                } else {
                                    false
                                }
                            })
                    }
                };
                if beats {
                    best = Some((weight, rec_idx, target));
                }
            }
        }
        if let Some((_, rec_idx, target)) = best
            && let Some(record) = st.targeted_decisions.records.get(rec_idx)
        {
            let _profile = host.profile_scope("targeted_ai.launch_command");
            // AI offers are best-effort and are re-evaluated on the next day.
            host.apply_take_targeted_decision(w, CountryId(actor), record.category_id.clone(), record.decision_id.clone(), target);
        }
    }
}

pub fn targeted_ai_weight_at(w: &mut World, host: &dyn PoliticsHost, actor: u16, rec_idx: usize, target: TargetId) -> TargetedAiWeight {
    let st = Arc::clone(&w.st);
    let Some(record) = st.targeted_decisions.records.get(rec_idx) else {
        return TargetedAiWeight::Absent;
    };
    let Some(value) = record.raw_body.get("ai_will_do") else {
        return TargetedAiWeight::Absent;
    };
    targeted_ai_weight_value(w, host, actor, value, target)
}

fn targeted_ai_weight_value(
    world: &mut World,
    host: &dyn PoliticsHost,
    actor: u16,
    value: &ScriptValue,
    target: TargetId,
) -> TargetedAiWeight {
    let Some(script) = value.as_block() else {
        return TargetedAiWeight::Unsupported("ai_will_do is not a block".into());
    };
    let Some(scope) = target_scope(world, target) else {
        return TargetedAiWeight::Unsupported("invalid target".into());
    };
    with_from(world, Some(scope), |w| match targeted_weight_script(w, host, script, actor) {
        Ok(weight) => TargetedAiWeight::Weight(weight.max(0.0)),
        Err(reason) => TargetedAiWeight::Unsupported(reason),
    })
}

/// Read-only AI weight evaluation using `targeted_invocation_trigger` (no `World` mutation).
/// Returns `Err(())` only if a numeric `base`/`factor`/`add` expression references `FROM`,
/// in which case the caller falls back to `targeted_ai_weight_at`.
/// `plan` is the per-record static analysis of the script (`PreparedAiWeight::build`).
pub(crate) fn targeted_ai_weight_at_ro(
    w: &World,
    host: &dyn PoliticsHost,
    actor: u16,
    rec_idx: usize,
    target: TargetId,
    plan: &PreparedAiWeight,
) -> Result<f64, ()> {
    let Some(record) = w.st.targeted_decisions.records.get(rec_idx) else {
        return Ok(0.0);
    };
    let Some(value) = record.raw_body.get("ai_will_do") else {
        return Ok(0.0);
    };
    let Some(script) = value.as_block() else {
        return Ok(0.0);
    };
    let Some(scope) = target_scope(w, target) else {
        return Ok(0.0);
    };
    targeted_weight_script_ro(w, host, script, plan, actor, scope)
}

fn targeted_weight_script_ro(
    w: &World,
    host: &dyn PoliticsHost,
    script: &Script,
    plan: &PreparedAiWeight,
    actor: u16,
    scope: TargetScope,
) -> Result<f64, ()> {
    let number = |value: &ScriptValue, mentions_from: bool| -> Result<Option<f64>, ()> {
        if mentions_from {
            return Err(());
        }
        Ok(host.country_script_number(w, value, CountryId(actor)).filter(|v| v.is_finite()))
    };
    let mut weight = 1.0;
    let mut base_seen = false;
    let mut factor_seen = false;
    let mut base_factor = 1.0;
    for (item, &from) in script.items.iter().zip(&plan.top_from) {
        if item.op != Op::Eq {
            return Ok(0.0);
        }
        match item.key.as_deref() {
            Some("base") if !base_seen => {
                let Some(v) = number(&item.value, from)? else { return Ok(0.0) };
                weight = v;
                base_seen = true;
            }
            Some("factor") if !factor_seen => {
                let Some(v) = number(&item.value, from)? else { return Ok(0.0) };
                base_factor = v;
                factor_seen = true;
            }
            Some("modifier") => {}
            _ => return Ok(0.0),
        }
    }
    weight *= base_factor;
    if !weight.is_finite() {
        return Ok(0.0);
    }
    let mut modifiers = plan.modifiers.iter();
    for item in &script.items {
        if item.key.as_deref() != Some("modifier") {
            continue;
        }
        let Some(prepared) = modifiers.next() else { return Ok(0.0) };
        if prepared.structural_zero {
            return Ok(0.0);
        }
        let Some(modifier) = item.value.as_block() else { return Ok(0.0) };
        let factor = match modifier.get("factor") {
            Some(v) => match number(v, prepared.factor_from)? {
                Some(n) => n,
                None => return Ok(0.0),
            },
            None => 1.0,
        };
        let add = match modifier.get("add") {
            Some(v) => match number(v, prepared.add_from)? {
                Some(n) => n,
                None => return Ok(0.0),
            },
            None => 0.0,
        };
        let trigger_ok =
            host.targeted_invocation_trigger(w, prepared.conditions.as_ref().unwrap_or(modifier), CountryId(actor), Some(scope));
        match trigger_ok {
            Some(true) => weight = weight * factor + add,
            Some(false) => {}
            None => return Ok(0.0),
        }
        if !weight.is_finite() {
            return Ok(0.0);
        }
    }
    Ok(weight.max(0.0))
}

fn targeted_weight_script(w: &World, host: &dyn PoliticsHost, script: &Script, actor: u16) -> Result<f64, String> {
    let number = |value: &ScriptValue| {
        host.country_script_number(w, value, CountryId(actor))
            .filter(|v| v.is_finite())
            .ok_or_else(|| "unsupported or non-finite AI number".to_string())
    };
    let mut weight = 1.0;
    let mut base_seen = false;
    let mut factor_seen = false;
    let mut base_factor = 1.0;
    // Base factor applies before modifiers, regardless of where it is written.
    for item in &script.items {
        if item.op != Op::Eq {
            return Err("unsupported ai_will_do operator".into());
        }
        match item.key.as_deref() {
            Some("base") if !base_seen => {
                weight = number(&item.value)?;
                base_seen = true;
            }
            Some("factor") if !factor_seen => {
                base_factor = number(&item.value)?;
                factor_seen = true;
            }
            Some("modifier") => {}
            _ => {
                return Err(format!("unsupported ai_will_do key: {}", item.key.as_deref().unwrap_or("<bare>")));
            }
        }
    }
    weight *= base_factor;
    if !weight.is_finite() {
        return Err("non-finite AI weight".into());
    }
    for item in &script.items {
        if item.key.as_deref() != Some("modifier") {
            continue;
        }
        let modifier = item.value.as_block().ok_or("AI modifier is not a block")?;
        if modifier.items.iter().any(|i| i.key.is_none()) {
            return Err("bare AI modifier item".into());
        }
        if modifier.items.iter().any(|i| matches!(i.key.as_deref(), Some("factor" | "add")) && i.op != Op::Eq) {
            return Err("unsupported AI modifier number operator".into());
        }
        if ["factor", "add"].iter().any(|key| modifier.items.iter().filter(|i| i.key.as_deref() == Some(key)).count() > 1) {
            return Err("duplicate AI modifier number".into());
        }
        let factor = modifier.get("factor").map(&number).transpose()?.unwrap_or(1.0);
        let add = modifier.get("add").map(&number).transpose()?.unwrap_or(0.0);
        let trigger_ok = {
            let _profile = host.profile_scope("targeted_ai.clone_conditions");
            host.eval_modifier_triggers(w, modifier, actor)
        };
        match trigger_ok {
            Some(true) => weight = weight * factor + add,
            Some(false) => {}
            None => return Err("unsupported or undecidable AI modifier condition".into()),
        }
        if !weight.is_finite() {
            return Err("non-finite AI weight".into());
        }
    }
    Ok(weight)
}

fn script_mentions_from(script: &Script) -> bool {
    script
        .items
        .iter()
        .any(|item| item.key.as_deref().is_some_and(|k| k.to_ascii_lowercase().contains("from")) || script_value_mentions_from(&item.value))
}

fn script_value_mentions_from(value: &ScriptValue) -> bool {
    match value {
        ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => s.to_ascii_lowercase().contains("from"),
        ScriptValue::Block(b) => script_mentions_from(b),
    }
}

/// Static, state-independent analysis of one `ai_will_do` block: which numbers mention `FROM`,
/// which modifiers are structurally unusable, and the condition script without `factor`/`add`.
/// Built once per record so the per-(actor, target) evaluation neither re-scans strings nor clones scripts.
pub(crate) struct PreparedAiWeight {
    top_from: Vec<bool>,
    modifiers: Vec<PreparedAiModifier>,
}

struct PreparedAiModifier {
    structural_zero: bool,
    factor_from: bool,
    add_from: bool,
    /// Some only when the modifier carries `factor`/`add`: the remaining conditions.
    conditions: Option<Script>,
}

impl PreparedAiWeight {
    pub(crate) fn build(script: &Script) -> Self {
        let top_from = script.items.iter().map(|item| script_value_mentions_from(&item.value)).collect();
        let modifiers = script
            .items
            .iter()
            .filter(|item| item.key.as_deref() == Some("modifier"))
            .map(|item| {
                let Some(modifier) = item.value.as_block() else {
                    return PreparedAiModifier { structural_zero: true, factor_from: false, add_from: false, conditions: None };
                };
                let is_num = |i: &&ScriptItem| matches!(i.key.as_deref(), Some("factor" | "add"));
                let structural_zero = modifier.items.iter().any(|i| i.key.is_none())
                    || modifier.items.iter().filter(is_num).any(|i| i.op != Op::Eq)
                    || ["factor", "add"].iter().any(|key| modifier.items.iter().filter(|i| i.key.as_deref() == Some(key)).count() > 1);
                let has_num = modifier.items.iter().any(|i| is_num(&i));
                PreparedAiModifier {
                    structural_zero,
                    factor_from: modifier.get("factor").is_some_and(script_value_mentions_from),
                    add_from: modifier.get("add").is_some_and(script_value_mentions_from),
                    conditions: has_num.then(|| Script {
                        items: modifier.items.iter().filter(|i| !matches!(i.key.as_deref(), Some("factor" | "add"))).cloned().collect(),
                    }),
                }
            })
            .collect();
        Self { top_from, modifiers }
    }
}
