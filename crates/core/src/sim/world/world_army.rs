//! Army training, fronts and order planning.
use super::{
    ArmyPlan, BTreeMap, Battle, FULL, HOURS_PER_DAY, IndexedParallelIterator, IntoParallelRefMutIterator, NO_HOP, NO_SLOT, NONE,
    ParallelIterator, PlanKind, World, is_front, leader_extra, raids, template_of,
};

use crate::sim::air_transport::ensure_airborne_battle_front;
use crate::sim::attache::share_attache_experience;
use crate::sim::battle_plan::assign_battle_plans;
use crate::sim::character_traits::unit_leader_skill_bonus_factor;
use crate::sim::exercise_attrition::apply_exercise_attrition;
use crate::sim::unit_doctrine_mastery::gain_land_unit_mastery;
use crate::sim::volunteers::volunteer_belligerent;

/// Exercise experience, the wiki's formula: each exercising division adds its battalions and
/// support companies ÷ 10 × `UNIT_EXPERIENCE_PER_TRAINING_DAY` × `TRAINING_EXPERIENCE_SCALE`
/// (0.0015 × 62 = 0.093) × fuel factor × strength ratio ÷ the interpolated division count,
/// which follows the divisions in the field and in training at once upward and downward by
/// `ARMY_COUNT_DAILY_LERP_FOR_TRAINING_XP` of the gap less `_DECREASE_` a day; at most
/// `TRAINING_MAX_DAILY_COUNTRY_EXP` a day. Sub-cent XP carries across days.
pub(super) fn tick_army_exercise(w: &mut World) {
    update_army_training_divisions(w);
    let exercising: std::collections::HashSet<u16> =
        w.army_command.armies.iter().filter(|a| a.exercising && !a.divisions.is_empty()).filter_map(|a| u16::try_from(a.id).ok()).collect();
    if exercising.is_empty() {
        return;
    }
    let mut field = vec![0i64; w.st.n_countries];
    let mut training = vec![0i64; w.st.n_countries];
    let mut earned = vec![0f64; w.st.n_countries];
    let per_division = w.st.defines.unit_experience_per_training_day as f64 * w.st.defines.training_experience_scale as f64;
    let min_strength = aoww_types::cast::f32_to_i32((w.st.defines.training_min_strength * FULL as f32).ceil());
    let training_org_cap = aoww_types::cast::f32_to_i32((w.st.defines.training_org * FULL as f32).round());
    let out_of_fuel_mult = w.st.defines.out_of_fuel_training_xp_mult as f64;
    let mut exercised: Vec<u32> = Vec::new();
    let sailing_ids: std::collections::HashSet<_> = w.logistics.transit.sailings.iter().map(|s| s.division).collect();
    let unit_fuel: BTreeMap<_, _> = crate::sim::unit_fuel::ratios::division_fuel_ratios(w).into_iter().collect();
    for d in &mut w.divisions {
        let c = d.owner.index();
        if c >= field.len() || d.strength <= 0 {
            continue;
        }
        let manpower = template_of(&w.training_state.templates, d).map_or(10_000, |t| t.manpower_cost_from(&w.st.unit_data));
        let effective = manpower.saturating_mul(d.strength.clamp(0, FULL) as i64) / FULL as i64;
        if let Some(slot) = field.get_mut(c) {
            *slot = slot.saturating_add(effective);
        }
        if !sailing_ids.contains(&d.id)
            && exercising.contains(&d.army)
            && d.strength >= min_strength
            && w.controller.get(d.loc as usize).copied() == Some(d.owner)
            && d.front == NONE
            && d.order == NO_HOP
            && d.next == NO_HOP
        {
            // Fuel-consuming templates use their local store for exercise.
            exercised.push(d.id);
            let ratio = unit_fuel.get(&d.id).copied().unwrap_or(1000) as f64 / 1000.0;
            let fuel = out_of_fuel_mult + (1.0 - out_of_fuel_mult) * ratio;
            let earning = aoww_types::cast::f64_to_i64(effective as f64 * fuel);
            if let Some(slot) = training.get_mut(c) {
                *slot = slot.saturating_add(earning);
            }
            let units =
                template_of(&w.training_state.templates, d).map_or(10, |t| t.sub_units().iter().map(|&(_, n)| n).sum::<u32>()) as f64;
            let strength = d.strength.clamp(0, FULL) as f64 / FULL as f64;
            let count = (w.experience.army_training_divisions.get(c).copied().unwrap_or(0) as f64 / 1_000_000.0).max(1.0);
            if let Some(slot) = earned.get_mut(c) {
                *slot += units / 10.0 * per_division * fuel * strength / count;
            }
            d.org = d.org.min(training_org_cap);
            // Exercise teaches up to TRAINING_MAX_LEVEL, no further.
            let cap = aoww_types::cast::f32_to_u16(
                w.st.defines.unit_exp_levels.get(w.st.defines.training_max_level as usize).map_or(10_000.0, |t| t * 10_000.0 - 1.0),
            );
            let gain = aoww_types::cast::f64_to_u16((w.st.defines.unit_experience_per_training_day as f64 * fuel * 10_000.0).round());
            if d.exp < cap {
                d.exp = d.exp.saturating_add(gain).min(cap);
            }
        }
    }
    // Training attrition (B3c): the same divisions that exercise lose equipment.
    let mastery: Vec<_> = exercised.iter().map(|&id| (id, HOURS_PER_DAY)).collect();
    gain_land_unit_mastery(w, &mastery, true);
    apply_exercise_attrition(w, exercised);
    for c in 0..field.len() {
        let f = field.get(c).copied().unwrap_or(0);
        let t = training.get(c).copied().unwrap_or(0);
        let e = earned.get(c).copied().unwrap_or(0.0);
        if f == 0 || t == 0 || e <= 0.0 {
            continue;
        }
        let factor = (1.0 + w.countries.country_mods.get(c).map_or(0.0, |m| m.army_experience_factor)).max(0.0) as f64;
        let daily_cap_micro = aoww_types::cast::f64_to_i64((w.st.defines.training_max_daily_country_exp as f64 * 1_000_000.0).round());
        let gain_micro = aoww_types::cast::f64_to_i64((e * factor * 1_000_000.0).round());
        let gain_micro = gain_micro.min(daily_cap_micro);
        let total = w.experience.army_training_xp_carry.get(c).copied().unwrap_or(0).saturating_add(gain_micro);
        let gained_hundredths = aoww_types::cast::to_i32((total / 10_000).min(i64::from(i32::MAX)));
        if let Some(carry) = w.experience.army_training_xp_carry.get_mut(c) {
            *carry = total % 10_000;
        }
        if let Some(xp) = w.experience.army_experience.get_mut(c) {
            *xp = xp.saturating_add(gained_hundredths).min(50_000);
        }
    }
}

