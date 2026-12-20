use crate::country_ai::land_neighbours;
use crate::sim::CountryId;
use crate::sim::advisor_traits::advisor_trait_changes;
use crate::sim::advisor_traits::held_advisor_role;
use crate::sim::intel_visibility::country_intel_modifier;
use crate::sim::targeted_runtime_state::selected_targeted_instances;
use crate::sim::{Static, World};

/// Monthly push (share of the popularity) of one neighbour, one faction leader, one major power
/// and the overlord toward their ruling ideology, and the most a country can be pushed in a month.
pub(crate) const DRIFT_NEIGHBOUR: f64 = 0.0005;
pub(crate) const DRIFT_FACTION: f64 = 0.002;
pub(crate) const DRIFT_MAJOR: f64 = 0.0002;
pub(crate) const DRIFT_MASTER: f64 = 0.004;
pub(crate) const DRIFT_MONTH_CAP: f64 = 0.02;

/// One unit of weekly bombing damage is this many hit points, one unit of convoy loss this many convoys; at most
/// five units count (`weekly_bombing_war_support`, `weekly_convoys_war_support`).
pub(crate) const WEEKLY_BOMBING_HP_PER_UNIT: f64 = 500.0;
pub(crate) const WEEKLY_CONVOYS_PER_UNIT: f64 = 10.0;

pub(super) struct WeeklyManpowerTechCache {
    st: std::sync::Weak<Static>,
    /// `(tech_index, live_has)` for every tech that can affect `weekly_manpower`.
    pub(super) techs: Vec<(usize, bool)>,
}

impl WeeklyManpowerTechCache {
    fn build(st: &std::sync::Arc<Static>) -> Self {
        const KEY: &str = "weekly_manpower";
        let techs = st
            .tech
            .techs
            .iter()
            .enumerate()
            .filter_map(|(i, tech)| {
                let live_has = st.intel_data.visibility.technology_modifiers.get(&tech.id).is_some_and(|m| m.contains_key(KEY));
                if live_has || tech.country_modifiers.weekly_manpower != 0.0 || tech.ideology_acceptance.get(KEY).is_some() {
                    Some((i, live_has))
                } else {
                    None
                }
            })
            .collect();
        Self { st: std::sync::Arc::downgrade(st), techs }
    }
}

thread_local! {
    static WEEKLY_MANPOWER_TECH_CACHE: std::cell::RefCell<Option<std::rc::Rc<WeeklyManpowerTechCache>>> =
        const { std::cell::RefCell::new(None) };
}

pub(super) fn weekly_manpower_tech_cache(st: &std::sync::Arc<Static>) -> std::rc::Rc<WeeklyManpowerTechCache> {
    if crate::cache_mode::bypassed() {
        return std::rc::Rc::new(WeeklyManpowerTechCache::build(st));
    }
    WEEKLY_MANPOWER_TECH_CACHE.with(|cell| {
        let mut slot = cell.borrow_mut();
        if let Some(cached) = slot.as_ref()
            && cached.st.strong_count() > 0
            && std::ptr::eq(cached.st.as_ptr(), std::sync::Arc::as_ptr(st))
        {
            return std::rc::Rc::clone(cached);
        }
        let built = std::rc::Rc::new(WeeklyManpowerTechCache::build(st));
        *slot = Some(std::rc::Rc::clone(&built));
        built
    })
}

#[cfg(feature = "test-support")]
pub(crate) use aoww_sim_economy::state_ticks::POPULATION_GROWTH_PER_MONTH;
pub(crate) use aoww_sim_economy::state_ticks::tick_free_repair;
pub(crate) use aoww_world::state_population;

pub(crate) fn tick_monthly_population(w: &mut World) {
    if crate::sim::world_day::date(w).2 == 1 {
        aoww_sim_economy::state_ticks::grow_population(w);
    }
}

