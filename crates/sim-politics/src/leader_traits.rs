//! Country leaders during play: the line of succession per ideology (`leader_roster`), who leads
//! the country now (`country_leaders`, rebuilt from the roster by `sync_leader`), and the effects
//! that change them (`add_country_leader_role`, `promote_character`, `retire_country_leader`,
//! `retire_character`, `kill_country_leader`, `create_country_leader`, `add_country_leader_trait`,
//! `remove_country_leader_trait`, `swap_ruler_traits`). The modifiers a leader's traits carry reach
//! the country through `refresh_country_mods_of`. See docs/scripting.md#script-country-leaders.
use super::{Bin, PoliticsHost, World};
use crate::leader_role_expiry::{
    reconcile_leader_role_expiries, set_leader_role_expiry, source_leader_role_expiry, tick_leader_role_expiries,
};
use crate::leader_sickness::reconcile_leader_sickness;
use crate::special_projects::{add_scientist_record, scientist_country, scientist_of_character};
use crate::world_view::split_forces;
use aoww_data::world_data::PARTIES;
use aoww_types::{CountryId, LeaderInfo, RosterLeader};

/// Engine rule (docs/country.md#political-trait-rule): removal is stable, so the other traits
/// keep the order in which they were gained; every copy of the name goes.
pub(crate) fn remove_political_trait(traits: &mut Vec<String>, name: &str) {
    traits.retain(|trait_id| trait_id != name);
}

pub fn swap_current_leader_traits(w: &mut World, host: &dyn PoliticsHost, c: u16, removed: &str, added: &str) -> bool {
    if c as usize >= w.st.n_countries {
        return false;
    }
    if !political_trait_known(w, removed) || !political_trait_known(w, added) {
        return false;
    }
    let group = leader_group(w, c);
    let Some(entry) = w.people.leader_roster.get_mut(c as usize).and_then(|r| r.iter_mut().find(|e| e.group == group)) else {
        return false;
    };
    swap_political_trait(&mut entry.leader.traits, removed, added);
    sync_leader(w, host, c);
    true
}

/// `swap_country_leader_traits` addresses a character role, unlike the
/// country's current `swap_ruler_traits`. Omitted ideology is unambiguous
/// only for a character with exactly one published political role.
pub fn swap_character_leader_traits(
    w: &mut World,
    host: &dyn PoliticsHost,
    ch: u32,
    ideology: Option<&str>,
    removed: &str,
    added: &str,
) -> bool {
    if !political_trait_known(w, removed) || !political_trait_known(w, added) {
        return false;
    }
    let Some((country, at)) = character_political_role(w, host, ch, ideology) else {
        return false;
    };
    if let Some(entry) = w.people.leader_roster.get_mut(country as usize).and_then(|r| r.get_mut(at)) {
        swap_political_trait(&mut entry.leader.traits, removed, added);
    }
    sync_leader(w, host, country);
    true
}

pub fn change_character_political_trait(
    w: &mut World,
    host: &dyn PoliticsHost,
    ch: u32,
    ideology: Option<&str>,
    name: &str,
    add: bool,
) -> bool {
    let Some((country, at)) = character_political_role(w, host, ch, ideology) else {
        return false;
    };
    let Some(entry) = w.people.leader_roster.get_mut(country as usize).and_then(|r| r.get_mut(at)) else {
        return false;
    };
    let traits = &mut entry.leader.traits;
    if add {
        if !traits.iter().any(|trait_id| trait_id == name) {
            traits.push(name.to_owned());
        }
    } else {
        remove_political_trait(traits, name);
    }
    sync_leader(w, host, country);
    true
}

