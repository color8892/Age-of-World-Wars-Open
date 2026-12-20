//! Country sources of `starting_compliance`, summed exactly as script numbers
//! (docs/country.md#compliance-resistance-rule). State-for-controller and bilateral
//! aggregates are separate inputs; this never substitutes for them.
use super::World;
use crate::modifiers::FixedModifiers;
use crate::sim::CountryId;
use crate::sim::advisor_traits::advisor_trait_changes;
use crate::sim::advisor_traits::held_advisor_role;
use crate::sim::attache::attache_modifiers;
use crate::sim::cryptology::agency_starting_compliance_raw;
use crate::sim::power_balance::bop_starting_compliance_raw;
use crate::sim::targeted_runtime_state::selected_targeted_instances;

const KEY: &str = "starting_compliance";

fn add(total: &mut i64, raw: &FixedModifiers, legacy_present: bool, sign: i64, source: &str) -> Result<(), String> {
    let value = match raw.get(KEY) {
        Some(Some(value)) => value,
        None if !legacy_present => 0,
        _ => return Err(format!("starting_compliance raw unresolved: {source}")),
    };
    // Exact script-number sum; an overflow is an error, never a value recovered from f32.
    let value = value.checked_mul(sign).ok_or_else(|| format!("starting_compliance product overflow: {source}"))?;
    *total = total.checked_add(value).ok_or_else(|| format!("starting_compliance sum overflow: {source}"))?;
    Ok(())
}