/// Engine rule: quantize the signed weekly total to micro-people, then use
/// calendar floor differences. Constant seven-day input sums exactly; day
/// and the existing free manpower remainder are the whole saved state.
/// The generic live country source walker is reused exactly once, without
/// adding the derived CountryMods cache. Retained selected-key metadata
/// distinguishes a missing parsed value from a genuinely absent source.
pub(crate) fn live_weekly_manpower(w: &World, owner: CountryId) -> Result<f64, String> {
    const KEY: &str = "weekly_manpower";
    let c = owner.index();
    let tag = w.st.tags.get(c).map(String::as_str).unwrap_or("");
    let fail = |source: &str| format!("{tag} weekly_manpower unresolved source: {source}");
    let mut extra = 0.0;
    let retained = |raw: &crate::modifiers::FixedModifiers, represented: bool, source: &str| -> Result<f64, String> {
        match raw.get(KEY) {
            None => Ok(0.0),
            Some(Some(_)) if represented => Ok(0.0),
            Some(Some(value)) => Ok(value as f64 / 100_000.0),
            Some(None) => Err(fail(source)),
        }
    };
    let shape = |block: &crate::pdx::Script, source: &str| -> Result<(), String> {
        for item in block.items.iter().filter(|i| i.key.as_deref() == Some(KEY)) {
            if !matches!(item.op, crate::pdx::Op::Eq | crate::pdx::Op::None) {
                return Err(fail(source));
            }
        }
        Ok(())
    };
    for id in w.politics.ideas.get(c).into_iter().flatten() {
        let idea = w.st.idea_data.ideas.get(id).ok_or_else(|| fail(id))?;
        extra += retained(&idea.ideology_acceptance, idea.modifiers.contains_key(KEY), id)?;
    }
    let researched = w.research.researched.get(c).map_or(&[][..], Vec::as_slice);
    if researched.get(w.st.tech.techs.len()..).is_some_and(|tail| tail.iter().any(|&done| done)) {
        return Err(fail("technology identity"));
    }
    let tech_cache = weekly_manpower_tech_cache(&w.st);
    for &(i, live_has) in &tech_cache.techs {
        if !researched.get(i).copied().unwrap_or(false) {
            continue;
        }
        let Some(tech) = w.st.tech.techs.get(i) else { continue };
        // Native technology whitelist currently does not parse this key.
        // Retained numeric metadata supplies it; typed legacy synthetic
        // projections can still carry a finite nonzero weekly value.
        if !live_has && tech.country_modifiers.weekly_manpower != 0.0 {
            retained(&tech.ideology_acceptance, true, &tech.id)?;
            extra += f64::from(tech.country_modifiers.weekly_manpower);
        } else {
            extra += retained(&tech.ideology_acceptance, live_has, &tech.id)?;
        }
    }
    let mut doctrine =
        |values: &std::collections::BTreeMap<String, f32>, raw: &[crate::modifiers::FixedModifiers], source: &str| -> Result<(), String> {
            let represented = values.contains_key(KEY);
            // Multiple retained blocks plus an unknown selected contribution
            // cannot be authorized by an aggregate value from another block.
            if raw.len() > 1 && raw.iter().any(|r| r.get(KEY) == Some(None)) {
                return Err(fail(source));
            }
            for r in raw {
                extra += retained(r, represented, source)?;
            }
            Ok(())
        };
    for id in w.research.doctrines.grand_doctrines.get(c).into_iter().flatten() {
        let node = w.st.doctrine_data.nodes.get(id).ok_or_else(|| fail(id))?;
        doctrine(&node.modifiers, &node.ideology_acceptance, id)?;
    }
    for progress in w.research.doctrines.doctrine_progress.get(c).into_iter().flatten() {
        let node = w.st.doctrine_data.nodes.get(&progress.sub).ok_or_else(|| fail(&progress.sub))?;
        doctrine(&node.modifiers, &node.ideology_acceptance, &progress.sub)?;
    }
    for reward in crate::sim::doctrine_progress::active_doctrine_rewards(w, owner) {
        doctrine(&reward.modifiers, &reward.ideology_acceptance, "doctrine reward")?;
    }
    if let Some(agency) = w.people.agency.get(c).and_then(Option::as_ref).filter(|a| a.created) {
        for &(id, levels) in &agency.upgrades {
            let source = w.st.intel_data.upgrades.get(id as usize).ok_or_else(|| fail("agency upgrade"))?;
            for i in 0..(levels as usize).min(source.level_modifiers.len().max(source.level_native_modifiers.len())) {
                if let Some(raw) = source.level_native_modifiers.get(i) {
                    extra += retained(raw, source.level_modifiers.get(i).is_some_and(|m| m.contains_key(KEY)), &source.id)?;
                }
            }
        }
    }
    let mut trait_source = |id: &str, sign: f64| -> Result<(), String> {
        if let Some(raw) = w.st.leader_acceptance.get(id) {
            let represented = w.st.leader_traits.get(id).is_some_and(|v| v.iter().any(|(key, _)| key == KEY));
            extra += retained(raw, represented, id)? * sign;
        }
        Ok(())
    };
    for id in w.politics.ideas.get(c).into_iter().flatten() {
        if let Some((ch, role)) = held_advisor_role(w, owner, id)?
            && let Some(char_def) = w.people.character_data.characters.get(ch as usize)
        {
            for (id, sign) in advisor_trait_changes(w, &char_def.id, role)? {
                trait_source(&id, sign as f64)?;
            }
        }
    }
    if let Some(leader) = w.people.country_leaders.get(c).and_then(Option::as_ref) {
        for id in &leader.traits {
            trait_source(id, 1.0)?;
        }
    }
    if w.people.attaches.iter().any(|&(sender, _)| sender == owner)
        && let Some(raw) = w.st.intel_data.static_native_modifiers.get("attache_sent")
    {
        extra += retained(raw, w.st.intel_data.attache_sent_modifiers.iter().any(|(key, _)| key == KEY), "attache_sent")?;
    }
    if let Some(pb) = w.countries.power_balance_state.get(c).and_then(Option::as_ref) {
        let def = w.st.bop.defs.get(pb.def as usize).ok_or_else(|| fail("BOP identity"))?;
        for (id, block) in def.active_direct(pb.range) {
            extra += retained(&block.native, block.values.iter().any(|(key, _)| key == KEY), id)?;
        }
        if let Some(i) = pb.range {
            let range = def.ranges.get(i as usize).ok_or_else(|| fail("BOP range"))?;
            extra += retained(&range.native_modifiers, range.modifiers.iter().any(|(key, _)| key == KEY), &range.id)?;
        }
        for id in &pb.modifiers {
            if let Some(raw) = w.st.bop.static_native_modifiers.get(id) {
                extra += retained(raw, w.st.bop.static_modifiers.get(id).is_some_and(|m| m.iter().any(|(key, _)| key == KEY)), id)?;
            }
        }
    }
    for id in w.countries.country_dynamic_mods.get(c).into_iter().flatten() {
        let block = w.st.intel_data.visibility.dynamic_modifiers.get(id).ok_or_else(|| fail(id))?;
        if !block.items.iter().any(|i| i.key.as_deref() == Some(KEY)) {
            continue;
        }
        shape(block, id)?;
        if block.get("enable").is_some_and(|v| v.as_block().is_none()) {
            return Err(fail(id));
        }
    }
    for &(id, end) in w.statecraft.decisions.decisions_active.get(c).into_iter().flatten() {
        if end <= w.day {
            continue;
        }
        let def = w.st.decision_data.decisions.get(id as usize).ok_or_else(|| fail("active decision identity"))?;
        if let Some(block) = &def.modifier {
            shape(block, &def.id)?;
        }
    }
    for active in selected_targeted_instances(w, owner).map_err(|e| fail(&e))? {
        let def =
            w.st.targeted_decisions
                .find_record(&active.category_id, &active.decision_id)
                .ok_or_else(|| fail("active targeted decision identity"))?;
        if let Some(value) = def.raw_body.get("modifier") {
            let block = value.as_block().ok_or_else(|| fail(&active.decision_id))?;
            shape(block, &active.decision_id)?;
        }
    }
    let live = country_intel_modifier(w, owner, KEY).ok_or_else(|| fail("live value/enable/decision scope"))?;
    let total = live + extra;
    if !total.is_finite() {
        return Err(fail("nonfinite total"));
    }
    Ok(total)
}

