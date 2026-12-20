//! Scripted limited conferences freeze their selected wars instead of capitulating a country.
use super::{BTreeSet, PEACE_DAYS, PeaceParticipant, PeacePending, World, grant_turn, lifecycle};
use crate::PoliticsHost;
use crate::occupation::return_control;
use crate::peace::lifecycle::fire_peace_conference_action;
use crate::peace::membership::{peace_family_members, peace_family_root};
use crate::peace::war_coalitions::observed_war_coalition;
use crate::peace::{peace_conference_contributions, peace_state_value};
use crate::world_view::split_country_books;
use aoww_types::CountryId;
use aoww_world::same_faction;
use std::collections::BTreeMap;

pub fn start_script_peace_conference(
    w: &mut World,
    host: &dyn PoliticsHost,
    winner: u16,
    loser: u16,
    factor: f64,
    winner_scope: &str,
    loser_scope: &str,
) -> Result<bool, String> {
    let Some(_transition) = lifecycle::Transition::enter(w, 2, winner, loser) else { return Ok(false) };
    let mut candidate = w.clone();
    let _identity = lifecycle::CloneIdentity::new(w, &candidate);
    let result = start_script_peace_transaction(&mut candidate, host, winner, loser, factor, winner_scope, loser_scope);
    if result.is_ok() {
        *w = candidate;
    }
    result
}

pub fn peace_references_country(w: &World, c: u16) -> bool {
    w.war.peace_pending.iter().any(|p| {
        p.defeated == c
            || p.winner == c
            || p.defeated_countries.contains(&c)
            || p.participants.iter().any(|x| x.country == c)
            || p.bids.iter().any(|b| b.bidder == c || b.recipient == c)
            || p.limited_pairs.as_ref().is_some_and(|pairs| pairs.iter().any(|&(a, b)| a == c || b == c))
    })
}

/// Scope names use explicit engine membership rules, not graph closure.
fn limited_peace_side(w: &World, host: &dyn PoliticsHost, main: u16, mode: &str) -> Result<Vec<u16>, String> {
    let n = w.st.n_countries;
    let mut side = BTreeSet::from([main]);
    match mode {
        "LIMITED" | "LIMITED_FACTION" => {
            if mode == "LIMITED_FACTION" && host.is_faction_leader(w, CountryId(main)) {
                side.extend((0..aoww_types::cast::to_u16(n)).filter(|&c| same_faction(w, main, c)));
            }
        }
        "FACTION" => {
            if let Some(leader) = w.diplomacy.factions.leader.get(main as usize).copied().flatten() {
                side.extend(
                    (0..aoww_types::cast::to_u16(n))
                        .filter(|&c| w.diplomacy.factions.leader.get(c as usize).copied().flatten() == Some(leader)),
                );
            }
        }
        _ => return Err("unknown peace conference scope".into()),
    }
    peace_family_members(w, &side.into_iter().collect::<Vec<_>>(), mode == "FACTION")
}

fn limited_peace_membership(
    w: &World,
    host: &dyn PoliticsHost,
    winner: u16,
    loser: u16,
    winner_scope: &str,
    loser_scope: &str,
) -> Result<([Vec<u16>; 2], BTreeSet<(u16, u16)>), String> {
    let observed = if winner_scope == "ALL" || loser_scope == "ALL" { Some(observed_war_coalition(w, winner, loser)?) } else { None };
    let mut sides = [Vec::new(), Vec::new()];
    for (index, (main, mode)) in [(winner, winner_scope), (loser, loser_scope)].into_iter().enumerate() {
        let computed = if mode == "ALL" {
            let members = observed.as_ref().ok_or("ALL has no selected context")?.0.get(index).ok_or("invalid side index")?;
            // Validate a relevant family even though neutral relatives do
            // not gain participation in an explicitly observed war.
            for &country in members {
                peace_family_root(w, CountryId(country))?;
            }
            members.iter().copied().filter(|&c| w.alive.get(c as usize).copied().unwrap_or(false)).collect()
        } else {
            limited_peace_side(w, host, main, mode)?
        };
        if let Some(slot) = sides.get_mut(index) {
            *slot = computed;
        }
    }
    if sides[0].iter().any(|c| sides[1].contains(c)) {
        return Err("overlapping conference sides".into());
    }
    let mut pairs = BTreeSet::new();
    for &a in &sides[0] {
        for &b in &sides[1] {
            let pair = (a.min(b), a.max(b));
            if w.wars.at_war(a, b) && observed.as_ref().is_none_or(|(_, allowed)| allowed.binary_search(&pair).is_ok()) {
                pairs.insert(pair);
            }
        }
    }
    if !pairs.contains(&(winner.min(loser), winner.max(loser))) {
        return Err("main conference countries must be alive".into());
    }
    for side in &mut sides {
        side.retain(|c| pairs.iter().any(|&(a, b)| a == *c || b == *c));
    }
    Ok((sides, pairs))
}

