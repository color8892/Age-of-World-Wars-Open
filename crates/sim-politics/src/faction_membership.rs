//! Faction membership clocks and explicit native dismissal rules.
use super::{BTreeMap, BTreeSet, Bin, CommandError, PoliticsHost, World};
use crate::faction_theaters::{migrate_faction_theaters, reconcile_faction_theaters};
use crate::world_view::split_country_books;
use aoww_types::CountryId;

pub fn can_kick_faction(w: &World, host: &dyn PoliticsHost, leader: u16, member: u16) -> Result<(), String> {
    if leader == member
        || w.alive.get(leader as usize) != Some(&true)
        || w.alive.get(member as usize) != Some(&true)
        || w.diplomacy.factions.leader.get(leader as usize) != Some(&Some(leader))
        || w.diplomacy.factions.leader.get(member as usize) != Some(&Some(leader))
    {
        return Err("only a living faction leader can remove another current member".into());
    }
    if w.diplomacy.subjects.overlord.get(member as usize).is_some_and(Option::is_some) {
        return Err("subjects cannot be removed from a faction".into());
    }
    if w.diplomacy
        .factions
        .joined_day
        .get(member as usize)
        .copied()
        .flatten()
        .is_some_and(|joined| w.day.saturating_sub(joined) < w.st.defines.faction_kick_min_membership_days)
    {
        return Err("member joined the faction too recently".into());
    }
    let mut dismissal = false;
    let mut allowed = false;
    let Some(leader_rules) = w.diplomacy.factions.rules.get(leader as usize) else {
        return Err("active faction rule unavailable".into());
    };
    for id in leader_rules {
        let def = w.st.faction_rule_defs.rules.get(id).ok_or("active faction rule unavailable")?;
        if def.kind != "dismissal_rules" {
            continue;
        }
        dismissal = true;
        let script = def.dismiss.as_ref().ok_or("dismissal rule has no trigger")?;
        if host.trigger_with_country_from(w, script, CountryId(member), leader) == Some(true) {
            allowed = true;
        }
    }
    if dismissal && !allowed {
        return Err("active faction dismissal rules are not met or unresolved".into());
    }
    Ok(())
}

/// Every live join/leave/switch uses this boundary, before any later effect
/// can restore the previous membership. Initial creation and saved-state
/// decoding are not live transitions and deliberately do not call it.
pub fn change_faction_membership(w: &mut World, host: &dyn PoliticsHost, member: u16, next: Option<u16>) -> bool {
    let Some(&previous) = w.diplomacy.factions.leader.get(member as usize) else {
        return false;
    };
    if previous == next {
        return false;
    }
    if previous.is_some() {
        host.revoke_intelligence_faction_departure(w, CountryId(member));
    }
    if let Some(slot) = w.diplomacy.factions.leader.get_mut(member as usize) {
        *slot = next;
    }
    true
}

/// The members remain in one continuing faction during a real leadership
/// succession. Migrate identity/consent/cooldowns once, then rebind members;
/// unlike a departure this must not revoke unrelated teammates' consent.
pub fn rebind_faction_successor(w: &mut World, host: &dyn PoliticsHost, old: u16, next: Option<u16>) {
    if let Some(successor) = next {
        migrate_faction_membership_timers(w, host, old, successor);
        for member in &mut w.diplomacy.factions.leader {
            if *member == Some(old) {
                *member = Some(successor);
            }
        }
    } else {
        let members = w
            .diplomacy
            .factions
            .leader
            .iter()
            .enumerate()
            .filter_map(|(c, l)| (*l == Some(old)).then_some(aoww_types::cast::to_u16(c)))
            .collect::<Vec<_>>();
        for member in members {
            change_faction_membership(w, host, member, None);
        }
    }
}

pub fn init_faction_rules<'a>(w: &mut World, history_factions: impl Iterator<Item = Option<&'a str>>) {
    w.diplomacy.factions.rules = vec![Vec::new(); w.st.n_countries];
    w.diplomacy.factions.joined_day = vec![None; w.st.n_countries];
    w.diplomacy.factions.kicked_until.clear();
    for (i, faction) in history_factions.enumerate() {
        if w.diplomacy.factions.leader.get(i) != Some(&Some(aoww_types::cast::to_u16(i))) {
            continue;
        }
        if let Some(token) = faction {
            load_faction_template_rules(w, aoww_types::cast::to_u16(i), token);
        }
    }
}

pub fn load_faction_template_rules(w: &mut World, leader: u16, template: &str) -> bool {
    let Some(rules) = w.st.faction_rule_defs.templates.get(template) else {
        return false;
    };
    let Some(slot) = w.diplomacy.factions.rules.get_mut(leader as usize) else {
        return false;
    };
    *slot = rules.clone();
    slot.sort();
    slot.dedup();
    true
}

pub fn note_faction_join(w: &mut World, member: u16) {
    if let Some(a) = split_country_books(w).0.countries.faction_influence_added.get_mut(member as usize) {
        *a = 0;
    }
    if let Some(day) = w.diplomacy.factions.joined_day.get_mut(member as usize) {
        *day = Some(w.day);
    }
}

pub fn migrate_faction_membership_timers(w: &mut World, host: &dyn PoliticsHost, old: u16, successor: u16) {
    migrate_faction_theaters(w, old, successor);
    host.migrate_intelligence_coordination(w, old, successor);
    let mut timers = BTreeMap::new();
    for &(leader, member, until) in &w.diplomacy.factions.kicked_until {
        let leader = if leader == old { successor } else { leader };
        if leader != member {
            timers.entry((leader, member)).and_modify(|existing: &mut u32| *existing = (*existing).max(until)).or_insert(until);
        }
    }
    w.diplomacy.factions.kicked_until = timers.into_iter().map(|((leader, member), until)| (leader, member, until)).collect();
}

