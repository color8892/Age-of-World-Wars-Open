use super::{
    CountryId, OFFSITE_CIV, OFFSITE_MIL, Scope, ScriptValue, World, diplomatic_opinion_milli, global_name, isolated_scope_frame,
    leader_level, num_equipment_in_armies_k, raid_variable, resolve_isolated_scope, resolve_peace_scope, script_mio_ref, script_unit,
    tag_index, temp,
};
pub(in crate::script) fn variable_country(w: &World, scope: Scope) -> Option<u16> {
    let c = match scope {
        Scope::Country(c) => c,
        Scope::State(_) if isolated_scope_frame(w).is_some_and(|f| matches!(f.root, Some(Scope::State(_)))) => return None,
        Scope::State(i) => w.state_owner.get(i)?.raw(),
        Scope::Character(ch) => crate::script::character_country(w, ch),
        Scope::Mio(m) => crate::sim::mio::mio_country(w, m),
        Scope::Unit(id) => script_unit(w, id)?.owner.raw(),
    };
    ((c as usize) < w.script_vars.country_vars.len()).then_some(c)
}

pub(in crate::script) fn variable_target<'a>(w: &World, name: &'a str, root: u16, scope: Scope) -> Option<(u16, &'a str)> {
    let name = name.strip_prefix("var:").unwrap_or(name);
    if name == "core_countries^num" {
        return None;
    }
    let (c, name) = match name.rsplit_once('.') {
        Some((tag, name)) => (tag_index(w, tag, root, scope)?, name),
        None => (variable_country(w, scope)?, name),
    };
    (!name.is_empty() && (c as usize) < w.script_vars.country_vars.len()).then_some((c, name))
}

/// The country a variable holds (`var:name` as a scope): its value must be a whole index of a country.
pub(in crate::script) fn variable_country_ref(w: &World, key: &str, root: u16, scope: Scope) -> Option<u16> {
    let name = key.strip_prefix("var:")?;
    let value = script_variable(w, name, root, scope)?;
    (value.is_finite() && value.fract() == 0.0 && value >= 0.0 && value < w.st.n_countries as f64)
        .then(|| aoww_types::cast::f64_to_u16(value))
}

pub(in crate::script) fn script_variable(w: &World, name: &str, root: u16, scope: Scope) -> Option<f64> {
    // The native state array count reads the live core list without filtering
    // country status. Recognize it before generic variable fallback so a
    // country variable cannot make this state-only operand valid elsewhere.
    if name.strip_prefix("var:").unwrap_or(name) == "core_countries^num" {
        return match scope {
            Scope::State(state) => w.state_grid.state_cores.get(state).map(|cores| cores.len() as f64),
            _ => None,
        };
    }
    if let Some(value) = raid_variable(w, name) {
        return Some(value);
    }
    let operand = name.strip_prefix("var:").unwrap_or(name);
    if let Some(field @ ("infrastructure_level" | "industrial_complex_level")) = operand.strip_prefix("PREV.") {
        let Scope::State(previous) = crate::script::previous_scope(w, scope)? else { return None };
        return script_variable(w, field, root, Scope::State(previous));
    }
    if let Scope::State(state) = scope {
        match name.strip_prefix("var:").unwrap_or(name) {
            "industrial_complex_level" => return w.buildings.state_civ.get(state).map(|&level| f64::from(level)),
            "infrastructure_level" => {
                return w
                    .st
                    .states
                    .get(state)
                    .and_then(|s| s.provinces.first())
                    .map(|&p| crate::sim::raids::setup::raid_building_level(w, p, "infrastructure") as f64);
            }
            "resistance" => return Some(w.occupation.state_resistance.get(state).copied().unwrap_or_default() as f64 / 100.0),
            "compliance" => return Some(w.occupation.state_compliance.get(state).copied().unwrap_or_default() as f64 / 100.0),
            _ => {}
        }
    }
    if let Scope::Character(character) = scope
        && name == "level"
    {
        return Some(leader_level(w, character) as f64);
    }
    if let Scope::Unit(id) = scope
        && let Some(d) = script_unit(w, id)
    {
        match name.strip_prefix("var:").unwrap_or(name) {
            "strength" => return Some(d.strength as f64 / 1000.0),
            "organisation" => return Some(d.org as f64 / 1000.0 * crate::sim::raids::setup::raid_unit_profile(w, d).org as f64),
            "experience" => return Some(d.exp as f64 / 10_000.0),
            _ => {}
        }
    }
    let raw = name.strip_prefix("var:").unwrap_or(name);
    // Temporary variables are unscoped within the current evaluation.
    if !raw.contains('.')
        && let Some(value) = temp(raw)
    {
        return Some(value);
    }
    if let Some(global) = global_name(raw) {
        return w.script_vars.global_vars.get(global).copied();
    }
    let (c, name) = variable_target(w, raw, root, scope)?;
    if let Some(value) = w.script_vars.country_vars.get(c as usize).and_then(|vars| vars.get(name)) {
        return Some(*value);
    }
    if let Some(archetype) = name.strip_prefix("num_equipment_in_armies_k@") {
        return Some(num_equipment_in_armies_k(w, c, archetype));
    }
    if let Some(target) = name.strip_prefix("opinion@") {
        let target = tag_index(w, target, root, scope)?;
        return diplomatic_opinion_milli(w, c, target).map(|value| value as f64 / 1000.0);
    }
    let i = c as usize;
    match name {
        "has_added_tension_amount" => Some(w.countries.tension_generated.get(i).copied().unwrap_or(0) as f64 / 1000.0),
        "num_of_factories" => Some(
            (0..w.st.states.len())
                .filter(|&s| w.state_owner.get(s).is_some_and(|&owner| owner == c))
                .map(|s| {
                    w.buildings.state_civ.get(s).copied().unwrap_or_default() as i64
                        + w.buildings.state_mil.get(s).copied().unwrap_or_default() as i64
                })
                .sum::<i64>() as f64
                + w.buildings.offsite_buildings.get(i).and_then(|o| o.get(OFFSITE_CIV)).copied().unwrap_or_default() as f64
                + w.buildings.offsite_buildings.get(i).and_then(|o| o.get(OFFSITE_MIL)).copied().unwrap_or_default() as f64,
        ),
        "num_owned_states" => Some(w.state_owner.iter().filter(|&&owner| owner == c).count() as f64),
        "num_armies" => Some(w.divisions.iter().filter(|d| d.owner == c && d.strength > 0).count() as f64),
        "political_power" => w.politics.political_power.get(i).map(|&v| v as f64 / 100.0),
        "command_power" => w.experience.command_power.get(i).map(|&v| v as f64 / 100.0),
        "army_experience" => w.experience.army_experience.get(i).map(|&v| v as f64 / 100.0),
        "navy_experience" => w.experience.navy_experience.get(i).map(|&v| v as f64 / 100.0),
        "air_experience" => w.air.experience.get(i).map(|&v| v as f64 / 100.0),
        "manpower" => w.pools.manpower.get(i).map(|&v| v as f64),
        "stability" => w.politics.stability.get(i).map(|&v| v as f64 / 1000.0),
        "faction_influence_ratio" => {
            Some(crate::sim::faction_influence::faction_influence_ratio(w, CountryId(aoww_types::cast::to_u16(i))))
        }
        "faction_influence_score" => {
            Some(crate::sim::faction_influence::faction_influence_score(w, CountryId(aoww_types::cast::to_u16(i))))
        }
        "war_support" => w.politics.war_support.get(i).map(|&v| v as f64 / 1000.0),
        // A repeatable stand-in for the game's random value in [0, 1): the same day and country
        // give the same number (see `stable_roll`).
        "random" => Some(crate::script::stable_roll(w.day, CountryId(c), 0x52A4) as f64 / (1u64 << 31) as f64),
        _ => {
            // `party_popularity@communism` (0..1) and `party_popularity_100@communism` (0..100).
            let (head, party) = name.split_once('@')?;
            let p = crate::game_data::PARTIES.iter().position(|&x| x == party)?;
            let share = *w.politics.popularity.get(i)?.get(p)?;
            match head {
                "party_popularity" => Some(share),
                "party_popularity_100" => Some(share * 100.0),
                _ => None,
            }
        }
    }
}

