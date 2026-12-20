use super::{
    CIVIL_WAR_INTERVENTION_TENSION, Event, GUARANTEE_RANGE, GUARANTEE_TENSION, Ideology, JUSTIFY_PP, JUSTIFY_TENSION_MAJOR,
    JUSTIFY_TENSION_MINOR, NONE, WAR_COOLDOWN_DAYS, WarCandidateInput, WarRecord, World, justify_duration_days, pure_declare_war_tension,
    pure_guarantee_join_tension, pure_justify_tension, war_candidate_score,
};
use crate::AiHost;
use crate::country_ai::capitulation::{hand_over_capitulation_spoils, nearest_enemy_by_land, partition_capitulated_control};
use crate::country_ai::guarantee_cost;
use crate::national::{self, Outlook};
use aoww_diplomacy::tension::TensionCause;
use aoww_logistics::lots::KINDS;
use aoww_types::CountryId;
use aoww_world::ledger::Asset;
use aoww_world::state::war_goal_origins::{WarGoalOrigin, WarGoalSelection};
use aoww_world::types::diplo::{ALLY, CAN_DECLARE, CAN_JUSTIFY, JUSTIFYING, TRUCE, WAR, WARGOAL};
use aoww_world::types::{DivisionKind, TacticalDirective};
use aoww_world::{AliveOwnerMethods, CapitalOwnerMethods, DivisionOwnerMethods, TerritoryOwnerMethods};

/// `owner`'s diplomatic standing with `target`, as `diplo::*` flags.
pub fn diplo_status(w: &World, host: &dyn AiHost, owner: CountryId, target: u16) -> u8 {
    let (o, t) = (owner.index(), target as usize);
    if owner == target || !w.alive.get(o).copied().unwrap_or(false) || !w.alive.get(t).copied().unwrap_or(false) {
        return 0;
    }
    let mut f = 0;
    if w.wars.at_war(owner.raw(), target) {
        f |= WAR;
    }
    if host.is_ally(w, owner, CountryId(target)) {
        f |= ALLY;
    }
    if host.has_usable_wargoal(w, owner, target) {
        f |= WARGOAL;
    }
    if w.statecraft.war_goals.justifying.get(o).is_some_and(|j| j.is_some_and(|(x, _)| x == target)) {
        f |= JUSTIFYING;
    }
    if host.has_truce(w, owner, target) {
        f |= TRUCE;
    }
    if war_justification_check(w, host, owner, target).is_ok() {
        f |= CAN_JUSTIFY;
    }
    if war_declaration_check(w, host, owner, target).is_ok() {
        f |= CAN_DECLARE;
    }
    f
}

/// Shared by command admission and player projections. Dates must fit before
/// political power or tension can be changed.
pub fn war_justification_check(w: &World, host: &dyn AiHost, owner: CountryId, target: u16) -> Result<(), &'static str> {
    diplomacy_pair_check(w, owner, target)?;
    if w.wars.at_war(owner.raw(), target) {
        return Err("already at war with this country");
    }
    if host.is_ally(w, owner, CountryId(target)) {
        return Err("cannot justify against an ally");
    }
    if host.has_usable_wargoal(w, owner, target) {
        return Err("already has a usable war goal");
    }
    if w.statecraft.war_goals.justifying.get(owner.index()).is_some_and(Option::is_some) {
        return Err("a war goal justification is already active");
    }
    if host.restricted_subject(w, owner) || !host.may_generate_wargoals(w, owner) {
        return Err("current country rules prohibit war goal justification");
    }
    if w.politics.political_power.get(owner.index()).copied().unwrap_or(0) < JUSTIFY_PP {
        return Err("insufficient political power for war goal justification");
    }
    w.day.checked_add(justify_days(w, owner, target)).ok_or("war goal justification date exhausted")?;
    Ok(())
}

pub fn war_declaration_check(w: &World, host: &dyn AiHost, owner: CountryId, target: u16) -> Result<(), &'static str> {
    diplomacy_pair_check(w, owner, target)?;
    if w.wars.at_war(owner.raw(), target) {
        return Err("already at war with this country");
    }
    if host.is_ally(w, owner, CountryId(target)) {
        return Err("cannot declare war on an ally");
    }
    if host.has_truce(w, owner, target) {
        return Err("an active truce blocks war declaration");
    }
    if host.non_aggression_until(w, owner, target).is_some() {
        return Err("an active non-aggression pact blocks war declaration");
    }
    if !host.has_usable_wargoal(w, owner, target) {
        return Err("war declaration requires a usable war goal");
    }
    Ok(())
}

/// The called ally pays its own treaty cost, so callers and UI queries must
/// check the ally's balance rather than the player's.
pub fn call_ally_check(w: &World, host: &dyn AiHost, owner: CountryId, ally: u16, enemy: u16) -> Result<(), &'static str> {
    diplomacy_pair_check(w, owner, ally)?;
    diplomacy_pair_check(w, CountryId(ally), enemy)?;
    if owner == enemy
        || !host.is_ally(w, owner, CountryId(ally))
        || host.is_ally(w, CountryId(ally), CountryId(enemy))
        || !w.wars.at_war(owner.raw(), enemy)
        || w.wars.at_war(ally, enemy)
    {
        return Err("call to arms requires an eligible ally and an existing enemy war");
    }
    if host
        .truce_break_cost(w, CountryId(ally), enemy)
        .is_some_and(|cost| w.politics.political_power.get(ally as usize).copied().unwrap_or(0) < cost)
    {
        return Err("ally has insufficient political power to break its truce");
    }
    host.check_war_coalition_relation(w, CountryId(ally), CountryId(enemy), Some((owner.raw(), enemy)))
        .map_err(|_| "ally cannot join this war coalition")?;
    Ok(())
}

