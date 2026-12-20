//! Role selection and daily reinforcement budgets. Core supplies script evaluation and inventory transactions.
use aoww_world::state::division_template::{DEFAULT_TEMPLATES, DivisionTemplate};
use aoww_world::{
    Static, World,
    helpers::REINFORCE_PER_DAY,
    types::{DivisionKind, FULL},
};
use std::collections::HashMap;

pub fn reinforcement_candidates(w: &World, st: &Static, delivery: &HashMap<u32, u16>) -> Vec<Vec<usize>> {
    let at_sea: Option<std::collections::HashSet<u32>> =
        (!w.logistics.transit.sailings.is_empty()).then(|| w.logistics.transit.sailings.iter().map(|s| s.division).collect());
    let in_airborne: Option<std::collections::HashSet<u32>> = (!w.air.airborne_runtime.flights.is_empty()).then(|| {
        w.air.airborne_runtime.flights.iter().filter(|f| !f.arrived && f.wings.iter().any(|w| w.phase != 3)).map(|f| f.division).collect()
    });
    let mut by_owner: Vec<Vec<usize>> = vec![Vec::new(); st.n_countries];
    for (i, d) in w.divisions.iter().enumerate() {
        if d.strength >= FULL || d.supply_lack >= 1000 || delivery.get(&d.id).copied().unwrap_or(0) == 0 {
            continue;
        }
        if at_sea.as_ref().is_some_and(|s| s.contains(&d.id)) || in_airborne.as_ref().is_some_and(|s| s.contains(&d.id)) {
            continue;
        }
        if let Some(bucket) = by_owner.get_mut(d.owner.index()) {
            bucket.push(i);
        }
    }
    by_owner
}

pub fn daily_reinforcement(missing: i32, ratio: i32) -> i32 {
    missing.min(REINFORCE_PER_DAY * ratio / 1000)
}

/// Pay differences between cumulative holdings. Independent
/// floor(gain * cost) can create small equipment families free.
pub fn reinforcement_cost(strength: i32, cost: i64, gain: i32) -> i64 {
    aoww_types::cast::to_i64(
        ((cost as i128 * (strength + gain) as i128 / FULL as i128) - (cost as i128 * strength as i128 / FULL as i128))
            .max(0)
            .min(i64::MAX as i128),
    )
}

/// Engine rule (docs/ai.md#ai-inventory): the land role groups the engine's templates can fill,
/// in tie-break order. Strategy `role_ratio` ids outside them (marines, mountaineers, anti-armor,
/// the naval roles) have no template kind here and are ignored.
pub const ROLE_GROUPS: usize = 6;

pub fn role_group(id: &str) -> Option<usize> {
    Some(match id {
        "infantry" | "militias" => 0,
        "garrison" => 1,
        "armor" | "heavy_armor" | "super_heavy_breakthrough_role" | "mega_heavy_breakthrough_role" => 2,
        "cavalry" => 3,
        "motorized" | "mechanized" | "mobile" | "mechanized_assault" => 4,
        "paratroopers" => 5,
        _ => return None,
    })
}

pub fn template_group(t: &DivisionTemplate, units: &aoww_data::units_data::UnitData) -> Option<usize> {
    if t.is_army_hq {
        return None;
    }
    if t.can_paradrop(units) {
        return Some(5);
    }
    match t.kind {
        DivisionKind::Infantry => Some(usize::from(t.priority != 0) ^ 1),
        DivisionKind::Armor => Some(2),
        DivisionKind::Cavalry => Some(3),
        DivisionKind::Motorized => Some(4),
        DivisionKind::RailwayGun => None,
    }
}

/// The country's wanted weight per role group: the `role_ratio` values of the strategy plans
/// whose conditions hold, summed, negatives counting as zero.
fn role_weights(w: &World, enabled: impl Fn(&aoww_script::Script) -> bool) -> [i64; ROLE_GROUPS] {
    let mut sum = [0i64; ROLE_GROUPS];
    let holds = |s: &Option<aoww_script::Script>| s.as_ref().is_none_or(&enabled);
    for plan in &w.st.game_rules.role_strategies {
        if !holds(&plan.allowed) || !holds(&plan.enable) {
            continue;
        }
        for (id, v) in &plan.ratios {
            if let Some(slot) = role_group(id).and_then(|g| sum.get_mut(g)) {
                *slot += i64::from(*v);
            }
        }
    }
    sum.map(|v| v.max(0))
}

