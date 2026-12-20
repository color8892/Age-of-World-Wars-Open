//! Player diplomacy: bilateral requests and the agreements they create.

use crate::sim::CountryId;
use crate::sim::World;
use crate::sim::attache::ai_accepts_attache;
use crate::sim::attache::establish_attache;
use crate::sim::faction_membership::change_faction_membership;
use crate::sim::faction_membership::faction_join_rules_allowed;
use crate::sim::faction_membership::faction_reinvite_allowed;
use crate::sim::faction_membership::note_faction_join;
use crate::sim::lend_lease_ai::ai_accepts_lend_lease_request;
use crate::sim::operative_missions::operative_faction_pressure_accepts;
use crate::sim::operative_missions::operative_faction_tension_allowed;
use crate::sim::rules::may_join_factions;
use crate::sim::world_autonomy::is_faction_leader;
use crate::sim::world_autonomy::is_in_faction;
pub use aoww_diplomacy::requests::{DiplomaticOutcome, DiplomaticRequest, RequestKind, VolunteerRules};
pub use aoww_diplomacy::wargoals::{WargoalBook, WargoalEntry};

pub fn load_volunteer_rules(game_dir: &std::path::Path) -> Result<VolunteerRules, String> {
    let sections = crate::defines::read_sections(&game_dir.join("common/defines"));
    let mut rules = VolunteerRules::default();
    if let Some(values) = sections.get("NDIPLOMACY") {
        rules.apply_ndiplomacy_kv(values)?;
    }
    let mut paths = std::fs::read_dir(game_dir.join("common/ideologies"))
        .map(|d| d.flatten().map(|e| e.path()).collect::<Vec<_>>())
        .unwrap_or_default();
    paths.sort();
    for path in paths {
        let Ok(text) = crate::pdx::read_text(&path) else {
            continue;
        };
        let (root, _) = crate::pdx::parse(&text);
        let Some(ideologies) = root.get_block("ideologies") else {
            continue;
        };
        for (index, party) in crate::game_data::PARTIES.iter().enumerate() {
            let Some(block) = ideologies.get_block(party) else {
                continue;
            };
            if let Some(value) = block.get_block("rules").and_then(|b| b.get_str("can_send_volunteers"))
                && let Some(slot) = rules.ideology_allow.get_mut(index)
            {
                *slot = value == "yes";
            }
            if let Some(value) = block.get_block("modifiers").and_then(|b| b.get_f64("send_volunteers_tension"))
                && let Some(slot) = rules.ideology_tension.get_mut(index)
            {
                *slot = value;
            }
        }
    }
    rules.validate()?;
    Ok(rules)
}

/// Score an alliance needs for the AI to want it (see `World::ai_wants_alliance`).
const AI_ALLIANCE_THRESHOLD: f32 = 0.5;
/// What each traded factory adds to the alliance score (at most 0.5 in all).
const TRADE_OPINION_PER_FACTORY: f64 = 0.05;

/// The absolute day a goal of `kind` registered on `day` lapses, from the
/// loaded type table; `Ok(None)` for unknown types and types without an `expire` —
/// neither may invent a deadline. The goal stays usable through
/// `day + expire - 1`, so it is valid for exactly `expire` days counting its
/// acquisition day (the inclusive boundary is an engine convention pending
/// native verification; it can only shift by one day). An unrepresentable
/// deadline is rejected rather than converted into a permanent right.
pub fn wargoal_expire_day(table: &[crate::game_data::WargoalType], kind: &str, day: u32) -> Result<Option<u32>, String> {
    let duration = table.iter().find(|t| t.id == kind).and_then(|t| t.expire_days);
    aoww_diplomacy::wargoals::wargoal_expire_day_for_duration(duration, kind, day)
}

pub use aoww_world::inspection::passage_table;

pub fn has_access(w: &World, beneficiary: u16, granter: u16) -> bool {
    beneficiary == granter
        || crate::sim::world_autonomy::is_ally(w, beneficiary, granter)
        || w.diplomacy.military_access.contains(&(granter, beneficiary))
}

pub use aoww_world::inspection::non_aggression_until;

pub fn can_request(w: &World, from: u16, to: u16, kind: RequestKind) -> bool {
    w.day.checked_add(14).is_some() && diplomatic_request_relation_allowed(w, from, to, kind)
}

