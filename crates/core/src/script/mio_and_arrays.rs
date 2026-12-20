use crate::pdx::{Op, Script, ScriptValue};
use crate::script::effects_extra::event_target_scope;
use crate::script::peace_context::resolve_peace_scope;
use crate::script::variables::world::script_number;
use crate::script::variables::world::variable_target;
use crate::sim::mio::add_mio_funds;
use crate::sim::mio::add_mio_size;
use crate::sim::mio::unlock_mio_trait;
use aoww_types::CountryId;

use crate::script::*;

/// with FROM its owner.
pub fn mio_trigger(w: &World, script: &Script, m: u32) -> Option<bool> {
    let owner = crate::sim::mio::mio_country(w, m);
    let _from = CountryFrom::enter(w, CountryId(owner));
    conditions::all(w, script, owner, Scope::Mio(m))
}

/// The country whose recruit list holds this character, or `NONE`.
pub(crate) fn character_country(w: &World, ch: u32) -> u16 {
    let Some(c) = w.people.character_data.characters.get(ch as usize) else { return NONE };
    for (i, set) in w.people.characters.iter().enumerate() {
        if set.contains(&c.id) {
            return aoww_types::cast::to_u16(i);
        }
    }
    NONE
}

/// Native diplomacy expiry starts with actor ROOT/FROM and recipient PREV.
/// This binds the initial hook; it does not add PREV to delayed event saves.
pub(crate) fn fire_wargoal_expire_on_action(w: &mut World, actor: u16, recipient: u16) {
    if actor as usize >= w.st.n_countries || recipient as usize >= w.st.n_countries {
        return;
    }
    let _scope = CountryOnActionScope::enter(actor, recipient);
    let _from = CountryFrom::enter(w, CountryId(actor));
    let previous = (w.event_queue.script_from, w.event_queue.script_from_state);
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::sim::world_decisions::fire_on_action(w, "on_wargoal_expire", actor, actor);
    }));
    // fire_on_action restores these on normal return; also restore on panic.
    (w.event_queue.script_from, w.event_queue.script_from_state) = previous;
    if let Err(payload) = outcome {
        std::panic::resume_unwind(payload);
    }
}

/// Typed organization references preserve the target's owner; numeric variables alone never qualify.
pub(crate) fn resolve_history_mio(w: &World, owner: CountryId, token: &str) -> Option<u32> {
    script_mio_ref(w, token, owner.raw(), Scope::Country(owner.raw()))
}

pub(crate) fn script_mio_ref(w: &World, token: &str, root: u16, scope: Scope) -> Option<u32> {
    if token == "THIS"
        && let Scope::Mio(m) = scope
    {
        return Some(m);
    }
    if let Some(name) = token.strip_prefix("temp_var:").or_else(|| token.strip_prefix("var:"))
        && let Some(m) = variables::temp_mio(name)
    {
        return w.production.mio.mios.get(m as usize).map(|_| m);
    }
    if let Some(name) = token.strip_prefix("var:") {
        let (country, name) =
            if let Some(global) = variables::global_name(name) { (NONE, global) } else { variable_target(w, name, root, scope)? };
        let value = if country == NONE {
            w.script_vars.global_vars.get(name).copied()
        } else {
            w.script_vars.country_vars.get(country as usize)?.get(name).copied()
        }?;
        return w
            .production
            .mio
            .mios
            .iter()
            .enumerate()
            .find(|(_, i)| {
                i.variable_refs.iter().any(|r| r.country == country && r.name == name)
                    && value == crate::sim::mio::mio_reference_number(i.country, i.org)
            })
            .map(|(m, _)| aoww_types::cast::to_u32(m));
    }
    if let Some(name) = token.strip_prefix("event_target:") {
        return match event_target_scope(w, name)? {
            Scope::Mio(m) => Some(m),
            _ => None,
        };
    }
    let token = token.strip_prefix("mio:").unwrap_or(token);
    scope_country(w, scope).and_then(|c| crate::sim::mio::mio_of(w, aoww_types::CountryId(c), token))
}