fn start_script_peace_transaction(
    w: &mut World,
    host: &dyn PoliticsHost,
    winner: u16,
    loser: u16,
    factor: f64,
    winner_scope: &str,
    loser_scope: &str,
) -> Result<bool, String> {
    let n = w.st.n_countries;
    if winner == loser || (winner as usize) >= n || (loser as usize) >= n || !factor.is_finite() || !(0.0..=1.0).contains(&factor) {
        return Err("invalid limited peace identities or score fraction".into());
    }
    if !w.wars.at_war(winner, loser) {
        return Ok(false);
    }
    let ([mut winners, mut losers], mut pairs) = limited_peace_membership(w, host, winner, loser, winner_scope, loser_scope)?;
    let main_pair = (winner.min(loser), winner.max(loser));
    if let Some(existing) = w.war.peace_pending.iter().find(|p| p.defeated_countries.iter().any(|c| losers.contains(c))) {
        // Repeating the same accepted operation must not restart its clock,
        // grant points again or reissue callbacks. A different scope is an error.
        return if existing.defeated == loser
            && existing.winner == winner
            && existing.limited_pairs.as_ref().is_some_and(|old| old.iter().copied().eq(pairs.iter().copied()))
            && existing.limited_contexts.iter().all(|&(a, b, id)| {
                super::war_coalitions::war_coalition_pair_identity(w, a, b).is_ok_and(|current| current.unwrap_or(0) == id)
            }) {
            Ok(false)
        } else {
            Err("country already belongs to another pending peace conference".into())
        };
    }
    if w.war.peace_pending.iter().any(|p| p.defeated_countries.iter().any(|c| winners.contains(c))) {
        return Err("conference winner is pending as a defeated country".into());
    }
    let deadline = if factor > 0.0 { w.day.checked_add(PEACE_DAYS).ok_or("peace conference date exhausted")? } else { w.day };
    let truce = if factor == 0.0 { Some(lifecycle::white_peace_deadline(w).map_err(|e| e.to_string())?) } else { None };
    if factor > 0.0 {
        peace_conference_contributions(w, &winners, &losers)?;
    }
    // Observing a selected raw pair establishes only its independent
    // identity. A later genuine call-to-arms can then retain that identity.
    for &(a, b) in &pairs {
        if super::war_coalitions::war_coalition_pair_identity(w, a, b)?.is_none() {
            super::war_coalitions::record_war_coalition_relation(w, CountryId(a), CountryId(b), None)?;
        }
    }
    let identities = pairs
        .iter()
        .map(|&(a, b)| super::war_coalitions::war_coalition_pair_identity(w, a, b).map(|identity| ((a, b), identity)))
        .collect::<Result<BTreeMap<_, _>, _>>()?;
    // Every callback pair is a stable identity, not a live faction query.
    fire_peace_conference_action(w, host, "on_before_peace_conference_start", &winners, &losers);
    if !w.wars.at_war(winner, loser) {
        return Ok(false);
    }
    let (after, eligible) = limited_peace_membership(w, host, winner, loser, winner_scope, loser_scope)?;
    let mut kept = BTreeSet::new();
    for &(a, b) in &pairs {
        if eligible.contains(&(a, b)) && Some(&super::war_coalitions::war_coalition_pair_identity(w, a, b)?) == identities.get(&(a, b)) {
            kept.insert((a, b));
        }
    }
    pairs = kept;
    if !pairs.contains(&main_pair) {
        return Ok(false);
    }
    winners.retain(|c| after[0].contains(c) && pairs.iter().any(|&(a, b)| a == *c || b == *c));
    losers.retain(|c| after[1].contains(c) && pairs.iter().any(|&(a, b)| a == *c || b == *c));
    // A callback may have opened a different main-pair conference for one
    // of these losers. It owns that transaction; never duplicate its key.
    if w.war.peace_pending.iter().any(|p| p.defeated_countries.iter().any(|c| losers.contains(c) || winners.contains(c))) {
        return Ok(false);
    }
    if let Some(until) = truce {
        fire_peace_conference_action(w, host, "on_peaceconference_started", &winners, &losers);
        let mut same_wars = BTreeSet::new();
        for &(a, b) in &pairs {
            if w.wars.at_war(a, b) && Some(&super::war_coalitions::war_coalition_pair_identity(w, a, b)?) == identities.get(&(a, b)) {
                same_wars.insert((a, b));
            }
        }
        pairs = same_wars;
        end_limited_peace_pairs(w, &pairs.iter().copied().collect::<Vec<_>>());
        for &(a, b) in &pairs {
            lifecycle::add_truce(w, a, b, until);
        }
        return_control(w, host);
        fire_peace_conference_action(w, host, "on_peaceconference_ended", &winners, &losers);
        return Ok(true);
    }
    let states: Vec<_> = (0..w.state_owner.len())
        .filter(|&s| w.state_owner.get(s).is_some_and(|owner| losers.contains(&owner.raw())))
        .map(|s| aoww_types::cast::to_u32(s))
        .collect();
    let total =
        states.iter().map(|&s| peace_state_value(w, s as usize)).sum::<f64>() * w.st.peace_rules.value("PEACE_SCORE_SCALE_FACTOR") * factor;
    if !total.is_finite() || total < 0.0 {
        return Err("invalid conference score budget".into());
    }
    let scores = peace_conference_contributions(w, &winners, &losers)?;
    let sum = scores.iter().sum::<f64>();
    if !sum.is_finite() {
        return Err("invalid conference contribution sum".into());
    }
    let mut pending = PeacePending {
        defeated: loser,
        defeated_countries: losers,
        winner,
        deadline,
        limited_contexts: pairs.iter().map(|&(a, b)| (a, b, identities.get(&(a, b)).copied().flatten().unwrap_or(0))).collect(),
        states,
        limited_pairs: Some(pairs.into_iter().collect()),
        participants: winners
            .iter()
            .zip(scores)
            .map(|(&country, contribution)| PeaceParticipant {
                country,
                contribution,
                allocation: if sum > 0.0 { total * contribution / sum } else { 0.0 },
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };
    grant_turn(&mut pending, &w.st.peace_rules);
    let winners: Vec<_> = pending.participants.iter().map(|p| p.country).collect();
    let losers = pending.defeated_countries.clone();
    w.war.peace_pending.push(pending);
    fire_peace_conference_action(w, host, "on_peaceconference_started", &winners, &losers);
    Ok(true)
}

pub(super) fn end_limited_peace_pairs(w: &mut World, pairs: &[(u16, u16)]) {
    for &(a, b) in pairs {
        w.wars.end(a, b);
    }
    super::war_coalitions::prune_war_coalitions(w);
    crate::war_goal_origins::prune_war_goal_origins(w);
    let selected = |a: u16, b: u16| pairs.binary_search(&(a.min(b), a.max(b))).is_ok();
    w.war.war_log.retain(|r| !selected(r.a, r.b));
    w.war.war_contribution.retain(|r| !selected(r.actor, r.enemy));
    split_country_books(w).0.countries.bombing_war_score.retain(|r| !selected(r.actor, r.enemy));
    w.war.war_capture_credit.retain(|&(a, b, _)| !selected(a, b));
}
