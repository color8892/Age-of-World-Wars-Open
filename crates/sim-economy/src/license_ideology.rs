//! Ideology term of licence acceptance (engine rule, docs/equipment.md#licence-acceptance-rule):
//! the buyer's ruling group selects the key `<group>_acceptance`, and the seller's sources of
//! that key are summed exactly as script numbers (docs/scripting.md#script-numbers). The sum
//! is truncated toward zero to whole units, then divided by
//! `LICENCE_ACCEPTANCE_IDEOLOGY_DIVISOR`, truncating toward zero. A source whose value is not
//! represented exactly keeps the term unknown.
use super::World;
use crate::EconomyHost;
use crate::license_acceptance::LICENCE_ACCEPTANCE_IDEOLOGY_DIVISOR;
use aoww_data::modifiers::FixedModifiers;
use aoww_data::world_data::PARTIES;
use aoww_types::CountryId;

fn contribution(raw: &FixedModifiers, key: &str, unrepresented: bool) -> Option<i64> {
    match raw.get(key) {
        Some(value) => value,
        None if unrepresented => None,
        None => Some(0),
    }
}

pub fn license_ideological_acceptance_points(w: &World, host: &dyn EconomyHost, seller: CountryId, buyer: CountryId) -> Option<i32> {
    let c = seller.index();
    if w.alive.get(c) != Some(&true) || w.alive.get(buyer.index()) != Some(&true) {
        return None;
    }
    // Custom group identity is not represented by World's four-party enum.
    if w.st.ideology_groups.values().any(|group| !PARTIES.contains(&group.as_str())) {
        return None;
    }
    let key = format!("{}_acceptance", host.leader_group(w, buyer.raw()));
    let mut total = 0i64;
    let mut add = |raw: &FixedModifiers, unrepresented: bool, sign: i64| -> Option<()> {
        let value = contribution(raw, &key, unrepresented)?;
        // Engine bound: a contribution must stay representable after weighting by
        // the script-number scale; a larger one keeps the term unknown.
        let scaled = value.checked_mul(100_000)? / 100_000;
        total = total.checked_add(scaled.checked_mul(sign)?)?;
        Some(())
    };
    for id in w.politics.ideas.get(c)? {
        let idea = w.st.idea_data.ideas.get(id)?;
        add(&idea.ideology_acceptance, idea.modifiers.contains_key(&key), 1)?;
    }
    for (tech, &done) in w.st.tech.techs.iter().zip(w.research.researched.get(c)?) {
        if done {
            add(&tech.ideology_acceptance, false, 1)?;
        }
    }
    for id in w.research.doctrines.grand_doctrines.get(c)? {
        let node = w.st.doctrine_data.nodes.get(id)?;
        if node.ideology_acceptance.is_empty() && node.modifiers.contains_key(&key) {
            return None;
        }
        if node.ideology_acceptance.iter().filter(|raw| raw.get(&key).is_some()).count() > 1 {
            return None;
        }
        for raw in &node.ideology_acceptance {
            add(raw, false, 1)?;
        }
    }
    for progress in w.research.doctrines.doctrine_progress.get(c)? {
        let node = w.st.doctrine_data.nodes.get(&progress.sub)?;
        if node.ideology_acceptance.is_empty() && node.modifiers.contains_key(&key) {
            return None;
        }
        if node.ideology_acceptance.iter().filter(|raw| raw.get(&key).is_some()).count() > 1 {
            return None;
        }
        for raw in &node.ideology_acceptance {
            add(raw, false, 1)?;
        }
    }
    for reward in host.active_doctrine_rewards(w, seller) {
        if reward.ideology_acceptance.is_empty() && reward.modifiers.contains_key(&key) {
            return None;
        }
        if reward.ideology_acceptance.iter().filter(|raw| raw.get(&key).is_some()).count() > 1 {
            return None;
        }
        for raw in &reward.ideology_acceptance {
            add(raw, false, 1)?;
        }
    }
    let empty = FixedModifiers::default();
    let trait_source = |id: &str| {
        let raw = w.st.leader_acceptance.get(id).unwrap_or(&empty);
        let missing = w.st.leader_traits.get(id).is_some_and(|m| m.iter().any(|(name, _)| name == &key));
        (raw, missing)
    };
    // Generated advisor ideas already contain their base traits. Add only
    // the saved changes here, matching advisor_trait_modifiers' identity.
    for id in w.politics.ideas.get(c)? {
        let Some((ch, role)) = host.held_advisor_role(w, seller, id).ok()? else {
            continue;
        };
        let character = w.people.character_data.characters.get(ch as usize)?.id.clone();
        for (id, sign) in host.advisor_trait_changes(w, &character, role).ok()? {
            let (raw, missing) = trait_source(&id);
            add(raw, missing, sign)?;
        }
    }
    if let Some(leader) = w.people.country_leaders.get(c)?.as_ref() {
        for id in &leader.traits {
            let (raw, missing) = trait_source(id);
            add(raw, missing, 1)?;
        }
    }
    if w.people.attaches.iter().any(|&(sender, _)| sender == seller) {
        if let Some(script) = w.st.intel_data.static_modifier_scripts.get("attache_sent") {
            add(&FixedModifiers::acceptance_from_script(script), false, 1)?;
        } else if aoww_world::shared_reads::attache_modifiers(w, c).iter().any(|(name, _)| name == &key) {
            return None;
        }
    }
    // Balance of power: the same sources and order as power_balance_country_modifiers,
    // each from its retained raw tokens (a numeric value without one stays unknown).
    if let Some(pb) = w.countries.power_balance_state.get(c)?.as_ref() {
        let def = w.st.bop.defs.get(pb.def as usize)?;
        let has = |values: &[(String, f64)]| values.iter().any(|(name, _)| name == &key);
        for (_, block) in def.active_direct(pb.range) {
            add(&block.native, has(&block.values), 1)?;
        }
        if let Some(range) = pb.range {
            let range = def.ranges.get(range as usize)?;
            add(&range.native_modifiers, has(&range.modifiers), 1)?;
        }
        for id in &pb.modifiers {
            let values = w.st.bop.static_modifiers.get(id)?;
            add(w.st.bop.static_native_modifiers.get(id).unwrap_or(&empty), has(values), 1)?;
        }
    }
    if w.people.agency.get(c).and_then(Option::as_ref).is_some_and(|a| {
        a.created
            && a.upgrades.iter().any(|&(id, levels)| {
                w.st.intel_data
                    .upgrades
                    .get(id as usize)
                    .is_some_and(|u| u.level_modifiers.iter().take(levels as usize).any(|m| m.contains_key(&key)))
            })
    }) {
        return None;
    }
    for id in w.countries.country_dynamic_mods.get(c)? {
        let script = w.st.intel_data.visibility.dynamic_modifiers.get(id)?;
        if !script.items.iter().any(|item| item.key.as_deref() == Some(key.as_str())) {
            continue;
        }
        if let Some(enable) = script.get("enable") {
            match host.script_trigger(w, enable.as_block()?, seller) {
                Some(true) => {}
                Some(false) => continue,
                None => return None,
            }
        }
        let mut raw = FixedModifiers::acceptance_from_script(script);
        if raw.get(&key) == Some(None) {
            let operand = script.items.iter().rev().find(|item| item.key.as_deref() == Some(key.as_str()))?.value.original_scalar()?;
            // Only a source-proven custom identity is admitted here. No
            // generic script-number fallback, ambient temps or builtins.
            raw.resolve_raw(&key, w.script_vars.country_vars.get(c)?.known_raw(operand)?);
        }
        add(&raw, false, 1)?;
    }
    for &(id, end) in w.statecraft.decisions.decisions_active.get(c)? {
        if end <= w.day {
            continue;
        }
        let definition = w.st.decision_data.decisions.get(id as usize)?;
        if let Some(script) = definition.modifier.as_ref()
            && script.items.iter().any(|item| item.key.as_deref() == Some(key.as_str()))
        {
            add(definition.ideology_acceptance.as_ref()?, true, 1)?;
        }
    }
    for (category_id, decision_id) in host.selected_targeted_decision_ids(w, seller).ok()? {
        let definition = w.st.targeted_decisions.find_record(&category_id, &decision_id)?;
        if let Some(value) = definition.raw_body.get("modifier")
            && value.as_block()?.items.iter().any(|item| item.key.as_deref() == Some(key.as_str()))
        {
            add(definition.ideology_acceptance.as_ref()?, true, 1)?;
        }
    }
    // Quantize the aggregate, not each source: sources that cancel stay cancelled.
    Some(i32::try_from(total / 100_000).ok()? / LICENCE_ACCEPTANCE_IDEOLOGY_DIVISOR)
}