/// Effects in organization `m` (trait/research callbacks), with country FROM its owner.
pub(crate) fn mio_effects(w: &mut World, script: &Script, m: u32) {
    let owner = crate::sim::mio::mio_country(w, m);
    let old = (w.event_queue.script_from, w.event_queue.script_from_state);
    (w.event_queue.script_from, w.event_queue.script_from_state) = (owner, usize::MAX);
    crate::script::effect_dispatch::effects(w, script, owner, Scope::Mio(m));
    (w.event_queue.script_from, w.event_queue.script_from_state) = old;
}

/// Triggers of a military industrial organization's own scope. None for other keys.
pub(crate) fn condition_mio(w: &World, lk: &str, op: Op, v: &ScriptValue, root: u16, m: u32) -> Option<Option<bool>> {
    let (i, d) = (w.production.mio.mios.get(m as usize)?, crate::sim::mio::mio_def(w, m)?);
    let wanted = |b: bool| Some(if yes(v) { b } else { !b });
    let has_trait = |token: &str| {
        d.trait_index(token).is_some_and(|t| i.traits.contains(&aoww_types::cast::to_u16(t)))
            || d.initial_trait.as_ref().is_some_and(|t| t.token == token)
    };
    Some(match lk {
        "owner" => v.as_block().and_then(|b| crate::script::conditions::all(w, b, root, Scope::Country(i.country))),
        "has_mio_size" => script_number(w, v, root, Scope::Mio(m)).map(|n| cmp(i.size as f64, op, n)),
        "has_mio_number_of_completed_traits" => script_number(w, v, root, Scope::Mio(m)).map(|n| cmp(i.traits.len() as f64, op, n)),
        "is_mio_assigned_to_task" => wanted(crate::sim::mio::mio_tasks(w, m) > 0),
        "has_mio_policy" => v.as_str().map(|t| w.st.mio.policy_by_token.get(t).is_some_and(|p| i.policy_allowed.contains(p))),
        "has_mio_policy_active" => v.as_str().map(|t| w.st.mio.policy_by_token.get(t).is_some_and(|&p| i.policy == Some(p))),
        "has_mio_equipment_type" => v.as_str().map(|t| {
            let mine = w.st.mio.expand(&d.equipment_type);
            w.st.mio.expand(&[t.to_owned()]).iter().any(|x| mine.contains(x))
        }),
        "has_mio_research_category" => v.as_str().map(|t| d.research_categories.iter().any(|c| c == t)),
        "is_mio_trait_completed" | "has_mio_trait" => v.as_str().map(has_trait),
        "is_mio_available" | "is_mio_visible" => wanted(crate::sim::mio::mio_enabled(w, m)),
        "is_military_industrial_organization" => v.as_str().map(|t| d.token == t),
        _ => return None,
    })
}