/// The template to recruit by the country's role ratios: the role furthest below its wanted share
/// of the divisions already fielded, with the country's first own template of that role (the
/// built-in ones when it has none). `None` when no plan gives a usable ratio.
pub fn recruit_by_role(
    w: &World,
    st: &Static,
    c: usize,
    has_tanks: bool,
    counts: &[u32; ROLE_GROUPS],
    enabled: impl Fn(&aoww_script::Script) -> bool,
) -> Option<(DivisionKind, u8)> {
    let weights = role_weights(w, enabled);
    let templates = w.training_state.templates.get(c)?;
    let mut candidate: [Option<usize>; ROLE_GROUPS] = [None; ROLE_GROUPS];
    for (i, t) in templates.iter().enumerate() {
        if let Some(slot) = template_group(t, &st.unit_data).and_then(|g| candidate.get_mut(g)) {
            // The country's first own template of the role (past the built-in ones) wins over
            // the built-in ones, as the old kind lookup did.
            let own = i >= DEFAULT_TEMPLATES as usize;
            if slot.is_none_or(|j| own && j < DEFAULT_TEMPLATES as usize) {
                *slot = Some(i);
            }
        }
    }
    let eligible = weights
        .into_iter()
        .zip(candidate)
        .zip(counts)
        .enumerate()
        .filter_map(|(g, ((weight, index), &count))| (weight > 0 && (g != 2 || has_tanks)).then_some((g, weight, index?, count)));
    let sum: i64 = eligible.clone().map(|(_, weight, _, _)| weight).sum();
    let total = i64::from(counts.iter().sum::<u32>()).max(1);
    // Compare shortfalls over one common denominator, breaking ties by lower group id.
    let (_, _, i, _) = eligible.max_by_key(|&(g, weight, _, count)| (weight * total - i64::from(count) * sum, std::cmp::Reverse(g)))?;
    Some((templates.get(i)?.kind, aoww_types::cast::to_u8(i.min(u8::MAX as usize))))
}

#[cfg(test)]
#[path = "recruitment_tests.rs"]
mod tests;

/// Counts are taken before queued deployments. Both recruitment passes
/// share the remaining supply and invalidate the same province choices.
pub struct DailyDeployment {
    pub count: Vec<u32>,
    pub spare: Vec<i32>,
    pub best_deploy: Vec<Option<Option<u32>>>,
}

pub fn daily_deployment(w: &World, st: &Static) -> DailyDeployment {
    let mut count = vec![0u32; st.n_countries];
    for d in &w.divisions {
        if let Some(slot) = count.get_mut(d.owner.index()) {
            *slot += 1;
        }
    }
    // As in the game there is no fixed cap: a country raises a division
    // when it has the manpower and the equipment for it. It deploys in
    // the country's province with the most supply to spare, not all at
    // the capital, where a growing stack would starve.
    let spare: Vec<i32> = w.supply.iter().zip(&w.logistics.supply_demand).map(|(s, d)| s - d).collect();
    let best_deploy = best_deploy_provinces(w, st, &spare);
    DailyDeployment { count, spare, best_deploy }
}

/// Precomputes each country's best `(spare[p], Reverse(p))` land province
/// in a single `O(N_provinces)` pass. `Some(p_opt)` is cached; `None`
/// marks a country as needing a rescan after its top province's `spare` changed.
pub fn best_deploy_provinces(w: &World, st: &Static, spare: &[i32]) -> Vec<Option<Option<u32>>> {
    let mut best: Vec<Option<(i32, u32)>> = vec![None; st.n_countries];
    for (p, &s) in spare.iter().enumerate() {
        if !st.land.get(p).copied().unwrap_or(false) {
            continue;
        }
        let owner = w.controller.get(p).copied().unwrap_or(aoww_types::CountryId::NONE);
        if owner == aoww_types::CountryId::NONE || owner.index() >= st.n_countries {
            continue;
        }
        let p_u32 = aoww_types::cast::to_u32(p);
        if let Some(slot) = best.get_mut(owner.index())
            && slot.is_none_or(|(best_s, best_p)| (s, std::cmp::Reverse(p_u32)) > (best_s, std::cmp::Reverse(best_p)))
        {
            *slot = Some((s, p_u32));
        }
    }
    best.into_iter().map(|slot| Some(slot.map(|(_, p)| p))).collect()
}

pub fn resolve_best_deploy_province(
    w: &World,
    st: &Static,
    spare: &[i32],
    best_deploy: &mut [Option<Option<u32>>],
    c: usize,
) -> Option<u32> {
    resolve_best_deploy_province_in(&w.controller, st, spare, best_deploy, c)
}

