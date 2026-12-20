//! Focus and research progression.
use super::{ResearchEligibility, World};
use crate::script::conditions::trigger_modifier_items;
use crate::script::focus_bypassed;
use crate::script::historical_focus_plan;
use crate::sim::CountryId;
use crate::sim::mio::advance_mio_research_work;
use crate::sim::mio::clear_mio_research_team;
use crate::sim::mio::clear_mio_research_work;
use crate::sim::mio::complete_mio_research;
use crate::sim::research_eligibility::matching_research_bonus;
use crate::sim::research_eligibility::research_base_speed_bonus;
use crate::sim::tech_sharing::tech_sharing_bonus;
use crate::sim::world_country::political_power_daily;

/// Political power in hundredths, shared by daily accrual and cabinet review.
pub(crate) const POLITICAL_POWER_CAP: i32 = 200_000;

/// Whether `owner` may start `focus` now: not done or under way, every
/// prerequisite group has a completed member, no exclusive one completed.
/// Unknown `available` conditions remain selectable by the player;
/// AI selection below requires a known-true result.
pub fn focus_available(w: &World, owner: CountryId, focus: u16) -> bool {
    let Some(tree) = w.focus.tree.get(owner.index()).copied().flatten() else { return false };
    let Some(focuses) = w.st.focus.trees.get(tree).map(|t| &t.focuses) else { return false };
    let Some(done) = w.focus.done.get(owner.index()) else { return false };
    let current = w.focus.current.get(owner.index()).copied().flatten();
    crate::focus::available(focuses, done, current, focus)
        && focuses.get(focus as usize).is_some_and(|f| crate::script::focus_allowed(w, owner.raw(), f))
}

/// Daily: research progression, technology completion, and AI research selection.
pub(super) fn research(w: &mut World) {
    #[cfg(any(test, feature = "test-support"))]
    let _profile = crate::testkit::profile_phase("call.research");
    let current_year = 1936 + aoww_types::cast::to_i32(w.day / 365);
    let st = w.st.clone();
    // One country at a time: a later country's pick sees what earlier ones finished today
    // (technology sharing), so completion and selection must not be split into two passes.
    for c in 0..st.n_countries {
        if !w.alive.get(c).copied().unwrap_or(false) {
            continue;
        }
        let n_slots = w.research.research_slots.get(c).copied().unwrap_or(0) as usize;
        if let Some(slots) = w.research.current_research.get_mut(c) {
            while slots.len() < n_slots {
                slots.push(None);
            }
        }

        // 1. Advance active research
        for slot_idx in 0..n_slots {
            if let Some((tech_idx, progress, total_days)) =
                w.research.current_research.get(c).and_then(|s| s.get(slot_idx)).copied().flatten()
            {
                let progress = advance_mio_research_work(w, CountryId(aoww_types::cast::to_u16(c)), aoww_types::cast::to_u8(slot_idx))
                    .unwrap_or(progress.saturating_add(1));
                if let Some(slot) = w.research.current_research.get_mut(c).and_then(|s| s.get_mut(slot_idx)) {
                    *slot = Some((tech_idx, progress, total_days));
                }
                if progress >= total_days {
                    let completed_tech = tech_idx;
                    if let Some(slot) = w.research.current_research.get_mut(c).and_then(|s| s.get_mut(slot_idx)) {
                        *slot = None;
                    }
                    clear_mio_research_work(w, CountryId(aoww_types::cast::to_u16(c)), aoww_types::cast::to_u8(slot_idx));
                    if let Some(done) = w.research.researched.get_mut(c).and_then(|r| r.get_mut(completed_tech as usize))
                        && !*done
                    {
                        *done = true;
                        crate::sim::research_eligibility::refresh_technology_effects(w, CountryId(aoww_types::cast::to_u16(c)));
                        w.event_queue.events.push(crate::country_ai::Event::Tech {
                            country: aoww_types::cast::to_u16(c),
                            tech: completed_tech,
                            day: w.day,
                        });
                        complete_mio_research(w, CountryId(aoww_types::cast::to_u16(c)), aoww_types::cast::to_u8(slot_idx), completed_tech);
                    } else {
                        clear_mio_research_team(w, CountryId(aoww_types::cast::to_u16(c)), aoww_types::cast::to_u8(slot_idx));
                    }
                }
            }
        }

        // 2. AI picks new research for empty slots
        if !w.research.tech_manual.get(c).copied().unwrap_or(false) {
            for slot_idx in 0..n_slots {
                if w.research.current_research.get(c).and_then(|s| s.get(slot_idx)).copied().flatten().is_none() {
                    let Some(picked) = pick_research(w, c, current_year) else {
                        break;
                    };
                    let speed_bonus = research_base_speed_bonus(w, CountryId(aoww_types::cast::to_u16(c)), picked);
                    let days = st.tech.research_days(picked, current_year, speed_bonus);
                    let days = consume_research_bonus(w, c, picked, days);
                    if let Some(slot) = w.research.current_research.get_mut(c).and_then(|s| s.get_mut(slot_idx)) {
                        *slot = Some((picked, 0, days));
                    }
                }
            }
        }
    }
}