/// Ongoing battles, for display: every front province under attack, with
/// the strongest attacking neighbour and how close the attack is to taking
/// it (0..=1000).
pub fn battles(w: &World) -> Vec<Battle> {
    let st = &*w.st;
    let mut out = Vec::new();
    for &p in w.combat.front.iter().take(w.combat.front_len) {
        let p = p as usize;
        let c = w.controller.get(p).copied().unwrap_or(aoww_types::CountryId::NONE);
        let pressure = w.combat.pressure.get(p).copied().unwrap_or(0);
        if pressure <= 0 || c == NONE {
            continue;
        }
        let from = st
            .map
            .neighbors(p)
            .iter()
            .copied()
            .filter(|&q| {
                w.controller.get(q as usize).is_some_and(|&qc| w.wars.at_war(c.raw(), qc.raw()))
                    && w.combat.prov_str.get(q as usize).copied().unwrap_or(0) > 0
            })
            .max_by_key(|&q| (w.combat.prov_str.get(q as usize).copied().unwrap_or(0), std::cmp::Reverse(q)));
        if let Some(q) = from
            && let Some(&attacker) = w.controller.get(q as usize)
        {
            out.push(Battle {
                province: aoww_types::cast::to_u32(p),
                from: q,
                attacker: attacker.raw(),
                defender: c.raw(),
                progress: aoww_types::cast::to_u16(pressure.min(FULL)),
            });
        }
    }
    out
}

/// Provinces bordering land held by an enemy of their controller.
pub fn front_flags(w: &World) -> Vec<bool> {
    w.combat.in_front.clone()
}