/// Picks a neighbour to attack, if the country is aggressive enough, the
/// world tense enough, and the target weak enough including its likely
/// guarantors.
pub(super) fn pick_war(w: &World, host: &dyn AiHost, c: u16, view: &Outlook, power: &[i64], neighbours: &[u16]) -> Option<u16> {
    let st = &*w.st;
    let ideology = w.politics.ideology.get(c as usize).copied()?;
    let con = w.countries.construction.get(c as usize)?;
    if w.session.human_country == Some(c)
        || host.restricted_subject(w, CountryId(c))
        || !host.may_generate_wargoals(w, CountryId(c))
        || neighbours.is_empty()
        || w.focus.manual.get(c as usize).copied().unwrap_or(false)
        || w.statecraft.war_goals.justifying.get(c as usize).is_some_and(Option::is_some)
        || w.statecraft.war_goals.wargoals.get(c as usize).is_some_and(|g| !g.is_empty())
        || ideology.aggression() == 0
        || w.statecraft.world_tension.tension < ideology.tension_needed()
        || w.wars.count(c) >= 2
        || con.last_war.is_some_and(|d| w.day < d + WAR_COOLDOWN_DAYS)
        || host.historical_focus_plan(w, CountryId(c)).is_some()
    {
        return None;
    }
    let mine = power.get(c as usize).copied().unwrap_or(0);
    let mine = if st.ai_legacy.get(c as usize).copied().unwrap_or(0) & aoww_types::ai_rules::ATTACK == 0 {
        view.discretionary_power(mine)?
    } else {
        mine
    };
    neighbours
        .iter()
        .copied()
        // Never attack allies, puppets, or same-faction members.
        .filter(|&d| !host.is_ally(w, CountryId(c), CountryId(d)))
        // Minor countries do not pick fights with the majors.
        .filter(|&d| {
            w.alive.get(d as usize).copied() == Some(true)
                && !w.wars.at_war(c, d)
                && (st.major.get(c as usize).copied() == Some(true) || st.major.get(d as usize).copied() != Some(true))
        })
        .filter(|&d| !host.has_truce(w, CountryId(c), d))
        .filter(|&d| host.non_aggression_until(w, CountryId(c), d).is_none())
        .filter_map(|d| {
            // A country already fighting elsewhere is a somewhat softer target.
            // `ai_badass_factor` of the target makes the AI see it as stronger (or weaker).
            let badass = w.countries.country_mods.get(d as usize).map_or(0.0, |m| f64::from(m.ai_badass_factor));
            let guarded: i64 =
                guarantors(w, CountryId(c), CountryId(d)).map(|g| power.get(g as usize).copied().unwrap_or(0) * 3 / 10).sum();
            let same_ideology = w.politics.ideology.get(d as usize).copied() == Some(ideology);
            // The country's own `ai_focus_aggressive_factor` scales how eager it is.
            let eager = w.countries.country_mods.get(c as usize).map_or(0.0, |m| f64::from(m.ai_focus_aggressive_factor));
            let score = war_candidate_score(WarCandidateInput {
                mine,
                defender_power: power.get(d as usize).copied().unwrap_or(0),
                badass,
                defender_wars: w.wars.count(d).into(),
                guarded_power: guarded,
                same_ideology,
                ideology,
                eager,
                world_tension: w.statecraft.world_tension.tension,
            })?;
            Some((score, d))
        })
        .max_by_key(|&(score, d)| (score, std::cmp::Reverse(d)))
        .map(|(_, d)| d)
}

/// Major democracies that would defend `defender` against `attacker`.
pub(super) fn guarantors(w: &World, attacker: CountryId, defender: CountryId) -> impl Iterator<Item = u16> + '_ {
    let st = &*w.st;
    let tense = w.statecraft.world_tension.tension >= GUARANTEE_TENSION
        && w.politics.ideology.get(defender.index()).copied() != Some(Ideology::Fascism);
    (0..aoww_types::cast::to_u16(st.n_countries)).filter(move |&g| {
        (w.diplomacy.guarantees.get(g as usize).is_some_and(|list| list.contains(&defender.raw()))
            || (tense
                && st.major.get(g as usize).copied() == Some(true)
                && (w.politics.ideology.get(g as usize).copied() == Some(Ideology::Democratic)
                    || w.countries.country_mods.get(g as usize).is_some_and(|m| m.can_guarantee_other_ideologies > 0.0))
                && capital_distance(w, g, defender.raw()) < GUARANTEE_RANGE))
            && g != attacker
            && g != defender
            && w.alive.get(g as usize).copied() == Some(true)
            && !w.wars.at_war(g, attacker.raw())
    })
}

pub(super) fn capital_distance(w: &World, a: u16, b: u16) -> f32 {
    let (Some(&ca), Some(&cb)) = (w.capital.get(a as usize), w.capital.get(b as usize)) else {
        return f32::INFINITY;
    };
    if ca == u32::MAX || cb == u32::MAX {
        return f32::INFINITY;
    }
    let map = &w.st.map;
    let (Some(&pa), Some(&pb)) = (map.centroid.get(ca.index()), map.centroid.get(cb.index())) else {
        return f32::INFINITY;
    };
    let mut dx = (pa.0 - pb.0).abs();
    dx = dx.min(map.width as f32 - dx);
    (dx * dx + (pa.1 - pb.1) * (pa.1 - pb.1)).sqrt()
}

/// Justifications that are done become war goals (and are used by
/// `use_wargoals`); ones against a country gone or already fought lapse.
/// Days `owner` needs to justify a war goal on `target`: the base time scaled by its own
/// `justify_war_goal_time` and the `enemy_justify_war_goal_time` of the target (at least one day).
pub fn justify_days(w: &World, owner: CountryId, target: u16) -> u32 {
    let own = w.countries.country_mods.get(owner.index()).map_or(0.0, |m| f64::from(m.justify_war_goal_time));
    let against = w.countries.country_mods.get(target as usize).map_or(0.0, |m| f64::from(m.enemy_justify_war_goal_time));
    // Fighting a major power adds the `justify_war_goal_when_in_major_war_time` of the country.
    let in_major_war = w.wars.enemies(owner.raw()).any(|e| w.st.major.get(e as usize).copied().unwrap_or(false));
    let major = if in_major_war {
        w.countries.country_mods.get(owner.index()).map_or(0.0, |m| f64::from(m.justify_war_goal_when_in_major_war_time))
    } else {
        0.0
    };
    justify_duration_days(own, against, major)
}

/// Whether `caller` calls `ally` into a war it starts or is dragged into: always, unless its
/// `ai_call_ally_desire_factor` (percent) is below zero, when it does so on that share of the cases
/// (a fixed hash of the day and the two countries decides).
pub fn ai_calls_ally(w: &World, caller: u16, ally: u16) -> bool {
    let desire = w.countries.country_mods.get(caller as usize).map_or(0.0, |m| f64::from(m.ai_call_ally_desire_factor));
    aoww_country::ai::ai_calls_ally(w.day, caller, ally, desire)
}

