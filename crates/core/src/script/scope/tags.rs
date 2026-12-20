use super::{
    NONE, Scope, World, current_from_country, event_target_scope, isolated_country_frame, previous_scope, previous_scope_n,
    resolve_isolated_scope, resolve_peace_scope, scope_country, script_unit, variable_country_ref,
};
/// The country a tag alias stands for right now, with the scope that used it as `PREV`
/// (`common/country_tag_aliases`). None when nothing fits and there is no fallback.
pub(crate) fn alias_country(w: &World, name: &str, root: u16, scope: Scope) -> Option<u16> {
    let alias = w.st.tag_aliases.get(name)?;
    let found = if let Some(var) = &alias.variable {
        let (owner, var) = match var.split_once('.') {
            Some((tag, var)) => (tag_index(w, tag, root, scope)?, var),
            None => (scope_country(w, scope)?, var.as_str()),
        };
        let held = *w.script_vars.country_vars.get(owner as usize)?.get(var)?;
        (held >= 0.0 && held.fract() == 0.0 && held <= u16::MAX as f64)
            .then(|| aoww_types::cast::f64_to_u16(held))
            .filter(|&c| usize::from(c) < w.st.n_countries)
    } else {
        let candidates: Vec<u16> = (0..aoww_types::cast::to_u16(w.st.n_countries))
            .filter(|&c| {
                w.alive.get(c as usize).copied().unwrap_or(false)
                    && alias.original_tag.as_deref().is_none_or(|t| w.st.tags.get(c as usize).is_some_and(|tag| tag == t))
            })
            .collect();
        // Triggers run in the candidate's scope; entering it makes the caller's scope its PREV.
        candidates.into_iter().find(|&c| {
            alias.triggers.items.is_empty() || crate::script::conditions::all(w, &alias.triggers, root, Scope::Country(c)) == Some(true)
        })
    };
    found
        .filter(|&c| w.alive.get(c as usize).copied().unwrap_or(false))
        .or_else(|| alias.fallback.as_deref().and_then(|t| tag_index(w, t, root, scope)))
}

pub(crate) fn tag_index(w: &World, s: &str, root: u16, scope: Scope) -> Option<u16> {
    if let Some(target) = resolve_isolated_scope(w, s, scope) {
        return match target? {
            Scope::Country(c) => Some(c),
            _ => None,
        };
    }
    if let Some(target) = resolve_peace_scope(w, s, scope) {
        return match target? {
            Scope::Country(c) => Some(c),
            _ => None,
        };
    }
    match s {
        "ROOT" => Some(root),
        "FROM" => Some(current_from_country(w)).filter(|&c| c != NONE),
        "THIS" => scope_country(w, scope),
        _ if s.starts_with("var:") => variable_country_ref(w, s, root, scope),
        // `PREV.PREV` (and further): the scope as many steps back.
        _ if s.starts_with("PREV.") && s.split('.').all(|p| p == "PREV") => {
            scope_country(w, previous_scope_n(w, scope, s.split('.').count())?)
        }
        _ if s.starts_with("event_target:") => match event_target_scope(w, s.strip_prefix("event_target:")?)? {
            Scope::Country(c) => Some(c),
            Scope::Character(ch) => Some(crate::script::character_country(w, ch)),
            Scope::Mio(m) => Some(crate::sim::mio::mio_country(w, m)),
            Scope::State(i) => w.state_owner.get(i).map(|id| id.raw()),
            Scope::Unit(id) => script_unit(w, id).map(|d| d.owner.raw()),
        },
        // The scope one came from; at the top of a script there is none, and PREV is THIS as before.
        "PREV" => scope_country(
            w,
            if isolated_country_frame(w).is_some() { previous_scope(w, scope)? } else { previous_scope(w, scope).unwrap_or(scope) },
        ),
        _ => w.st.tag_lookup.get(s).copied().or_else(|| alias_country(w, s, root, scope)),
    }
}

pub(crate) fn is_tag(w: &World, key: &str) -> bool {
    key.len() == 3
        && key.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        && (w.st.tag_lookup.contains_key(key) || w.st.tag_aliases.contains_key(key))
}