fn diplomatic_request_relation_allowed(w: &World, from: u16, to: u16, kind: RequestKind) -> bool {
    if from == to
        || from as usize >= w.st.n_countries
        || to as usize >= w.st.n_countries
        || !w.alive.get(from as usize).copied().unwrap_or(false)
        || !w.alive.get(to as usize).copied().unwrap_or(false)
        || w.diplomacy.pending_diplomacy.iter().any(|r| r.from == from && r.to == to && r.kind == kind)
    {
        return false;
    }
    match kind {
        RequestKind::MilitaryAccess => !w.wars.at_war(from, to) && !crate::diplomacy::has_access(w, from, to),
        RequestKind::NonAggression => !w.wars.at_war(from, to) && crate::diplomacy::non_aggression_until(w, from, to).is_none(),
        RequestKind::FactionInvite => {
            is_faction_leader(w, from)
                && !is_in_faction(w, to)
                && may_join_factions(w, to)
                && !w.wars.at_war(from, to)
                && operative_faction_tension_allowed(w, from, to)
                && faction_reinvite_allowed(w, from, to)
                && faction_join_rules_allowed(w, from, to)
        }
        RequestKind::FactionJoin => {
            !is_in_faction(w, from)
                && may_join_factions(w, from)
                && is_faction_leader(w, to)
                && !w.wars.at_war(from, to)
                && operative_faction_tension_allowed(w, to, from)
                && faction_reinvite_allowed(w, to, from)
                && faction_join_rules_allowed(w, to, from)
        }
        RequestKind::WhitePeace => w.wars.at_war(from, to) && crate::sim::peace::lifecycle::white_peace_deadline(w).is_ok(),
        RequestKind::Attache => crate::sim::attache::can_send_attache(w, CountryId(from), CountryId(to)),
        RequestKind::LendLease => {
            crate::sim::lend_lease::can_lend_lease(w, aoww_types::CountryId(to), aoww_types::CountryId(from)).is_ok()
                && !crate::sim::lend_lease::is_lend_leasing(w, aoww_types::CountryId(to), aoww_types::CountryId(from))
        }
    }
}

pub(crate) fn send_diplomatic_request(w: &mut World, from: u16, to: u16, kind: RequestKind) {
    if !crate::diplomacy::can_request(w, from, to, kind) {
        return;
    }
    let Some(expires) = w.day.checked_add(14) else {
        return;
    };
    let request = DiplomaticRequest { from, to, kind, expires };
    w.diplomacy.pending_diplomacy.push(request);
    if w.session.human_country != Some(to) {
        let accepted = ai_accepts_request(w, request);
        respond_diplomatic_request(w, to, from, kind, accepted);
    }
}

/// Engine rule: an alliance of `inviter` with `joiner` is wanted when its score reaches
/// `AI_ALLIANCE_THRESHOLD`. The score is 1 when the two share an ideology or an enemy and a
/// quarter of that otherwise, times `1 + ai_get_ally_desire_factor / 100` of the inviter and
/// `1 + ai_join_ally_desire_factor / 100` of the joiner (each at least zero). A friendly pair
/// therefore refuses only below -50 percent, an unfriendly one only accepts from +100 percent.
pub(crate) fn ai_wants_alliance(w: &World, inviter: u16, joiner: u16, friendly: bool) -> bool {
    let get = w.countries.country_mods.get(inviter as usize).map_or(0.0, |m| m.ai_get_ally_desire_factor);
    let join = w.countries.country_mods.get(joiner as usize).map_or(0.0, |m| m.ai_join_ally_desire_factor);
    // Trade between the two raises the score; between faction members the `faction_trade_opinion_factor` of both
    // (their mean) scales it.
    let trade = trade_between(w, inviter, joiner);
    let same = if crate::sim::world_autonomy::same_faction(w, inviter, joiner) {
        let m = |c: u16| w.countries.country_mods.get(c as usize).map_or(0.0, |m| m.faction_trade_opinion_factor);
        1.0 + f64::from(m(inviter) + m(joiner)) / 2.0
    } else {
        1.0
    };
    let opinion = aoww_types::cast::f64_to_f32((trade * TRADE_OPINION_PER_FACTORY * same.max(0.0)).min(0.5));
    let score = (if friendly { 1.0 } else { 0.25 } + opinion) * (1.0 + get / 100.0).max(0.0) * (1.0 + join / 100.0).max(0.0);
    score >= AI_ALLIANCE_THRESHOLD
}