/// World tension a guarantor `g` adds by joining a war: 20, scaled by its `guarantee_tension`.
pub fn guarantee_join_tension(w: &World, g: u16) -> i32 {
    let factor = w.countries.country_mods.get(g as usize).map_or(0.0, |m| f64::from(m.guarantee_tension));
    pure_guarantee_join_tension(factor)
}

/// World tension a war declared on `defender` adds: `base`, scaled by its `enemy_declare_war_tension`.
pub fn declare_war_tension(w: &World, defender: CountryId, base: i32) -> i32 {
    let factor = w.countries.country_mods.get(defender.index()).map_or(0.0, |m| f64::from(m.enemy_declare_war_tension));
    pure_declare_war_tension(base, factor)
}

/// World tension a justification by `owner` against `target` adds: `base` scaled by the
/// `generate_wargoal_tension` of `owner` and the `generate_wargoal_tension_against` of `target`.
pub fn justify_tension(w: &World, owner: CountryId, target: u16, base: i32) -> i32 {
    let own = w.countries.country_mods.get(owner.index()).map_or(0.0, |m| f64::from(m.generate_wargoal_tension));
    let against = w.countries.country_mods.get(target as usize).map_or(0.0, |m| f64::from(m.generate_wargoal_tension_against));
    pure_justify_tension(base, own, against)
}

pub fn finish_justifications(w: &mut World, host: &dyn AiHost) {
    for c in 0..w.st.n_countries {
        let Some((target, ready)) = w.statecraft.war_goals.justifying.get(c).copied().flatten() else {
            continue;
        };
        let Some(&target_alive) = w.alive.get(target as usize) else { continue };
        if w.alive.get(c).copied() != Some(true) || !target_alive || w.wars.at_war(aoww_types::cast::to_u16(c), target) {
            w.statecraft.war_goals.set_justifying(c, None);
        } else if w.day >= ready {
            // A failed checked grant retains the pending justification:
            // no target or deadline is silently invented or discarded.
            if host.grant_wargoal(w, CountryId(aoww_types::cast::to_u16(c)), target, Some("take_state")).is_ok() {
                w.statecraft.war_goals.set_justifying(c, None);
            }
        } else {
            // wiki: on_justifying_wargoal_pulse fires (by weight) every day
            // while the country is justifying; FROM is the target nation.
            host.fire_on_action(w, "on_justifying_wargoal_pulse", CountryId(aoww_types::cast::to_u16(c)), target);
        }
    }
}

pub(super) fn diplomacy_pair_check(w: &World, owner: CountryId, target: u16) -> Result<(), &'static str> {
    if owner == target || !w.alive.get(owner.index()).copied().unwrap_or(false) || !w.alive.get(target as usize).copied().unwrap_or(false) {
        return Err("diplomacy requires two distinct living countries");
    }
    Ok(())
}

/// The player starts justifying a war goal (political power and world
/// tension as for the AI).
pub fn player_justify(w: &mut World, host: &dyn AiHost, owner: CountryId, target: u16) {
    if diplo_status(w, host, owner, target) & CAN_JUSTIFY == 0 {
        return;
    }
    let c = owner.index();
    w.politics.spend_political_power(c, JUSTIFY_PP);
    let until = w.day + justify_days(w, owner, target);
    w.statecraft.war_goals.set_justifying(c, Some((target, until)));
    host.add_tension(
        w,
        justify_tension(
            w,
            owner,
            target,
            if w.st.major.get(c).copied().unwrap_or(false) { JUSTIFY_TENSION_MAJOR } else { JUSTIFY_TENSION_MINOR },
        ),
        TensionCause::Justify,
        owner,
        target,
    );
    w.event_queue.log_event(Event::Justify { country: owner.raw(), target, day: w.day });
}

/// The player uses a war goal to declare war.
pub fn player_declare(w: &mut World, host: &dyn AiHost, owner: CountryId, target: u16) {
    if diplo_status(w, host, owner, target) & CAN_DECLARE == 0 {
        return;
    }
    declare_war_using_wargoal(w, host, owner, CountryId(target));
}

pub fn set_guarantee(w: &mut World, owner: CountryId, target: u16, enabled: bool) {
    let n = w.st.n_countries;
    if owner == target
        || owner.index() >= n
        || target as usize >= n
        || w.alive.get(owner.index()).copied() != Some(true)
        || w.alive.get(target as usize).copied() != Some(true)
        || w.wars.at_war(owner.raw(), target)
    {
        return;
    }
    let cost = guarantee_cost(w, owner);
    let Some(list) = w.diplomacy.guarantees.get(owner.index()) else {
        return;
    };
    if enabled {
        if list.contains(&target) || w.politics.political_power.get(owner.index()).copied().unwrap_or(0) < cost {
            return;
        }
        w.politics.spend_political_power(owner.index(), cost);
        w.diplomacy.add_guarantee(owner.index(), target);
    } else {
        w.diplomacy.remove_guarantee(owner.index(), target);
    }
}

pub fn leave_faction(w: &mut World, host: &dyn AiHost, owner: CountryId) {
    let Some(leader) = w.diplomacy.factions.leader.get(owner.index()).copied().flatten() else { return };
    host.change_faction_membership(w, owner, None);
    w.diplomacy.factions.clear_joined_day(owner.index());
    if leader == owner {
        w.diplomacy.factions.clear_faction_rules(owner.index());
        let members = w
            .diplomacy
            .factions
            .leader
            .iter()
            .enumerate()
            .filter_map(|(c, member)| (*member == Some(owner.raw())).then_some(aoww_types::cast::to_u16(c)))
            .collect::<Vec<_>>();
        for member in members {
            host.change_faction_membership(w, CountryId(member), None);
            w.diplomacy.factions.clear_joined_day(member as usize);
        }
    }
}