pub(super) fn rebuild_front(w: &mut World) {
    let st = &*w.st;
    let (controller, wars) = (&w.controller, &w.wars);
    w.combat.in_front.par_iter_mut().enumerate().with_min_len(1024).for_each(|(p, f)| *f = is_front(st, wars, controller, p));
    w.combat.front_len = 0;
    for (p, &f) in w.combat.in_front.iter().enumerate() {
        if f {
            if let Some(slot) = w.combat.front.get_mut(w.combat.front_len) {
                *slot = aoww_types::cast::to_u32(p);
            }
            w.combat.front_len += 1;
        } else {
            if let Some(slot) = w.combat.pressure.get_mut(p) {
                *slot = 0;
            }
            if let Some(slot) = w.combat.incoming.get_mut(p) {
                *slot = 0;
            }
        }
    }
    ensure_airborne_battle_front(w);
}

pub use aoww_world::inspection::army_division_capacity;

pub use aoww_world::inspection::army_group_capacity;

/// Daily army XP from the country's active ideas and advisors.
pub(super) fn tick_army_experience(w: &mut World) {
    for (xp, mods) in w.experience.army_experience.iter_mut().zip(&w.countries.country_mods) {
        let gain = aoww_types::cast::f32_to_i32(
            (mods.army_experience_daily.max(0.0) * (1.0 + mods.army_experience_factor).max(0.0) * 100.0).round(),
        );
        *xp = xp.saturating_add(gain).clamp(0, 50_000);
    }
}

/// Each country's interpolated division count for exercise experience: the divisions in the
/// field and in training (C), and otherwise max(C, previous + (C − previous) ×
/// `ARMY_COUNT_DAILY_LERP_FOR_TRAINING_XP` − `ARMY_COUNT_DAILY_DECREASE_FOR_TRAINING_XP`).
pub(crate) fn update_army_training_divisions(w: &mut World) {
    let n = w.st.n_countries;
    let mut count = vec![0i64; n];
    for d in &w.divisions {
        if d.strength > 0
            && let Some(slot) = count.get_mut(d.owner.index())
        {
            *slot += 1;
        }
    }
    for (slot, q) in count.iter_mut().zip(w.training_state.training.iter()) {
        *slot += aoww_types::cast::to_i64(q.len());
    }
    let (lerp, decrease) = (w.st.defines.army_training_count_lerp as f64, w.st.defines.army_training_count_decrease as f64);
    w.experience.army_training_divisions.resize(n, 0);
    for (c, slot) in w.experience.army_training_divisions.iter_mut().enumerate().take(n) {
        let now = count.get(c).copied().unwrap_or(0) as f64;
        let previous = *slot as f64 / 1_000_000.0;
        let next = now.max(previous + (now - previous) * lerp - decrease);
        *slot = aoww_types::cast::f64_to_i64((next * 1_000_000.0).round());
    }
}

/// Strength damage is stored as millionths of a division, weighted by
/// that division's manpower. NMilitary.FIELD_EXPERIENCE_SCALE converts it
/// to country XP; all rounding happens once per country per day.
pub(super) fn apply_combat_army_experience(w: &mut World, damage_by_country: &[i64]) {
    let mut earned_by = vec![0i32; w.experience.army_experience.len()];
    for (c, &damage) in damage_by_country.iter().enumerate() {
        if c >= w.experience.army_experience.len() {
            break;
        }
        let factor = (1.0 + w.countries.country_mods.get(c).map_or(0.0, |m| m.army_experience_factor)).max(0.0) as f64;
        let earned = aoww_types::cast::f64_to_i32(
            (damage.max(0) as f64 / 1_000_000.0 * w.st.defines.field_experience_scale as f64 * factor * 100.0).round(),
        );
        let earned = earned.min(aoww_types::cast::f32_to_i32((w.st.defines.field_experience_max_per_day * 100.0).round()));
        if let Some(xp) = w.experience.army_experience.get_mut(c) {
            *xp = xp.saturating_add(earned).clamp(0, 50_000);
        }
        if let Some(slot) = earned_by.get_mut(c) {
            *slot = earned;
        }
    }
    share_attache_experience(w, &earned_by);
}

/// One distance field per distinct (target, owner) of the player's move
/// orders: hops to the target over land the owner holds or is at war with
/// (so a march into enemy land leads to the border and attacks there).
/// Orders that have arrived, or cannot be reached, end (the divisions hold).
pub(super) fn plan_orders(w: &mut World) {
    assign_battle_plans(w);
    assign_fronts(w);
    let receivers = w.divisions.iter().map(|d| (d.id, volunteer_belligerent(w, d))).collect::<BTreeMap<_, _>>();
    let raid_units: std::collections::BTreeSet<_> =
        w.war.conflicts.active_raids.iter().filter(|r| r.unit.kind == raids::RaidUnit::DIVISION).map(|r| r.unit.id).collect();
    for d in w.divisions.iter_mut().filter(|d| raid_units.contains(&d.id)) {
        d.manual = true;
        d.order = NO_HOP;
        d.front = aoww_types::CountryId(NONE);
        d.next = NO_HOP;
        d.progress_m = 0;
    }
    let passage = crate::diplomacy::passage_table(w);
    aoww_sim_land::orders::route_orders(w, &receivers, &passage);
}

