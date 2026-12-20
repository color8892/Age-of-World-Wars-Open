//! Strategic appointments use the live role book, the player's admission
//! checks and the same payment path. Only recruited characters are considered.

use crate::characters::CharacterData;
use crate::modifiers::CountryMods;
use crate::sim::advisor_traits::{held_advisor_role, ordered_advisor_traits};
use crate::sim::world_country::{advisor_cost, advisor_error, set_advisor};
use crate::sim::{CountryId, World};
use std::cmp::Reverse;

fn benefit(w: &World, owner: CountryId, character: &str, role: u32, value_recovery: bool) -> Option<i32> {
    let mut mods = CountryMods::default();
    for name in ordered_advisor_traits(w, character, role).ok()? {
        for (key, value) in w.st.leader_traits.get(name)? {
            mods.add(key, *value);
        }
    }
    // Engine rule: value industrial growth and research in peace, readiness
    // in war. Count stability/support only up to their remaining headroom.
    let c = owner.index();
    let at_war = w.wars.any(owner.raw());
    let headroom = |level: i32| (1000 - level.clamp(0, 1000)) as f32 / 1000.0;
    let stability = mods.stability.min(headroom(crate::sim::world_country::stability_eff(w, owner.raw())));
    let support = mods.war_support.min(headroom(crate::sim::world_country::war_support_eff(w, owner.raw())));
    let growth = mods.research_speed + mods.construction_speed - mods.consumer_goods_factor;
    let recovery = if value_recovery { mods.army_morale + mods.army_org_regain } else { 0.0 };
    let readiness = mods.army_attack + mods.army_defence + mods.army_experience_daily + mods.army_experience_factor + recovery;
    let industry = mods.factory_output + mods.production_efficiency_gain;
    let relief = if w.commerce.trade.res_shortage.get(c).is_some_and(|row| row.iter().any(|&v| v > 0.0)) {
        -mods.production_lack_of_resource_penalty
    } else {
        0.0
    };
    let value = stability + support + industry + relief + growth + readiness + if at_war { readiness } else { growth };
    (value.is_finite() && value > 0.0).then(|| aoww_types::cast::f32_to_i32((value * 10_000.0).round()))
}

pub(crate) fn fill_advisor_vacancy(w: &mut World, owner: CountryId, budget: i32) {
    let c = owner.index();
    if w.alive.get(c) != Some(&true)
        || w.session.human_country == Some(owner.raw())
        || w.focus.manual.get(c) == Some(&true)
        || w.countries.country_mods.get(c).is_none_or(|m| m.disabled_ideas > 0.0)
    {
        return;
    }
    let Some(recruited) = w.people.characters.get(c) else { return };
    let catalog = &w.people.character_data;
    let mut occupied = Vec::new();
    for token in w.politics.ideas.get(c).into_iter().flatten() {
        match held_advisor_role(w, owner, token) {
            Ok(Some((ch, role))) => {
                let Some(a) = catalog.characters.get(ch as usize).and_then(|ch| ch.advisors.get(role as usize)) else { return };
                occupied.push(a.slot.as_str());
            }
            Ok(None) => {}
            Err(_) => return,
        }
    }
    // At the accrual cap, consider organization recovery for an existing
    // army. An empty roster does not justify paying for that benefit.
    let value_recovery = w.politics.political_power.get(c).is_some_and(|&pp| pp >= crate::sim::world_technology::POLITICAL_POWER_CAP)
        && w.divisions.iter().any(|d| d.owner == owner && d.strength > 0);
    let mut best = None;
    for id in recruited {
        let Some(&ch) = catalog.by_id.get(id) else { continue };
        let Some(person) = catalog.characters.get(ch as usize) else { continue };
        for (role, a) in person.advisors.iter().enumerate() {
            let role = aoww_types::cast::to_u32(role);
            let seat = aoww_types::cast::to_u32(occupied.iter().filter(|&&slot| slot == a.slot.as_str()).count());
            if seat >= CharacterData::seat_count(&a.slot) || !w.st.idea_data.ideas.contains_key(&a.token) || a.cost < 0 {
                continue;
            }
            let Ok(at) = w.people.advisor_role_traits.binary_search_by(|row| row.key().cmp(&(id.as_str(), role))) else { continue };
            if w.people.advisor_role_traits.get(at).is_none_or(|row| row.appointed_owner.is_some()) {
                continue;
            }
            let Some(cost) = advisor_cost(w, owner, a).checked_mul(100) else { continue };
            if cost > budget || a.cost.checked_mul(100).is_none() {
                continue;
            }
            let Some(score) = benefit(w, owner, id, role, value_recovery) else { continue };
            let key = (score, Reverse((cost, ch, role, seat)));
            if score > 0 && best.is_none_or(|previous| key > previous) && advisor_error(w, owner, ch, role, seat).is_none() {
                best = Some(key);
            }
        }
    }
    if let Some((_, Reverse((_, ch, role, seat)))) = best {
        set_advisor(w, owner, ch, role, seat);
    } else if w.politics.political_power.get(c) == Some(&crate::sim::world_technology::POLITICAL_POWER_CAP)
        && let Some(decision) = surplus_decision(w, owner, budget)
    {
        crate::sim::world_decisions::take_decision(w, owner, decision);
    }
}