pub fn call_ally(w: &mut World, host: &dyn AiHost, owner: CountryId, ally: u16, enemy: u16) {
    if call_ally_check(w, host, owner, ally, enemy).is_err() {
        return;
    }
    if !host.settle_war_join(w, CountryId(ally), enemy) {
        return;
    }
    declare_joined_war_relation(w, host, owner.raw(), ally, enemy);
    w.war.log_war(WarRecord { a: ally, b: enemy, since: w.day, balance: 0 });
    w.event_queue.log_event(Event::CallToArms { caller: owner.raw(), ally, enemy, day: w.day });
}

pub(super) fn use_wargoals(w: &mut World, host: &dyn AiHost) {
    for c in 0..aoww_types::cast::to_u16(w.st.n_countries) {
        if host.is_puppet(w, CountryId(c))
            || w.focus.manual.get(c as usize).copied() == Some(true)
            || w.alive.get(c as usize).copied() != Some(true)
            || w.statecraft.war_goals.wargoals.get(c as usize).is_none_or(Vec::is_empty)
        {
            continue;
        }
        // Consume only the original targets. A declaration on_action can
        // grant or cancel goals, and its writes must survive this pass.
        let goals = w.statecraft.war_goals.wargoals.get(c as usize).cloned().unwrap_or_default();
        for t in goals {
            if !w.statecraft.war_goals.wargoals.get(c as usize).is_some_and(|list| list.contains(&t)) {
                continue;
            }
            if t as usize >= w.st.n_countries
                || w.alive.get(t as usize).copied() != Some(true)
                || w.wars.at_war(c, t)
                || host.is_ally(w, CountryId(c), CountryId(t))
            {
                host.consume_wargoal_target(w, CountryId(c), t);
                continue;
            }
            if !host.has_usable_wargoal(w, CountryId(c), t) {
                continue;
            }
            let truce = host.has_truce(w, CountryId(c), t);
            if truce || host.non_aggression_until(w, CountryId(c), t).is_some() {
                continue;
            }
            declare_war_using_wargoal(w, host, CountryId(c), CountryId(t));
        }
    }
}

/// Declares one war relation and fires the game's on_actions for it:
/// `on_war_relation_added` (runs once for each new pair of belligerents;
/// ROOT attacker, FROM defender) and, for each side that just entered war
/// from peace, `on_war` (THIS is that country).
pub fn declare_war_relation(w: &mut World, host: &dyn AiHost, attacker: CountryId, defender: CountryId) {
    declare_war_relation_with_origin(w, host, attacker, defender, None);
}

/// Publish the cause before declaration on_actions inspect the new war.
/// A new raw relation clears any previous war's stale pair identity.
pub fn declare_war_relation_with_origin(
    w: &mut World,
    host: &dyn AiHost,
    attacker: CountryId,
    defender: CountryId,
    origin: Option<WarGoalOrigin>,
) {
    declare_war_relation_in_context(w, host, attacker, defender, origin, None);
}

pub fn declare_joined_war_relation(w: &mut World, host: &dyn AiHost, caller: u16, joiner: u16, enemy: u16) {
    declare_war_relation_in_context(w, host, CountryId(joiner), CountryId(enemy), None, Some((caller, enemy)));
}

pub(super) fn declare_war_relation_in_context(
    w: &mut World,
    host: &dyn AiHost,
    attacker: CountryId,
    defender: CountryId,
    origin: Option<WarGoalOrigin>,
    parent: Option<(u16, u16)>,
) {
    if host.check_war_coalition_relation(w, attacker, defender, parent).is_err() {
        return;
    }
    let already_at_war = w.wars.at_war(attacker.raw(), defender.raw());
    let attacker_at_peace = !w.wars.any(attacker.raw());
    let defender_at_peace = !w.wars.any(defender.raw());
    // A complete, isolated typed declaration proves which direction began
    // with a goal. This is positive observation of the transition, never
    // a guess from an absent reverse row or a preexisting war graph.
    let isolated_typed = attacker_at_peace
        && defender_at_peace
        && origin.as_ref().is_some_and(|r| r.owner == attacker && r.target == defender && !r.untyped && !r.kinds.is_empty());
    // Prune while the old relation is still inactive. Re-publishing first
    // would make an ended pair look live inside its previous generation.
    host.prune_war_coalitions(w);
    if !already_at_war {
        w.war.forget_goal_origins_between(attacker.raw(), defender.raw());
    }
    w.wars.declare(attacker.raw(), defender.raw());
    if !already_at_war {
        let coalition_recorded = host.record_war_coalition_relation(w, attacker, defender, parent);
        assert!(coalition_recorded, "preflight checked war coalition");
        if let Some(origin) = origin {
            let origin_recorded = host.record_war_goal_origin_with_selections(w, origin);
            assert!(origin_recorded, "validated direct declaration origin");
        }
        if isolated_typed {
            w.wars.record_isolated_defender(defender, attacker);
        }
        host.fire_on_action(w, "on_war_relation_added", attacker, defender.raw());
    }
    if attacker_at_peace {
        host.fire_on_action(w, "on_war", attacker, NONE);
    }
    if defender_at_peace {
        host.fire_on_action(w, "on_war", defender, NONE);
    }
}

pub fn declare_war(w: &mut World, host: &dyn AiHost, attacker: CountryId, defender: CountryId) {
    declare_war_with_origin(w, host, attacker, defender, None, false);
}

pub fn declare_war_using_wargoal(w: &mut World, host: &dyn AiHost, attacker: CountryId, defender: CountryId) {
    if !host.wargoal_book_valid(w) || !host.has_usable_wargoal(w, attacker, defender.raw()) {
        return;
    }
    let Some(row) = w.statecraft.war_goals.wargoal_book.rows.get(attacker.index()) else {
        return;
    };
    let mut kinds: Vec<_> =
        row.iter().filter(|e| e.target == defender && e.expire_day.is_none_or(|at| at > w.day)).map(|e| e.kind.clone()).collect();
    let untyped = !w.statecraft.war_goals.wargoal_book.manages(attacker.index(), defender.raw())
        || w.statecraft.war_goals.wargoal_book.has_untyped(attacker.index(), defender.raw());
    // This entry point has no type selector. A single typed right is
    // recoverable; mixed rights prove a goal was used, not which type.
    let untyped = untyped || kinds.len() != 1;
    let selections = if let (false, Some(first_kind)) = (untyped, kinds.first()) {
        row.iter()
            .filter(|e| e.target == defender && e.kind == *first_kind && e.expire_day.is_none_or(|at| at > w.day))
            .filter_map(|e| e.generator.as_ref().map(|states| WarGoalSelection { kind: e.kind.clone(), states: states.clone() }))
            .collect()
    } else {
        Vec::new()
    };
    if untyped {
        kinds.clear();
    }
    let origin = WarGoalOrigin { owner: attacker.raw(), target: defender.raw(), kinds, untyped, selections };
    declare_war_with_origin(w, host, attacker, defender, Some(origin), true);
}

