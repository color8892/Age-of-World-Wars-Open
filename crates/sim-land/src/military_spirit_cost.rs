//! Engine rule: raw additive military-spirit category cost factors.

use crate::LandHost;
use aoww_data::modifiers::{FixedModifiers, ordinary_constant_raw};
use aoww_types::CountryId;
use aoww_world::World;

fn source_value(raw: &FixedModifiers, legacy: Option<f64>, key: &str, source: &str) -> Result<f64, String> {
    let value = match raw.get(key) {
        Some(None) => return Err(format!("unresolved military spirit cost: {source}/{key}")),
        Some(Some(value)) => legacy.unwrap_or(f64::from(aoww_types::cast::f64_to_f32(value as f64 / 100_000.0))),
        None if legacy.is_none() => 0.0,
        None => return Err(format!("military spirit cost lacks raw provenance: {source}/{key}")),
    };
    if !value.is_finite() {
        return Err(format!("nonfinite military spirit cost: {source}/{key}"));
    }
    Ok(value)
}

fn add(total: &mut f64, raw: &FixedModifiers, legacy: Option<f64>, key: &str, source: &str, sign: f64) -> Result<(), String> {
    *total += source_value(raw, legacy, key, source)? * sign;
    if !total.is_finite() {
        return Err(format!("military spirit cost sum overflow: {source}/{key}"));
    }
    Ok(())
}

fn doctrine(total: &mut f64, sources: &[FixedModifiers], legacy: Option<f64>, key: &str, id: &str) -> Result<(), String> {
    if sources.iter().any(|raw| raw.get(key) == Some(None)) {
        return Err(format!("unresolved doctrine military spirit cost: {id}/{key}"));
    }
    if let Some(value) = legacy {
        if !value.is_finite() || !sources.iter().any(|raw| raw.get(key).is_some()) {
            return Err(format!("invalid doctrine military spirit cost provenance: {id}/{key}"));
        }
        *total += value;
    } else {
        for raw in sources {
            add(total, raw, None, key, id, 1.0)?;
        }
    }
    if !total.is_finite() {
        return Err("military spirit cost sum overflow".into());
    }
    Ok(())
}

