//! Character traits changing during play (`add_trait`, `remove_trait`, `add_unit_leader_trait`,
//! `remove_unit_leader_trait`). See docs/scripting.md#script-character-traits.
use super::{BTreeSet, Bin, PoliticsHost, World, military_hour};

/// The key a character's changes are kept under: the character, and the slot for an advisor role.
fn trait_key(id: &str, slot: Option<&str>) -> String {
    match slot {
        Some(slot) => format!("{id}@{slot}"),
        None => id.to_owned(),
    }
}

/// Whether the unit leader role of `ch` has the trait now.
pub fn unit_leader_has_trait(w: &World, host: &dyn PoliticsHost, ch: u32, name: &str) -> bool {
    if host.timed_unit_leader_trait_active(w, ch, name, military_hour(w)) {
        return true;
    }
    let Some(c) = w.people.character_data.characters.get(ch as usize) else { return false };
    let key = trait_key(&c.id, None);
    if w.people.traits_removed.get(&key).is_some_and(|r| r.iter().any(|t| t == name)) {
        return false;
    }
    c.leader.as_ref().is_some_and(|l| l.traits.iter().any(|t| t == name))
        || w.people.traits_added.get(&key).is_some_and(|a| a.iter().any(|t| t == name))
}

/// Adds or removes a trait of one role of character `ch`. False when the role cannot be found.
pub fn change_character_trait(
    w: &mut World,
    host: &dyn PoliticsHost,
    ch: u32,
    name: &str,
    add: bool,
    slot: Option<&str>,
    ideology: Option<&str>,
) -> bool {
    let Some(character) = w.people.character_data.characters.get(ch as usize) else { return false };
    if slot == Some("navy_leader")
        || (slot.is_none() && ideology.is_none() && character.leader.is_none() && character.navy_leader.is_some())
    {
        if ideology.is_some() {
            return false;
        }
        return host.change_navy_leader_trait(w, ch, name, add);
    }
    let id = character.id.clone();
    if let Some(ideology) = ideology {
        return crate::leader_traits::change_character_political_trait(w, host, ch, Some(ideology), name, add);
    }
    if let Some(slot) = slot {
        return host.change_advisor_trait(w, ch, slot, name, add);
    }
    let affects_skill =
        w.st.border_war_traits.traits.get(name).is_some_and(|t| t.personal_modifiers.get("skill_bonus_factor").is_some_and(|v| *v != 0.0));
    let previous_skill_factor = affects_skill.then(|| unit_leader_skill_bonus_factor(w, host, ch));
    let base =
        w.people.character_data.characters.get(ch as usize).and_then(|c| c.leader.as_ref()).map(|l| l.traits.clone()).unwrap_or_default();
    let key = trait_key(&id, None);
    let started_with = base.iter().any(|t| t == name);
    let added = w.people.traits_added.entry(key.clone()).or_default();
    added.retain(|t| t != name);
    if add {
        if !started_with {
            added.push(name.to_owned());
        }
        if let Some(r) = w.people.traits_removed.get_mut(&key) {
            r.retain(|t| t != name);
        }
    } else if started_with {
        let r = w.people.traits_removed.entry(key).or_default();
        if !r.iter().any(|t| t == name) {
            r.push(name.to_owned());
        }
    }
    w.people.traits_added.retain(|_, v| !v.is_empty());
    w.people.traits_removed.retain(|_, v| !v.is_empty());
    if previous_skill_factor.is_some_and(|factor| factor != unit_leader_skill_bonus_factor(w, host, ch)) {
        host.refresh_army_status_skill_bonuses(w);
    }
    true
}

pub fn unit_leader_skill_bonus_factor(w: &World, host: &dyn PoliticsHost, ch: u32) -> f64 {
    (1.0 + unit_leader_active_trait_names(w, host, ch)
        .iter()
        .filter_map(|name| w.st.border_war_traits.traits.get(*name))
        .map(|t| t.personal_modifiers.get("skill_bonus_factor").copied().unwrap_or(0.0))
        .sum::<f64>())
    .max(0.0)
}

/// Enumerate the union, including timed status grants, before testing activity.
pub fn unit_leader_active_trait_names<'w>(w: &'w World, host: &dyn PoliticsHost, ch: u32) -> BTreeSet<&'w str> {
    let Some(character) = w.people.character_data.characters.get(ch as usize) else {
        return BTreeSet::new();
    };
    character
        .leader
        .as_ref()
        .into_iter()
        .flat_map(|r| r.traits.iter())
        .chain(w.people.traits_added.get(&character.id).into_iter().flatten())
        .chain(w.people.timed_unit_leader_traits.iter().filter(|r| r.character == ch).map(|r| &r.name))
        .map(String::as_str)
        .filter(|name| unit_leader_has_trait(w, host, ch, name))
        .collect()
}

pub use aoww_world::shared_reads::advisor_trait_modifiers;

/// The trait changes.
pub fn state_character_traits(w: &mut World, b: &mut Bin) {
    b.item(&mut w.people.traits_added);
    b.item(&mut w.people.traits_removed);
    if w.people.traits_added.keys().chain(w.people.traits_removed.keys()).any(|k| k.is_empty()) {
        b.fail("invalid character traits");
    }
}