pub(crate) fn focus_ai_weight(w: &World, c: u16, f: &crate::focus::Focus) -> f32 {
    if f.ai_weight <= 0.0 {
        return 0.0;
    }
    ai_will_do_weight(w, c, f.ai_weight, f.ai_will_do.as_ref())
}

/// An `ai_will_do` block's value for the country: the base `factor`, then each `modifier`
/// whose conditions hold multiplies it by its `factor` and adds its `add`.
pub(crate) fn ai_will_do_weight(w: &World, c: u16, base: f32, script: Option<&crate::pdx::Script>) -> f32 {
    let mut weight = base;
    let Some(script) = script else { return weight };
    for item in &script.items {
        if item.key.as_deref().is_some_and(|k| k.eq_ignore_ascii_case("modifier")) {
            let Some(b) = item.value.as_block() else { continue };
            let factor = b.get("factor").and_then(|x| x.as_f64()).unwrap_or(1.0);
            let add = b.get("add").and_then(|x| x.as_f64()).unwrap_or(0.0);
            if trigger_modifier_items(w, &b.items, c) == Some(true) {
                weight *= aoww_types::cast::f64_to_f32(factor);
                weight += aoww_types::cast::f64_to_f32(add);
            }
        }
    }
    weight.max(0.0)
}

pub(crate) fn has_tech(w: &World, c: u16, tech_name: &str) -> bool {
    w.st.tech
        .index(tech_name)
        .and_then(|idx| w.research.researched.get(c as usize).and_then(|r| r.get(idx as usize).copied()))
        .unwrap_or(false)
}

pub(crate) fn complete_focus_by_id(w: &mut World, c: u16, focus_id: &str) {
    let Some(t) = w.focus.tree.get(c as usize).copied().flatten() else { return };
    let (f, len, reward) = {
        let Some(tree) = w.st.focus.trees.get(t) else { return };
        let Some(idx) = tree.focuses.iter().position(|fc| fc.id == focus_id) else { return };
        (idx, tree.focuses.len(), tree.focuses.get(idx).and_then(|fc| fc.reward.clone()))
    };
    let Some(done) = w.focus.done.get_mut(c as usize) else { return };
    done.resize(len, false);
    if !done.get(f).copied().unwrap_or(true) {
        if let Some(slot) = done.get_mut(f) {
            *slot = true;
        }
        if let Some((curr, _)) = w.focus.current.get(c as usize).copied().flatten()
            && curr as usize == f
            && let Some(slot) = w.focus.current.get_mut(c as usize)
        {
            *slot = None;
        }
        if let Some(reward) = &reward {
            crate::script::effect_dispatch::run_effects(w, reward, c);
        }
        w.event_queue.events.push(crate::country_ai::Event::Focus {
            country: c,
            focus: aoww_types::cast::to_u16(f),
            day: w.day,
            id: Some(focus_id.to_owned()),
        });
    }
}