/// Every seventh day the base stability and war support move by the `stability_weekly` and
/// `war_support_weekly` modifiers of the country (fractions; 0.01 is one point of 100), within 0..=1000.
pub(crate) fn tick_weekly_stability(w: &mut World) {
    if !w.day.is_multiple_of(7) {
        return;
    }
    for c in 0..w.st.n_countries.min(w.countries.country_mods.len()) {
        // What bombing and convoy losses did this week; it counts once and starts over.
        let bombed = w.countries.weekly_bombed.get_mut(c).map_or(0, std::mem::take);
        let lost = w.countries.weekly_convoys_lost.get_mut(c).map_or(0, std::mem::take);
        if !w.alive.get(c).copied().unwrap_or(false) {
            continue;
        }
        let Some(m) = w.countries.country_mods.get(c).copied() else { continue };
        let step = |weekly: f32| aoww_types::cast::f64_to_i32((f64::from(weekly) * 1000.0).round());
        {
            let units_bombed = (bombed as f64 / 1_000_000.0 / WEEKLY_BOMBING_HP_PER_UNIT).min(5.0);
            let units_lost = (lost as f64 / WEEKLY_CONVOYS_PER_UNIT).min(5.0);
            let extra = f64::from(m.weekly_bombing_war_support) * units_bombed + f64::from(m.weekly_convoys_war_support) * units_lost;
            if extra != 0.0
                && let Some(ws) = w.politics.war_support.get_mut(c)
            {
                *ws = (*ws + aoww_types::cast::f64_to_i32((extra * 1000.0).round())).clamp(0, 1000);
            }
        }
        // The `*_weekly_factor` scales the weekly gain, not the loss.
        let gain = |weekly: f32, factor: f32| if weekly > 0.0 { weekly * (1.0 + factor).max(0.0) } else { weekly };
        if m.stability_weekly != 0.0
            && let Some(stab) = w.politics.stability.get_mut(c)
        {
            *stab = (*stab + step(gain(m.stability_weekly, m.stability_weekly_factor))).clamp(0, 1000);
        }
        let mut ws_delta = m.war_support_weekly;
        if w.wars.any(aoww_types::cast::to_u16(c)) {
            ws_delta += m.weekly_casualties_war_support;
        }
        if ws_delta != 0.0
            && let Some(ws) = w.politics.war_support.get_mut(c)
        {
            *ws = (*ws + step(gain(ws_delta, m.war_support_weekly_factor))).clamp(0, 1000);
        }
    }
}

