use super::{
    CountryId, EffectCtx, IsolatedCountries, IsolatedEvaluation, Scope, World, add_direct_state_recruitment, captured_army_leaders,
    direct_state_key_supported, navy_leaders, note_reward_failure, refresh_nuclear_supply, script_number, state_scope_trigger,
    truck_wear_state_sources_checked,
};
/// Only local-intelligence attachments gain this bounded lifecycle. Other
/// dynamic modifier types retain their established behavior.
pub(crate) fn state_local_intel_remove_trigger(w: &World, holder: CountryId, state: usize, id: &str) -> Option<bool> {
    if state >= w.st.states.len() || w.alive.get(holder.index()) != Some(&true) {
        return None;
    }
    let block = w.st.intel_data.visibility.dynamic_modifiers.get(id)?;
    if !block.items.iter().any(|i| i.key.as_deref() == Some("local_intel_to_enemies")) {
        return Some(false);
    }
    let Some(value) = block.get("remove_trigger") else {
        return Some(false);
    };
    let _countries = IsolatedCountries::enter_scopes(w, Some(Scope::State(state)), None, None);
    let _variables = IsolatedEvaluation::enter();
    let _roles = navy_leaders::IsolatedRoles::enter();
    let _defeat = captured_army_leaders::IsolatedDefeat::enter();
    crate::script::conditions::all(w, value.as_block()?, holder.raw(), Scope::State(state))
}

/// Engine local-intelligence rule: attached STATE ROOT only. No caller's
/// event FROM, previous scope or temporary variables may authorize disclosure.
pub(crate) fn state_local_intel_modifier(w: &World, holder: CountryId, state: usize) -> Option<f64> {
    state_isolated_modifier(w, holder, state, "local_intel_to_enemies")
}

pub(crate) fn state_recruitment_modifier(w: &World, holder: CountryId, state: usize) -> Option<f64> {
    state_isolated_modifier(w, holder, state, "local_non_core_manpower")
}

pub(crate) fn expire_state_recruitment_modifiers(w: &mut World) -> Result<(), String> {
    let mut removals = Vec::new();
    for state in 0..w.st.states.len() {
        let holder = crate::sim::world_map_state::state_holder(w, state);
        if w.alive.get(holder as usize) != Some(&true) {
            continue;
        }
        for id in w.state_grid.state_dynamic_mods.get(state).into_iter().flatten() {
            let block = w.st.intel_data.visibility.dynamic_modifiers.get(id).ok_or("unresolved state modifier definition")?;
            if !block.items.iter().any(|i| i.key.as_deref() == Some("local_non_core_manpower")) {
                continue;
            }
            let Some(trigger) = block.get("remove_trigger") else {
                continue;
            };
            let _countries = IsolatedCountries::enter_scopes(w, Some(Scope::State(state)), None, None);
            let _variables = IsolatedEvaluation::enter();
            let _roles = navy_leaders::IsolatedRoles::enter();
            let _defeat = captured_army_leaders::IsolatedDefeat::enter();
            match crate::script::conditions::all(
                w,
                trigger.as_block().ok_or("invalid recruitment remove_trigger")?,
                holder,
                Scope::State(state),
            ) {
                Some(true) => removals.push((state, id.clone())),
                Some(false) => {}
                None => return Err("unresolved recruitment remove_trigger".into()),
            }
        }
    }
    for (state, id) in removals {
        if let Some(mods) = w.state_grid.state_dynamic_mods.get_mut(state) {
            mods.remove(&id);
        }
    }
    Ok(())
}

pub(in crate::script) fn state_isolated_modifier(w: &World, holder: CountryId, state: usize, key: &str) -> Option<f64> {
    if state >= w.st.states.len() || w.alive.get(holder.index()) != Some(&true) {
        return None;
    }
    let _countries = IsolatedCountries::enter_scopes(w, Some(Scope::State(state)), None, None);
    let _variables = IsolatedEvaluation::enter();
    let _roles = navy_leaders::IsolatedRoles::enter();
    let _defeat = captured_army_leaders::IsolatedDefeat::enter();
    let mut total = if crate::sim::world_map_state::state_holder(w, state) == holder {
        crate::sim::catalog_buildings::geographic_state_modifier(w, state, key)
    } else {
        0.0
    };
    for id in w.state_grid.state_dynamic_mods.get(state)? {
        let block = w.st.intel_data.visibility.dynamic_modifiers.get(id)?;
        if !block.items.iter().any(|i| i.key.as_deref() == Some(key)) {
            continue;
        }
        if let Some(value) = block.get("enable") {
            match crate::script::conditions::all(w, value.as_block()?, holder.raw(), Scope::State(state)) {
                Some(true) => {}
                Some(false) => continue,
                None => return None,
            }
        }
        if let Some(value) = block.get("remove_trigger") {
            match crate::script::conditions::all(w, value.as_block()?, holder.raw(), Scope::State(state)) {
                Some(true) => continue,
                Some(false) => {}
                None => return None,
            }
        }
        for item in block.items.iter().filter(|i| i.key.as_deref() == Some(key)) {
            total += script_number(w, &item.value, holder.raw(), Scope::State(state))?;
        }
    }
    total.is_finite().then_some(total)
}