/// Daily: political power (+2, with ideas' modifiers), focus progress and
/// completion, and the AI's next focus.
pub(super) fn focuses(world: &mut World) {
    #[cfg(any(test, feature = "test-support"))]
    let _profile = crate::testkit::profile_phase("call.focuses");
    let st = world.st.clone();
    for c in 0..st.n_countries {
        if !world.alive.get(c).copied().unwrap_or(false) {
            continue;
        }
        let gain = political_power_daily(world, aoww_types::cast::to_u16(c));
        if let Some(pp) = world.politics.political_power.get_mut(c) {
            *pp = pp.saturating_add(aoww_types::cast::f32_to_i32(gain * 100.0)).min(POLITICAL_POWER_CAP);
        }
        let Some(tree) = world.focus.tree.get(c).copied().flatten() else { continue };
        let Some(focuses) = st.focus.trees.get(tree).map(|t| &t.focuses) else { continue };
        if let Some(done) = world.focus.done.get_mut(c)
            && done.len() != focuses.len()
        {
            *done = vec![false; focuses.len()];
        }
        if let Some((f, days)) = world.focus.current.get(c).copied().flatten()
            && let Some(def) = focuses.get(f as usize)
        {
            let capitulated = !def.available_if_capitulated
                && (world.war.peace_capitulated.get(c).copied().unwrap_or(false)
                    || crate::sim::exile::exile_host(world, aoww_types::cast::to_u16(c)).is_some());
            let available = if capitulated {
                Some(false)
            } else {
                def.available.as_ref().map_or(Some(true), |s| crate::script::conditions::trigger(world, s, aoww_types::cast::to_u16(c)))
            };
            let cancel = def
                .cancel
                .as_ref()
                .is_some_and(|s| crate::script::conditions::trigger(world, s, aoww_types::cast::to_u16(c)) == Some(true))
                || (available == Some(false) && !def.continue_if_invalid && def.cancel_if_invalid);
            if cancel {
                if let Some(curr) = world.focus.current.get_mut(c) {
                    *curr = None;
                }
            } else if def.automatic_bypass && focus_bypassed(world, aoww_types::cast::to_u16(c), def) {
                if let Some(curr) = world.focus.current.get_mut(c) {
                    *curr = None;
                }
                if let Some(slot) = world.focus.done.get_mut(c).and_then(|d| d.get_mut(f as usize)) {
                    *slot = true;
                }
                if let Some(effect) = &def.bypass_effect {
                    crate::script::effect_dispatch::run_effects(world, effect, aoww_types::cast::to_u16(c));
                }
            } else if available == Some(true) || def.continue_if_invalid {
                // `continue_if_invalid` keeps progress going whatever `available` answers, an
                // unknown answer included (engine rule): otherwise one unsupported trigger would
                // hold the focus forever.
                let days = days.saturating_add(1);
                if days >= def.days {
                    if let Some(curr) = world.focus.current.get_mut(c) {
                        *curr = None;
                    }
                    if let Some(slot) = world.focus.done.get_mut(c).and_then(|d| d.get_mut(f as usize)) {
                        *slot = true;
                    }
                    world.event_queue.events.push(crate::country_ai::Event::Focus {
                        country: aoww_types::cast::to_u16(c),
                        focus: f,
                        day: world.day,
                        id: Some(def.id.clone()),
                    });
                    if let Some(reward) = &def.reward {
                        crate::script::effect_dispatch::run_effects(world, reward, aoww_types::cast::to_u16(c));
                    }
                } else if let Some(curr) = world.focus.current.get_mut(c) {
                    *curr = Some((f, days));
                }
            }
            // False with both flags disabled, or unknown without continue_if_invalid: preserve progress.
        }
        if world.focus.tree.get(c).copied().flatten() != Some(tree) {
            continue;
        }
        // Automatic bypass applies to the player too; bypass effects are
        // distinct from completion rewards and execute only on the transition.
        if world.focus.current.get(c).copied().flatten().is_none() {
            for (f, focus) in focuses.iter().enumerate() {
                if !world.focus.done.get(c).and_then(|d| d.get(f)).copied().unwrap_or(true)
                    && focus.automatic_bypass
                    && world.focus.done.get(c).is_some_and(|done| crate::focus::available(focuses, done, None, aoww_types::cast::to_u16(f)))
                    && focus_bypassed(world, aoww_types::cast::to_u16(c), focus)
                {
                    if let Some(slot) = world.focus.done.get_mut(c).and_then(|d| d.get_mut(f)) {
                        *slot = true;
                    }
                    if let Some(effect) = &focus.bypass_effect {
                        crate::script::effect_dispatch::run_effects(world, effect, aoww_types::cast::to_u16(c));
                    }
                    if world.focus.tree.get(c).copied().flatten() != Some(tree) {
                        break;
                    }
                }
            }
        }
        if world.focus.tree.get(c).copied().flatten() != Some(tree) {
            continue;
        }
        // Picked and applied before the next country is looked at: a select effect may change
        // another country's tree, focus or conditions.
        if world.focus.current.get(c).copied().flatten().is_none()
            && !world.focus.manual.get(c).copied().unwrap_or(false)
            && let Some(f) = pick_focus(world, c, focuses)
        {
            if let Some(curr) = world.focus.current.get_mut(c) {
                *curr = Some((f, 0));
            }
            if let Some(ti) = world.focus.tree.get(c).copied().flatten() {
                let se = world.st.focus.trees.get(ti).and_then(|t| t.focuses.get(f as usize)).and_then(|focus| focus.select_effect.clone());
                if let Some(se) = se {
                    crate::script::effect_dispatch::run_effects(world, &se, aoww_types::cast::to_u16(c));
                }
            }
        }
    }
}