/// Factories the two countries trade with each other, both ways.
pub(crate) fn trade_between(w: &World, a: u16, b: u16) -> f64 {
    let one = |buyer: u16, seller: u16| {
        w.commerce
            .trade
            .trades
            .get(buyer as usize)
            .map_or(0.0, |t| t.iter().filter(|x| x.seller == seller).map(|x| f64::from(x.factories.max(0))).sum::<f64>())
    };
    one(a, b) + one(b, a)
}

fn ai_accepts_request(w: &World, request: DiplomaticRequest) -> bool {
    let (a, b) = (request.from, request.to);
    let shared_enemy = w.wars.enemies(a).any(|e| w.wars.at_war(b, e));
    let same_ideology =
        matches!((w.politics.ideology.get(a as usize), w.politics.ideology.get(b as usize)), (Some(ia), Some(ib)) if ia == ib);
    match request.kind {
        RequestKind::MilitaryAccess => same_ideology || shared_enemy,
        RequestKind::NonAggression => same_ideology && !crate::sim::wargoals::has_usable_wargoal(w, CountryId(b), a),
        RequestKind::FactionInvite => {
            operative_faction_pressure_accepts(w, a, b, ai_wants_alliance(w, a, b, same_ideology || shared_enemy))
        }
        RequestKind::FactionJoin => operative_faction_pressure_accepts(w, b, a, ai_wants_alliance(w, b, a, same_ideology || shared_enemy)),
        RequestKind::WhitePeace => {
            w.war.war_log.iter().any(|r| (r.a == a && r.b == b || r.a == b && r.b == a) && w.day.saturating_sub(r.since) >= 180)
        }
        RequestKind::Attache => ai_accepts_attache(w, CountryId(a), CountryId(b)),
        RequestKind::LendLease => ai_accepts_lend_lease_request(w, a, b),
    }
}

pub(crate) fn respond_diplomatic_request(w: &mut World, to: u16, from: u16, kind: RequestKind, accept: bool) {
    let Some(pos) = w.diplomacy.pending_diplomacy.iter().position(|r| r.from == from && r.to == to && r.kind == kind && r.expires > w.day)
    else {
        return;
    };
    if accept && kind == RequestKind::WhitePeace && crate::sim::peace::lifecycle::white_peace_deadline(w).is_err() {
        return;
    }
    w.diplomacy.pending_diplomacy.remove(pos);
    let mut accepted = accept && diplomatic_request_relation_allowed(w, from, to, kind);
    if accepted {
        match kind {
            RequestKind::MilitaryAccess => w.diplomacy.military_access.push((to, from)),
            RequestKind::NonAggression => {
                crate::sim::non_aggression::sign_non_aggression(w, from, to);
            }
            RequestKind::FactionInvite => {
                change_faction_membership(w, to, Some(from));
                note_faction_join(w, to);
            }
            RequestKind::FactionJoin => {
                change_faction_membership(w, from, Some(to));
                note_faction_join(w, from);
            }
            RequestKind::WhitePeace => {
                accepted = crate::sim::peace::lifecycle::make_white_peace(w, from, to).unwrap_or(false);
            }
            RequestKind::Attache => {
                establish_attache(w, CountryId(from), CountryId(to));
            }
            RequestKind::LendLease => {
                let lines = crate::sim::lend_lease_ai::lend_lease_offer(
                    w,
                    CountryId(to),
                    CountryId(from),
                    w.session.human_country != Some(to),
                    true,
                );
                let _ = crate::sim::lend_lease::start_lend_lease(w, CountryId(to), CountryId(from), &lines);
            }
        }
    }
    w.diplomacy.diplomacy_outcomes.push(DiplomaticOutcome { from, to, kind, accepted, day: w.day });
    if w.diplomacy.diplomacy_outcomes.len() > 64 {
        w.diplomacy.diplomacy_outcomes.remove(0);
    }
}

pub(crate) fn tick_diplomacy_requests(w: &mut World) {
    let expired: Vec<_> = w.diplomacy.pending_diplomacy.iter().copied().filter(|r| r.expires <= w.day).collect();
    w.diplomacy.pending_diplomacy.retain(|r| r.expires > w.day);
    for r in expired {
        w.diplomacy.diplomacy_outcomes.push(DiplomaticOutcome { from: r.from, to: r.to, kind: r.kind, accepted: false, day: w.day });
    }
    w.diplomacy.non_aggression.retain(|&(_, _, until, _)| until > w.day);
    w.diplomacy.diplomacy_outcomes.retain(|o| w.day.saturating_sub(o.day) <= 30);
}
