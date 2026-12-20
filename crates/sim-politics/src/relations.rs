//! Diplomatic relations beyond scripted opinion modifiers (v141): the improve-relations action,
//! the remembered value of lend-lease received, and AI answers to production license requests.
//! The opinion total that uses them is `diplomatic_opinion_milli`. See docs/country.md#relations.
use crate::{Bin, PoliticsHost, World};
use aoww_types::CountryId;

/// Opinion an improve-relations action adds per month before modifiers. The game keeps this
/// number in its executable; the engine uses the `improve_relation` definition's monthly decay
/// (3) so a boost and its fading are symmetrical (an engine estimate).
const RELATION_GAIN_PER_MONTH: f64 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelationsError {
    /// Same country, a dead country or an out-of-range index.
    Invalid,
    /// The two countries are at war.
    AtWar,
    /// The action is already running.
    Already,
    /// Not enough political power to start.
    NoPoliticalPower,
}

/// Whether `actor` is improving `target`'s opinion of it.
pub fn is_improving_relations(w: &World, actor: u16, target: u16) -> bool {
    w.diplomacy.relation_boosts.binary_search(&(actor, target)).is_ok()
}

/// `actor` starts improving `target`'s opinion of it: `NDiplomacy.BASE_IMPROVE_RELATION_COST`
/// political power now, then a daily upkeep (`improve_relations_daily_cost`).
pub fn can_start_improving_relations(w: &World, actor: u16, target: u16) -> Result<(), RelationsError> {
    let n = w.st.n_countries;
    if actor == target
        || actor as usize >= n
        || target as usize >= n
        || w.alive.get(actor as usize) != Some(&true)
        || w.alive.get(target as usize) != Some(&true)
    {
        return Err(RelationsError::Invalid);
    }
    if w.wars.at_war(actor, target) {
        return Err(RelationsError::AtWar);
    }
    let Err(_) = w.diplomacy.relation_boosts.binary_search(&(actor, target)) else {
        return Err(RelationsError::Already);
    };
    let cost = aoww_types::cast::f64_to_i32((f64::from(w.st.defines.improve_relation_cost) * 100.0).round());
    if w.politics.political_power.get(actor as usize).copied().unwrap_or(0) < cost {
        return Err(RelationsError::NoPoliticalPower);
    }
    Ok(())
}

/// Daily political power (hundredths) the action costs: `BASE_IMPROVE_RELATION_SAME_IDEOLOGY_
/// GROUP_MAINTAIN_COST` (0.2) or `_DIFFERENT_IDEOLOGY_GROUP_` (0.4), × (1 +
/// `improve_relations_maintain_cost_factor`).
pub fn improve_relations_daily_cost(w: &World, actor: u16, target: u16) -> i32 {
    let d = &w.st.defines;
    let base = if matches!(
        (w.politics.ideology.get(actor as usize), w.politics.ideology.get(target as usize)),
        (Some(a), Some(b)) if a == b
    ) {
        d.improve_relation_same_cost
    } else {
        d.improve_relation_diff_cost
    };
    let mod_cost = w.countries.country_mods.get(actor as usize).map_or(0.0, |m| f64::from(m.improve_relations_cost));
    let factor = (1.0 + mod_cost).max(0.0);
    aoww_types::cast::f64_to_i32((f64::from(base) * factor * 100.0).round())
}

pub fn start_improving_relations(w: &mut World, actor: u16, target: u16) -> Result<(), RelationsError> {
    can_start_improving_relations(w, actor, target)?;
    let Err(at) = w.diplomacy.relation_boosts.binary_search(&(actor, target)) else {
        return Err(RelationsError::Already);
    };
    let cost = aoww_types::cast::f64_to_i32((f64::from(w.st.defines.improve_relation_cost) * 100.0).round());
    if let Some(pp) = w.politics.political_power.get_mut(actor as usize) {
        *pp -= cost;
    }
    w.diplomacy.relation_boosts.insert(at, (actor, target));
    Ok(())
}

/// Stops the action; the opinion it built fades by the `improve_relation` decay.
pub fn stop_improving_relations(w: &mut World, actor: u16, target: u16) -> bool {
    match w.diplomacy.relation_boosts.binary_search(&(actor, target)) {
        Ok(i) => {
            w.diplomacy.relation_boosts.remove(i);
            true
        }
        Err(_) => false,
    }
}