/// The AI's next focus for `c` from `focuses`, its current tree.
fn pick_focus(world: &World, c: usize, focuses: &[crate::focus::Focus]) -> Option<u16> {
    // Historical strategy plans specify an ordered focus route. Only
    // select an entry when its prerequisites and scripted conditions
    // are true; otherwise try later entries or the regular AI weight.
    let plan = historical_focus_plan(world, aoww_types::cast::to_u16(c));
    if let Some(plan) = plan {
        let eligible: Vec<_> = focuses
            .iter()
            .enumerate()
            .filter(|&(f, focus)| {
                let f_u16 = aoww_types::cast::to_u16(f);
                focus.ai_weight > 0.0
                    && world.focus.done.get(c).is_some_and(|done| crate::focus::available(focuses, done, None, f_u16))
                    && crate::script::focus_allowed(world, aoww_types::cast::to_u16(c), focus)
                    && focus
                        .available
                        .as_ref()
                        .is_none_or(|s| crate::script::conditions::trigger(world, s, aoww_types::cast::to_u16(c)) == Some(true))
            })
            .filter_map(|(f, focus)| {
                let w = focus_ai_weight(world, aoww_types::cast::to_u16(c), focus);
                (w > 0.0).then_some((aoww_types::cast::to_u16(f), w))
            })
            .collect();
        plan.iter()
            .find_map(|id| eligible.iter().find(|&&(f, _)| focuses.get(f as usize).is_some_and(|focus| focus.id == *id)).map(|&(f, _)| f))
            .or_else(|| eligible.into_iter().max_by(|&(fa, wa), &(fb, wb)| wa.total_cmp(&wb).then(fb.cmp(&fa))).map(|(f, _)| f))
    } else {
        let mut best: Option<(u16, f32)> = None;
        for (f_idx, focus) in focuses.iter().enumerate() {
            let f = aoww_types::cast::to_u16(f_idx);
            if focus.ai_weight <= 0.0
                || !world.focus.done.get(c).is_some_and(|done| crate::focus::available(focuses, done, None, f))
                || !crate::script::focus_allowed(world, aoww_types::cast::to_u16(c), focus)
                || !focus
                    .available
                    .as_ref()
                    .is_none_or(|s| crate::script::conditions::trigger(world, s, aoww_types::cast::to_u16(c)) == Some(true))
            {
                continue;
            }
            let w = focus_ai_weight(world, aoww_types::cast::to_u16(c), focus);
            if w > 0.0
                && best.is_none_or(|(fb, wb)| match w.total_cmp(&wb) {
                    std::cmp::Ordering::Greater => true,
                    std::cmp::Ordering::Equal => f < fb,
                    std::cmp::Ordering::Less => false,
                })
            {
                best = Some((f, w));
            }
        }
        best.map(|(f, _)| f)
    }
}

/// Applies the bonuses a research gets when it starts: the first matching limited-use bonus
/// (one use spent) plus technology sharing, which add up. Both stay fixed for this research.
pub(super) fn consume_research_bonus(w: &mut World, c: usize, tech: u16, days: u32) -> u32 {
    let sharing = tech_sharing_bonus(w, aoww_types::cast::to_u16(c), tech);
    let Some((i, _)) = matching_research_bonus(w, c, tech) else {
        return if sharing > 0.0 { crate::sim::research_eligibility::apply_research_bonus_days(days, sharing) } else { days };
    };
    let Some(bonuses) = w.research.research_bonuses.get_mut(c) else {
        return if sharing > 0.0 { crate::sim::research_eligibility::apply_research_bonus_days(days, sharing) } else { days };
    };
    let Some(bonus) = bonuses.get_mut(i) else {
        return if sharing > 0.0 { crate::sim::research_eligibility::apply_research_bonus_days(days, sharing) } else { days };
    };
    let reduced = crate::sim::research_eligibility::apply_research_bonus_days(days, bonus.bonus + sharing);
    bonus.uses -= 1;
    if bonus.uses == 0 {
        bonuses.remove(i);
    }
    reduced
}