/// Effects of a military industrial organization's own scope; false for other keys.
pub(crate) fn effect_mio(w: &mut World, lk: &str, key: &str, v: &ScriptValue, root: u16, m: u32) -> bool {
    let num = script_number(w, v, root, Scope::Mio(m));
    let ok = match lk {
        "owner" => {
            if let Some(b) = v.as_block() {
                let owner = crate::sim::mio::mio_country(w, m);
                crate::script::effect_dispatch::effects(w, b, root, Scope::Country(owner));
            }
            true
        }
        "add_mio_size" => num.map(|n| add_mio_size(w, m, aoww_types::cast::f64_to_i32(n.round()))).is_some(),
        "add_mio_funds" => num.map(|n| add_mio_funds(w, m, aoww_types::cast::f64_to_i64((n * 100.0).round()))).is_some(),
        "add_mio_task_capacity" => num.is_some_and(|n| {
            if !n.is_finite() || n.fract() != 0.0 || n < i32::MIN as f64 || n > i32::MAX as f64 {
                return false;
            }
            let Some(mio) = w.production.mio.mios.get_mut(m as usize) else {
                return false;
            };
            mio.task_capacity = mio.task_capacity.saturating_add(aoww_types::cast::f64_to_i32(n));
            true
        }),
        "set_mio_design_team_change_cost" => num.is_some_and(|n| {
            if !n.is_finite() || n < 0.0 || n * 1000.0 > u32::MAX as f64 {
                return false;
            }
            let Some(mio) = w.production.mio.mios.get_mut(m as usize) else {
                return false;
            };
            mio.design_change_base = Some(aoww_types::cast::f64_to_u32((n * 1000.0).round()));
            mio.design_change_factor = 0;
            true
        }),
        "add_mio_design_team_change_cost" => num.is_some_and(|n| {
            if !n.is_finite() {
                return false;
            }
            let Some(i) = w.production.mio.mios.get_mut(m as usize) else {
                return false;
            };
            i.design_change_factor = i.design_change_factor.saturating_add(aoww_types::cast::f64_to_i32((n * 1000.0).round()));
            true
        }),
        "add_mio_funds_gain_factor" | "add_mio_research_bonus" | "add_mio_design_team_assign_cost" => num.is_some_and(|n| {
            let Some(i) = w.production.mio.mios.get_mut(m as usize) else {
                return false;
            };
            let slot = match lk {
                "add_mio_funds_gain_factor" => &mut i.funds_gain,
                "add_mio_research_bonus" => &mut i.research_bonus,
                _ => &mut i.design_team_cost,
            };
            *slot = slot.saturating_add(aoww_types::cast::f64_to_i32((n * 1000.0).round()));
            true
        }),
        "complete_mio_trait" => {
            let token = v.as_str().or_else(|| v.as_block().and_then(|b| b.get_str("trait")));
            let t = token.and_then(|t| crate::sim::mio::mio_def(w, m)?.trait_index(t));
            t.is_some_and(|t| unlock_mio_trait(w, m, t, true))
        }
        // The organization's displayed name and icon: kept by the game for its interface only.
        "set_mio_name_key" | "set_mio_icon" => true,
        _ => return false,
    };
    if !ok {
        audit_unsupported("effect", key);
    }
    true
}

/// other suffix, come back `None` (unknown).
pub(crate) fn flag_name<'a>(w: &World, raw: &'a str, root: u16, scope: Scope) -> Option<std::borrow::Cow<'a, str>> {
    let Some((head, suffix)) = raw.split_once('@') else { return Some(raw.into()) };
    let country = match suffix {
        "ROOT" => tag_index(w, "ROOT", root, scope),
        "FROM" => Some(current_from_country(w)).filter(|&c| c != NONE),
        "THIS" => match scope {
            Scope::Country(c) => Some(c),
            _ => None,
        },
        "PREV" => match previous_scope(w, scope) {
            Some(Scope::Country(c)) => Some(c),
            _ => None,
        },
        _ => None,
    }?;
    Some(format!("{head}{}", w.st.tags.get(country as usize)?).into())
}

pub(in crate::script) fn valid_array_name(name: &str) -> bool {
    !name.contains(['.', '^']) && !name.is_empty()
}

pub(in crate::script) enum ArrayOwner {
    Global,
    Country(u16),
}

impl ArrayOwner {
    pub(in crate::script) fn get<'a>(&self, w: &'a World, name: &str) -> Option<&'a Vec<String>> {
        match *self {
            Self::Global => w.script_vars.global_arrays.get(name),
            Self::Country(c) => w.script_vars.country_arrays.get(c as usize)?.get(name),
        }
    }

    pub(in crate::script) fn edit(&self, w: &mut World, name: &str, edit: variables::ArrayEdit) -> bool {
        let arrays = match *self {
            Self::Global => &mut w.script_vars.global_arrays,
            Self::Country(c) => {
                let Some(arrays) = w.script_vars.country_arrays.get_mut(c as usize) else { return false };
                arrays
            }
        };
        variables::edit_array(arrays, name, edit)
    }
}

