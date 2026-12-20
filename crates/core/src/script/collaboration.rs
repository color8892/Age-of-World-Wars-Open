//! Checked collaboration effects for the proven owning-country raw domain.
use super::{EffectCtx, Op, Scope, ScriptValue, World, audit_detail_print, audit_unsupported};
use crate::script::tag_index;
use crate::script::variables::raw_variables::native_country_operand;
use crate::sim::CountryId;
use crate::sim::country_collaboration::country_collaboration_raw;

pub(super) fn trigger_collaboration(w: &World, value: &ScriptValue, root: u16, scope: Scope) -> Option<bool> {
    let Scope::Country(actor) = scope else {
        return None;
    };
    let block = value.as_block()?;
    if block.items.len() != 2
        || ["target", "value"].iter().any(|key| block.items.iter().filter(|item| item.key.as_deref() == Some(*key)).count() != 1)
    {
        return None;
    }
    let target_item = block.items.iter().find(|item| item.key.as_deref() == Some("target"))?;
    let amount = block.items.iter().find(|item| item.key.as_deref() == Some("value"))?;
    if target_item.op != Op::Eq || !matches!(amount.op, Op::Gt | Op::Lt) {
        return None;
    }
    let target = tag_index(w, target_item.value.as_str()?, root, scope)?;
    let rhs = native_country_operand(w, &amount.value, CountryId(actor))?;
    // Query has no mutation feature/owned-state gate and never clamps RHS.
    let actual = country_collaboration_raw(w, actor, target).ok()?;
    Some(match amount.op {
        Op::Gt => actual > rhs,
        Op::Lt => actual < rhs,
        _ => unreachable!(),
    })
}

pub(super) fn effect_collaboration(w: &mut World, ctx: &EffectCtx) {
    // Native feature 0x1B is this exact pack, independently of Agency creation.
    if !w.st.installed_dlcs.contains("La Resistance") {
        return;
    }
    let unsupported = || audit_unsupported("effect", ctx.key);
    let Scope::Country(actor) = ctx.scope else {
        unsupported();
        return;
    };
    let Some(block) = ctx.v.as_block() else {
        unsupported();
        return;
    };
    if block.items.len() != 2
        || block.items.iter().any(|item| item.op != Op::Eq || !matches!(item.key.as_deref(), Some("target" | "value")))
        || ["target", "value"].iter().any(|key| block.items.iter().filter(|item| item.key.as_deref() == Some(*key)).count() != 1)
    {
        unsupported();
        return;
    }
    let Some(target) = block.get_str("target").and_then(|token| tag_index(w, token, ctx.root, ctx.scope)) else {
        unsupported();
        return;
    };
    let Some(raw) = block.get("value").and_then(|value| native_country_operand(w, value, CountryId(actor))) else {
        unsupported();
        return;
    };
    let result = match ctx.lk {
        "set_collaboration" => crate::sim::country_collaboration::set_country_collaboration_raw(w, actor, target, raw),
        "add_collaboration" => crate::sim::country_collaboration::add_country_collaboration_raw(w, actor, target, raw),
        _ => {
            unsupported();
            return;
        }
    };
    if let Err(reason) = result {
        unsupported();
        audit_detail_print(ctx.key, &reason);
    }
}