/// What the country's active `ai_strategy` plans say about research: percentage weights per
/// technology and the technologies to research first.
fn research_preferences(w: &World, c: usize) -> (Vec<(&str, i32)>, Vec<&str>) {
    let owner = aoww_types::cast::to_u16(c);
    let holds = |s: &Option<crate::pdx::Script>| s.as_ref().is_none_or(|s| crate::script::conditions::trigger(w, s, owner) == Some(true));
    let (mut weights, mut forced) = (Vec::new(), Vec::new());
    for plan in &w.st.game_rules.research_strategies {
        if !holds(&plan.allowed) || !holds(&plan.enable) {
            continue;
        }
        weights.extend(plan.weights.iter().map(|(id, v)| (id.as_str(), *v)));
        forced.extend(plan.forced.iter().map(String::as_str));
    }
    (weights, forced)
}

const PARATROOPER_TECH: &str = "paratroopers";

/// The first year the AI of a country with no plan of its own for it takes the paratrooper technology,
/// once at war (the year the great powers raised their first parachute units in earnest).
const PARATROOPER_RESEARCH_YEAR: i32 = 1940;

/// Engine rule (docs/ai.md#air-transport): the paratrooper technology comes first for a country
/// whose active `ai_strategy` plans weight it by 100% or more (Germany's, from mid-1937, so the
/// battalions stand before it attacks), and for any country at war from [`PARATROOPER_RESEARCH_YEAR`].
fn paratrooper_wanted(w: &World, c: usize, current_year: i32, weights: &[(&str, i32)]) -> bool {
    let percent: i32 = weights.iter().filter(|(id, _)| *id == PARATROOPER_TECH).map(|(_, v)| *v).sum();
    percent >= 100 || (current_year >= PARATROOPER_RESEARCH_YEAR && w.wars.any(aoww_types::cast::to_u16(c)))
}

/// A country's own output of a resource from which one excavation level (+10%) adds a unit.
const RESOURCE_RESEARCH_MIN_OUTPUT: i32 = 10;

/// The technology a short resource asks for. Engine rule (docs/ai.md#resource-research): when the
/// last settlement left the country short of a resource it mines at least
/// [`RESOURCE_RESEARCH_MIN_OUTPUT`] of, the first researchable technology (load order) that raises
/// that output and is not ahead of its year, unless one of that kind is already under research.
fn resource_research(w: &World, c: usize, current_year: i32) -> Option<u16> {
    let trade = &w.commerce.trade;
    let (short, output) = (trade.res_shortage.get(c)?, trade.res_production.get(c)?);
    let wanted: Vec<usize> = short
        .iter()
        .zip(output)
        .enumerate()
        .filter(|&(_, (&lack, &made))| lack > 0.0 && made >= RESOURCE_RESEARCH_MIN_OUTPUT)
        .map(|(r, _)| r)
        .collect();
    // One refinery level already gains a unit of rubber from a refining technology.
    let refining = short.get(crate::sim::res::RUBBER).is_some_and(|&lack| lack > 0.0)
        && w.state_owner.iter().zip(&w.buildings.state_refinery).any(|(o, &n)| o.index() == c && n > 0);
    if wanted.is_empty() && !refining {
        return None;
    }
    let techs = &w.st.tech.techs;
    let raises =
        |m: &crate::modifiers::CountryMods, r: usize| m.local_resources_factor > 0.0 || m.resource_factor.get(r).is_some_and(|&v| v > 0.0);
    let under_research = w.research.current_research.get(c).map_or(&[][..], Vec::as_slice);
    if under_research.iter().flatten().any(|&(tech, _, _)| {
        techs.get(tech as usize).is_some_and(|t| t.refinery_rubber > 0 || (0..crate::sim::res::N).any(|r| raises(&t.country_modifiers, r)))
    }) {
        return None;
    }
    let owner = CountryId(aoww_types::cast::to_u16(c));
    techs.iter().enumerate().find_map(|(idx, t)| {
        let idx = aoww_types::cast::to_u16(idx);
        (t.start_year <= current_year
            && (wanted.iter().any(|&r| raises(&t.country_modifiers, r)) || (refining && t.refinery_rubber > 0))
            && crate::sim::research_eligibility::research_eligibility(w, owner, idx) == ResearchEligibility::Allowed)
            .then_some(idx)
    })
}