/// [`resolve_best_deploy_province`] for a caller that holds a view of the World.
pub fn resolve_best_deploy_province_in(
    controller: &[aoww_types::CountryId],
    st: &Static,
    spare: &[i32],
    best_deploy: &mut [Option<Option<u32>>],
    c: usize,
) -> Option<u32> {
    if let Some(cached) = best_deploy.get(c).copied().flatten() {
        return cached;
    }
    let found = spare
        .iter()
        .enumerate()
        .filter(|&(p, _)| {
            st.land.get(p).copied().unwrap_or(false)
                && controller.get(p).copied() == Some(aoww_types::CountryId(aoww_types::cast::to_u16(c)))
        })
        .max_by_key(|&(p, &s)| (s, std::cmp::Reverse(p)))
        .map(|(p, _)| aoww_types::cast::to_u32(p));
    if let Some(slot) = best_deploy.get_mut(c) {
        *slot = Some(found);
    }
    found
}

pub fn division_role_counts(w: &World, st: &Static) -> Vec<[u32; ROLE_GROUPS]> {
    let mut role_counts = vec![[0u32; ROLE_GROUPS]; st.n_countries];
    for d in &w.divisions {
        let o = d.owner.index();
        if let Some(g) =
            w.training_state.templates.get(o).and_then(|ts| ts.get(d.template_id as usize)).and_then(|t| template_group(t, &st.unit_data))
            && let Some(slot) = role_counts.get_mut(o).and_then(|row| row.get_mut(g))
        {
            *slot += 1;
        }
    }
    role_counts
}
/// A major power, or a country that has researched any armor technology, can raise armor.
pub fn can_field_armor(w: &World, st: &Static, c: usize) -> bool {
    let res_row = w.research.researched.get(c);
    st.major.get(c).copied().unwrap_or(false)
        || st.armor_techs.iter().any(|&t| res_row.and_then(|r| r.get(t as usize)).copied().unwrap_or(false))
}

/// The template the role strategies would raise next, before any chance of skipping the day, so
/// production can plan the equipment for it. `None` when the roles pick nothing and the daily
/// pattern decides.
pub fn planned_recruit_template(
    w: &World,
    st: &Static,
    c: usize,
    counts: &[u32; ROLE_GROUPS],
    enabled: impl Fn(&aoww_script::Script) -> bool,
) -> Option<u8> {
    recruit_by_role(w, st, c, can_field_armor(w, st, c), counts, enabled).map(|(_, template_id)| template_id)
}

pub fn daily_recruitment_choice(
    w: &World,
    st: &Static,
    c: usize,
    c_count: u32,
    counts: &[u32; ROLE_GROUPS],
    enabled: impl Fn(&aoww_script::Script) -> bool,
) -> Option<(DivisionKind, u8)> {
    // Engine rule: with `ai_desired_divisions_factor` below zero the AI recruits on only that share of the
    // days (one fixed draw per day and country). Above zero it still raises one a day.
    let desired = w.countries.country_mods.get(c).map_or(0.0, |m| m.ai_desired_divisions_factor);
    let share = (1.0 + f64::from(desired)).max(0.0);
    if desired < 0.0 && !aoww_types::rng::chance(aoww_types::rng::Stream::AiRecruitment, &[u64::from(w.day), c as u64], share) {
        return None;
    }
    let is_maj = st.major.get(c).copied().unwrap_or(false);
    let has_tanks = can_field_armor(w, st, c);

    let by_role = recruit_by_role(w, st, c, has_tanks, counts, enabled);
    let (kind, template_id) = if let Some(pick) = by_role {
        pick
    } else if has_tanks && c_count.is_multiple_of(6) {
        (DivisionKind::Armor, 2)
    } else if (is_maj && c_count % 10 == 1) || (c_count % 8 == 1) {
        (DivisionKind::Cavalry, 1)
    } else {
        (DivisionKind::Infantry, 0)
    };

    let template_id = if by_role.is_some() {
        template_id
    } else {
        w.training_state
            .templates
            .get(c)
            .into_iter()
            .flatten()
            .enumerate()
            .skip(DEFAULT_TEMPLATES as usize)
            .find(|(_, t)| t.kind == kind && !t.can_paradrop(&st.unit_data))
            .map_or(template_id, |(i, _)| aoww_types::cast::to_u8(i.min(u8::MAX as usize)))
    };
    Some((kind, template_id))
}