/// Attach an existing, currently unowned character. Moving an owned
/// character remains the separate `set_nationality` operation. Repeated
/// recruitment is a no-op and does not revive a deliberately removed role.
pub fn recruit_existing_character(w: &mut World, country: CountryId, id: &str) -> Result<bool, String> {
    if w.alive.get(country.index()) != Some(&true) {
        return Err("recruitment requires a living country".into());
    }
    let ch = *w.people.character_data.by_id.get(id).ok_or("unknown recruit character")?;
    let character = w.people.character_data.characters.get(ch as usize).filter(|c| c.id == id).ok_or("invalid recruit identity")?;
    if w.people.characters.iter().enumerate().any(|(owner, set)| owner != country.index() && set.contains(id)) {
        return Err("character already recruited by another country".into());
    }
    let scientist_role = character.scientist.clone();
    let Some(chars) = w.people.characters.get_mut(country.index()) else {
        return Err("recruitment requires a valid country".into());
    };
    if chars.contains(id) {
        return Ok(false);
    }
    chars.insert(id.to_owned());
    crate::advisor_traits::construct_advisor_trait_roles(w, ch);
    if crate::special_projects::revive_scientist_in(crate::world_view::split_special_projects(w).0.sp, ch).is_none()
        && let Some(role) = scientist_role
    {
        add_scientist_record(w, ch, &role, 0, None);
    }
    Ok(true)
}

/// The group an ideology or sub-ideology name belongs to.
pub fn ideology_group_of(w: &World, name: &str) -> String {
    w.st.ideology_groups.get(name).cloned().unwrap_or_else(|| name.to_owned())
}

/// Makes the first leader of the ruling group the country's leader (none if the group has
/// none), and recomputes the country's modifiers.
pub fn sync_leader(w: &mut World, host: &dyn PoliticsHost, c: u16) {
    reconcile_leader_role_expiries(w);
    let group = leader_group(w, c);
    let leader = w.people.leader_roster.get(c as usize).and_then(|r| r.iter().find(|e| e.group == group)).map(|e| e.leader.clone());
    if let Some(slot) = w.people.country_leaders.get_mut(c as usize) {
        *slot = leader;
    }
    host.refresh_country_mods_of(w, c);
}

pub fn add_leader_role_timed(
    w: &mut World,
    host: &dyn PoliticsHost,
    c: u16,
    group: &str,
    ideology: &str,
    leader: LeaderInfo,
    promote: bool,
    expiry: Option<u64>,
) -> bool {
    let key = (leader.character.clone(), ideology.to_owned());
    let source_expiry = expiry
        .or_else(|| {
            w.people.leader_role_expiries.iter().find(|r| r.owner == c && r.character == key.0 && r.ideology == key.1).map(|r| r.due_hour)
        })
        .or_else(|| source_leader_role_expiry(w, CountryId(c), &key.0, &key.1));
    if expiry.is_none() && source_expiry.is_some_and(|due| due <= w.event_queue.script_military_hour.unwrap_or(w.day as u64 * 24)) {
        return false;
    }
    let Some(roster) = w.people.leader_roster.get_mut(c as usize) else { return false };
    let at = roster.iter().position(|e| e.ideology == ideology && e.leader.character == leader.character);
    let entry = RosterLeader { group: group.to_owned(), ideology: ideology.to_owned(), leader };
    match at {
        Some(i) if !promote => {
            if let Some(slot) = roster.get_mut(i) {
                *slot = entry;
            }
        }
        Some(i) => {
            roster.remove(i);
            let first = roster.iter().position(|e| e.group == group).unwrap_or(roster.len());
            roster.insert(first, entry);
        }
        None if promote => {
            let first = roster.iter().position(|e| e.group == group).unwrap_or(roster.len());
            roster.insert(first, entry);
        }
        None => roster.push(entry),
    }
    if expiry.is_some() || !w.people.leader_role_expiries.iter().any(|r| r.owner == c && r.character == key.0 && r.ideology == key.1) {
        set_leader_role_expiry(w, CountryId(c), &key.0, &key.1, source_expiry);
    }
    sync_leader(w, host, c);
    if expiry.is_some() {
        tick_leader_role_expiries(w, host, w.event_queue.script_military_hour.unwrap_or(w.day as u64 * 24));
    }
    true
}