/// Keeps the armies honest once a day: members that died drop out, and a
/// plan that is executing issues its orders — a front plan sets the
/// divisions' `front` (which `assign_fronts` then spreads along the
/// border) and a move plan sends them to its target. A paused plan leaves
/// the divisions where they are, still under the player's command, so
/// nothing new is ordered. The commander's skill also lands on each
/// member as `leader_bonus`, which combat reads.
pub(super) fn refresh_armies(w: &mut World) {
    if !w.army_command.armies.is_empty() {
        let mut ids: Vec<u32> = w.divisions.iter().map(|d| d.id).collect();
        ids.sort_unstable();
        for a in w.army_command.armies.iter_mut() {
            a.divisions.retain(|id| ids.binary_search(id).is_ok());
        }
    }
    // Armies of countries that no longer exist are gone with them.
    let alive_c = &w.alive;
    w.army_command.armies.retain(|a| alive_c.get(a.owner as usize).copied().unwrap_or(false));
    // Army groups follow their armies: a dead owner's group is gone, and
    // deleted armies drop out of the group they were in.
    w.army_command.army_groups.retain(|g| alive_c.get(g.owner as usize).copied().unwrap_or(false));
    if !w.army_command.army_groups.is_empty() {
        let mut live_armies: Vec<u32> = w.army_command.armies.iter().map(|a| a.id).collect();
        live_armies.sort_unstable();
        for g in w.army_command.army_groups.iter_mut() {
            g.armies.retain(|id| live_armies.binary_search(id).is_ok());
        }
    }
    // The group's field marshal shares a ratio of the regular skill bonus
    // with every member army (NMilitary.FIELD_MARSHAL_ARMY_BONUS_RATIO).
    let bonuses = army_status_skill_bonuses_scaled(w, true);
    let plan_of = |army: u16| bonuses.binary_search_by_key(&(army as u32), |b| b.0).ok().and_then(|idx| bonuses.get(idx).map(|b| b.1));
    let has_sailings = !w.logistics.transit.sailings.is_empty();
    let sailing_ids: Option<Vec<u32>> = (w.logistics.transit.sailings.len() > 8).then(|| {
        let mut ids: Vec<u32> = w.logistics.transit.sailings.iter().map(|s| s.division).collect();
        ids.sort_unstable();
        ids
    });
    for d in w.divisions.iter_mut() {
        let Some((attack, defense, plan)) = plan_of(d.army) else {
            if d.army != NONE {
                d.army = NONE;
            }
            d.leader_attack = 0;
            d.leader_defense = 0;
            continue;
        };
        d.leader_attack = attack;
        d.leader_defense = defense;
        // A division at sea takes no army-plan orders; it resumes them once it has landed.
        let is_sailing = has_sailings
            && match &sailing_ids {
                Some(ids) => ids.binary_search(&d.id).is_ok(),
                None => w.logistics.transit.sailings.iter().any(|s| s.division == d.id),
            };
        let plan = if is_sailing { None } else { plan };
        match plan {
            Some(p) if p.executing => {
                d.manual = true;
                match p.kind {
                    PlanKind::Front => {
                        // `assign_fronts` spreads the front's members along
                        // the border as it moves.
                        if w.alive.get(p.enemy as usize).copied().unwrap_or(false) && w.wars.at_war(d.owner.raw(), p.enemy) {
                            d.front = aoww_types::CountryId(p.enemy);
                            d.order = NO_HOP;
                        } else {
                            d.front = aoww_types::CountryId(NONE);
                            d.order = NO_HOP;
                        }
                        d.order_slot = NO_SLOT;
                    }
                    PlanKind::Move => {
                        d.front = aoww_types::CountryId(NONE);
                        d.order = p.target;
                        d.order_slot = NO_SLOT;
                    }
                }
            }
            Some(_) => {
                // Paused: hold in place, no new orders.
                d.manual = true;
                d.front = aoww_types::CountryId(NONE);
                d.order = NO_HOP;
                d.order_slot = NO_SLOT;
            }
            None => {}
        }
    }
}