pub fn military_spirit_cost_factor(w: &World, host: &dyn LandHost, owner: CountryId, key: &str) -> Result<f64, String> {
    if !matches!(
        key,
        "army_spirit_category_type_cost_factor" | "navy_spirit_category_type_cost_factor" | "air_spirit_category_type_cost_factor"
    ) {
        return Err("unknown military spirit category cost key".into());
    }
    let c = owner.index();
    if w.alive.get(c) != Some(&true) {
        return Err("invalid or inactive military spirit country".into());
    }
    let empty = FixedModifiers::default();
    let mut total = 0.0;
    for id in w.politics.ideas.get(c).ok_or("invalid idea dimension")? {
        let s = w.st.idea_data.ideas.get(id).ok_or_else(|| format!("unknown active idea: {id}"))?;
        add(&mut total, &s.ideology_acceptance, s.modifiers.get(key).map(|&v| v as f64), key, id, 1.0)?;
    }
    if let Some(agency) = w.people.agency.get(c).ok_or("invalid agency dimension")?.as_ref().filter(|a| a.created) {
        for &(id, levels) in &agency.upgrades {
            let s = w.st.intel_data.upgrades.get(id as usize).ok_or("unknown active agency upgrade")?;
            let count = (levels as usize).min(s.level_modifiers.len().max(s.level_native_modifiers.len()));
            for i in 0..count {
                add(
                    &mut total,
                    s.level_native_modifiers.get(i).unwrap_or(&empty),
                    s.level_modifiers.get(i).and_then(|m| m.get(key)).map(|&v| v as f64),
                    key,
                    &s.id,
                    1.0,
                )?;
            }
        }
    }
    let research = w.research.researched.get(c).ok_or("invalid research dimension")?;
    if research.len() != w.st.tech.techs.len() {
        return Err("invalid technology dimension".into());
    }
    for (s, &done) in w.st.tech.techs.iter().zip(research) {
        if done {
            let legacy = w.st.intel_data.visibility.technology_modifiers.get(&s.id).and_then(|m| m.get(key)).copied();
            add(&mut total, &s.ideology_acceptance, legacy, key, &s.id, 1.0)?;
        }
    }
    for id in w.research.doctrines.grand_doctrines.get(c).ok_or("invalid grand doctrine dimension")? {
        let s = w.st.doctrine_data.nodes.get(id).ok_or("unknown active doctrine")?;
        doctrine(&mut total, &s.ideology_acceptance, s.modifiers.get(key).map(|&v| v as f64), key, id)?;
    }
    for progress in w.research.doctrines.doctrine_progress.get(c).ok_or("invalid doctrine progress dimension")? {
        let s = w.st.doctrine_data.nodes.get(&progress.sub).ok_or("unknown active subdoctrine")?;
        doctrine(&mut total, &s.ideology_acceptance, s.modifiers.get(key).map(|&v| v as f64), key, &progress.sub)?;
    }
    for s in host.active_doctrine_rewards(w, owner) {
        doctrine(&mut total, &s.ideology_acceptance, s.modifiers.get(key).map(|&v| v as f64), key, "doctrine reward")?;
    }
    let mut trait_add = |id: &str, sign: f64| -> Result<(), String> {
        let raw = w.st.leader_acceptance.get(id);
        let legacy = w.st.leader_traits.get(id);
        if raw.is_none() && legacy.is_none() {
            return Err(format!("unknown active country trait: {id}"));
        }
        let mut matched = false;
        for (name, value) in legacy.into_iter().flatten() {
            if name == key {
                matched = true;
                add(&mut total, raw.unwrap_or(&empty), Some(*value as f64), key, id, sign)?;
            }
        }
        if !matched {
            add(&mut total, raw.unwrap_or(&empty), None, key, id, sign)?;
        }
        Ok(())
    };
    for id in w.politics.ideas.get(c).ok_or("invalid idea dimension")? {
        if let Some((ch, role)) = host.held_advisor_role(w, owner, id)? {
            let character = w.people.character_data.characters.get(ch as usize).ok_or("unknown active character")?;
            for (id, sign) in host.advisor_trait_changes(w, &character.id, role)? {
                trait_add(&id, sign as f64)?;
            }
        }
    }
    if let Some(leader) = w.people.country_leaders.get(c).ok_or("invalid leader dimension")?.as_ref() {
        for id in &leader.traits {
            trait_add(id, 1.0)?;
        }
    }
    if w.people.attaches.iter().any(|&(sender, _)| sender == owner) {
        let s = w.st.intel_data.static_modifier_scripts.get("attache_sent");
        let fallback = s.map(FixedModifiers::native_from_script).unwrap_or_default();
        let raw = w.st.intel_data.static_native_modifiers.get("attache_sent").unwrap_or(&fallback);
        let mut matched = false;
        for (name, value) in &w.st.intel_data.attache_sent_modifiers {
            if name == key {
                matched = true;
                add(&mut total, raw, Some(*value as f64), key, "attache_sent", 1.0)?;
            }
        }
        if !matched {
            add(&mut total, raw, None, key, "attache_sent", 1.0)?;
        }
    }
    if let Some(pb) = w.countries.power_balance_state.get(c).ok_or("invalid BOP dimension")?.as_ref() {
        let def = w.st.bop.defs.get(pb.def as usize).ok_or("unknown active BOP")?;
        for (id, block) in def.active_direct(pb.range) {
            let mut matched = false;
            for (name, value) in &block.values {
                if name == key {
                    matched = true;
                    add(&mut total, &block.native, Some(*value), key, id, 1.0)?;
                }
            }
            if !matched {
                add(&mut total, &block.native, None, key, id, 1.0)?;
            }
        }
        if let Some(index) = pb.range {
            let s = def.ranges.get(index as usize).ok_or("unknown active BOP range")?;
            let mut matched = false;
            for (name, value) in &s.modifiers {
                if name == key {
                    matched = true;
                    add(&mut total, &s.native_modifiers, Some(*value), key, &s.id, 1.0)?;
                }
            }
            if !matched {
                add(&mut total, &s.native_modifiers, None, key, &s.id, 1.0)?;
            }
        }
        for id in &pb.modifiers {
            let values = w.st.bop.static_modifiers.get(id).ok_or("unknown active BOP static source")?;
            let raw = w.st.bop.static_native_modifiers.get(id).unwrap_or(&empty);
            let mut matched = false;
            for (name, value) in values {
                if name == key {
                    matched = true;
                    add(&mut total, raw, Some(*value), key, id, 1.0)?;
                }
            }
            if !matched {
                add(&mut total, raw, None, key, id, 1.0)?;
            }
        }
    }
    for id in w.countries.country_dynamic_mods.get(c).ok_or("invalid dynamic modifier dimension")? {
        let s = w.st.intel_data.visibility.dynamic_modifiers.get(id).ok_or_else(|| format!("unknown active dynamic modifier: {id}"))?;
        if !s.items.iter().any(|item| item.key.as_deref() == Some(key)) {
            continue;
        }
        if let Some(enable) = s.get("enable") {
            match host.trigger(w, enable.as_block().ok_or("malformed dynamic modifier enable")?, owner) {
                Some(true) => {}
                Some(false) => continue,
                None => return Err(format!("unknown dynamic modifier enable: {id}")),
            }
        }
        for item in &s.items {
            if item.key.as_deref() == Some(key) {
                let token = item.value.original_scalar().ok_or_else(|| format!("dynamic cost lacks original scalar: {id}/{key}"))?;
                let raw = ordinary_constant_raw(token)
                    .or_else(|| {
                        if token.starts_with('@') {
                            w.st.intel_data
                                .visibility
                                .dynamic_modifier_constants
                                .get(id)
                                .and_then(|m| m.get(token))
                                .and_then(|v| ordinary_constant_raw(v))
                        } else {
                            w.script_vars.country_vars.get(c).and_then(|vars| vars.known_raw(token))
                        }
                    })
                    .ok_or_else(|| format!("unknown dynamic cost operand: {id}/{token}"))?;
                let value = f64::from(aoww_types::cast::f64_to_f32(raw as f64 / 100_000.0));
                if !value.is_finite() {
                    return Err("nonfinite dynamic military spirit cost".into());
                }
                total += value;
                if !total.is_finite() {
                    return Err("military spirit cost sum overflow".into());
                }
            }
        }
    }
    for &(id, end) in w.statecraft.decisions.decisions_active.get(c).ok_or("invalid decision dimension")? {
        if end <= w.day {
            continue;
        }
        let s = w.st.decision_data.decisions.get(id as usize).ok_or("unknown active decision")?;
        if let Some(modifier) = s.modifier.as_ref() {
            let raw = s.ideology_acceptance.as_ref().unwrap_or(&empty);
            let selected = modifier.items.iter().filter(|item| item.key.as_deref() == Some(key)).count();
            if selected > 1 || selected == 1 && raw.get(key).is_none() {
                return Err(format!("ambiguous or missing decision cost provenance: {}", s.id));
            }
            add(&mut total, raw, None, key, &s.id, 1.0)?;
        }
    }
    for active in host.selected_targeted_instances(w, owner)? {
        let s = w.st.targeted_decisions.find_record(&active.category_id, &active.decision_id).ok_or("unknown active targeted decision")?;
        if let Some(modifier) = s.raw_body.get("modifier") {
            let modifier = modifier.as_block().ok_or("malformed targeted decision modifier")?;
            let raw = s.ideology_acceptance.as_ref().unwrap_or(&empty);
            let selected = modifier.items.iter().filter(|item| item.key.as_deref() == Some(key)).count();
            if selected > 1 || selected == 1 && raw.get(key).is_none() {
                return Err(format!("ambiguous or missing targeted decision cost provenance: {}", active.decision_id));
            }
            add(&mut total, raw, None, key, &active.decision_id, 1.0)?;
        }
    }
    Ok(total)
}