/// Forced script declarations supply their own type, independently of
/// currently held goals. A missing type has no recoverable provenance.
pub fn declare_war_with_type(w: &mut World, host: &dyn AiHost, attacker: CountryId, defender: CountryId, kind: Option<&str>) {
    let _ = declare_war_with_generator(w, host, attacker, defender, kind, None);
}

pub fn declare_war_with_generator(
    w: &mut World,
    host: &dyn AiHost,
    attacker: CountryId,
    defender: CountryId,
    kind: Option<&str>,
    generator: Option<Vec<u32>>,
) -> Result<(), String> {
    if kind.is_some_and(|s| s.trim().is_empty())
        || generator.is_some() && kind.is_none()
        || generator.as_ref().is_some_and(|states| !host.wargoal_generator_states_valid(w, states))
    {
        return Err("invalid declaration war-goal type or state selection".into());
    }
    if host.has_truce(w, attacker, defender.raw()) {
        return Err("declaration blocked by an active truce".into());
    }
    let origin = kind.map(|kind| WarGoalOrigin {
        owner: attacker.raw(),
        target: defender.raw(),
        kinds: vec![kind.to_owned()],
        untyped: false,
        selections: generator.map(|states| vec![WarGoalSelection { kind: kind.to_owned(), states }]).unwrap_or_default(),
    });
    declare_war_with_origin(w, host, attacker, defender, origin, false);
    Ok(())
}

pub(super) fn declare_war_with_origin(
    w: &mut World,
    host: &dyn AiHost,
    attacker: CountryId,
    defender: CountryId,
    origin: Option<WarGoalOrigin>,
    consume_goal: bool,
) {
    if attacker == defender
        || w.alive.get(attacker.index()) != Some(&true)
        || w.alive.get(defender.index()) != Some(&true)
        || w.wars.at_war(attacker.raw(), defender.raw())
        || host.is_ally(w, attacker, defender)
        || host.non_aggression_until(w, attacker, defender.raw()).is_some()
    {
        return;
    }
    // No side may declare during a truce, script declarations included
    // (docs/country.md#truce-nap-clocks).
    if host.has_truce(w, attacker, defender.raw()) {
        return;
    }
    if host.check_war_coalition_relation(w, attacker, defender, None).is_err() {
        return;
    }
    let guarantors: Vec<u16> = guarantors(w, attacker, defender).collect();
    if consume_goal {
        host.consume_wargoal_target(w, attacker, defender.raw());
    }
    declare_war_relation_with_origin(w, host, attacker, defender, origin);
    w.war.log_war(WarRecord { a: attacker.raw(), b: defender.raw(), since: w.day, balance: 0 });
    w.countries.set_last_war(attacker.index(), w.day);
    let big = w.st.major.get(attacker.index()).copied().unwrap_or(false) || w.st.major.get(defender.index()).copied().unwrap_or(false);
    host.add_tension(w, declare_war_tension(w, defender, if big { 50 } else { 15 }), TensionCause::DeclareWar, attacker, defender.raw());
    // Stepping into a civil war adds `CIVIL_WAR_INTERVENTION_TENSION` plus the attacker's `civil_war_involvement_tension`.
    if host.in_civil_war(w, defender) && !host.in_civil_war(w, attacker) {
        let extra = f64::from(CIVIL_WAR_INTERVENTION_TENSION)
            + 1000.0 * w.countries.country_mods.get(attacker.index()).map_or(0.0, |m| f64::from(m.civil_war_involvement_tension));
        host.add_tension(w, aoww_types::cast::f64_to_i32(extra.round().max(0.0)), TensionCause::DeclareWar, attacker, defender.raw());
    }
    w.event_queue.log_event(Event::War { attacker: attacker.raw(), defender: defender.raw(), day: w.day });
    host.fire_on_action(w, "on_declare_war", attacker, defender.raw());

    // Overlord enters the war to protect attacked puppet
    if let Some(master) = host.master(w, defender)
        && master != attacker
        && w.alive.get(master.index()).copied() == Some(true)
        && !w.wars.at_war(master.raw(), attacker.raw())
        && host.check_war_coalition_relation(w, master, attacker, Some((defender.raw(), attacker.raw()))).is_ok()
        && host.settle_war_join(w, master, attacker.raw())
    {
        declare_joined_war_relation(w, host, defender.raw(), master.raw(), attacker.raw());
        w.war.log_war(WarRecord { a: attacker.raw(), b: master.raw(), since: w.day, balance: 0 });
        w.event_queue.log_event(Event::CallToArms { caller: defender.raw(), ally: master.raw(), enemy: attacker.raw(), day: w.day });
    }

    // Call to arms: defender's faction and puppets
    let n_countries = aoww_types::cast::to_u16(w.st.n_countries);
    let mut defender_allies = Vec::new();
    for other in 0..n_countries {
        if other != attacker
            && other != defender
            && w.alive.get(other as usize).copied() == Some(true)
            && host.is_ally(w, defender, CountryId(other))
        {
            defender_allies.push(other);
        }
    }
    for &ally in &defender_allies {
        if !w.wars.at_war(ally, attacker.raw())
            && ai_calls_ally(w, defender.raw(), ally)
            && host.check_war_coalition_relation(w, CountryId(ally), attacker, Some((defender.raw(), attacker.raw()))).is_ok()
            && host.settle_war_join(w, CountryId(ally), attacker.raw())
        {
            declare_joined_war_relation(w, host, defender.raw(), ally, attacker.raw());
            w.war.log_war(WarRecord { a: attacker.raw(), b: ally, since: w.day, balance: 0 });
            w.event_queue.log_event(Event::CallToArms { caller: defender.raw(), ally, enemy: attacker.raw(), day: w.day });
        }
    }

    // Call to arms: attacker's puppets and faction members
    let mut attacker_allies = Vec::new();
    for other in 0..aoww_types::cast::to_u16(w.st.n_countries) {
        if other != attacker
            && w.alive.get(other as usize).copied() == Some(true)
            && (host.is_puppet_of(w, CountryId(other), attacker.raw())
                || (host.is_faction_leader(w, attacker) && host.same_faction(w, attacker, other)))
        {
            attacker_allies.push(other);
        }
    }
    for &ally in &attacker_allies {
        if !w.wars.at_war(ally, defender.raw())
            && ai_calls_ally(w, attacker.raw(), ally)
            && host.check_war_coalition_relation(w, CountryId(ally), defender, Some((attacker.raw(), defender.raw()))).is_ok()
            && host.settle_war_join(w, CountryId(ally), defender.raw())
        {
            declare_joined_war_relation(w, host, attacker.raw(), ally, defender.raw());
            w.war.log_war(WarRecord { a: ally, b: defender.raw(), since: w.day, balance: 0 });
            w.event_queue.log_event(Event::CallToArms { caller: attacker.raw(), ally, enemy: defender.raw(), day: w.day });
        }
        for &da in &defender_allies {
            if !w.wars.at_war(ally, da)
                && host.check_war_coalition_relation(w, CountryId(ally), CountryId(da), Some((attacker.raw(), da))).is_ok()
                && host.settle_war_join(w, CountryId(ally), da)
            {
                declare_joined_war_relation(w, host, attacker.raw(), ally, da);
            }
        }
    }

    for g in guarantors {
        if !w.wars.at_war(g, attacker.raw())
            && host.check_war_coalition_relation(w, CountryId(g), attacker, Some((defender.raw(), attacker.raw()))).is_ok()
            && host.settle_war_join(w, CountryId(g), attacker.raw())
        {
            declare_joined_war_relation(w, host, defender.raw(), g, attacker.raw());
            w.war.log_war(WarRecord { a: attacker.raw(), b: g, since: w.day, balance: 0 });
            host.add_tension(w, guarantee_join_tension(w, g), TensionCause::Guarantee, CountryId(g), attacker.raw());
            w.event_queue.log_event(Event::Guarantee { guarantor: g, attacker: attacker.raw(), defender: defender.raw(), day: w.day });
        }
    }
}

