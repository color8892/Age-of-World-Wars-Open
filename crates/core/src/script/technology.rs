//! Literal technology levels supported by the researched-membership model.
//! Native debug, AST, ITA and NOR scripts explicitly use 0 to remove a technology.
//! Higher native levels and research-completion callbacks require separate support.
use super::{EffectCtx, Op, Scope, World, audit_unsupported};
use crate::sim::CountryId;
use std::collections::BTreeMap;

pub(super) fn effect_technology_levels(w: &mut World, ctx: &EffectCtx) {
    if set_technology_levels(w, ctx).is_none() {
        audit_unsupported("effect", ctx.key);
    }
}

fn set_technology_levels(w: &mut World, ctx: &EffectCtx) -> Option<()> {
    let Scope::Country(country) = ctx.scope else {
        return None;
    };
    let researched = w.research.researched.get(country as usize)?;
    let block = ctx.v.as_block()?;
    // Resolve and validate the complete block before changing any membership.
    // A contradictory duplicate has no established native resolution rule.
    let mut updates = BTreeMap::new();
    for item in &block.items {
        let key = item.key.as_deref()?;
        if item.op != Op::Eq {
            return None;
        }
        let value = item.value.as_str()?;
        if key == "popup" {
            if !matches!(value, "yes" | "no") {
                return None;
            }
            continue; // Presentation metadata, not a technology identity.
        }
        let level = match value {
            "yes" => true, // Retained engine compatibility aliases.
            "no" => false,
            _ => match value.parse::<f64>().ok()? {
                0.0 => false,
                1.0 => true,
                _ => return None,
            },
        };
        let index = w.st.tech.index(key)? as usize;
        researched.get(index)?;
        if updates.insert(index, level).is_some_and(|prior| prior != level) {
            return None;
        }
    }
    if updates.iter().any(|(&index, &level)| researched.get(index).copied() != Some(level)) {
        for (index, level) in updates {
            if let Some(slot) = w.research.researched.get_mut(country as usize).and_then(|r| r.get_mut(index)) {
                *slot = level;
            }
        }
        crate::sim::research_eligibility::refresh_technology_effects(w, CountryId(country));
    }
    Some(())
}