/// Strict native STATE form: reject a whole unsupported modifier.
pub(in crate::script) fn effect_direct_state_modifier(w: &mut World, ctx: &EffectCtx) {
    let result = (|| -> Result<(), String> {
        let Scope::State(state) = ctx.scope else {
            return Err("add_state_modifier requires STATE scope".into());
        };
        let body = ctx.v.as_block().ok_or("add_state_modifier requires a block")?;
        let first = body.items.first().filter(|_| body.items.len() == 1);
        let Some(first) = first.filter(|item| item.key.as_deref() == Some("modifier") && item.op == crate::pdx::Op::Eq) else {
            return Err("unsupported direct state modifier body".into());
        };
        let modifier = first.value.as_block().ok_or("state modifier requires a modifier block")?;
        if modifier.items.is_empty() {
            return Err("empty state modifier".into());
        }
        let mut proposed = w.state_grid.direct_state_modifiers.get(state).ok_or("invalid direct state")?.clone();
        let mut recruitment = 0.0;
        for item in &modifier.items {
            let key = item.key.as_deref().ok_or("state modifier requires named keys")?;
            if item.op != crate::pdx::Op::Eq || !direct_state_key_supported(w, key) {
                return Err(format!("unsupported direct state modifier: {key}"));
            }
            // This native producer accepts scalar values/expressions only.
            // The general script-number `{ value = ... }` form is not a
            // valid modifier field and must fail before any ledger commit.
            if item.value.as_str().is_none() {
                return Err(format!("direct state modifier requires a scalar: {key}"));
            }
            let value = match (key, item.value.as_str()) {
                (
                    "no_compliance_gain" | "disable_strategic_redeployment" | "disable_strategic_redeployment_for_controller",
                    Some("yes"),
                ) => 1.0,
                ("no_compliance_gain" | "disable_strategic_redeployment" | "disable_strategic_redeployment_for_controller", Some("no")) => {
                    0.0
                }
                _ => {
                    script_number(w, &item.value, ctx.root, ctx.scope).ok_or_else(|| format!("unresolved direct state modifier: {key}"))?
                }
            };
            if !value.is_finite() || value.abs() > 1_000_000.0 {
                return Err(format!("nonfinite or out-of-range direct state modifier: {key}"));
            }
            if key == "local_non_core_manpower" {
                recruitment += value;
                if !recruitment.is_finite() {
                    return Err("direct recruitment sum overflow".into());
                }
            } else {
                let sum = proposed.0.get(key).copied().unwrap_or(0.0) + value;
                if !sum.is_finite() || sum.abs() > 1_000_000.0 {
                    return Err(format!("direct state modifier sum out of range: {key}"));
                }
                if sum == 0.0 {
                    proposed.0.remove(key);
                } else {
                    proposed.0.insert(key.into(), sum);
                }
            }
        }
        let slot = w.state_grid.direct_state_modifiers.get_mut(state).ok_or("invalid direct state")?;
        let previous = std::mem::replace(slot, proposed);
        if let Err(error) =
            truck_wear_state_sources_checked(w, state, recruitment).and_then(|()| add_direct_state_recruitment(w, state, recruitment))
        {
            if let Some(slot) = w.state_grid.direct_state_modifiers.get_mut(state) {
                *slot = previous;
            }
            return Err(error);
        }
        w.commerce.trade.res_production = crate::sim::trade::resource_production(w);
        refresh_nuclear_supply(w);
        Ok(())
    })();
    if let Err(reason) = result {
        note_reward_failure(w, CountryId(ctx.country), &format!("add_state_modifier:{reason}"));
    }
}

/// Enabled state dynamic modifiers evaluated in their real STATE scope.
/// Unknown triggers or numeric expressions remain unknown to every consumer.
pub(crate) fn state_scope_modifier_value(w: &World, owner: CountryId, state: usize, key: &str) -> Option<f64> {
    if owner.index() >= w.st.n_countries || state >= w.st.states.len() {
        return None;
    }
    let mut total = if crate::sim::world_map_state::state_holder(w, state) == owner {
        crate::sim::catalog_buildings::geographic_state_modifier(w, state, key)
    } else {
        0.0
    };
    for id in w.state_grid.state_dynamic_mods.get(state).into_iter().flatten() {
        let block = w.st.intel_data.visibility.dynamic_modifiers.get(id)?;
        if !block.items.iter().any(|i| i.key.as_deref() == Some(key)) {
            continue;
        }
        if let Some(enable) = block.get("enable").and_then(|v| v.as_block()) {
            match state_scope_trigger(w, enable, owner.raw(), state) {
                Some(true) => {}
                Some(false) => continue,
                None => return None,
            }
        }
        for item in block.items.iter().filter(|i| i.key.as_deref() == Some(key)) {
            total += script_number(w, &item.value, owner.raw(), Scope::State(state))?;
        }
    }
    total.is_finite().then_some(total)
}
