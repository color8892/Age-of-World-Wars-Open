//! The typed CActivateTargetedDecisionEffect, distinct from activate_mission.
use super::{EffectCtx, Op, Scope, World, audit_detail_print, audit_unsupported};
use crate::script::current_from_country;
use crate::script::isolated_scope_frame;
use crate::script::note_reward_failure;
use crate::script::peace_context::resolve_peace_scope;
use crate::script::previous_scope;
use crate::sim::CountryId;
use crate::targeted_decision_candidates::TargetId;

/// Convert a represented native target frame without replacing a state,
/// character or missing PREV with its owner/current country.
fn targeted_activation_frame_target(w: &World, scope: Option<Scope>) -> Result<TargetId, String> {
    match scope {
        Some(Scope::Country(country)) if (country as usize) < w.st.n_countries => Ok(TargetId::Country(country)),
        Some(Scope::State(index)) => {
            w.st.states.get(index).map(|state| TargetId::State(state.id)).ok_or_else(|| "invalid targeted activation state frame".into())
        }
        _ => Err("missing or unsupported targeted activation target frame".into()),
    }
}

pub(super) fn effect_activate_targeted(w: &mut World, ctx: &EffectCtx) {
    let result = (|| -> Result<(), String> {
        let Scope::Country(actor) = ctx.scope else {
            return Err("targeted activation actor scope unresolved".into());
        };
        let block = ctx.v.as_block().ok_or("targeted activation needs decision/target payload")?;
        if block.items.len() != 2
            || block.items.iter().any(|item| item.op != Op::Eq || !matches!(item.key.as_deref(), Some("decision" | "target")))
            || ["decision", "target"].iter().any(|key| block.items.iter().filter(|item| item.key.as_deref() == Some(key)).count() != 1)
        {
            return Err("unsupported or duplicate targeted activation selector".into());
        }
        let name = block.get_str("decision").ok_or("invalid targeted decision identity")?;
        let token = block.get_str("target").ok_or("targeted activation needs represented scalar target")?;
        let target = match token {
            "THIS" => TargetId::Country(actor),
            "ROOT" => {
                // An explicit isolated frame with no ROOT is not permission
                // to borrow ctx.root. Preserve that absence as Unknown.
                let root = if let Some(frame) = isolated_scope_frame(w) {
                    frame.root
                } else {
                    resolve_peace_scope(w, "ROOT", ctx.scope).unwrap_or(Some(Scope::Country(ctx.root)))
                };
                targeted_activation_frame_target(w, root)?
            }
            "PREV" => targeted_activation_frame_target(w, previous_scope(w, ctx.scope))?,
            "FROM" => {
                let from = if let Some(state) = crate::script::current_from_state(w) {
                    Some(Scope::State(state))
                } else {
                    Some(Scope::Country(current_from_country(w)))
                };
                targeted_activation_frame_target(w, from)?
            }
            _ => {
                if let Some(&country) = w.st.tag_lookup.get(token) {
                    TargetId::Country(country)
                } else if let Some(state) = token.parse::<u32>().ok().filter(|&id| crate::script::state_by_id(w, id).is_some()) {
                    TargetId::State(state)
                } else {
                    return Err("unresolved targeted activation target expression".into());
                }
            }
        };
        let mut records = w.st.targeted_decisions.records.iter().filter(|record| record.decision_id == name);
        let record = records.next().ok_or("unknown targeted activation definition")?;
        let category = record.category_id.clone();
        if records.next().is_some() {
            return Err("ambiguous targeted activation definition".into());
        }
        crate::sim::targeted_runtime_state::reenable_targeted_instance(w, CountryId(actor), &category, name, target)
    })();
    if let Err(reason) = result {
        audit_unsupported("effect", ctx.key);
        audit_detail_print(ctx.key, &reason);
        note_reward_failure(w, CountryId(ctx.country), "activate_targeted_decision_unresolved");
    }
}