/// Makes `character` the first of its group (`group` names it when it holds several roles).
/// A character with no role yet gets its own from `common/characters`.
pub fn promote_leader(w: &mut World, host: &dyn PoliticsHost, c: u16, character: &str, group: Option<&str>) -> bool {
    let Some(roster) = w.people.leader_roster.get(c as usize) else { return false };
    // Merge held roles with definitions by exact identity. Held traits win;
    // missing roles can only be obtained from a recruited character.
    let mut roles: Vec<_> = roster.iter().filter(|r| r.leader.character == character).cloned().collect();
    if w.people.characters.get(c as usize).is_some_and(|set| set.contains(character)) {
        for role in w.st.character_roles.get(character).into_iter().flatten() {
            if !roles.iter().any(|r| r.ideology == role.ideology || (r.ideology == r.group && r.group == role.group)) {
                roles.push(role.clone());
            }
        }
    }
    let role = if let Some(wanted) = group {
        let exact: Vec<_> = roles.iter().filter(|r| r.ideology == wanted).collect();
        if let [only] = exact.as_slice() {
            Some((*only).clone())
        } else if exact.is_empty() {
            let group = ideology_group_of(w, wanted);
            let matches: Vec<_> = roles.iter().filter(|r| r.group == group).collect();
            if let [only] = matches.as_slice() { Some((*only).clone()) } else { None }
        } else {
            None
        }
    } else if let [only] = roles.as_slice() {
        Some(only.clone())
    } else {
        None
    };
    match role {
        Some(r) => add_leader_role(w, host, c, &r.group, &r.ideology, r.leader, true),
        None => false,
    }
}

/// Removes the current leader from the line of succession; the next of the group, if any, leads.
pub fn retire_current_leader(w: &mut World, host: &dyn PoliticsHost, c: u16) -> bool {
    let group = leader_group(w, c);
    let Some(roster) = w.people.leader_roster.get_mut(c as usize) else { return false };
    let Some(i) = roster.iter().position(|e| e.group == group) else { return false };
    roster.remove(i);
    sync_leader(w, host, c);
    true
}

/// `retire_character`: the character leaves every role it has for the country, and the country
/// no longer holds it. False when it held nothing (not recruited, no role, no line of succession).
pub fn retire_character_fully(w: &mut World, host: &dyn PoliticsHost, c: u16, character: &str) -> bool {
    let mut changed = retire_leader_character(w, host, c, character);
    let data = w.people.character_data.clone();
    // The scientist role ends while the character is still recruited, so
    // `scientist_country` can confirm whose record it is; the semantics
    // follow `remove_scientist_role`: the facility frees at once (the
    // daily tick would otherwise leave it unoperable until tomorrow) and
    // a later re-recruit revives the record through `add_scientist_record`.
    if let Some(&ch) =
        data.by_id.get(character).or_else(|| data.by_id.iter().find(|(k, _)| k.eq_ignore_ascii_case(character)).map(|(_, v)| v))
        && let Some(s) = scientist_of_character(w, ch)
        && scientist_country(w, host, s) == c
    {
        crate::special_projects::retire_scientist_in(crate::world_view::split_special_projects(w).0.sp, s);
        host.reconcile_supportive_scientists(w);
        changed = true;
    }
    let held = w.people.characters.get(c as usize).and_then(|set| set.iter().find(|id| id.eq_ignore_ascii_case(character)).cloned());
    if let Some(id) = held {
        if let Some(&ch) = data.by_id.get(&id) {
            split_forces(w).0.naval.navy_role_grant_timers.retain(|r| r.character != ch);
        }
        if let Some(set) = w.people.characters.get_mut(c as usize) {
            set.remove(&id);
        }
        changed = true;
    }
    if let Some(&ch) =
        data.by_id.get(character).or_else(|| data.by_id.iter().find(|(k, _)| k.eq_ignore_ascii_case(character)).map(|(_, v)| v))
    {
        if aoww_world::inspection::captured_army_leader(w, ch).is_some_and(|capture| capture.owner == c) {
            changed |= host.release_captured_army_leader(w, ch);
        }
        let (forces, _) = split_forces(w);
        for a in forces.army_command.armies.iter_mut().filter(|a| a.owner == c && a.general == Some(ch)) {
            a.general = None;
            changed = true;
        }
        for g in forces.army_command.army_groups.iter_mut().filter(|g| g.owner == c && g.marshal == Some(ch)) {
            g.marshal = None;
            changed = true;
        }
        if let Some(char_def) = data.characters.get(ch as usize)
            && let Some(ideas) = w.politics.ideas.get_mut(c as usize)
        {
            let tokens: Vec<String> = char_def.advisors.iter().map(|a| a.token.clone()).collect();
            let before = ideas.len();
            ideas.retain(|i| !tokens.contains(i));
            if ideas.len() != before {
                host.refresh_country_mods_of(w, c);
                changed = true;
            }
        }
    }
    host.reconcile_naval_organization(w);
    reconcile_leader_sickness(w, host);
    changed
}