/// Wars persist until a scripted peace or capitulation. Front movement
/// alone does not grant a white peace in the original game.
pub(super) fn expire_truces(w: &mut World, host: &dyn AiHost) {
    w.diplomacy.expire_truces(w.day);
    w.war.retain_war_log(|r| w.wars.at_war(r.a, r.b));
    host.prune_war_goal_origins(w);
}

/// A country at war that has lost its capital and most of its victory
/// points capitulates; the enemy holding most of its 1936 land annexes the rest.
pub fn check_capitulations(w: &mut World, host: &dyn AiHost) {
    host.tick_peace_conferences(w);
    let st = w.st.clone();
    let nc = st.n_countries;
    let mut lost_capital_flags = vec![false; nc];
    let mut any_lost_capital = false;
    for ci in 0..nc {
        if w.alive.get(ci).copied() == Some(true) {
            let cap = w.capital.get(ci).copied().unwrap_or(aoww_types::ProvinceId(u32::MAX));
            if cap == u32::MAX
                || w.controller.get(cap.index()).copied().map(aoww_types::CountryId::raw) != Some(aoww_types::cast::to_u16(ci))
            {
                if let Some(slot) = lost_capital_flags.get_mut(ci) {
                    *slot = true;
                }
                any_lost_capital = true;
            }
        }
    }
    let mut held_vp = vec![0i32; nc];
    let mut best_vp: Vec<(i32, u32)> = vec![(i32::MIN, u32::MAX); nc];
    if any_lost_capital {
        for (p, &c) in w.controller.iter().enumerate() {
            if c != NONE {
                let ci = c.index();
                if lost_capital_flags.get(ci).copied() == Some(true) {
                    let vp = aoww_world::helpers::vp_of(w, p);
                    if let Some(slot) = held_vp.get_mut(ci) {
                        *slot += vp;
                    }
                    // The capital only moves within the country's own land.
                    if st.is_land(p)
                        && aoww_world::helpers::province_has_core(w, c, p)
                        && let Some(best) = best_vp.get_mut(ci)
                        && vp > best.0
                    {
                        *best = (vp, aoww_types::cast::to_u32(p));
                    }
                }
            }
        }
    }
    for c in 0..aoww_types::cast::to_u16(nc) {
        let ci = c as usize;
        if w.alive.get(ci).copied() != Some(true) {
            continue;
        }
        let lost_capital = lost_capital_flags.get(ci).copied().unwrap_or(false);
        if lost_capital && let Some(&(_, best)) = best_vp.get(ci) {
            // Move the capital to the most valuable province still held.
            w.capital.seat_capital(ci, aoww_types::ProvinceId(best));
        }
        // A government in exile has already capitulated; its host's war goes on.
        if host.exile_host(w, CountryId(c)).is_some() {
            continue;
        }
        // Collaboration built by an enemy's agency lowers the surrender
        // limit, so the country gives in while it still holds more.
        let collab_raw = w
            .wars
            .enemies(c)
            .try_fold(0i64, |best, builder| host.country_collaboration_raw(w, CountryId(builder), c).map(|raw| best.max(raw)));
        let Ok(collab_raw) = collab_raw else { continue };
        let collab = collab_raw as f32 / 100_000.0;
        let limit_scale = 1.0 / (1.0 - st.defines.collab_surrender_reduction * collab).max(0.1);
        // Engine rule: a country keeps 30% of its starting victory points before it capitulates;
        // its `surrender_limit` modifier lowers that share (0.1 means 20%), never below zero.
        let keep_share = (30.0 - 100.0 * w.countries.country_mods.get(ci).map_or(0.0, |m| m.surrender_limit)).max(0.0);
        let start_vp = st.start_vp.get(ci).copied().unwrap_or(0);
        let collapsed = w.capital.get(ci).copied().unwrap_or(aoww_types::ProvinceId(u32::MAX)) == u32::MAX
            || (lost_capital
                && start_vp > 0
                && ((held_vp.get(ci).copied().unwrap_or(0) * 100) as f32) < (start_vp as f32 * keep_share) * limit_scale);
        // A country waiting for its peace conference stays collapsed even
        // though its capital has moved to what it still holds.
        let waiting = w.war.peace_capitulated.get(ci).copied().unwrap_or(false)
            || w.war.peace_pending.iter().any(|p| p.limited_pairs.is_none() && p.defeated_countries.contains(&c));
        if !(collapsed || waiting) || !w.wars.any(c) {
            continue;
        }
        // One conference owns this country's pending treaty. A real third-
        // party collapse waits for that transaction instead of creating a
        // duplicate defeated-key conference or firing its hooks every tick.
        if w.war.peace_pending.iter().any(|p| p.limited_pairs.is_some() && p.defeated_countries.contains(&c)) {
            continue;
        }
        // The human player may hold a peace conference first.
        if host.release_country_garrison(w, CountryId(c)).is_err() {
            continue;
        }
        // The enemy holding most of the country's 1936 provinces annexes it.
        let mut taken = vec![0u32; nc];
        for (p, &holder) in w.controller.iter().enumerate() {
            if aoww_world::helpers::province_has_core(w, CountryId(c), p)
                && holder != NONE
                && w.wars.at_war(c, holder.raw())
                && let Some(slot) = taken.get_mut(holder.index())
            {
                *slot += 1;
            }
        }
        let enemies: Vec<u16> = w.wars.enemies(c).collect();
        let winner =
            enemies.iter().copied().max_by_key(|&e| (taken.get(e as usize).copied().unwrap_or(0), std::cmp::Reverse(e))).unwrap_or(NONE);
        if winner == NONE {
            continue;
        }
        // The game fires on_capitulation_immediate at the beginning of the
        // capitulation process (wiki: ROOT capitulated country, FROM winner).
        if !waiting {
            host.fire_on_action(w, "on_capitulation_immediate", CountryId(c), winner);
        }
        if host.hold_peace_conference(w, CountryId(c)) {
            continue;
        }
        // With a faction partner still fighting, the country goes into exile there instead of
        // being annexed: its land is occupied, not taken (see `sim/exile.rs`).
        let civil_counterpart = enemies.iter().copied().find(|&e| host.civil_war_between(w, CountryId(e), c));
        if civil_counterpart.is_none()
            && let Some(exile_host) = host.gie_host_for(w, CountryId(c), &enemies)
        {
            let nearest = nearest_enemy_by_land(w, c, &enemies, &taken);
            partition_capitulated_control(w, host, c, &enemies, &nearest, winner);
            host.capitulate_into_exile(w, CountryId(c), exile_host, &enemies, &taken, winner);
            continue;
        }
        // A civil war ends with the counterpart inheriting the loser's
        // forces as its own — divisions keep their templates and unit
        // leaders, wings, fleets, stocks and manpower transfer, nothing is
        // "captured kit" between two sides of one country. The land
        // partition below still places the states.
        let retirement_before = w.clone();
        if let Some(counterpart) = civil_counterpart {
            // Just before the annexation the loser still owns everything
            // (scope: ROOT = the side that won the civil war, FROM = the side
            // being absorbed). The war-end hook itself fires after on_annex below.
            host.fire_on_action(w, "on_civil_war_end_before_annexation", CountryId(counterpart), c);
            if !host.inherit_civil_war_loser(w, CountryId(counterpart), c) {
                *w = retirement_before;
                host.note_reward_failure(w, CountryId(counterpart), "capitulation inheritance preflight failed");
                continue;
            }
        }
        // Partition remaining land of c among the victorious coalition:
        // 1. Liberate cores: if an enemy had original ownership of p, return it.
        // 2. Otherwise the enemy nearest to p by land, counting provinces
        //    from the ground each enemy holds (all enemies spread at the
        //    same pace, so two armies closing on a country from opposite
        //    sides meet in the middle); ties go to the one who took more.
        // 3. Fallback, for land no enemy reaches: the primary coalition winner.
        let nearest = nearest_enemy_by_land(w, c, &enemies, &taken);
        partition_capitulated_control(w, host, c, &enemies, &nearest, winner);
        // A state has one owner even when its provinces were split in the
        // field; use the controller of its state capital after partition.
        w.state_owner.reassign_holders(|i, owner| {
            let state = st.states.get(i).filter(|_| owner.raw() == c)?;
            let holder = w.controller.get(state.capital as usize).copied().unwrap_or(CountryId::NONE);
            Some(CountryId(if holder == NONE { winner } else { holder.raw() }))
        });
        // Collaboration turns into compliance in the states the collaborating
        // conqueror takes.
        for i in 0..w.state_owner.len() {
            let Some(&owner) = w.state_owner.get(i) else { continue };
            if owner == c || owner == NONE || w.occupation.state_compliance_owner.get(i).copied() != Some(c) {
                continue;
            }
            let Ok(k_raw) = host.country_collaboration_raw(w, owner, c) else { continue };
            if k_raw > 0 {
                let k = k_raw as f32 / 100_000.0;
                let compliance = aoww_types::cast::f32_to_u16((k * st.defines.collab_compliance * 10_000.0).clamp(0.0, 10_000.0));
                w.occupation.raise_state_compliance(i, compliance);
                w.occupation.set_state_compliance_owner(i, owner.raw());
            }
        }
        // Divide the defeated country's equipment, fuel and convoys among the
        // coalition (see `hand_over_capitulation_spoils`); it keeps nothing.
        host.retire_country_intelligence(w, CountryId(c));
        hand_over_capitulation_spoils(w, host, c, &enemies, &taken, winner, 0.0, &Default::default(), [0; KINDS]);
        if let Err(reason) = host.inherit_recruitment_country(w, CountryId(c), winner) {
            *w = retirement_before;
            host.note_reward_failure(w, CountryId(winner), &reason);
            continue;
        }
        if let Some(slot) = w.pools.count_mut(Asset::Ships, ci) {
            *slot = 0;
        }
        if let Some(slot) = w.pools.count_mut(Asset::Submarines, ci) {
            *slot = 0;
        }
        w.divisions.wipe_out_divisions_of(c);
        w.wars.end_all(c);
        host.reconcile_land_reserves(w);
        host.clear_war_goal_origins_of(w, CountryId(c));
        w.alive.mark_dead(ci);
        host.reconcile_naval_organization(w);
        w.capital.seat_capital(ci, aoww_types::ProvinceId(u32::MAX));
        host.add_tension(w, 20, TensionCause::Capitulation, CountryId(c), winner);
        w.event_queue.log_event(Event::Capitulation { country: c, annexed_by: winner, day: w.day });
        host.fire_on_action(w, "on_capitulation", CountryId(c), winner);
        host.fire_on_action(w, "on_annex", CountryId(winner), c);
        if let Some(counterpart) = civil_counterpart {
            // Scope: ROOT = the side that won the civil war, FROM = the side being absorbed.
            host.fire_on_action(w, "on_civil_war_end", CountryId(counterpart), c);
        }
    }
    host.reconcile_naval_runtime(w);
    host.reconcile_unit_fuel_buffers(w);
}