// Only an explicit global prefix selects the shared store. Unknown tags still fail.
pub(in crate::script) fn script_array_owner<'a>(w: &World, spec: &'a str, root: u16, scope: Scope) -> Option<(ArrayOwner, &'a str)> {
    if let Some(name) = variables::global_name(spec) {
        return valid_array_name(name).then_some((ArrayOwner::Global, name));
    }
    let (owner, name) = if let Some((owner, name)) = spec.rsplit_once('.') {
        (tag_index(w, owner, root, scope)?, name)
    } else {
        variable_target(w, spec, root, scope)?
    };
    (valid_array_name(name) && (owner as usize) < w.script_vars.country_arrays.len()).then_some((ArrayOwner::Country(owner), name))
}

/// Resolve PREV while the current scope is still on the stack. A literal
/// local name cannot contain a dot, so owner keys cannot alias local arrays.
pub(in crate::script) fn temp_array_key<'a>(w: &World, spec: &'a str, root: u16, scope: Scope) -> Option<std::borrow::Cow<'a, str>> {
    if !spec.contains('.') {
        return (!spec.is_empty() && !spec.contains('^')).then_some(std::borrow::Cow::Borrowed(spec));
    }
    let (ArrayOwner::Country(owner), name) = script_array_owner(w, spec, root, scope)? else { return None };
    Some(std::borrow::Cow::Owned(format!("{owner}.{name}")))
}

pub(in crate::script) fn scoped_temp_array(w: &World, spec: &str, root: u16, scope: Scope) -> Option<Vec<String>> {
    variables::temp_array(&temp_array_key(w, spec, root, scope)?)
}

pub(crate) fn script_array_value(w: &World, token: &str, root: u16, scope: Scope) -> Option<String> {
    // Omission is handled by the caller; an explicit empty value is not THIS.
    if token.is_empty() {
        return None;
    }
    let upper = token.to_ascii_uppercase();
    let resolved = resolve_isolated_scope(w, token, scope).or_else(|| resolve_peace_scope(w, token, scope));
    let target = if let Some(resolved) = resolved {
        Some(resolved?)
    } else {
        match upper.as_str() {
            "THIS" => Some(scope),
            "ROOT" => Some(Scope::Country(tag_index(w, "ROOT", root, scope)?)),
            "FROM" => Some(if let Some(state) = crate::script::current_from_state(w) {
                Scope::State(state)
            } else {
                Scope::Country(tag_index(w, "FROM", root, scope)?)
            }),
            "FROMFROM" | "FROM.FROM" => Some(Scope::State(crate::script::current_from_from_state(w)?)),
            _ if upper.split('.').all(|part| part == "PREV") => Some(previous_scope_n(w, scope, upper.split('.').count())?),
            _ if token.starts_with("event_target:") => Some(event_target_scope(w, &token[13..])?),
            _ => None,
        }
    };
    if let Some(target) = target {
        return match target {
            Scope::State(i) => Some(w.st.states.get(i)?.id.to_string()),
            other => scope_country(w, other).and_then(|c| w.st.tags.get(c as usize).cloned()),
        };
    }
    // Engine rule: explicit known country identities beat colliding ordinary variables.
    if w.st.tag_lookup.contains_key(token) || w.st.tag_aliases.contains_key(token) {
        let country = tag_index(w, token, root, scope)?;
        return w.st.tags.get(country as usize).cloned();
    }
    if let Some(name) = token.strip_prefix("temp_var:") {
        let value = variables::temp(name)?;
        return value.is_finite().then(|| value.to_string());
    }
    // A plain token is numeric only when it names an actually stored operand.
    // Otherwise ordinary unbound literals remain literals; no unknown-to-zero conversion.
    let stored = variables::temp(token).is_some()
        || variables::global_name(token).is_some_and(|name| w.script_vars.global_vars.contains_key(name))
        || variable_target(w, token, root, scope).is_some_and(|(c, name)| {
            w.script_vars.country_vars.get(c as usize).is_some_and(|vars| vars.contains_key(name)) || variables::temp(name).is_some()
        });
    if stored || token.starts_with("var:") || token.starts_with("temp_var:") {
        let number = script_number(w, &ScriptValue::Scalar(token.into()), root, scope)?;
        return number.is_finite().then(|| number.to_string());
    }
    if ["ROOT.", "THIS.", "FROM.", "PREV.", "FROMFROM.", "EVENT_TARGET:", "VAR:", "TEMP_VAR:"]
        .iter()
        .any(|prefix| upper.starts_with(prefix))
    {
        return None;
    }
    Some(token.to_owned())
}