/// Adds or removes a trait of the country's current leader. False when it has none.
pub fn change_leader_trait(w: &mut World, host: &dyn PoliticsHost, c: u16, name: &str, add: bool) -> bool {
    let group = leader_group(w, c);
    let Some(entry) = w.people.leader_roster.get_mut(c as usize).and_then(|r| r.iter_mut().find(|e| e.group == group)) else {
        return false;
    };
    if add {
        if !entry.leader.traits.iter().any(|t| t == name) {
            entry.leader.traits.push(name.to_owned());
        }
    } else {
        remove_political_trait(&mut entry.leader.traits, name);
    }
    sync_leader(w, host, c);
    true
}

/// Engine rule (docs/country.md#political-trait-rule): `added` takes the place of `removed`. A
/// trait the role already has is not added a second time, and a missing `removed` leaves
/// `added` at the end.
fn swap_political_trait(traits: &mut Vec<String>, removed: &str, added: &str) {
    if removed == added {
        return;
    }
    let at = traits.iter().position(|trait_id| trait_id == removed);
    remove_political_trait(traits, removed);
    if traits.iter().any(|trait_id| trait_id == added) {
        return;
    }
    traits.insert(at.unwrap_or(traits.len()), added.to_owned());
}

fn political_trait_known(w: &World, name: &str) -> bool {
    w.st.leader_traits.contains_key(name)
        || w.st.leader_acceptance.contains_key(name)
        || w.st.leader_trait_targeted_modifiers.contains_key(name)
}

fn character_political_role(w: &World, host: &dyn PoliticsHost, ch: u32, ideology: Option<&str>) -> Option<(u16, usize)> {
    let character = w.people.character_data.characters.get(ch as usize)?;
    let country = host.character_country(w, ch);
    let roster = w.people.leader_roster.get(country as usize)?;
    // A group key or one of its sub-ideologies selects that group's role:
    // vanilla writes both (Canada's focus uses `ideology = liberalism`).
    // An unregistered name selects nothing.
    let group = match ideology {
        None => None,
        Some(name) if PARTIES.contains(&name) => Some(name),
        Some(name) => Some(w.st.ideology_groups.get(name)?.as_str()),
    };
    let mut roles =
        roster.iter().enumerate().filter(|(_, row)| row.leader.character == character.id && group.is_none_or(|group| row.group == group));
    let (at, _) = roles.next()?;
    roles.next().is_none().then_some((country, at))
}

/// The ideology group (`democratic`, `fascism`, ...) the country is ruled by.
pub fn leader_group(w: &World, c: u16) -> &'static str {
    w.politics.ideology.get(c as usize).and_then(|&id| PARTIES.get(id as usize)).copied().unwrap_or("democratic")
}

/// Gives `leader` a role in `group`. A character already holding one for the group is replaced
/// in its place; `promote` puts the role first, which makes it that party's leader.
pub fn add_leader_role(
    w: &mut World,
    host: &dyn PoliticsHost,
    c: u16,
    group: &str,
    ideology: &str,
    leader: LeaderInfo,
    promote: bool,
) -> bool {
    add_leader_role_timed(w, host, c, group, ideology, leader, promote, None)
}

/// Removes every role of `character` from the country's lines of succession.
pub fn retire_leader_character(w: &mut World, host: &dyn PoliticsHost, c: u16, character: &str) -> bool {
    let Some(roster) = w.people.leader_roster.get_mut(c as usize) else { return false };
    let before = roster.len();
    roster.retain(|e| e.leader.character != character);
    let changed = roster.len() != before;
    if changed {
        sync_leader(w, host, c);
    }
    changed
}

/// The lines of succession.
pub fn state_leader_roster(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.people.leader_roster);
    if w.people.leader_roster.len() != w.st.n_countries
        || w.people
            .leader_roster
            .iter()
            .flatten()
            .any(|e| e.group.is_empty() || e.ideology.is_empty() || ideology_group_of(w, &e.ideology) != e.group)
    {
        b.fail("invalid leader roster");
    }
}
