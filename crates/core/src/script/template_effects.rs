//! Script effects on division templates and advisors: `delete_unit_template_and_units`,
//! `set_division_template_lock`, `country_lock_all_division_template` and `activate_advisor`,
//! as the game's own documentation gives them.
use super::{EffectCtx, World, audit_unsupported, yes};
use crate::script::scope_country;
use crate::sim::CountryId;

fn template_index_named(w: &World, owner: CountryId, name: &str) -> Option<u8> {
    w.training_state.templates.get(owner.index())?.iter().position(|t| t.name == name).and_then(|i| u8::try_from(i).ok())
}

pub(super) fn effect_templates(w: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, scope, country, .. } = *ctx;
    let c = scope_country(w, scope).unwrap_or(country);
    let get = |k: &str| v.as_block().and_then(|b| b.get_str(k)).map(str::to_owned);
    let flag = |k: &str, default: bool| get(k).map_or(default, |s| s.eq_ignore_ascii_case("yes"));
    let done = match lk {
        "delete_unit_template_and_units" => {
            match get("division_template") {
                Some(name) => {
                    if let Some(i) = template_index_named(w, CountryId(c), &name) {
                        crate::sim::template_locks::delete_template_and_units(w, CountryId(c), i, flag("disband", false));
                    }
                    // A template the country does not have: nothing to delete, as in the game.
                    true
                }
                None => false,
            }
        }
        "set_division_template_lock" => match get("division_template") {
            Some(name) => {
                if let Some(i) = template_index_named(w, CountryId(c), &name)
                    && let Some(tmpl) = w.training_state.templates.get(c as usize).and_then(|ts| ts.get(i as usize))
                {
                    let id = tmpl.id;
                    crate::sim::template_locks::set_template_lock(w, CountryId(c), id, flag("is_locked", true));
                }
                true
            }
            None => false,
        },
        "country_lock_all_division_template" => {
            let locked = if v.as_block().is_some() { flag("is_locked", true) } else { yes(v) };
            crate::sim::template_locks::set_country_template_lock(w, CountryId(c), locked);
            true
        }
        // `activate_advisor = TOKEN`: the advisor takes its seat for free, replacing the first
        // holder of a full slot.
        _ => match v.as_str().and_then(|t| w.people.character_data.advisor(t).map(|(_, a)| (a.token.clone(), a.slot.clone()))) {
            Some((token, slot)) => {
                let i = c as usize;
                if w.politics.ideas.get(i).is_some_and(|ideas| !ideas.contains(&token)) {
                    let ch = &*w.people.character_data;
                    let holders: Vec<String> = w
                        .politics
                        .ideas
                        .get(i)
                        .map(|ideas| ideas.iter().filter(|id| ch.advisor(id).is_some_and(|(_, x)| x.slot == slot)).cloned().collect())
                        .unwrap_or_default();
                    if holders.len() >= crate::characters::CharacterData::seat_count(&slot) as usize
                        && let Some(first) = holders.first()
                    {
                        let first = first.clone();
                        if let Some(ideas) = w.politics.ideas.get_mut(i) {
                            ideas.retain(|id| *id != first);
                        }
                    }
                    if let Some(ideas) = w.politics.ideas.get_mut(i) {
                        ideas.push(token);
                    }
                    crate::sim::world_country::refresh_country_mods_of(w, c);
                }
                true
            }
            None => false,
        },
    };
    if !done {
        audit_unsupported("effect", key);
    }
}