pub(in crate::script) fn script_array_edit<'a>(
    w: &World,
    b: &'a Script,
    adding: bool,
    root: u16,
    scope: Scope,
) -> Option<(&'a str, variables::ArrayEdit)> {
    let (name, value) = if b.get("array").is_some() {
        (b.get_str("array")?, b.get("value"))
    } else {
        let mut entries = b.items.iter().filter(|i| !matches!(i.key.as_deref(), Some("index" | "tooltip")));
        let entry = entries.next()?;
        if entries.next().is_some() {
            return None;
        }
        (entry.key.as_deref()?, Some(&entry.value))
    };
    let index = if let Some(value) = b.get("index") {
        let n = script_number(w, value, root, scope)?;
        if !n.is_finite() || n < 0.0 || n.fract() != 0.0 || n >= usize::MAX as f64 {
            return None;
        }
        Some(aoww_types::cast::f64_to_usize(n))
    } else {
        None
    };
    let value = match value {
        Some(value) => Some(script_array_value(w, value.as_str()?, root, scope)?),
        None => None,
    };
    let edit = if adding {
        variables::ArrayEdit::Insert {
            value: match value {
                Some(v) => v,
                None => script_array_value(w, "THIS", root, scope)?,
            },
            index,
        }
    } else {
        variables::ArrayEdit::Remove { value, index }
    };
    Some((name, edit))
}

/// A state argument: a state id, or `FROM` while a state-targeted decision runs.
#[cfg(feature = "test-support")]
pub(crate) fn state_arg(w: &World, v: &ScriptValue) -> Option<usize> {
    state_arg_in(w, v, NONE, Scope::Country(NONE))
}

pub(crate) fn state_arg_in(w: &World, v: &ScriptValue, root: u16, scope: Scope) -> Option<usize> {
    let s = v.as_str()?;
    if let Some((name, index)) = s.rsplit_once('^') {
        let number = script_number(w, &ScriptValue::Scalar(index.into()), root, scope)?;
        if !number.is_finite() || number < 0.0 || number.fract() != 0.0 || number >= usize::MAX as f64 {
            return None;
        }
        let values = scoped_temp_array(w, name, root, scope).or_else(|| {
            let (c, n) = script_array_owner(w, name, root, scope)?;
            c.get(w, n).cloned()
        })?;
        return crate::script::state_by_id(w, values.get(aoww_types::cast::f64_to_usize(number))?.parse().ok()?);
    }
    if let Some(target) = resolve_isolated_scope(w, s, scope) {
        return match target? {
            Scope::State(i) => Some(i),
            _ => None,
        };
    }
    if let Some(target) = resolve_peace_scope(w, s, scope) {
        return match target? {
            Scope::State(i) => Some(i),
            _ => None,
        };
    }
    if s.eq_ignore_ascii_case("FROM") {
        return crate::script::current_from_state(w);
    }
    if s.eq_ignore_ascii_case("FROM.FROM") || s.eq_ignore_ascii_case("FROMFROM") {
        return crate::script::current_from_from_state(w);
    }
    s.parse().ok().and_then(|id| crate::script::state_by_id(w, id))
}

/// A trigger judged in a state's scope, `root` being the country the script runs for.
pub(crate) fn state_scope_trigger(w: &World, s: &Script, root: u16, state: usize) -> Option<bool> {
    crate::script::conditions::all(w, s, root, Scope::State(state))
}