/// Opinion (thousandths) `actor`'s action adds each month: the engine's base gain plus
/// `opinion_gain_monthly` (and `_same_ideology` when they share an ideology), × (1 +
/// `opinion_gain_monthly_factor` (and `_same_ideology_factor`)).
pub fn relation_gain_milli(w: &World, actor: u16, target: u16) -> i64 {
    let Some(m) = w.countries.country_mods.get(actor as usize) else {
        return 0;
    };
    let same = matches!(
        (w.politics.ideology.get(actor as usize), w.politics.ideology.get(target as usize)),
        (Some(a), Some(b)) if a == b
    );
    let flat =
        RELATION_GAIN_PER_MONTH + m.opinion_gain_monthly as f64 + if same { m.opinion_gain_monthly_same_ideology as f64 } else { 0.0 };
    let factor = 1.0 + m.opinion_gain_monthly_factor as f64 + if same { m.opinion_gain_monthly_same_ideology_factor as f64 } else { 0.0 };
    aoww_types::cast::f64_to_i64((flat * factor.max(0.0) * 1000.0).round().max(0.0))
}

/// Opinion (thousandths) `from` holds of `to` from the relations kept here: what `to`'s
/// improve-relations built, and `MAX_OPINION_FOR_LEASED_IC` × remembered IC ÷
/// `MAX_REMEMBERED_LEASED_IC` for lend-lease `to` delivered.
pub fn relations_opinion_milli(w: &World, from: u16, to: u16) -> i64 {
    let d = &w.st.defines;
    let improved = w
        .diplomacy
        .improved_opinion
        .binary_search_by_key(&(from, to), |e| (e.0, e.1))
        .ok()
        .and_then(|i| w.diplomacy.improved_opinion.get(i))
        .map_or(0, |e| e.2);
    let leased = match w.commerce.equipment_market.leased_ic.binary_search_by_key(&(from, to), |e| (e.0, e.1)) {
        Ok(i) if d.leased_ic_max > 0.0 => {
            let max = aoww_types::cast::f32_to_i64(d.leased_ic_max) * 1000;
            let amt = w.commerce.equipment_market.leased_ic.get(i).map_or(0, |e| e.2);
            (aoww_types::cast::f32_to_i64(d.leased_ic_opinion) * 1000).saturating_mul(amt.min(max)) / max
        }
        _ => 0,
    };
    improved + leased
}

/// The `improve_relation` definition's cap and monthly decay, in thousandths.
fn improve_relation_limits(w: &World) -> (i64, i64) {
    let extra = w.st.opinion_extra.get("improve_relation");
    let cap = extra.and_then(|e| e.max_trust).unwrap_or(w.st.defines.opinion_max) as i64 * 1000;
    let decay = extra.map_or(3000, |e| e.decay_milli as i64);
    (cap, decay)
}

/// `receiver` remembers `ic` of equipment lend-leased by `sender`, up to
/// `NDiplomacy.MAX_REMEMBERED_LEASED_IC`.
pub fn remember_leased_ic(w: &mut World, sender: CountryId, receiver: CountryId, ic: f64) {
    let max = aoww_types::cast::f32_to_i64(w.st.defines.leased_ic_max) * 1000;
    let add = (ic * 1000.0).round();
    if add.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) || max <= 0 {
        return;
    }
    let add = aoww_types::cast::f64_to_i64(add.min(max as f64));
    let (market, _) = crate::world_view::split_leased_ic(w);
    match market.leased_ic.binary_search_by_key(&(receiver, sender), |e| (CountryId(e.0), CountryId(e.1))) {
        Ok(i) => {
            if let Some(entry) = market.leased_ic.get_mut(i) {
                entry.2 = (entry.2 + add).min(max);
            }
        }
        Err(i) => market.leased_ic.insert(i, (receiver.raw(), sender.raw(), add)),
    }
}

