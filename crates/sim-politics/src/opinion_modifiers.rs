use crate::opinion_amounts::{
    opinion_effective_raw, opinion_template_raw, script_opinion_modifier_raw, script_opinion_whole_milli, set_opinion_amount,
};
use crate::relations::relations_opinion_milli;
use crate::{Bin, PoliticsHost, World};
use aoww_types::CountryId;
pub fn has_script_opinion_modifier(w: &World, from: u16, to: u16, id: &str) -> bool {
    w.diplomacy.opinions.modifiers.iter().any(|(a, b, k)| *a == from && *b == to && k == id)
        && w.diplomacy.opinions.expiry.iter().find(|(a, b, k, _)| *a == from && *b == to && k == id).is_none_or(|e| e.3 > w.day)
}

/// The current mutable amount projected to thousandths. Calendar month
/// updates mutate raw amounts; queries do not replay elapsed-time decay.
/// `None` if it is not in force or its template is unsupported.
pub fn script_opinion_modifier_milli(w: &World, from: u16, to: u16, id: &str) -> Option<i64> {
    if !has_script_opinion_modifier(w, from, to, id) {
        return None;
    }
    script_opinion_modifier_raw(w, from, to, id).map(|raw| raw / 100)
}

/// Sum of the live scripted modifiers `from` holds towards `to`, in thousandths; `trade` picks the
/// trade opinion (`trade = yes` definitions) instead of the diplomatic one.
pub fn script_opinion_milli(w: &World, from: u16, to: u16, trade: bool) -> i64 {
    w.diplomacy
        .opinions
        .modifiers
        .iter()
        .filter(|(a, b, id)| *a == from && *b == to && w.st.opinion_extra.get(id).is_some_and(|e| e.trade) == trade)
        .filter_map(|(_, _, id)| script_opinion_modifier_milli(w, from, to, id))
        .sum()
}

/// Checked script-only adapter for decision consumers. Unlike the legacy
/// display sum, an active unsupported instance cannot disappear as zero.
pub fn checked_script_opinion_milli(w: &World, from: u16, to: u16, trade: bool) -> Option<i64> {
    if from == to || from as usize >= w.st.n_countries || to as usize >= w.st.n_countries {
        return None;
    }
    w.diplomacy
        .opinions
        .modifiers
        .iter()
        .filter(|(a, b, id)| {
            *a == from
                && *b == to
                && w.st.opinion_extra.get(id).is_some_and(|e| e.trade) == trade
                && has_script_opinion_modifier(w, from, to, id)
        })
        .try_fold(0i64, |total, (_, _, id)| total.checked_add(script_opinion_modifier_milli(w, from, to, id)?))
}

/// Scripted contribution only, whole points (towards zero). Use
/// `diplomatic_opinion_milli` for the capped sum with supported live relations.
pub fn script_opinion(w: &World, from: u16, to: u16) -> i64 {
    script_opinion_milli(w, from, to, false) / 1000
}

/// Scripted contribution to the trade opinion (`trade = yes` modifiers), whole points.
pub fn script_trade_opinion(w: &World, from: u16, to: u16) -> i64 {
    script_opinion_milli(w, from, to, true) / 1000
}

pub fn trade_opinion_milli(w: &World, host: &dyn PoliticsHost, from: u16, to: u16) -> Option<i64> {
    diplomatic_opinion_milli(w, host, from, to)?.checked_add(script_opinion_whole_milli(w, from, to, true)?)
}