/// Engine rule: on the first day of each month the party popularity of a country drifts toward
/// the ruling ideology of its land neighbours (`DRIFT_NEIGHBOUR` each), of the leader of its
/// faction, of every other major power, and, for a subject, of its overlord (`DRIFT_MASTER`
/// scaled by `1 + master_ideology_drift`). The total push is capped at `DRIFT_MONTH_CAP` and
/// scaled by `1 - drift_defence_factor` (never below zero). The pushed party gains and the others
/// shrink in proportion, so the total stays 1.
pub(crate) fn tick_monthly_ideology_drift(w: &mut World) {
    if crate::sim::world_day::date(w).2 != 1 {
        return;
    }
    let n = w.st.n_countries;
    let neighbours = land_neighbours(w);
    let ruling: Vec<usize> = w.politics.ideology.iter().map(|&i| i as usize).collect();
    let mut alive = vec![false; n];
    for s in 0..w.st.states.len() {
        let h = crate::sim::world_map_state::state_holder(w, s);
        if let Some(slot) = alive.get_mut(h as usize) {
            *slot = true;
        }
    }
    let majors: Vec<usize> =
        (0..n).filter(|&c| w.st.major.get(c).copied().unwrap_or(false) && alive.get(c).copied().unwrap_or(false)).collect();
    for c in 0..n {
        if w.politics.popularity.get(c).is_none_or(|p| p.iter().sum::<f64>() <= 0.0) || !alive.get(c).copied().unwrap_or(false) {
            continue;
        }
        let mut push = [0.0f64; 4];
        for &o in neighbours.get(c).into_iter().flatten() {
            if let Some(&r) = ruling.get(o as usize)
                && let Some(slot) = push.get_mut(r)
            {
                *slot += DRIFT_NEIGHBOUR;
            }
        }
        if let Some(l) = w.diplomacy.factions.leader.get(c).copied().flatten()
            && l as usize != c
            && let Some(&r) = ruling.get(l as usize)
            && let Some(slot) = push.get_mut(r)
        {
            *slot += DRIFT_FACTION;
        }
        for &m in majors.iter().filter(|&&m| m != c) {
            if let Some(&r) = ruling.get(m)
                && let Some(slot) = push.get_mut(r)
            {
                *slot += DRIFT_MAJOR;
            }
        }
        let mods = w.countries.country_mods.get(c).copied().unwrap_or_default();
        if let Some(master) = crate::sim::world_autonomy::master(w, aoww_types::cast::to_u16(c))
            && let Some(&r) = ruling.get(master as usize)
            && let Some(slot) = push.get_mut(r)
        {
            *slot += DRIFT_MASTER * (1.0 + f64::from(mods.master_ideology_drift)).max(0.0);
        }
        if let Some(&r) = ruling.get(c)
            && let Some(slot) = push.get_mut(r)
        {
            *slot = 0.0;
        }
        let total: f64 = push.iter().sum();
        if total <= 0.0 {
            continue;
        }
        let scale = (DRIFT_MONTH_CAP.min(total) / total) * (1.0 - f64::from(mods.drift_defence)).max(0.0);
        for (i, p) in push.iter().enumerate().filter(|(_, p)| **p > 0.0) {
            push_popularity(w, c, i, p * scale);
        }
    }
}

/// Raise party `i` of country `c` by `add`; the others shrink in proportion.
pub(crate) fn push_popularity(w: &mut World, c: usize, i: usize, add: f64) {
    let Some(p) = w.politics.popularity.get_mut(c) else { return };
    let cur = p.get(i).copied().unwrap_or(0.0);
    let new = (cur + add).clamp(0.0, 1.0);
    let rest: f64 = p.iter().enumerate().filter(|&(j, _)| j != i).map(|(_, &v)| v).sum();
    for (j, slot) in p.iter_mut().enumerate() {
        if j == i {
            *slot = new;
        } else {
            *slot = if rest > 0.0 { *slot / rest * (1.0 - new) } else { (1.0 - new) / 3.0 };
        }
    }
}

pub(crate) fn tick_weekly_manpower(w: &mut World) -> Result<(), String> {
    aoww_sim_economy::state_ticks::tick_weekly_manpower(w, live_weekly_manpower)
}