/// A trigger judged in a character's scope (`THIS` = the character).
pub(crate) fn character_scope_trigger(w: &World, s: &Script, root: u16, character: u32) -> Option<bool> {
    crate::script::conditions::all(w, s, root, Scope::Character(character))
}

/// Engine rule (docs/scripting.md#wargoal-generator): a state token in the
/// current scope chain (`THIS`, `PREV`, `PREV.PREV`, `state_id`) names
/// that state; anything else is not a state.
pub(crate) fn generator_scope_state(w: &World, raw: &str, scope: Scope) -> Option<u32> {
    let upper = raw.to_ascii_uppercase();
    let target = match upper.as_str() {
        "THIS" | "STATE_ID" => Some(scope),
        _ if upper.split('.').all(|p| p == "PREV") => previous_scope_n(w, scope, upper.split('.').count()),
        _ => None,
    }?;
    match target {
        Scope::State(i) => w.st.states.get(i).map(|s| s.id),
        _ => None,
    }
}

/// Resolve only evidenced generator forms: numeric state IDs or a named
/// country array containing those IDs. An absent field is not an empty
/// selection; unresolved special tokens must not become unrestricted goals.
pub(crate) fn wargoal_effect_generator(w: &World, v: &ScriptValue, root: u16, scope: Scope) -> Result<Option<Vec<u32>>, String> {
    let b = v.as_block().ok_or("war goal must be a block")?;
    let mut fields = b.items.iter().filter(|i| i.key.as_deref() == Some("generator"));
    let Some(field) = fields.next() else { return Ok(None) };
    if field.op != Op::Eq || fields.next().is_some() {
        return Err("ambiguous war goal generator".into());
    }
    let read_id = |raw: &str| -> Result<u32, String> {
        if let Some(id) = generator_scope_state(w, raw, scope) {
            return Ok(id);
        }
        let id = raw.parse::<u32>().map_err(|_| format!("unresolved generator state {raw}"))?;
        if id == 0 || crate::script::state_by_id(w, id).is_none() {
            return Err(format!("unknown generator state {raw}"));
        }
        Ok(id)
    };
    let mut states = if let Some(list) = field.value.as_block() {
        list.items
            .iter()
            .map(|item| {
                if item.key.is_some() || item.op != Op::None {
                    return Err("generator list must contain state IDs".into());
                }
                read_id(item.value.as_str().ok_or("generator state must be scalar")?)
            })
            .collect::<Result<Vec<_>, String>>()?
    } else {
        let raw = field.value.as_str().ok_or("generator must be a state ID, list or array")?;
        // Engine rule: the built-in state arrays read the war goal's target country.
        let builtin = matches!(raw, "owned_states" | "controlled_states" | "core_states");
        if builtin {
            let target = b.get_str("target").and_then(|t| tag_index(w, t, root, scope)).ok_or("unresolved generator target country")?;
            w.st.states
                .iter()
                .enumerate()
                .filter(|&(i, _)| match raw {
                    "owned_states" => w.state_owner.get(i).copied() == Some(CountryId(target)),
                    "controlled_states" => crate::sim::world_map_state::state_holder(w, i) == target,
                    _ => crate::sim::world_map_state::state_has_core(w, CountryId(target), i),
                })
                .map(|(_, s)| s.id)
                .collect()
        } else if let Some(id) = generator_scope_state(w, raw, scope) {
            vec![id]
        } else if let Some(list) = scoped_temp_array(w, raw, root, scope) {
            list.iter().map(|value| read_id(value)).collect::<Result<Vec<_>, _>>()?
        } else if raw.parse::<u32>().is_ok() {
            vec![read_id(raw)?]
        } else {
            let (owner, name) = script_array_owner(w, raw, root, scope).ok_or("unresolved generator array owner")?;
            let values = owner.get(w, name).ok_or_else(|| format!("unresolved generator array {raw}"))?;
            values.iter().map(|value| read_id(value)).collect::<Result<Vec<_>, _>>()?
        }
    };
    states.sort_unstable();
    states.dedup();
    Ok(Some(states))
}