/// Engine rule (docs/ai.md#ai-inventory): a technology's score is its `ai_will_do`, times
/// `1 + the plans' research_weight_factor / 100`, divided by `1 + RESEARCH_AHEAD_OF_TIME_FACTOR`
/// per year before its date (at most MAX_AHEAD_RESEARCH_PENALTY years are considered),
/// times `1 + RESEARCH_YEARS_BEHIND_FACTOR` per year after it, times `1 + RESEARCH_LENGTH_FACTOR
/// x BASE_DAYS / (BASE_DAYS + days)` (shorter research scores higher) and `1 + RESEARCH_BONUS_FACTOR`
/// x its speed bonus. A `research_tech` plan entry is taken first. Among the scores within
/// RESEARCH_WEIGHT_TRUNCATION_THRESHOLD of the best, the pick is fixed by the country and the day.
pub(super) fn pick_research(w: &World, c: usize, current_year: i32) -> Option<u16> {
    let st = &*w.st;
    let d = &st.defines;
    let owner = CountryId(aoww_types::cast::to_u16(c));
    let current_research = w.research.current_research.get(c).map_or(&[][..], Vec::as_slice);
    let (weights, forced) = research_preferences(w, c);
    let mut candidates: Vec<(u16, f32)> = Vec::new();
    let mut forced_pick: Option<u16> = None;
    let mut paratrooper_pick: Option<u16> = None;
    for (idx, t) in st.tech.techs.iter().enumerate() {
        let ahead = (t.start_year - current_year).max(0) as f32;
        if ahead > d.ai_research_max_ahead {
            continue;
        }
        let u_idx = aoww_types::cast::to_u16(idx);
        if current_research.iter().flatten().any(|&(tech, _, _)| tech == u_idx) {
            continue;
        }
        if crate::sim::research_eligibility::research_eligibility(w, owner, u_idx) != ResearchEligibility::Allowed {
            continue;
        }
        if forced_pick.is_none() && forced.iter().any(|f| *f == t.id) {
            forced_pick = Some(u_idx);
        }
        if t.id == PARATROOPER_TECH && paratrooper_wanted(w, c, current_year, &weights) {
            paratrooper_pick = Some(u_idx);
        }
        // A plan's zero weight is not a ban; the floor keeps every researchable technology in play.
        let mut score = ai_will_do_weight(w, owner.raw(), t.ai_weight, t.ai_will_do.as_ref()).max(0.1);
        let percent: i32 = weights.iter().filter(|(id, _)| *id == t.id).map(|(_, v)| *v).sum();
        score *= (1.0 + percent as f32 / 100.0).max(0.0);
        score /= 1.0 + d.ai_research_ahead_factor * ahead;
        score *= 1.0 + d.ai_research_years_behind_factor * (current_year - t.start_year).max(0) as f32;
        let bonus = research_base_speed_bonus(w, owner, u_idx);
        let days = st.tech.research_days(u_idx, current_year, bonus) as f32;
        score *= 1.0 + d.ai_research_length_factor * d.ai_research_base_days / (d.ai_research_base_days + days);
        score *= 1.0 + d.ai_research_bonus_factor * bonus.max(0.0);
        candidates.push((u_idx, score));
    }
    if let Some(pick) = forced_pick.or(paratrooper_pick).or_else(|| resource_research(w, c, current_year)) {
        return Some(pick);
    }
    let best = candidates.iter().map(|&(_, s)| s).fold(0.0f32, f32::max);
    let cut = best * d.ai_research_truncation;
    let top: Vec<u16> = candidates.iter().filter(|&&(_, s)| s >= cut).map(|&(i, _)| i).collect();
    if top.is_empty() {
        return None;
    }
    // A fixed, reproducible choice among the near-best, per (country, day).
    top.get(aoww_types::rng::index(aoww_types::rng::Stream::AiResearch, &[c as u64, u64::from(w.day)], top.len())).copied()
}