pub fn faction_reinvite_allowed(w: &World, leader: u16, member: u16) -> bool {
    !w.diplomacy.factions.kicked_until.iter().any(|&(l, m, until)| l == leader && m == member && until > w.day)
}

pub fn faction_join_rules_allowed(w: &World, host: &dyn PoliticsHost, leader: u16, member: u16) -> bool {
    w.diplomacy.factions.rules.get(leader as usize).is_some_and(|rules| {
        rules.iter().all(|id| {
            let Some(def) = w.st.faction_rule_defs.rules.get(id) else {
                return false;
            };
            if def.kind != "joining_rules" && def.kind != "joining_rule" {
                return true;
            }
            def.joining.as_ref().is_some_and(|script| host.trigger_with_country_from(w, script, CountryId(member), leader) == Some(true))
        })
    })
}

pub fn kick_faction(w: &mut World, host: &dyn PoliticsHost, leader: u16, member: u16) -> Result<(), CommandError> {
    can_kick_faction(w, host, leader, member).map_err(|reason| match reason.as_str() {
        "active faction rule unavailable" | "dismissal rule has no trigger" => CommandError::invalid(reason),
        _ => CommandError::forbidden(reason),
    })?;
    let truce =
        w.day.checked_add(w.st.defines.faction_kick_truce_days).ok_or(CommandError::Invalid("faction truce date exhausted".into()))?;
    let reinvite =
        w.day.checked_add(w.st.defines.faction_reinvite_days).ok_or(CommandError::Invalid("faction reinvite date exhausted".into()))?;
    change_faction_membership(w, host, member, None);
    if let Some(slot) = w.diplomacy.factions.joined_day.get_mut(member as usize) {
        *slot = None;
    }
    reconcile_faction_theaters(w, host);
    host.reconcile_intelligence_coordination(w);
    // The native define supplies duration but not coalition-wide parties;
    // the existing bilateral treaty model records leader and removed member.
    let pair = (leader.min(member), leader.max(member));
    crate::peace::add_truce(w, pair.0, pair.1, truce);
    w.diplomacy.factions.kicked_until.retain(|r| (r.0, r.1) != (leader, member));
    w.diplomacy.factions.kicked_until.push((leader, member, reinvite));
    w.diplomacy.factions.kicked_until.sort_unstable();
    Ok(())
}

pub fn set_faction_rule(w: &mut World, country: CountryId, id: &str) -> bool {
    let Some(leader) = w.diplomacy.factions.leader.get(country.index()).copied().flatten() else {
        return false;
    };
    if !w.st.faction_rule_defs.rules.contains_key(id) {
        return false;
    }
    let group = w.st.faction_rule_defs.groups.get(id);
    let defs = &w.st.faction_rule_defs;
    let Some(rules) = w.diplomacy.factions.rules.get_mut(leader as usize) else {
        return false;
    };
    if let Some(group) = group {
        rules.retain(|old| defs.groups.get(old) != Some(group));
    }
    if !rules.iter().any(|old| old == id) {
        rules.push(id.into());
        rules.sort();
    }
    true
}

pub fn faction_rules_valid(world: &World) -> bool {
    world.diplomacy.factions.rules.len() == world.st.n_countries
        && world.diplomacy.factions.joined_day.len() == world.st.n_countries
        && world.diplomacy.factions.rules.iter().all(|rules| {
            let mut groups = BTreeSet::new();
            !rules.windows(2).any(|w| matches!(w, [a, b] if a >= b))
                && rules.iter().all(|id| {
                    world.st.faction_rule_defs.rules.contains_key(id)
                        && world.st.faction_rule_defs.groups.get(id).is_none_or(|group| groups.insert(group))
                })
        })
        && world.diplomacy.factions.joined_day.iter().all(|d| d.is_none_or(|d| d <= world.day))
        && !world.diplomacy.factions.kicked_until.windows(2).any(|w| matches!(w, [a, b] if (a.0, a.1) >= (b.0, b.1)))
        && world
            .diplomacy
            .factions
            .kicked_until
            .iter()
            .all(|&(l, m, _)| l != m && (l as usize) < world.st.n_countries && (m as usize) < world.st.n_countries)
}

pub fn state_faction_rules(w: &mut World, b: &mut Bin) {
    #[cfg(feature = "layout-proofs")]
    let start = b.schema_position();
    b.vec_len(&mut w.diplomacy.factions.rules, w.st.n_countries);
    b.vec_len(&mut w.diplomacy.factions.joined_day, w.st.n_countries);
    b.vec(&mut w.diplomacy.factions.kicked_until);
    #[cfg(feature = "layout-proofs")]
    b.record_schema_extension(start, "faction dismissal rules and membership clocks");
    if !b.is_err() && !faction_rules_valid(w) {
        b.fail("invalid faction rules or membership clocks");
    }
}

#[cfg(any(test, feature = "test-support"))]
pub fn reset_faction_rule_fixture(w: &mut World) {
    w.diplomacy.factions.rules = vec![Vec::new(); w.st.n_countries];
    w.diplomacy.factions.joined_day = vec![None; w.st.n_countries];
    w.diplomacy.factions.kicked_until.clear();
}