// At the weekly review spend at most once, after mobilization and cabinet
// appointments. Only evaluate ordinary choices with a proven immediate gain.
pub(super) fn surplus_decision(w: &World, owner: CountryId, budget: i32) -> Option<u16> {
    use crate::sim::{decision_lifecycle::decision_numbers, world_decisions::decision_state};
    use aoww_world::types::decision_state::READY;
    let mut best = None;
    for (index, def) in w.st.decision_data.decisions.iter().enumerate() {
        let Some(weight) = def.ai_will_do.as_ref() else { continue };
        if def.custom_cost_trigger.is_some()
            || def.cancel_effect.is_some()
            || def.remove_effect.is_some()
            || def.modifier.is_some()
            || !def.targeted_modifiers.is_empty()
        {
            continue;
        }
        let Some(effect) = def.complete_effect.as_ref() else { continue };
        let Some(score) = decision_score(w, owner, weight, effect) else { continue };
        let Ok(id) = u16::try_from(index) else { continue };
        let Some((cost, 0, _)) = decision_numbers(w, owner, id) else { continue };
        if cost <= 0 || cost.checked_mul(100).is_none_or(|price| price > budget) {
            continue;
        }
        let rank = (score, Reverse((cost, def.id.as_str(), id)));
        if best.is_none_or(|old| rank > old) && decision_state(w, owner, id) == Some((READY, 0)) {
            best = Some(rank);
        }
    }
    best.map(|(_, Reverse((_, _, id)))| id)
}

fn decision_score(w: &World, owner: CountryId, weight: &crate::pdx::Script, effect: &crate::pdx::Script) -> Option<f64> {
    let c = owner.index();
    let mut useful = false;
    for item in &effect.items {
        if item.op != crate::pdx::Op::Eq {
            return None;
        }
        let amount = item.value.as_f64()?;
        if !amount.is_finite() || amount < 0.0 {
            return None;
        }
        useful |= match item.key.as_deref()? {
            "add_stability" => {
                amount >= 0.001 && *w.politics.stability.get(c)? < 1000 && crate::sim::world_country::stability_eff(w, owner.raw()) < 1000
            }
            "add_war_support" => {
                amount >= 0.001
                    && *w.politics.war_support.get(c)? < 1000
                    && crate::sim::world_country::war_support_eff(w, owner.raw()) < 1000
            }
            "add_manpower" => amount >= 1.0 && *w.pools.manpower.get(c)? < 250_000,
            _ => return None,
        };
    }
    if !useful {
        return None;
    }
    let mut score = weight.get("factor")?.as_f64()?;
    let mut seen = false;
    for item in &weight.items {
        if item.op != crate::pdx::Op::Eq {
            return None;
        }
        match item.key.as_deref()? {
            "factor" if !seen => seen = true,
            "modifier" => {
                let b = item.value.as_block()?;
                if crate::script::conditions::trigger_modifier_items(w, &b.items, owner.raw())? {
                    if let Some(factor) = b.get("factor") {
                        score *= factor.as_f64()?;
                    }
                    if let Some(add) = b.get("add") {
                        score += add.as_f64()?;
                    }
                }
            }
            _ => return None,
        }
    }
    (score.is_finite() && score > 0.0).then_some(score)
}