/// Diplomatic opinion including the live relations defined in vanilla
/// `00_opinion_modifiers.txt`, bounded by NDiplomacy's opinion caps.
/// Unknown definitions or active contributions whose amount is not represented
/// in world state return None; the script-only sum is never substituted for them.
pub fn diplomatic_opinion_milli(w: &World, host: &dyn PoliticsHost, from: u16, to: u16) -> Option<i64> {
    let (a, b) = (from as usize, to as usize);
    if a >= w.st.n_countries || b >= w.st.n_countries || w.alive.get(a) != Some(&true) || w.alive.get(b) != Some(&true) {
        return None;
    }
    let (lo, hi) = (w.st.defines.opinion_min as i64 * 1000, w.st.defines.opinion_max as i64 * 1000);
    if lo > hi {
        return None;
    }
    if from == to {
        return Some(hi);
    }
    let mut ids = Vec::new();
    // Territory: each relation counts once per pair, however many states it covers, and
    // follows the legal owner (an engine estimate; the game does not document either).
    let (mut cores, mut claims, mut claimed) = (false, false, false);
    for (s, &owner) in w.state_owner.iter().enumerate() {
        let claims_slice = w.state_grid.state_claims.get(s);
        if owner == to {
            cores |= crate::state_has_core(w, CountryId(from), s);
            claims |= claims_slice.is_some_and(|c| c.contains(&from));
        } else if owner == from {
            claimed |= claims_slice.is_some_and(|c| c.contains(&to));
        }
    }
    if cores {
        ids.push("holds_our_cores");
    }
    if claims {
        ids.push("holds_our_claims");
    }
    if claimed {
        ids.push("claims_on_us");
    }
    ids.push(ruling_party_opinion_modifier(w, from, to)?);
    if w.wars.at_war(from, to) {
        ids.push("at_war");
    } else if (0..aoww_types::cast::to_u16(w.st.n_countries)).any(|c| c != to && crate::same_faction(w, c, to) && w.wars.at_war(from, c)) {
        ids.push("at_war_with_faction");
    }
    if crate::same_faction(w, from, to) {
        ids.push("in_faction");
    }
    if w.diplomacy.military_access.contains(&(to, from)) {
        ids.push("military_access");
    }
    if w.diplomacy.military_access.contains(&(from, to)) {
        ids.push("offer_military_access");
    }
    if w.diplomacy.non_aggression.iter().any(|&(x, y, until, _)| until > w.day && ((x, y) == (from, to) || (x, y) == (to, from))) {
        ids.push("non_aggression_pact");
    }
    if w.diplomacy.subjects.overlord.get(a).copied().flatten() == Some(to) {
        ids.push("puppet_opinion");
    }
    let guarantee_target = w.st.opinion_extra.get("guarantee").is_some_and(|e| e.target);
    let g_idx = if guarantee_target { b } else { a };
    let g_target = if guarantee_target { from } else { to };
    if w.diplomacy.guarantees.get(g_idx).is_some_and(|g| g.contains(&g_target)) {
        ids.push("guarantee");
    }
    if w.diplomacy.embargoes.contains(&(to, from)) {
        ids.push("embargoed_us");
    }
    if w.people.attaches.contains(&(to, from)) {
        ids.push("attache_sent");
    }
    if w.diplomacy.opinions.modifiers.iter().any(|(x, y, id)| {
        *x == from && *y == to && has_script_opinion_modifier(w, from, to, id) && !matches!(w.st.opinion_data.get(id), Some(Some(_)))
    }) {
        return None;
    }
    let mut total = script_opinion_whole_milli(w, from, to, false)?
        .checked_add(relations_opinion_milli(w, from, to))?
        .checked_add(host.volunteer_opinion_milli(w, CountryId(from), CountryId(to)))?;
    // Democracies like a country less by `OPINION_FOR_DEMO_FROM_WT_GENERATION` per percent of
    // world tension it generated.
    if w.politics.ideology.get(a).copied() == Some(aoww_country::politics::Ideology::Democratic) {
        let per_percent = f64::from(w.st.defines.opinion_demo_wt);
        let tension = f64::from(w.countries.tension_generated.get(b).copied().unwrap_or(0));
        total = total.checked_add(aoww_types::cast::f64_to_i64((per_percent * tension / 10.0 * 1000.0).round()))?;
    }
    for id in ids {
        let value = (*w.st.opinion_data.get(id)?)? as i64 * 1000;
        if w.st.opinion_extra.get(id).is_some_and(|e| e.trade) {
            return None;
        }
        // Native static reasons and the live instance list are separate
        // contributions, including when both refer to the same template.
        total = total.checked_add(value)?;
    }
    // Election option effects publish fascists/communists_in_government
    // into the ordinary directional live modifier list, consumed above.
    // Popularity alone neither publishes a modifier nor makes it unknown.
    Some(total.clamp(lo, hi))
}