/// AI tactical directives: evaluate whether to spend Command Power on LastStand or ForceAttack.
pub(super) fn ai_tactical_directives(w: &mut World, host: &dyn AiHost, outlook: &[Outlook]) {
    const DIRECTIVE_COST: i32 = 25_00;
    let st = w.st.clone();
    let nc = st.n_countries;
    let mut eligible = vec![false; nc];
    let mut any_eligible = false;
    for c in 0..aoww_types::cast::to_u16(nc) {
        let ci = c as usize;
        if w.alive.get(ci).copied() == Some(true)
            && w.wars.any(c)
            && w.session.human_country != Some(c)
            && w.experience.command_power.get(ci).copied().unwrap_or(0) >= DIRECTIVE_COST
            && let Some(slot) = eligible.get_mut(ci)
        {
            *slot = true;
            any_eligible = true;
        }
    }
    if !any_eligible {
        return;
    }

    // 1. Check for defensive crisis (LastStand):
    // If capital or important VP province (>= 10 VP) is under attack (incoming >= 50).
    let mut defensive_target: Vec<Option<u32>> = vec![None; nc];
    let mut need_vp_scan = false;
    for c in 0..aoww_types::cast::to_u16(nc) {
        let ci = c as usize;
        if eligible.get(ci).copied() != Some(true) {
            continue;
        }
        let cap = w.capital.get(ci).copied().unwrap_or(aoww_types::ProvinceId(u32::MAX));
        if cap != u32::MAX
            && w.controller.get(cap.index()).copied() == Some(aoww_types::CountryId(c))
            && w.combat.incoming.get(cap.index()).copied().unwrap_or(0) >= 50
        {
            if let Some(slot) = defensive_target.get_mut(ci) {
                *slot = Some(cap.raw());
            }
        } else {
            need_vp_scan = true;
        }
    }
    if need_vp_scan {
        for (p, &c) in w.controller.iter().enumerate() {
            if w.combat.incoming.get(p).copied().unwrap_or(0) < 50 {
                continue;
            }
            if c != NONE {
                let ci = c.index();
                if ci < nc
                    && eligible.get(ci).copied() == Some(true)
                    && defensive_target.get(ci).copied().flatten().is_none()
                    && aoww_world::helpers::vp_of(w, p) >= 10
                    && let Some(slot) = defensive_target.get_mut(ci)
                {
                    *slot = Some(aoww_types::cast::to_u32(p));
                }
            }
        }
    }

    // 2. Single read pass over divisions to find LastStand availability and ForceAttack spearheads.
    let away = national::in_transit(w, host);
    let mut has_last_stand_div = vec![false; nc];
    let mut spearhead_loc: Vec<Option<u32>> = vec![None; nc];
    for d in &w.divisions {
        if d.manual || d.strength <= 0 || d.directive != TacticalDirective::None || away.contains(&d.id) {
            continue;
        }
        let ci = d.owner.index();
        if ci >= nc || eligible.get(ci).copied() != Some(true) {
            continue;
        }
        if defensive_target.get(ci).copied().flatten() == Some(d.loc)
            && let Some(slot) = has_last_stand_div.get_mut(ci)
        {
            *slot = true;
        }
        if spearhead_loc.get(ci).copied().flatten().is_none()
            && w.experience.command_power.get(ci).copied().unwrap_or(0) >= DIRECTIVE_COST + 10_00
            && d.kind == DivisionKind::Armor
            && d.org >= 700
            && national::ready(d)
            && outlook.get(ci).is_some_and(|view| !national::pause_new_front(w, ci, *view))
        {
            let loc = d.loc as usize;
            if st
                .map
                .neighbors(loc)
                .iter()
                .any(|&q| w.controller.get(q as usize).is_some_and(|other| w.wars.at_war(d.owner.raw(), other.raw())))
                && let Some(slot) = spearhead_loc.get_mut(ci)
            {
                *slot = Some(d.loc);
            }
        }
    }

    // 3. Resolve chosen directive per country in deterministic country order, then apply in one pass.
    let mut chosen: Vec<Option<(u32, TacticalDirective)>> = vec![None; nc];
    let mut any_chosen = false;
    for ci in 0..nc {
        if !eligible.get(ci).copied().unwrap_or(false) {
            continue;
        }
        if has_last_stand_div.get(ci).copied().unwrap_or(false)
            && let Some(target) = defensive_target.get(ci).copied().flatten()
        {
            if let Some(slot) = chosen.get_mut(ci) {
                *slot = Some((target, TacticalDirective::LastStand));
            }
            w.experience.spend_command_power(ci, DIRECTIVE_COST);
            any_chosen = true;
        } else if let Some(loc) = spearhead_loc.get(ci).copied().flatten() {
            if let Some(slot) = chosen.get_mut(ci) {
                *slot = Some((loc, TacticalDirective::ForceAttack));
            }
            w.experience.spend_command_power(ci, DIRECTIVE_COST);
            any_chosen = true;
        }
    }
    if !any_chosen {
        return;
    }
    let until = w.day + 7;
    w.divisions.set_directives_where(
        |d| {
            if d.manual || d.strength <= 0 || d.directive != TacticalDirective::None || away.contains(&d.id) {
                return None;
            }
            chosen
                .get(d.owner.index())
                .copied()
                .flatten()
                .filter(|&(target_loc, directive)| {
                    d.loc == target_loc && (directive != TacticalDirective::ForceAttack || national::ready(d))
                })
                .map(|(_, directive)| directive)
        },
        until,
    );
}