/// Daily: running actions end when the two countries are at war or one is gone, and charge
/// their upkeep (an action the actor cannot pay for ends). Every 30 days an action adds its
/// gain up to the `improve_relation` cap, opinion no longer boosted fades by its decay, and
/// remembered lend-lease fades by `MONTHLY_LEASED_IC_DECAY`.
pub fn tick_relations(w: &mut World) {
    let boosts = std::mem::take(&mut w.diplomacy.relation_boosts);
    let mut kept = Vec::with_capacity(boosts.len());
    for (actor, target) in boosts {
        if w.alive.get(actor as usize) != Some(&true) || w.alive.get(target as usize) != Some(&true) || w.wars.at_war(actor, target) {
            continue;
        }
        let cost = improve_relations_daily_cost(w, actor, target);
        let Some(pp) = w.politics.political_power.get_mut(actor as usize) else {
            continue;
        };
        if *pp < cost {
            continue;
        }
        *pp -= cost;
        kept.push((actor, target));
    }
    w.diplomacy.relation_boosts = kept;
    if !w.day.is_multiple_of(30) {
        return;
    }
    let (cap, decay) = improve_relation_limits(w);
    for &(actor, target) in &w.diplomacy.relation_boosts.clone() {
        let gain = relation_gain_milli(w, actor, target);
        match w.diplomacy.improved_opinion.binary_search_by_key(&(target, actor), |e| (e.0, e.1)) {
            Ok(i) => {
                if let Some(entry) = w.diplomacy.improved_opinion.get_mut(i) {
                    entry.2 = (entry.2 + gain).min(cap);
                }
            }
            Err(i) if gain > 0 => w.diplomacy.improved_opinion.insert(i, (target, actor, gain.min(cap))),
            Err(_) => {}
        }
    }
    let boosts = &w.diplomacy.relation_boosts;
    for e in &mut w.diplomacy.improved_opinion {
        if boosts.binary_search(&(e.1, e.0)).is_err() {
            e.2 = (e.2 - decay).max(0);
        }
    }
    w.diplomacy.improved_opinion.retain(|e| e.2 > 0);
    let (market, st) = crate::world_view::split_leased_ic(w);
    let fade = aoww_types::cast::f32_to_i64(st.defines.leased_ic_decay) * 1000;
    for e in market.leased_ic.iter_mut() {
        e.2 = (e.2 - fade).max(0);
    }
    market.leased_ic.retain(|e| e.2 > 0);
}

/// A removed country leaves no relations behind.
pub fn reset_relations_of(w: &mut World, c: u16) {
    w.diplomacy.relation_boosts.retain(|&(a, b)| a != c && b != c);
    w.diplomacy.relation_modifiers.retain(|(a, b, _)| *a != c && *b != c);
    w.diplomacy.improved_opinion.retain(|e| e.0 != c && e.1 != c);
    crate::world_view::split_leased_ic(w).0.leased_ic.retain(|e| e.0 != c && e.1 != c);
}

/// Daily: AI licensors answer the license requests made to them the day before or earlier,
/// by the engine acceptance score (docs/equipment.md#licence-acceptance-rule). A model request
/// whose source can no longer be frozen (for example a sub-licence) is refused without a score.
/// Scripted requests are left to their scripts.
pub fn tick_license_replies(w: &mut World, host: &dyn PoliticsHost) {
    let due: Vec<(u64, u16, u16, Option<String>)> = w
        .commerce
        .equipment_market
        .production_licensing
        .requests
        .iter()
        .filter(|r| !r.scripted && r.day < w.day && w.session.human_country != Some(r.seller))
        .map(|r| {
            let equipment = r.source.as_ref().and_then(|s| host.freeze_license_source_equipment(w, CountryId(r.seller), s));
            (r.id, r.seller, r.buyer, equipment)
        })
        .collect();
    for (id, seller, buyer, equipment) in due {
        let named =
            w.commerce.equipment_market.production_licensing.requests.iter().find(|r| r.id == id).is_some_and(|r| r.source.is_some());
        let accept =
            (!named || equipment.is_some()) && host.ai_accepts_licence(w, CountryId(seller), CountryId(buyer), equipment.as_deref());
        let answered = if named {
            host.reply_named_production_license(w, CountryId(seller), id, accept).is_ok()
        } else {
            host.reply_license_access(w, CountryId(seller), id, accept).is_ok()
        };
        if !answered {
            // A request that can no longer be honoured is turned down.
            let _ = if named {
                host.reply_named_production_license(w, CountryId(seller), id, false)
            } else {
                host.reply_license_access(w, CountryId(seller), id, false)
            };
        }
    }
}

pub fn state_relations(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.diplomacy.relation_boosts);
    b.vec(&mut w.diplomacy.improved_opinion);
    b.vec(crate::world_view::split_leased_ic(w).0.leased_ic);
    let n = aoww_types::cast::to_u16(w.st.n_countries);
    let pair = |a: u16, c: u16| a != c && a < n && c < n;
    if w.diplomacy.relation_boosts.windows(2).any(|p| matches!(p, [a, b] if a >= b))
        || w.diplomacy.relation_boosts.iter().any(|&(a, c)| !pair(a, c))
        || w.diplomacy.improved_opinion.windows(2).any(|p| matches!(p, [a, b] if (a.0, a.1) >= (b.0, b.1)))
        || w.diplomacy.improved_opinion.iter().any(|e| !pair(e.0, e.1) || e.2 <= 0)
        || w.commerce.equipment_market.leased_ic.windows(2).any(|p| matches!(p, [a, b] if (a.0, a.1) >= (b.0, b.1)))
        || w.commerce.equipment_market.leased_ic.iter().any(|e| !pair(e.0, e.1) || e.2 <= 0)
    {
        b.fail("invalid diplomatic relations");
    }
}