/// Native first-party-leader ideology identity, then ruling-group fallback.
/// An absent party leader does not make the group comparison unknown.
pub fn ruling_party_opinion_modifier(w: &World, from: u16, to: u16) -> Option<&'static str> {
    use aoww_data::world_data::PARTIES;
    if w.st.ideology_groups.values().any(|group| !PARTIES.contains(&group.as_str())) {
        return None;
    }
    let left_group = *PARTIES.get(*w.politics.ideology.get(from as usize)? as usize)?;
    let right_group = *PARTIES.get(*w.politics.ideology.get(to as usize)? as usize)?;
    let left = w.people.leader_roster.get(from as usize)?.iter().find(|r| r.group == left_group);
    let right = w.people.leader_roster.get(to as usize)?.iter().find(|r| r.group == right_group);
    if let (Some(left), Some(right)) = (left, right) {
        // A stored role with no recoverable ideology token is not evidence
        // for two equal native ideology identities.
        if left.ideology.is_empty() || right.ideology.is_empty() {
            return None;
        }
        let known = |name: &str| w.st.ideology_groups.contains_key(name) || PARTIES.contains(&name);
        if !known(&left.ideology) || !known(&right.ideology) {
            return None;
        }
        if left.ideology == right.ideology {
            return Some("same_ruling_party");
        }
    }
    Some(if left_group == right_group { "similar_ruling_party" } else { "different_party_types" })
}

pub fn change_opinion_modifier(w: &mut World, from: u16, to: u16, id: &str, remove: bool) -> bool {
    if from as usize >= w.st.n_countries
        || to as usize >= w.st.n_countries
        || from == to
        || !matches!(w.st.opinion_data.get(id), Some(Some(_)))
    {
        return false;
    }
    let entry = (from, to, id.to_owned());
    let amount = if remove {
        None
    } else {
        let Some((delta, lo, hi)) = opinion_template_raw(w, id) else {
            return false;
        };
        let old = if w.diplomacy.opinions.modifiers.contains(&entry) {
            let Some(raw) = opinion_effective_raw(w, from, to, id) else {
                return false;
            };
            raw
        } else {
            0
        };
        Some((old + delta).clamp(lo, hi))
    };
    let duration = w.st.opinion_duration.get(id).copied().unwrap_or(0);
    let until = if duration > 0 && !remove {
        let Some(until) = w.day.checked_add(duration) else {
            return false;
        };
        // Native duplicate add extends the deadline, never shortens it.
        Some(w.diplomacy.opinions.expiry.iter().find(|r| r.0 == from && r.1 == to && r.2 == id).map_or(until, |r| until.max(r.3)))
    } else {
        None
    };
    w.diplomacy.opinions.expiry.retain(|(a, b, k, _)| *a != from || *b != to || k != id);
    w.diplomacy.opinions.started.retain(|(a, b, k, _)| *a != from || *b != to || k != id);
    if remove {
        w.diplomacy.opinions.modifiers.retain(|e| e != &entry);
        w.diplomacy.opinions.amounts.retain(|r| r.from != from || r.to != to || r.id != id);
    } else if !w.diplomacy.opinions.modifiers.contains(&entry) {
        w.diplomacy.opinions.modifiers.push(entry);
        w.diplomacy.opinions.modifiers.sort();
    }
    if let Some(raw) = amount {
        set_opinion_amount(w, from, to, id, raw);
    }
    if !remove && w.st.opinion_extra.get(id).is_some_and(|e| e.decay_milli > 0) {
        w.diplomacy.opinions.started.push((from, to, id.to_owned(), w.day));
        w.diplomacy.opinions.started.sort();
    }
    if !remove && let Some(until) = until {
        w.diplomacy.opinions.expiry.push((from, to, id.to_owned(), until));
        w.diplomacy.opinions.expiry.sort();
    }
    true
}