/// Only known, finite operands are accepted. Unknown RHS values must not
/// silently become zero and erase a country's scripted balance.
pub(in crate::script) fn script_number(w: &World, value: &ScriptValue, root: u16, scope: Scope) -> Option<f64> {
    script_number_depth(w, value, root, scope, 0)
}

pub(in crate::script) fn script_number_depth(w: &World, value: &ScriptValue, root: u16, scope: Scope, depth: u8) -> Option<f64> {
    if depth >= 32 {
        return None;
    }
    if let Some(token) = value.as_str()
        && let Some(target) = resolve_isolated_scope(w, token, scope)
    {
        return match target? {
            Scope::Country(c) => Some(c as f64),
            Scope::State(s) => w.st.states.get(s).map(|s| s.id as f64),
            _ => None,
        };
    }
    if let Some(token) = value.as_str()
        && let Some(target) = resolve_peace_scope(w, token, scope)
    {
        return match target? {
            Scope::Country(c) => Some(c as f64),
            Scope::State(s) => w.st.states.get(s).map(|s| s.id as f64),
            _ => None,
        };
    }
    let result = if let Some(s) = value.as_str() {
        s.parse::<f64>()
            .ok()
            .or_else(|| {
                (s.eq_ignore_ascii_case("FROM.FROM") || s.eq_ignore_ascii_case("FROMFROM"))
                    .then(|| crate::script::current_from_from_state(w).and_then(|i| w.st.states.get(i)).map(|st| st.id as f64))
                    .flatten()
            })
            .or_else(|| {
                script_mio_ref(w, s, root, scope)
                    .filter(|_| s.starts_with("mio:") || s.starts_with("event_target:") || s.starts_with("temp_var:") || s == "THIS")
                    .and_then(|m| w.production.mio.mios.get(m as usize))
                    .map(|i| crate::sim::mio::mio_reference_number(i.country, i.org))
            })
            .or_else(|| script_variable(w, s, root, scope))
            // A country in a variable is its index, as in the game: tags, ROOT, THIS, PREV, FROM.
            .or_else(|| tag_index(w, s, root, scope).map(|c| c as f64))?
    } else {
        let b = value.as_block()?;
        aoww_script_ops::numeric::expression(b, &|v| script_number_depth(w, v, root, scope, depth + 1))?
    };
    result.is_finite().then_some(result)
}