/// Current represented country sources, as a script number (1/100000 units).
/// No percentage clamp, alive/owned-state gate or float reconstruction.
pub(crate) fn country_starting_compliance_raw(w: &World, owner: CountryId) -> Result<i64, String> {
    let c = owner.index();
    if c >= w.st.n_countries {
        return Err("invalid starting_compliance country".into());
    }
    let mut total = 0i64;
    for id in w.politics.ideas.get(c).ok_or("invalid ideas dimension")? {
        let source = w.st.idea_data.ideas.get(id).ok_or_else(|| format!("unknown active idea: {id}"))?;
        add(&mut total, &source.ideology_acceptance, source.modifiers.contains_key(KEY), 1, id)?;
    }
    let researched = w.research.researched.get(c).ok_or("invalid researched dimension")?;
    if researched.len() != w.st.tech.techs.len() {
        return Err("invalid technology dimension".into());
    }
    for (source, &done) in w.st.tech.techs.iter().zip(researched) {
        if done {
            let present = w.st.intel_data.visibility.technology_modifiers.get(&source.id).is_some_and(|m| m.contains_key(KEY));
            add(&mut total, &source.ideology_acceptance, present, 1, &source.id)?;
        }
    }
    let mut doctrine = |id: &str, sources: &[FixedModifiers], present: bool| -> Result<(), String> {
        // Direct+nested definitions have unresolved native merge identity.
        let retained = sources.iter().filter(|m| m.get(KEY).is_some()).count();
        if (retained == 0 && present) || retained > 1 {
            return Err(format!("ambiguous starting_compliance doctrine source: {id}"));
        }
        for source in sources {
            add(&mut total, source, false, 1, id)?;
        }
        Ok(())
    };
    for id in w.research.doctrines.grand_doctrines.get(c).ok_or("invalid grand doctrine dimension")? {
        let source = w.st.doctrine_data.nodes.get(id).ok_or_else(|| format!("unknown active doctrine: {id}"))?;
        doctrine(id, &source.ideology_acceptance, source.modifiers.contains_key(KEY))?;
    }
    for progress in w.research.doctrines.doctrine_progress.get(c).ok_or("invalid doctrine progress dimension")? {
        let source = w.st.doctrine_data.nodes.get(&progress.sub).ok_or("unknown active subdoctrine")?;
        doctrine(&progress.sub, &source.ideology_acceptance, source.modifiers.contains_key(KEY))?;
    }
    for source in crate::sim::doctrine_progress::active_doctrine_rewards(w, owner) {
        doctrine("doctrine reward", &source.ideology_acceptance, source.modifiers.contains_key(KEY))?;
    }
    let empty = FixedModifiers::default();
    let mut trait_source = |id: &str, sign: i64| -> Result<(), String> {
        let raw = w.st.leader_acceptance.get(id);
        let legacy = w.st.leader_traits.get(id);
        if raw.is_none() && legacy.is_none() {
            return Err(format!("unknown active country trait: {id}"));
        }
        add(&mut total, raw.unwrap_or(&empty), legacy.is_some_and(|m| m.iter().any(|(key, _)| key == KEY)), sign, id)
    };
    // Advisor base traits are already folded into their generated idea.
    for id in &w.politics.ideas[c] {
        let Some((ch, role)) = held_advisor_role(w, owner, id)? else {
            continue;
        };
        let character = &w.people.character_data.characters[ch as usize];
        for (id, sign) in advisor_trait_changes(w, &character.id, role)? {
            trait_source(&id, sign)?;
        }
    }
    if let Some(leader) = w.people.country_leaders.get(c).ok_or("invalid country leader dimension")?.as_ref() {
        for id in &leader.traits {
            trait_source(id, 1)?;
        }
    }
    if w.people.attaches.iter().any(|&(sender, _)| sender == owner) {
        let raw = w.st.intel_data.static_native_modifiers.get("attache_sent");
        let script = w.st.intel_data.static_modifier_scripts.get("attache_sent");
        let fallback = script.map(FixedModifiers::native_from_script).unwrap_or_default();
        let present = attache_modifiers(w, c).iter().any(|(key, _)| key == KEY)
            || script.is_some_and(|s| s.items.iter().any(|i| i.key.as_deref() == Some(KEY)));
        add(&mut total, raw.unwrap_or(&fallback), present, 1, "attache_sent")?;
    }
    for value in [bop_starting_compliance_raw(w, owner)?, agency_starting_compliance_raw(w, owner)?] {
        total = total.checked_add(value).ok_or("starting_compliance sum overflow")?;
    }
    for id in w.countries.country_dynamic_mods.get(c).ok_or("invalid dynamic modifier dimension")? {
        let source =
            w.st.intel_data.visibility.dynamic_modifiers.get(id).ok_or_else(|| format!("unknown active dynamic modifier: {id}"))?;
        if !source.items.iter().any(|i| i.key.as_deref() == Some(KEY)) {
            continue;
        }
        if let Some(enable) = source.get("enable") {
            let enable = enable.as_block().ok_or("malformed dynamic modifier enable")?;
            match crate::script::conditions::trigger(w, enable, owner.raw()) {
                Some(true) => {}
                Some(false) => continue,
                None => return Err(format!("unknown dynamic modifier enable: {id}")),
            }
        }
        let mut raw = FixedModifiers::native_from_script(source);
        if raw.get(KEY) == Some(None) {
            let token = source
                .items
                .iter()
                .rev()
                .find(|i| i.key.as_deref() == Some(KEY))
                .and_then(|i| i.value.original_scalar())
                .ok_or("dynamic modifier lacks original scalar")?;
            let value = if token.starts_with('@') {
                w.st.intel_data
                    .visibility
                    .dynamic_modifier_constants
                    .get(id)
                    .and_then(|m| m.get(token))
                    .and_then(|v| crate::modifiers::ordinary_constant_raw(v))
            } else {
                w.script_vars.country_vars.get(c).and_then(|v| v.known_raw(token))
            }
            .ok_or_else(|| format!("unknown dynamic starting_compliance operand: {id}/{token}"))?;
            raw.resolve_raw(KEY, value);
        }
        add(&mut total, &raw, false, 1, id)?;
    }
    for &(id, end) in w.statecraft.decisions.decisions_active.get(c).ok_or("invalid decisions dimension")? {
        if end <= w.day {
            continue;
        }
        let source = w.st.decision_data.decisions.get(id as usize).ok_or("unknown active decision")?;
        let Some(modifier) = source.modifier.as_ref() else {
            continue;
        };
        let present = modifier.items.iter().any(|i| i.key.as_deref() == Some(KEY));
        add(&mut total, source.ideology_acceptance.as_ref().unwrap_or(&empty), present, 1, &source.id)?;
    }
    for active in selected_targeted_instances(w, owner)? {
        let source =
            w.st.targeted_decisions.find_record(&active.category_id, &active.decision_id).ok_or("unknown active targeted decision")?;
        let present = match source.raw_body.get("modifier") {
            Some(value) => {
                value.as_block().ok_or("malformed targeted decision modifier")?.items.iter().any(|i| i.key.as_deref() == Some(KEY))
            }
            None => continue,
        };
        add(&mut total, source.ideology_acceptance.as_ref().unwrap_or(&empty), present, 1, &active.decision_id)?;
    }
    Ok(total)
}