pub(super) use aoww_sim_land::front_assignment::assign_fronts;

fn army_status_skill_bonuses(w: &World) -> Vec<(u32, (i16, i16, Option<ArmyPlan>))> {
    army_status_skill_bonuses_scaled(w, false)
}

fn army_status_skill_bonuses_scaled(w: &World, apply_scale: bool) -> Vec<(u32, (i16, i16, Option<ArmyPlan>))> {
    let marshal_bonus = if w.army_command.army_groups.is_empty() {
        Vec::new()
    } else {
        let mut v = w
            .army_command
            .army_groups
            .iter()
            .flat_map(|g| {
                let (attack, defense) = g
                    .marshal
                    .and_then(|m| w.people.character_data.characters.get(m as usize))
                    .and_then(|c| c.leader.as_ref())
                    .map_or((0i16, 0i16), |l| {
                        let ratio = w.st.defines.field_marshal_army_bonus_ratio
                            * aoww_types::cast::f64_to_f32(g.marshal.map_or(1.0, |m| unit_leader_skill_bonus_factor(w, m)));
                        let extra = g.marshal.map_or([0; 4], |m| leader_extra(&w.people.leader_progress, m));
                        (
                            aoww_types::cast::to_i16(aoww_types::cast::f32_to_i32(
                                (crate::characters::skill_attack_bonus(l.attack_skill.saturating_add(extra[0])) as f32 * ratio).round(),
                            )),
                            aoww_types::cast::to_i16(aoww_types::cast::f32_to_i32(
                                (crate::characters::skill_defense_bonus(l.defense_skill.saturating_add(extra[1])) as f32 * ratio).round(),
                            )),
                        )
                    });
                g.armies.iter().map(move |&id| (id, attack, defense))
            })
            .collect::<Vec<_>>();
        v.sort_unstable_by_key(|&(id, _, _)| id);
        v
    };
    let mut out: Vec<(u32, (i16, i16, Option<ArmyPlan>))> = w
        .army_command
        .armies
        .iter()
        .map(|a| {
            let factor = a.general.map_or(1.0, |g| unit_leader_skill_bonus_factor(w, g));
            let attack = aoww_types::cast::to_i16(aoww_types::cast::f64_to_i32(
                (a.attack_bonus(&w.people.character_data, &w.people.leader_progress) as f64 * factor).round(),
            ));
            let defense = aoww_types::cast::to_i16(aoww_types::cast::f64_to_i32(
                (a.defense_bonus(&w.people.character_data, &w.people.leader_progress) as f64 * factor).round(),
            ));
            let (ga, gd) = marshal_bonus
                .binary_search_by_key(&a.id, |&(id, _, _)| id)
                .ok()
                .and_then(|idx| marshal_bonus.get(idx))
                .map_or((0, 0), |&(_, ga, gd)| (ga, gd));
            let (mut attack, mut defense) = (attack + ga, defense + gd);
            if apply_scale {
                // Above `24 + max_commander_army_size` divisions the bonuses fall in proportion, to nothing at twice the limit.
                let limit = (24.0 + w.countries.country_mods.get(a.owner as usize).map_or(0.0, |m| m.max_commander_army_size)).max(1.0);
                let size = a.divisions.len() as f32;
                let scale = if size > limit { (2.0 - size / limit).clamp(0.0, 1.0) } else { 1.0 };
                if scale < 1.0 {
                    attack = aoww_types::cast::to_i16(aoww_types::cast::f32_to_i32(((attack as f32) * scale).round()));
                    defense = aoww_types::cast::to_i16(aoww_types::cast::f32_to_i32(((defense as f32) * scale).round()));
                }
            }
            (a.id, (attack, defense, a.plan))
        })
        .collect();
    out.sort_unstable_by_key(|&(id, _)| id);
    out
}

/// A serial status boundary updates only cached skill combat inputs, not orders.
pub(crate) fn refresh_army_status_skill_bonuses(w: &mut World) {
    let values = army_status_skill_bonuses(w);
    for d in &mut w.divisions {
        let (a, b, _) =
            values.binary_search_by_key(&(d.army as u32), |v| v.0).ok().and_then(|idx| values.get(idx)).map_or((0, 0, None), |v| v.1);
        d.leader_attack = a;
        d.leader_defense = b;
    }
}
