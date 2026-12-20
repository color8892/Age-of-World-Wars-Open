use super::{
    ConditionResult, CountryFrom, CountryId, Op, Scope, ScriptValue, World, audit_unsupported, condition_captured_army_leaders,
    condition_country_basics, condition_country_relations, condition_country_stats, condition_doctrine_cipher_and_logic, condition_extra,
    condition_iteration_scopes, condition_military_and_buildings, condition_mio, condition_peace_context, condition_power_balance,
    condition_raids, condition_scope_changes_and_characters, condition_special_projects, condition_state_scope,
    condition_variables_and_flags, is_tag, isolated_country_frame, lower, resolve_isolated_scope, scope_country, script_mio_ref, yes,
};
/// One trigger keyword's truth in `scope`. The arms live in the
/// `condition_*` methods below, tried in this order: the same arm order
/// the one big match had, which matters because guard arms (`(_, _) if ..`)
/// and specific arms overlap. The first method with an arm for the key
/// answers; then scripted triggers; then the keyword is unmodelled.
pub(in crate::script) fn condition(w: &World, key: &str, op: Op, v: &ScriptValue, root: u16, scope: Scope) -> Option<bool> {
    let lk = lower(key);
    condition_with_lower(w, key, &lk, op, v, root, scope)
}

pub(super) fn condition_with_lower(w: &World, key: &str, lk: &str, op: Op, v: &ScriptValue, root: u16, scope: Scope) -> Option<bool> {
    let _mio_from =
        if let Scope::Mio(m) = scope { Some(CountryFrom::enter(w, CountryId(crate::sim::mio::mio_country(w, m)))) } else { None };
    if let Some(target) = resolve_isolated_scope(w, key, scope) {
        if op != Op::Eq {
            return None;
        }
        return crate::script::conditions::all(w, v.as_block()?, root, target?);
    }
    // Independent country invocations must not admit malformed controls
    // through the legacy interpreter's permissive scalar-wrapper fallback.
    if isolated_country_frame(w).is_some() && !aoww_script_ops::flow::valid_isolated_control(lk, op, v) {
        return None;
    }
    if let Some(answer) = condition_peace_context(w, key, lk, op, v, root, scope) {
        return answer;
    }
    if let Some(r) = condition_power_balance(w, lk, op, v, root, scope) {
        return r;
    }
    if let Some(r) = condition_special_projects(w, key, lk, op, v, root, scope) {
        return r;
    }
    if let Some(r) = condition_raids(w, key, lk, op, v, root, scope) {
        return r;
    }
    if let Some(r) = condition_captured_army_leaders(w, lk, op, v, root, scope) {
        return r;
    }
    if (key.starts_with("var:") || key.starts_with("temp_var:"))
        && let Some(m) = script_mio_ref(w, key, root, scope)
    {
        return crate::script::conditions::all(w, v.as_block()?, root, Scope::Mio(m));
    }
    if lk == "has_military_industrial_organization" {
        return v.as_str().map(|t| script_mio_ref(w, t, root, scope).is_some());
    }
    // `mio:TOKEN = { ... }`: the country's organization of that token (false without one).
    if let Some(token) = key.strip_prefix("mio:") {
        let Some(m) = scope_country(w, scope).and_then(|c| crate::sim::mio::mio_of(w, aoww_types::CountryId(c), token)) else {
            return Some(false);
        };
        return crate::script::conditions::all(w, v.as_block()?, root, Scope::Mio(m));
    }
    if let Scope::Country(c) = scope
        && matches!(lk, "any_military_industrial_organization" | "all_military_industrial_organization")
    {
        let b = v.as_block()?;
        let mine: Vec<u32> = w
            .production
            .mio
            .mios
            .iter()
            .enumerate()
            .filter(|(_, m)| m.country == c)
            .map(|(idx, _)| aoww_types::cast::to_u32(idx))
            .collect();
        let results: Vec<Option<bool>> = mine.iter().map(|&m| crate::script::conditions::all(w, b, root, Scope::Mio(m))).collect();
        return if lk == "any_military_industrial_organization" {
            if results.contains(&Some(true)) {
                Some(true)
            } else if results.contains(&None) {
                None
            } else {
                Some(false)
            }
        } else if results.contains(&Some(false)) {
            Some(false)
        } else if results.contains(&None) {
            None
        } else {
            Some(true)
        };
    }
    if let Scope::Mio(m) = scope {
        if let Some(r) = condition_mio(w, lk, op, v, root, m) {
            return r;
        }
        // Other triggers in an organization's scope are its owner's.
        let control = matches!(
            lk,
            "not"
                | "or"
                | "and"
                | "if"
                | "else"
                | "else_if"
                | "limit"
                | "hidden_trigger"
                | "custom_trigger_tooltip"
                | "custom_override_tooltip"
                | "from.from"
                | "fromfrom"
                | "from"
                | "root"
                | "prev"
                | "this"
        );
        if !control && !key.starts_with("var:") && !key.starts_with("event_target:") && !is_tag(w, key) {
            return condition_with_lower(w, key, lk, op, v, root, Scope::Country(crate::sim::mio::mio_country(w, m)));
        }
    }
    if let ConditionResult::Handled(result) = condition_doctrine_cipher_and_logic(w, key, lk, op, v, root, scope) {
        return result;
    }
    if let ConditionResult::Handled(result) = condition_iteration_scopes(w, key, lk, op, v, root, scope) {
        return result;
    }
    if let ConditionResult::Handled(result) = condition_country_basics(w, key, lk, op, v, root, scope) {
        return result;
    }
    if let ConditionResult::Handled(result) = condition_scope_changes_and_characters(w, key, lk, op, v, root, scope) {
        return result;
    }
    if let ConditionResult::Handled(result) = condition_country_relations(w, key, lk, op, v, root, scope) {
        return result;
    }
    if let ConditionResult::Handled(result) = condition_variables_and_flags(w, key, lk, op, v, root, scope) {
        return result;
    }
    if let ConditionResult::Handled(result) = condition_country_stats(w, key, lk, op, v, root, scope) {
        return result;
    }
    if let ConditionResult::Handled(result) = condition_state_scope(w, key, lk, op, v, root, scope) {
        return result;
    }
    if let ConditionResult::Handled(result) = condition_military_and_buildings(w, key, lk, op, v, root, scope) {
        return result;
    }
    if let ConditionResult::Handled(result) = condition_extra(w, key, lk, op, v, root, scope) {
        return result;
    }
    match (lk, scope) {
        // A scripted trigger (common/scripted_triggers): `name = yes`
        // asks for its conditions, `= no` for their opposite.
        (_, _) if w.st.decision_data.scripted_triggers.contains_key(lk) => {
            let s = w.st.decision_data.scripted_triggers.get(lk)?;
            let r = crate::script::conditions::all(w, s, root, scope)?;
            Some(if yes(v) { r } else { !r })
        }
        // Other triggers in a person's scope are their country's, as in an organization's.
        (_, Scope::Character(ch)) if crate::script::character_country(w, ch) != crate::sim::NONE => {
            condition_with_lower(w, key, lk, op, v, root, Scope::Country(crate::script::character_country(w, ch)))
        }
        // Anything else is not modelled.
        _ => {
            audit_unsupported("trigger", key);
            None
        }
    }
}
