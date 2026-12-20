//! Native country scorer targets and ordered numeric score modifiers.
use super::{CountryFrom, EffectCtx, NONE, Scope, ScopeTrail, Script, ScriptValue, World, audit_unsupported, conditions, variables};
use crate::script::conditions::all_items;
use crate::script::tag_index;
use crate::script::variables::world::script_number;
use crate::script::variables::world::variable_target;
use crate::sim::CountryId;
use crate::sim::civil_war::is_dynamic_tag;
use std::collections::BTreeSet;

pub(super) fn scorer_targets(w: &World, block: &Script, root: u16, owner: CountryId) -> Option<BTreeSet<u16>> {
    let mut targets = BTreeSet::new();
    for item in &block.items {
        match item.key.as_deref() {
            Some("targets") => {
                for value in &item.value.as_block()?.items {
                    targets.insert(tag_index(w, value.value.as_str()?, root, Scope::Country(owner.raw()))?);
                }
            }
            Some("target_array") => {
                let name = item.value.as_str()?;
                match name {
                    "global.countries" => targets.extend(0..aoww_types::cast::to_u16(w.st.n_countries)),
                    "global.majors" => targets.extend(
                        (0..aoww_types::cast::to_u16(w.st.n_countries)).filter(|&c| w.st.major.get(c as usize).copied().unwrap_or(false)),
                    ),
                    "faction_members" => targets.extend(
                        (0..aoww_types::cast::to_u16(w.st.n_countries))
                            .filter(|&c| crate::sim::world_autonomy::same_faction(w, owner.raw(), c)),
                    ),
                    "subjects" => targets.extend(
                        (0..aoww_types::cast::to_u16(w.st.n_countries))
                            .filter(|&c| w.diplomacy.subjects.overlord.get(c as usize).copied().flatten() == Some(owner.raw())),
                    ),
                    "neighbors" => {
                        for (p, &ctrl) in w.controller.iter().enumerate() {
                            if ctrl == owner {
                                for &q in w.st.map.neighbors(p) {
                                    if let Some(&c) = w.controller.get(q as usize)
                                        && c != owner
                                        && c != NONE
                                    {
                                        targets.insert(c.raw());
                                    }
                                }
                            }
                        }
                    }
                    _ => {
                        let scope = Scope::Country(owner.raw());
                        let temporary = crate::script::mio_and_arrays::scoped_temp_array(w, name, root, scope);
                        let array = if let Some(values) = &temporary {
                            values
                        } else {
                            let (source, key) = crate::script::script_array_owner(w, name, root, scope)?;
                            let Some(values) = source.get(w, key) else { continue };
                            values
                        };
                        for value in array {
                            targets.insert(tag_index(w, value, root, Scope::Country(owner.raw()))?);
                        }
                    }
                }
            }
            Some("targets_dynamic" | "target_non_existing" | "target_root_trigger" | "target_trigger" | "score") => {}
            _ => return None,
        }
    }
    targets.retain(|&c| {
        (c as usize) < w.st.n_countries
            && (block.get_str("target_non_existing") == Some("yes") || w.alive.get(c as usize).copied().unwrap_or(false))
            && (block.get_str("targets_dynamic") != Some("no") || !is_dynamic_tag(w, c))
    });
    Some(targets)
}

pub(super) fn highest_scored_country(w: &World, request: &Script, root: u16, owner: CountryId) -> Option<u16> {
    let definition = w.st.country_scorers.get(request.get_str("scorer")?)?;
    let _from = CountryFrom::enter(w, owner);
    let _owner_scope = ScopeTrail::enter(Scope::Country(owner.raw()));
    let mut best = None;
    for group in definition.items.iter().filter(|i| i.key.as_deref() == Some("targets")) {
        let group = group.value.as_block()?;
        if group
            .get("target_root_trigger")
            .and_then(ScriptValue::as_block)
            .is_some_and(|s| crate::script::conditions::all(w, s, root, Scope::Country(owner.raw())) != Some(true))
        {
            continue;
        }
        let score = group.get("score")?.as_block()?;
        for country in scorer_targets(w, group, root, owner)? {
            let scope = Scope::Country(country);
            let _target_scope = ScopeTrail::enter(scope);
            if group
                .get("target_trigger")
                .and_then(ScriptValue::as_block)
                .is_some_and(|s| crate::script::conditions::all(w, s, root, scope) != Some(true))
            {
                continue;
            }
            let mut value = score.get("base").or_else(|| score.get("factor")).map_or(Some(1.0), |v| script_number(w, v, root, scope))?;
            for modifier in score.items.iter().filter(|i| i.key.as_deref() == Some("modifier")) {
                let modifier = modifier.value.as_block()?;
                match all_items(w, &modifier.items, conditions::SkipKeys::FactorAndAdd, root, scope) {
                    Some(false) => continue,
                    None => return None,
                    Some(true) => {}
                }
                if let Some(add) = modifier.get("add") {
                    // Negation is part of the score expression, not the variable's name.
                    let delta = match add.as_str().and_then(|s| s.strip_prefix('-')) {
                        Some(name) if add.as_f64().is_none() => -variables::world::script_variable(w, name, root, scope)?,
                        _ => script_number(w, add, root, scope)?,
                    };
                    value += delta;
                }
                if let Some(factor) = modifier.get("factor") {
                    value *= script_number(w, factor, root, scope)?;
                }
            }
            if !value.is_finite() {
                return None;
            }
            // Native scorer comments require a positive result. Equal
            // scores use stable country identity, not HashMap order.
            if value > 0.0 && best.is_none_or(|(previous, id)| value > previous || (value == previous && country < id)) {
                best = Some((value, country));
            }
        }
    }
    best.map(|(_, country)| country)
}

pub(super) fn effect_country_scorer(w: &mut World, ctx: &EffectCtx) {
    let Some(request) = ctx.v.as_block() else {
        audit_unsupported("effect", ctx.key);
        return;
    };
    let name = request.get_str("var").unwrap_or("highest_scored_country");
    if name.is_empty() {
        audit_unsupported("effect", ctx.key);
        return;
    }
    let result = highest_scored_country(w, request, ctx.root, CountryId(ctx.country));
    // Native prose swaps these lifetimes. Actual scripted effects write
    // GLOBAL.platonic_* with the unsuffixed keyword, and only _temp is
    // exposed as a trigger. Follow that cross-checked script evidence.
    if ctx.lk.ends_with("_temp") {
        variables::store_temp(name, result.map(|c| c as f64));
    } else if let Some(key) = variables::global_name(name) {
        if let Some(result) = result {
            w.script_vars.global_vars.insert(key.into(), result as f64);
        } else {
            w.script_vars.global_vars.remove(key);
        }
    } else if let Some((country, key)) = variable_target(w, name, ctx.root, ctx.scope) {
        if let Some(vars) = w.script_vars.country_vars.get_mut(country as usize) {
            if let Some(result) = result {
                vars.insert(key.into(), result as f64);
            } else {
                vars.remove(key);
            }
        }
    } else {
        audit_unsupported("effect", ctx.key);
        return;
    }
    if result.is_none() {
        audit_unsupported("effect", ctx.key);
    }
}
