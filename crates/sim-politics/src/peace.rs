//! Turn-based peace negotiations. Bids reserve score; settlement changes ownership only at conference end.
use crate::PoliticsHost;
use crate::exile::exile_war_score_legitimacy;
use crate::exile_air::clear_exile_air_country;
use crate::faction_membership::{change_faction_membership, note_faction_join, rebind_faction_successor};
use crate::occupation::{release_country_garrison, return_control};
use crate::peace::cost_modifiers::peace_action_modified_cost;
use crate::peace::lifecycle::fire_peace_conference_action;
use crate::peace::limited::end_limited_peace_pairs;
use crate::peace::membership::{peace_family_root, peace_is_descendant, peace_reconcile_annexed_families, peace_treaty_dispositions_valid};
use crate::world_view::{split_country_books, split_forces};
use aoww_types::{CountryId, NONE};
use aoww_world::types::category_slots;
use aoww_world::{World, province_has_core, state_of_province, state_population, subject_tier, vp_of};
use std::collections::BTreeSet;

pub use aoww_data::peace_data::{PeaceCostModifier, PeaceRules};
pub use aoww_world::state::peace::{PeaceAction, PeaceBid, PeaceParticipant, PeacePending, WarCoalition, WarCoalitions, WarContribution};
#[path = "peace_cost_modifiers.rs"]
mod cost_modifiers;
#[path = "peace_lifecycle.rs"]
pub mod lifecycle;
#[path = "limited_peace.rs"]
pub mod limited;
pub use crate::war_coalitions;
pub use lifecycle::{add_truce, truce_between};
#[path = "peace_membership.rs"]
mod membership;
pub const PEACE_DAYS: u32 = 30;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeaceCommand {
    PeaceTake { owner: CountryId, defeated: u16, states: Vec<u32> },
    PeaceDone { owner: CountryId, defeated: u16 },
    PeaceDemand { owner: CountryId, defeated: u16, state: u32, recipient: u16, action: PeaceAction },
    PeaceSubmit { owner: CountryId, defeated: u16 },
    PeaceWithdraw { owner: CountryId, defeated: u16, state: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeaceError {
    NotFound(&'static str),
    Forbidden(&'static str),
    Conflict(&'static str),
    Invalid(&'static str),
    Insufficient(&'static str),
}
#[derive(Debug, Clone, Copy)]
pub enum WarContributionKind {
    Casualties,
    LandDamage,
    LandEquipmentIc,
    /// Industrial capacity of enemy aircraft shot down (engine rule, docs/air.md#air-war-score).
    AirIcLoss,
    /// Hit points of enemy buildings destroyed by strategic bombing.
    StrategicBombing,
    /// Crew and industrial capacity of enemy ships sunk, and enemy convoys sunk.
    SunkShipManpower,
    SunkShipIc,
    SunkConvoy,
}
pub fn hold_peace_conference(w: &mut World, host: &dyn PoliticsHost, c: u16) -> bool {
    if (c as usize) >= w.st.n_countries
        || !w.war.peace_conference
        || w.war.conflicts.civil_wars.iter().any(|w| w.parent == c || w.revolter == c)
    {
        return false;
    }
    if w.war.peace_pending.iter().any(|p| p.defeated_countries.contains(&c)) {
        return true;
    }
    let Some(deadline) = w.day.checked_add(PEACE_DAYS) else {
        return false;
    };
    let Some(_transition) = lifecycle::Transition::enter(w, 1, c, c) else {
        return true;
    };
    if release_country_garrison(w, CountryId(c)).is_err() {
        return false;
    }
    if let Some(slot) = w.war.peace_capitulated.get_mut(c as usize) {
        *slot = true;
    }
    for d in split_forces(w).0.divisions.iter_mut().filter(|d| d.owner == c) {
        d.strength = 0;
    }
    // Waiting conferences also return successfully below. Record the
    // destroyed army's physical oil before any such paused save boundary.
    host.reconcile_unit_fuel_buffers(w);
    let faction = w.diplomacy.factions.leader.get(c as usize).copied().flatten();
    let losers: Vec<u16> = (0..aoww_types::cast::to_u16(w.st.n_countries))
        .filter(|&x| {
            x == c || faction.is_some() && w.diplomacy.factions.leader.get(x as usize).copied().flatten() == faction && w.wars.any(x)
        })
        .collect();
    let majors: Vec<u16> = losers.iter().copied().filter(|&x| w.st.major.get(x as usize).copied().unwrap_or(false)).collect();
    let required = if majors.is_empty() { &losers } else { &majors };
    if required.iter().any(|&x| !w.war.peace_capitulated.get(x as usize).copied().unwrap_or(false)) {
        return true;
    }
    let enemies: Vec<u16> = (0..aoww_types::cast::to_u16(w.st.n_countries))
        .filter(|&e| {
            losers.iter().any(|&l| w.wars.at_war(l, e)) && w.alive.get(e as usize).copied().unwrap_or(false) && !losers.contains(&e)
        })
        .collect();
    if enemies.is_empty() {
        return true;
    }
    if let Err(error) = peace_conference_contributions(w, &enemies, &losers) {
        host.diag_msg(&format!("peace conference contribution unresolved: {error}"));
        return true;
    }
    fire_peace_conference_action(w, host, "on_before_peace_conference_start", &enemies, &losers);
    if w.war.peace_pending.iter().any(|p| p.defeated_countries.contains(&c)) {
        return true;
    }
    let enemies: Vec<_> = enemies
        .into_iter()
        .filter(|&e| w.alive.get(e as usize).copied().unwrap_or(false) && losers.iter().any(|&l| w.wars.at_war(l, e)))
        .collect();
    let Some(&first_enemy) = enemies.first() else {
        return true;
    };
    let states: Vec<u32> = (0..w.state_owner.len())
        .filter(|&s| w.state_owner.get(s).is_some_and(|o| losers.contains(&o.raw())))
        .map(|s| aoww_types::cast::to_u32(s))
        .collect();
    let total = states.iter().map(|&s| peace_state_value(w, s as usize)).sum::<f64>() * w.st.peace_rules.value("PEACE_SCORE_SCALE_FACTOR");
    let scores = match peace_conference_contributions(w, &enemies, &losers) {
        Ok(scores) => scores,
        Err(error) => {
            host.diag_msg(&format!("peace conference contribution unresolved: {error}"));
            return true;
        }
    };
    let sum = scores.iter().sum::<f64>();
    // No invented occupation/division proxy: a zero-contribution conference grants no demands.
    let mut p = PeacePending {
        defeated: c,
        defeated_countries: losers,
        winner: w.session.human_country.filter(|h| enemies.contains(h)).unwrap_or(first_enemy),
        deadline,
        turn: 0,
        states,
        participants: enemies
            .iter()
            .zip(scores)
            .map(|(&country, contribution)| PeaceParticipant {
                country,
                contribution,
                allocation: if sum > 0. { total * contribution / sum } else { 0. },
                ..Default::default()
            })
            .collect(),
        bids: Vec::new(),
        limited_pairs: None,
        limited_contexts: Vec::new(),
    };
    grant_turn(&mut p, &w.st.peace_rules);
    for &loser in &p.defeated_countries {
        if let Some(slot) = w.war.peace_capitulated.get_mut(loser as usize) {
            *slot = true;
        }
        for d in split_forces(w).0.divisions.iter_mut().filter(|d| d.owner == loser) {
            d.strength = 0;
        }
    }
    let winners: Vec<_> = p.participants.iter().map(|p| p.country).collect();
    let defeated = p.defeated_countries.clone();
    w.war.peace_pending.push(p);
    for d in split_forces(w).0.divisions.iter_mut().filter(|d| d.owner == c) {
        d.strength = 0;
    }
    host.reconcile_unit_fuel_buffers(w);
    host.reconcile_border_hour_units(w);
    fire_peace_conference_action(w, host, "on_peaceconference_started", &winners, &defeated);
    true
}
pub fn peace_takeable(w: &World, defeated: u16) -> Vec<usize> {
    w.war
        .peace_pending
        .iter()
        .find(|p| p.defeated == defeated)
        .map_or_else(Vec::new, |p| p.states.iter().copied().map(|s| s as usize).collect())
}
pub fn peace_cost(
    w: &World,
    host: &dyn PoliticsHost,
    defeated: u16,
    bidder: u16,
    state: u32,
    recipient: u16,
    action: PeaceAction,
) -> Option<f64> {
    let p = w.war.peace_pending.iter().find(|p| p.defeated == defeated)?;
    if state as usize >= w.st.states.len()
        || !p.states.contains(&state)
        || !p.participants.iter().any(|x| x.country == bidder && !x.done)
        || recipient as usize >= w.st.n_countries
    {
        return None;
    }
    if action == PeaceAction::Take
        && recipient != bidder
        && !p.participants.iter().any(|x| x.country == recipient)
        && !peace_is_descendant(w, CountryId(recipient), bidder)
    {
        return None;
    }
    if action != PeaceAction::Take
        && (recipient == bidder
            || w.st.states.get(state as usize).is_none_or(|st| !province_has_core(w, CountryId(recipient), st.capital as usize)))
    {
        return None;
    }
    if action != PeaceAction::Take {
        if p.participants.iter().any(|x| x.country == recipient) {
            return None;
        }
        if peace_family_root(w, CountryId(bidder)).is_err()
            || peace_family_root(w, CountryId(recipient)).is_err()
            || action == PeaceAction::Puppet && peace_is_descendant(w, CountryId(bidder), recipient)
        {
            return None;
        }
        let tier = if action == PeaceAction::Puppet { "autonomy_puppet" } else { "autonomy_free" };
        host.autonomy_rank(w, tier)?;
        // State bids cannot represent incompatible national dispositions.
        // Same-state rivals still contest normally; distinct states must agree.
        if p.bids.iter().any(|b| {
            b.cost > 0.0
                && b.state != state
                && b.recipient == recipient
                && b.action != PeaceAction::Take
                && (b.action != action || action == PeaceAction::Puppet && b.bidder != bidder)
        }) {
            return None;
        }
    }
    let r = &w.st.peace_rules;
    let mut cost = peace_state_value(w, state as usize);
    cost *= match action {
        PeaceAction::Take => 1.,
        PeaceAction::Puppet => r.value("BASE_PEACE_PUPPET_FACTOR") / 100.,
        PeaceAction::Liberate => r.value("BASE_PEACE_LIBERATE_FACTOR") / 100.,
    };
    cost = peace_action_modified_cost(w, host, defeated, bidder, state, recipient, action, cost)?;
    if let Some(m) = w.countries.country_mods.get(bidder as usize) {
        let factor = match action {
            PeaceAction::Take => m.annex_cost_factor,
            PeaceAction::Puppet => m.puppet_cost_factor,
            PeaceAction::Liberate => 0.0,
        };
        cost *= (1.0 + factor as f64).max(0.1);
    }
    let contests = p.bids.iter().filter(|b| b.state == state).map(|b| b.contests).max().unwrap_or(0);
    cost *= r
        .value("PEACE_COST_FACTOR_CONTESTED_BID")
        .powi(aoww_types::cast::to_i32(contests.min(aoww_types::cast::f64_to_u32(r.value("PEACE_COST_FACTOR_CONTESTED_MAX")))));
    if let Some(incumbent) = p.bids.iter().find(|b| b.state == state && b.settled && b.bidder != bidder) {
        for age in 0..incumbent.uncontested.min(aoww_types::cast::f64_to_u32(r.value("PEACE_COST_FACTOR_UNCONTESTED_MAX"))) {
            cost *= (r.value("PEACE_COST_FACTOR_UNCONTESTED_BID_MIN") + age as f64 * r.value("PEACE_COST_FACTOR_UNCONTESTED_BID_STEP"))
                .min(r.value("PEACE_COST_FACTOR_UNCONTESTED_BID_MAX"));
        }
    }
    cost.is_finite().then(|| cost.ceil().clamp(1., r.value("PEACE_ACTION_MAX_COST")))
}
pub fn peace_demand(
    w: &mut World,
    host: &dyn PoliticsHost,
    defeated: u16,
    bidder: u16,
    state: u32,
    recipient: u16,
    action: PeaceAction,
) -> Result<(), PeaceError> {
    let cost = peace_cost(w, host, defeated, bidder, state, recipient, action).ok_or(PeaceError::Invalid("invalid peace demand"))?;
    let p = w.war.peace_pending.iter_mut().find(|p| p.defeated == defeated).ok_or(PeaceError::NotFound("peace conference"))?;
    if p.bids.iter().any(|b| b.state == state && b.settled && b.bidder == bidder) {
        return Err(PeaceError::Conflict("demand already held"));
    }
    let participant =
        p.participants.iter_mut().find(|x| x.country == bidder).ok_or(PeaceError::NotFound("participant not found in conference"))?;
    if participant.submitted {
        return Err(PeaceError::Conflict("turn already submitted"));
    }
    let old = p.bids.iter().find(|b| b.bidder == bidder && b.state == state).map_or(0., |b| b.cost);
    if cost > participant.available() + old {
        return Err(PeaceError::Insufficient("insufficient conference score"));
    }
    let contests = p.bids.iter().filter(|b| b.state == state).map(|b| b.contests).max().unwrap_or(0);
    participant.spent += cost - old;
    p.bids.retain(|b| !(b.bidder == bidder && b.state == state));
    p.bids.push(PeaceBid { bidder, state, recipient, action, cost, contests, uncontested: 0, settled: false });
    Ok(())
}
pub fn peace_withdraw(w: &mut World, defeated: u16, bidder: u16, state: u32) {
    let Some(p) = w.war.peace_pending.iter_mut().find(|p| p.defeated == defeated) else {
        return;
    };
    let Some(x) = p.participants.iter_mut().find(|x| x.country == bidder && !x.submitted) else {
        return;
    };
    p.bids.retain(|b| {
        if b.bidder == bidder && b.state == state && !b.settled {
            x.spent -= b.cost;
            false
        } else {
            true
        }
    });
}
pub fn peace_submit(w: &mut World, defeated: u16, bidder: u16) {
    if let Some(p) = w.war.peace_pending.iter_mut().find(|p| p.defeated == defeated) {
        if let Some(x) = p.participants.iter_mut().find(|x| x.country == bidder && !x.done && !x.submitted) {
            x.submitted = true;
        } else {
            return;
        }
    }
    resolve_peace_turn(w, defeated);
}
pub fn tick_peace_conferences(w: &mut World, host: &dyn PoliticsHost) {
    let ids: Vec<u16> = w.war.peace_pending.iter().map(|p| p.defeated).collect();
    for c in ids {
        let Some(p) = w.war.peace_pending.iter().find(|p| p.defeated == c) else {
            continue;
        };
        if p.participants.iter().all(|x| x.done) {
            finish_peace_conference(w, host, c);
            continue;
        }
        let expired = w.day >= p.deadline;
        let auto: Vec<u16> = p
            .participants
            .iter()
            .filter(|x| !x.done && !x.submitted && (Some(x.country) != w.session.human_country || expired))
            .map(|x| x.country)
            .collect();
        for country in auto {
            let states = peace_takeable(w, c);
            for s in states {
                // Automatic negotiators fold to an existing claim rather than create an endless all-state bidding loop.
                if w.war
                    .peace_pending
                    .iter()
                    .find(|p| p.defeated == c)
                    .is_some_and(|p| p.bids.iter().any(|b| b.state == aoww_types::cast::to_u32(s) && b.bidder != country && b.cost > 0.))
                {
                    continue;
                }
                let _ = peace_demand(w, host, c, country, aoww_types::cast::to_u32(s), country, PeaceAction::Take);
            }
            peace_submit(w, c, country);
        }
        if w.war.peace_pending.iter().find(|p| p.defeated == c).is_some_and(|p| {
            expired
                || p.participants.iter().all(|x| x.done)
                || p.turn >= aoww_types::cast::to_u32(w.st.peace_rules.distribution.len())
                    && p.bids.iter().all(|b| b.settled || b.cost == 0.)
        }) {
            finish_peace_conference(w, host, c);
        }
    }
}

pub fn peace_validate_command(w: &World, host: &dyn PoliticsHost, cmd: &PeaceCommand) -> Result<(), PeaceError> {
    let (owner, defeated) = match cmd {
        PeaceCommand::PeaceTake { owner: CountryId(owner), defeated, .. }
        | PeaceCommand::PeaceDone { owner: CountryId(owner), defeated }
        | PeaceCommand::PeaceDemand { owner: CountryId(owner), defeated, .. }
        | PeaceCommand::PeaceSubmit { owner: CountryId(owner), defeated }
        | PeaceCommand::PeaceWithdraw { owner: CountryId(owner), defeated, .. } => (*owner, *defeated),
    };
    let p = w.war.peace_pending.iter().find(|p| p.defeated == defeated).ok_or(PeaceError::NotFound("conference"))?;
    let x = p.participants.iter().find(|x| x.country == owner && !x.done).ok_or(PeaceError::Forbidden("not a conference participant"))?;
    if matches!(cmd, PeaceCommand::PeaceDone { .. }) {
        lifecycle::white_peace_deadline(w).map_err(|e| {
            PeaceError::Invalid(match e {
                crate::CommandError::Invalid(_) => "white-peace truce date exhausted",
                _ => "invalid white-peace deadline",
            })
        })?;
    }
    if x.submitted && !matches!(cmd, PeaceCommand::PeaceDone { .. }) {
        return Err(PeaceError::Conflict("turn already submitted"));
    }
    if let PeaceCommand::PeaceWithdraw { state, .. } = cmd
        && !p.bids.iter().any(|b| b.bidder == owner && b.state == *state && !b.settled && b.cost > 0.)
    {
        return Err(PeaceError::NotFound("demand to withdraw"));
    }
    if let PeaceCommand::PeaceTake { states, .. } = cmd {
        let mut unique = std::collections::BTreeSet::new();
        let mut total = 0.;
        for &s in states {
            if !unique.insert(s) {
                continue;
            }
            if p.bids.iter().any(|b| b.state == s && b.settled && b.bidder == owner) {
                return Err(PeaceError::Conflict("demand already held"));
            }
            let cost = peace_cost(w, host, defeated, owner, s, owner, PeaceAction::Take).ok_or(PeaceError::Invalid("invalid state"))?;
            let old = p.bids.iter().find(|b| b.state == s && b.bidder == owner).map_or(0., |b| b.cost);
            total += cost - old;
        }
        if total > x.available() {
            return Err(PeaceError::Insufficient("insufficient conference score"));
        }
    }
    if let PeaceCommand::PeaceDemand { state, recipient, action, .. } = cmd {
        let cost = peace_cost(w, host, defeated, owner, *state, *recipient, *action).ok_or(PeaceError::Invalid("invalid demand"))?;
        if p.bids.iter().any(|b| b.state == *state && b.settled && b.bidder == owner) {
            return Err(PeaceError::Conflict("demand already held"));
        }
        let reserved = p.bids.iter().find(|b| b.bidder == owner && b.state == *state).map_or(0., |b| b.cost);
        if cost > x.available() + reserved {
            return Err(PeaceError::Insufficient("insufficient conference score"));
        }
    }
    Ok(())
}

pub fn peace_state_value(w: &World, s: usize) -> f64 {
    let Some(state) = w.st.states.get(s) else {
        return 0.0;
    };
    let r = &w.st.peace_rules;
    r.value("STATE_VALUE_BASE")
        + (category_slots(&state.category) + w.buildings.state_extra_slots.get(s).copied().unwrap_or(0)).max(0) as f64
            * r.value("STATE_VALUE_BUILDING_SLOTS_MULT")
        + state_population(w, s) as f64 / 10000. * r.value("STATE_VALUE_MANPOWER_FACTOR")
}

pub fn resolve_peace_turn(w: &mut World, defeated: u16) {
    let Some(p) = w.war.peace_pending.iter_mut().find(|p| p.defeated == defeated) else {
        return;
    };
    if p.participants.iter().any(|x| !x.submitted && !x.done) {
        return;
    }
    for &s in &p.states {
        let candidates: Vec<usize> = p.bids.iter().enumerate().filter(|(_, b)| b.state == s && b.cost > 0.).map(|(i, _)| i).collect();
        if candidates.len() == 1 {
            if let Some(b) = candidates.first().and_then(|&idx| p.bids.get_mut(idx)) {
                if b.settled {
                    b.uncontested += 1;
                } else {
                    b.settled = true;
                    b.uncontested = 1;
                }
            }
        } else if candidates.len() > 1 {
            for &i in &candidates {
                let Some(b) = p.bids.get_mut(i) else {
                    continue;
                };
                let refund =
                    w.st.peace_rules
                        .refunds
                        .get((b.contests as usize).min(w.st.peace_rules.refunds.len().saturating_sub(1)))
                        .copied()
                        .unwrap_or(0.0);
                if let Some(x) = p.participants.iter_mut().find(|x| x.country == b.bidder) {
                    x.spent -= b.cost * refund;
                }
                b.contests += 1;
                b.cost = 0.;
                b.settled = false;
                b.uncontested = 0;
            }
        }
    }
    // Conflicting claims remain contestable next turn, with the loaded refund and price escalation.
    let awarded: Vec<u32> = p.bids.iter().filter(|b| b.settled).map(|b| b.state).collect();
    p.bids.retain(|b| b.cost > 0. || !awarded.contains(&b.state));
    p.turn += 1;
    for x in &mut p.participants {
        x.submitted = false;
    }
    grant_turn(p, &w.st.peace_rules);
}

pub fn record_war_contribution(w: &mut World, actor: u16, enemy: u16, kind: WarContributionKind, amount: f64) -> f64 {
    if actor == NONE || enemy == NONE || !amount.is_finite() || amount <= 0. || !w.wars.at_war(actor, enemy) {
        return 0.;
    }
    let key = match kind {
        WarContributionKind::Casualties => "WAR_SCORE_LOSSES_RATIO",
        WarContributionKind::LandDamage => "WAR_SCORE_LAND_DAMAGE_FACTOR",
        WarContributionKind::LandEquipmentIc => "WAR_SCORE_LAND_IC_LOSS_FACTOR",
        WarContributionKind::AirIcLoss => "WAR_SCORE_AIR_IC_LOSS_FACTOR",
        WarContributionKind::StrategicBombing => "WAR_SCORE_STRATEGIC_BOMBING_FACTOR",
        WarContributionKind::SunkShipManpower => "WAR_SCORE_GAIN_FOR_SUNK_SHIP_MANPOWER_FACTOR",
        WarContributionKind::SunkShipIc => "WAR_SCORE_GAIN_FOR_SUNK_SHIP_PRODUCTION_COST_FACTOR",
        WarContributionKind::SunkConvoy => "WAR_SCORE_GAIN_FOR_SUNK_CONVOY",
    };
    let score = amount * w.st.peace_rules.value(key) / if matches!(kind, WarContributionKind::Casualties) { 1000. } else { 1. };
    if let Some(r) = w.war.war_contribution.iter_mut().find(|r| r.actor == actor && r.enemy == enemy) {
        r.score += score;
    } else {
        w.war.war_contribution.push(WarContribution { actor, enemy, score });
    }
    score
}

pub fn record_peace_capture(w: &mut World, actor: u16, enemy: u16, province: u32) {
    if !w.wars.at_war(actor, enemy) || w.war.war_capture_credit.iter().any(|&(_, e, p)| e == enemy && p == province) {
        return;
    }
    let Some(s) = state_of_province(w, province) else {
        return;
    };
    let worth = vp_of(w, province as usize) as f64 * w.st.peace_rules.value("VICTORY_POINT_WORTH_FACTOR_WARSCORE")
        + peace_state_value(w, s) / w.st.states.get(s).map_or(1, |st| st.provinces.len().max(1)) as f64
            * w.st.peace_rules.value("PROVINCE_WORTH_FROM_STATE_VALUE_FACTOR_WARSCORE");
    w.war.war_capture_credit.push((actor, enemy, province));
    let score = worth * w.st.peace_rules.value("WAR_SCORE_PROVINCE_FACTOR");
    exile_war_score_legitimacy(w, actor, score);
    if let Some(r) = w.war.war_contribution.iter_mut().find(|r| r.actor == actor && r.enemy == enemy) {
        r.score += score;
    } else {
        w.war.war_contribution.push(WarContribution { actor, enemy, score });
    }
}

/// Native default YES transfers only each subject's own snapshot share.
/// A master cannot transfer a received share onward in the same conference.
pub fn peace_conference_contributions(w: &World, participants: &[u16], losers: &[u16]) -> Result<Vec<f64>, String> {
    let base: Vec<f64> = participants
        .iter()
        .map(|&actor| w.war.war_contribution.iter().filter(|r| r.actor == actor && losers.contains(&r.enemy)).map(|r| r.score).sum())
        .collect();
    if base.iter().any(|s| !s.is_finite() || *s < 0.0) {
        return Err("invalid actual war contribution".into());
    }
    match aoww_world::shared_reads::game_rule(w, "peace_score_to_overlord").unwrap_or("YES") {
        "NO" => return Ok(base),
        "YES" => {}
        _ => return Err("unknown peace_score_to_overlord option".into()),
    }
    let mut scores = base.clone();
    for (i, &subject) in participants.iter().enumerate() {
        let Some(master) = w.diplomacy.subjects.overlord.get(subject as usize).copied().flatten() else {
            continue;
        };
        let Some(master_index) = participants.iter().position(|&c| c == master) else {
            continue;
        };
        let tag = w.st.tags.get(subject as usize).map(String::as_str).unwrap_or("");
        let ratio =
            subject_tier(w, subject).ok_or_else(|| format!("unknown autonomy tier for {tag}"))?.peace_score_ratio_transferred_to_overlord;
        if !ratio.is_finite() || !(0.0..=1.0).contains(&ratio) {
            return Err("invalid autonomy peace transfer ratio".into());
        }
        // The overlord's `peace_score_ratio_transferred_to_players` scales how much of it reaches the overlord.
        let ratio = (ratio
            * (1.0 + f64::from(w.countries.country_mods.get(master as usize).map_or(0.0, |m| m.peace_score_ratio_transferred_to_players)))
                .max(0.0))
        .clamp(0.0, 1.0);
        let share = base.get(i).copied().unwrap_or(0.0) * ratio;
        if let Some(slot) = scores.get_mut(i) {
            *slot -= share;
        }
        if let Some(slot) = scores.get_mut(master_index) {
            *slot += share;
        }
    }
    Ok(scores)
}

pub fn peace_clear_faction(w: &mut World, host: &dyn PoliticsHost, country: CountryId) {
    let old = w.diplomacy.factions.leader.get(country.index()).copied().flatten();
    change_faction_membership(w, host, country.raw(), None);
    if let Some(slot) = w.diplomacy.factions.joined_day.get_mut(country.index()) {
        *slot = None;
    }
    if old == Some(country.raw()) {
        let successor = (0..aoww_types::cast::to_u16(w.st.n_countries))
            .find(|&c| c != country && w.diplomacy.factions.leader.get(c as usize).copied().flatten() == Some(country.raw()));
        let rules = w.diplomacy.factions.rules.get_mut(country.index()).map(std::mem::take).unwrap_or_default();
        if let Some(next) = successor
            && let Some(slot) = w.diplomacy.factions.rules.get_mut(next as usize)
        {
            *slot = rules;
        }
        rebind_faction_successor(w, host, country.raw(), successor);
    }
}

pub fn finish_peace_conference(w: &mut World, host: &dyn PoliticsHost, c: u16) {
    if !w.war.peace_pending.iter().any(|p| p.defeated == c) {
        return;
    }
    let mut staged = w.clone();
    match finish_peace_conference_staged(&mut staged, host, c) {
        Ok(()) => *w = staged,
        Err(reason) => host.note_reward_failure(w, CountryId(c), &format!("peace settlement:{reason}")),
    }
}

fn finish_peace_conference_staged(w: &mut World, host: &dyn PoliticsHost, c: u16) -> Result<(), String> {
    let Some(i) = w.war.peace_pending.iter().position(|p| p.defeated == c) else {
        return Ok(());
    };
    // Engine rule: every war ended by a treaty receives the same checked
    // base truce as white peace. Capture the actual pairs before territory
    // transfers or callbacks can change their relationships.
    let Ok(until) = lifecycle::white_peace_deadline(w) else {
        host.diag_msg("peace conference truce date exhausted");
        return Err("peace conference truce date exhausted".into());
    };
    let Some(pending) = w.war.peace_pending.get(i) else {
        return Ok(());
    };
    let pairs: BTreeSet<_> = pending.limited_pairs.as_ref().map_or_else(
        || {
            pending
                .defeated_countries
                .iter()
                .flat_map(|&loser| w.wars.enemies(loser).map(move |enemy| (loser.min(enemy), loser.max(enemy))))
                .collect()
        },
        |_| {
            pending
                .limited_contexts
                .iter()
                .filter_map(|&(a, b, identity)| {
                    (w.wars.at_war(a, b)
                        && war_coalitions::war_coalition_pair_identity(w, a, b).is_ok_and(|now| now.unwrap_or(0) == identity))
                    .then_some((a, b))
                })
                .collect()
        },
    );
    let main = (pending.winner.min(pending.defeated), pending.winner.max(pending.defeated));
    if pending.limited_pairs.is_some() && !pairs.contains(&main) {
        let canceled = w.war.peace_pending.remove(i);
        let winners = canceled.participants.iter().map(|p| p.country).collect::<Vec<_>>();
        fire_peace_conference_action(w, host, "on_peaceconference_ended", &winners, &canceled.defeated_countries);
        return Ok(());
    }
    let mut p = pending.clone();
    if p.limited_pairs.is_some() {
        let active_losers =
            p.defeated_countries.iter().copied().filter(|c| pairs.iter().any(|&(a, b)| a == *c || b == *c)).collect::<BTreeSet<_>>();
        p.bids.retain(|b| !b.settled || w.state_owner.get(b.state as usize).is_some_and(|c| active_losers.contains(&c.raw())));
        p.limited_pairs = Some(pairs.iter().copied().collect());
        p.limited_contexts.retain(|&(a, b, _)| pairs.contains(&(a, b)));
    }
    peace_treaty_dispositions_valid(w, host, &p)?;
    w.war.peace_pending.remove(i);
    for b in p.bids.iter().filter(|b| b.settled) {
        host.transfer_state_ending_wars(w, b.state as usize, CountryId(b.recipient), p.limited_pairs.as_deref());
        let (books, read) = split_country_books(w);
        if let Some(slot) = books.alive.get_mut(b.recipient as usize) {
            *slot = true;
        }
        let cap = books.capital.get(b.recipient as usize).copied().unwrap_or(aoww_types::ProvinceId(u32::MAX));
        if (cap == u32::MAX || read.controller.get(cap.index()).copied() != Some(aoww_types::CountryId(b.recipient)))
            && let Some(st) = read.st.states.get(b.state as usize)
            && let Some(slot) = books.capital.get_mut(b.recipient as usize)
        {
            *slot = aoww_types::ProvinceId(st.capital);
        }
        match b.action {
            PeaceAction::Take => {}
            PeaceAction::Puppet => {
                peace_clear_faction(w, host, CountryId(b.recipient));
                let freedom = host.autonomy_rank(w, "autonomy_puppet").unwrap_or_default();
                host.set_subject_autonomy(w, CountryId(b.recipient), CountryId(b.bidder), "autonomy_puppet", freedom);
                change_faction_membership(w, host, b.recipient, w.diplomacy.factions.leader.get(b.bidder as usize).copied().flatten());
                if w.diplomacy.factions.leader.get(b.recipient as usize).copied().flatten().is_some() {
                    note_faction_join(w, b.recipient);
                }
            }
            PeaceAction::Liberate => {
                peace_clear_faction(w, host, CountryId(b.recipient));
                host.set_subject_autonomy(w, CountryId(b.recipient), CountryId(b.bidder), "autonomy_free", 1.0);
            }
        }
    }
    if p.limited_pairs.is_some() {
        end_limited_peace_pairs(w, &pairs.iter().copied().collect::<Vec<_>>());
    }
    for &(a, b) in &pairs {
        lifecycle::add_truce(w, a, b, until);
    }
    for &loser in &p.defeated_countries {
        if p.limited_pairs.is_none() {
            w.wars.end_all(loser);
            crate::war_goal_origins::clear_war_goal_origins_of(w, CountryId(loser));
        }
        let survives = w.state_owner.contains(&aoww_types::CountryId(loser));
        let was_capitulated = w.war.peace_capitulated.get(loser as usize).copied().unwrap_or(false);
        if !survives {
            host.retire_country_intelligence(w, CountryId(loser));
        }
        if !survives {
            release_country_garrison(w, CountryId(loser))?;
            host.inherit_recruitment_country(w, CountryId(loser), p.winner)?;
        }
        if let Some(slot) = split_country_books(w).0.alive.get_mut(loser as usize) {
            *slot = survives;
        }
        host.reconcile_naval_organization(w);
        if !survives {
            host.clear_air_hour_country(w, CountryId(loser));
            clear_exile_air_country(w, loser);
        }
        let clear_capitulation = p.limited_pairs.is_none() || !w.wars.any(loser);
        if clear_capitulation && let Some(slot) = w.war.peace_capitulated.get_mut(loser as usize) {
            *slot = false;
        }
        let (books, read) = split_country_books(w);
        if books.alive.get(loser as usize).copied().unwrap_or(false)
            && let Some(s) = read.state_owner.iter().position(|&o| o == loser)
            && let Some(st) = read.st.states.get(s)
            && let Some(slot) = books.capital.get_mut(loser as usize)
        {
            *slot = aoww_types::ProvinceId(st.capital);
        }
        // wiki: on_uncapitulation fires when a previously capitulated
        // country changes its status to no longer having capitulated.
        if was_capitulated && survives && clear_capitulation {
            host.fire_on_action(w, "on_uncapitulation", CountryId(loser), NONE);
        }
    }
    peace_reconcile_annexed_families(w, host, &p.defeated_countries);
    war_coalitions::prune_war_coalitions(w);
    // A conference can leave a fleet record behind when its country loses
    // its last state. Account for that unit's physical oil now, before a
    // paused save can observe a live store owned by a dead country.
    host.reconcile_unit_fuel_buffers(w);
    if p.limited_pairs.is_none() {
        w.war.war_contribution.retain(|r| !p.defeated_countries.contains(&r.enemy) && !p.defeated_countries.contains(&r.actor));
        split_country_books(w)
            .0
            .countries
            .bombing_war_score
            .retain(|r| !p.defeated_countries.contains(&r.enemy) && !p.defeated_countries.contains(&r.actor));
        w.war.war_capture_credit.retain(|&(a, e, _)| !p.defeated_countries.contains(&a) && !p.defeated_countries.contains(&e));
    }
    return_control(w, host);
    let winners: Vec<_> = p.participants.iter().map(|p| p.country).collect();
    fire_peace_conference_action(w, host, "on_peaceconference_ended", &winners, &p.defeated_countries);
    Ok(())
}

pub fn apply_peace(w: &mut World, host: &dyn PoliticsHost, cmd: &PeaceCommand) -> Result<(), PeaceError> {
    peace_validate_command(w, host, cmd)?;
    match cmd {
        PeaceCommand::PeaceTake { owner: CountryId(owner), defeated, states } => {
            // Native enable predicates may observe bids created earlier
            // in this batch. If a later quote becomes Unknown/too costly,
            // restore the whole conference, not a partial reservation.
            // peace_demand changes only this conference's bids/spent.
            let index = w.war.peace_pending.iter().position(|p| p.defeated == *defeated).ok_or(PeaceError::NotFound("peace conference"))?;
            let before = w.war.peace_pending.get(index).cloned().ok_or(PeaceError::NotFound("peace conference"))?;
            let mut unique = std::collections::BTreeSet::new();
            for &s in states {
                if !unique.insert(s) {
                    continue;
                }
                if let Err(error) = peace_demand(w, host, *defeated, *owner, s, *owner, PeaceAction::Take) {
                    if let Some(slot) = w.war.peace_pending.get_mut(index) {
                        *slot = before;
                    }
                    return Err(error);
                }
            }
        }
        PeaceCommand::PeaceDone { owner: CountryId(owner), defeated } => {
            if let Some(p) = w.war.peace_pending.iter_mut().find(|p| p.defeated == *defeated)
                && let Some(x) = p.participants.iter_mut().find(|x| x.country == *owner)
            {
                x.done = true;
                x.submitted = true;
            }
            resolve_peace_turn(w, *defeated);
            if w.war.peace_pending.iter().find(|p| p.defeated == *defeated).is_some_and(|p| p.participants.iter().all(|x| x.done)) {
                finish_peace_conference(w, host, *defeated);
            }
        }
        PeaceCommand::PeaceDemand { owner: CountryId(owner), defeated, state, recipient, action } => {
            peace_demand(w, host, *defeated, *owner, *state, *recipient, *action)?;
        }
        PeaceCommand::PeaceSubmit { owner: CountryId(owner), defeated } => peace_submit(w, *defeated, *owner),
        PeaceCommand::PeaceWithdraw { owner: CountryId(owner), defeated, state } => peace_withdraw(w, *defeated, *owner, *state),
    }
    Ok(())
}
pub fn grant_turn(p: &mut PeacePending, r: &PeaceRules) {
    let Some(&fraction) = r.distribution.get(p.turn as usize) else {
        return;
    };
    let allocations: Vec<f64> = p.participants.iter().map(|x| x.allocation).collect();
    let mut granted: Vec<f64> = p.participants.iter().map(|x| x.granted).collect();
    aoww_diplomacy::peace::grant_peace_turn_shares(&allocations, &mut granted, fraction, r.value("PEACE_SCORE_MINOR_BOOST_FRACTION"));
    for (x, g) in p.participants.iter_mut().zip(granted) {
        x.granted = g;
    }
}

pub use aoww_world::state::peace::PeaceCombatCredit;