pub fn tick_opinion_expiry(w: &mut World) {
    let mut removed = Vec::new();
    for (a, b, id) in &w.diplomacy.opinions.modifiers {
        if w.diplomacy.opinions.expiry.iter().any(|(x, y, k, until)| a == x && b == y && id == k && *until <= w.day)
            || opinion_effective_raw(w, *a, *b, id).is_some_and(|raw| raw / 100_000 == 0)
        {
            removed.push((*a, *b, id.clone()));
        }
    }
    if !removed.is_empty() {
        w.diplomacy
            .opinions
            .modifiers
            .retain(|(a, b, id)| removed.binary_search_by(|(x, y, k)| (*x, *y, k.as_str()).cmp(&(*a, *b, id.as_str()))).is_err());
        w.diplomacy
            .opinions
            .expiry
            .retain(|(a, b, id, _)| removed.binary_search_by(|(x, y, k)| (*x, *y, k.as_str()).cmp(&(*a, *b, id.as_str()))).is_err());
        w.diplomacy
            .opinions
            .amounts
            .retain(|r| removed.binary_search_by(|(x, y, k)| (*x, *y, k.as_str()).cmp(&(r.from, r.to, r.id.as_str()))).is_err());
    }
    let live = &w.diplomacy.opinions.modifiers;
    w.diplomacy
        .opinions
        .started
        .retain(|(a, b, id, _)| live.binary_search_by(|(x, y, k)| (*x, *y, k.as_str()).cmp(&(*a, *b, id.as_str()))).is_ok());
}

pub fn state_opinion_modifiers(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.diplomacy.opinions.modifiers);
    if w.diplomacy.opinions.modifiers.windows(2).any(|p| matches!(p, [a, b] if a >= b))
        || w.diplomacy.opinions.modifiers.iter().any(|(a, c, id)| {
            *a == *c
                || *a as usize >= w.st.n_countries
                || *c as usize >= w.st.n_countries
                || !matches!(w.st.opinion_data.get(id), Some(Some(_)))
        })
    {
        b.fail("invalid opinion modifiers");
    }
    b.vec(&mut w.diplomacy.opinions.expiry);
    let invalid = w.diplomacy.opinions.expiry.windows(2).any(|p| matches!(p, [a, b] if (&a.0, &a.1, &a.2) >= (&b.0, &b.1, &b.2)))
        || w.diplomacy.opinions.expiry.iter().any(|(a, c, id, until)| {
            *until == 0 || !w.diplomacy.opinions.modifiers.contains(&(*a, *c, id.clone())) || !w.st.opinion_duration.contains_key(id)
        })
        || w.diplomacy.opinions.modifiers.iter().any(|(a, c, id)| {
            w.st.opinion_duration.contains_key(id) && !w.diplomacy.opinions.expiry.iter().any(|(x, y, k, _)| a == x && c == y && id == k)
        });
    if invalid {
        b.fail("invalid opinion expiry");
    }
    // The day each decaying modifier started.
    b.vec(&mut w.diplomacy.opinions.started);
    let decaying = |id: &String| w.st.opinion_extra.get(id).is_some_and(|e| e.decay_milli > 0);
    let bad_started =
        w.diplomacy.opinions.started.windows(2).any(|p| matches!(p, [a, b] if (&a.0, &a.1, &a.2) >= (&b.0, &b.1, &b.2)))
            || w.diplomacy.opinions.started.iter().any(|(a, c, id, since)| {
                *since > w.day || !decaying(id) || !w.diplomacy.opinions.modifiers.contains(&(*a, *c, id.clone()))
            })
            || w.diplomacy
                .opinions
                .modifiers
                .iter()
                .any(|(a, c, id)| decaying(id) && !w.diplomacy.opinions.started.iter().any(|(x, y, k, _)| a == x && c == y && id == k));
    if bad_started {
        b.fail("invalid opinion start days");
    }
}
