//! Phase 2 division movement, sea landing, attrition, and casualty settlement for `World::hours_batch`.

use aoww_types::rng::{self, Stream};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::Relaxed};

use aoww_data::units_data::UnitData;
use aoww_types::CountryId;
use aoww_types::cast::to_u32;

use crate::army_abilities::AbilityCombatModifiers;
use crate::combat::{self, AbilityMarch, ControllerPenalty, MoveInputs, MoveUnit, div_power, edge_length};
use crate::support_companies::settle_casualties;
use crate::{acclimatization, support_companies};
use aoww_data::modifiers::CountryMods;
use aoww_data::unit_medals::{UnitMedal, division_bonus};
use aoww_types::{NONE, WeatherCondition};
use aoww_world::state::division_template::{DivisionTemplate, TemplateCombat};
use aoww_world::state::peace::LandEquipmentHourLoss;
use aoww_world::types::{Division, NO_SLOT, TacticalDirective};
use aoww_world::{FULL, KINDS, NO_HOP, helpers::template_of};

pub struct MovementEnv<'a> {
    pub host: &'a dyn crate::LandHost,
    pub move_inputs: &'a MoveInputs<'a>,
    pub today: u32,
    pub start_hour: u32,
    pub hour: usize,
    pub advance: &'a [u32],
    pub airborne_mask: &'a [bool],
    pub issued_equipment: &'a [(i32, [i64; KINDS])],
    pub templates: &'a [Vec<DivisionTemplate>],
    pub tc: &'a [Vec<Option<TemplateCombat>>],
    pub named_combat: &'a HashMap<u32, TemplateCombat>,
    pub ability_combat: &'a [(u32, AbilityCombatModifiers)],
    pub sea_targets: &'a [u32],
    pub sea_arrivals: &'a [(usize, u32)],
    pub landing_permitted: &'a [bool],
    pub ability_march: &'a [(u32, AbilityMarch)],
    pub province_attrition: &'a [(u32, f32)],
    pub controller_penalties: &'a [ControllerPenalty],
    pub division_fuel: &'a [Option<u16>],
    pub volunteer_belligerents: &'a [(u32, u16)],
    pub hq_speed: &'a [(u32, f32)],
    pub country_mods: &'a [CountryMods],
    pub unit_medals_awarded: &'a [(u32, u8)],
    pub medal_defs: &'a [UnitMedal],
    /// Built once per hours batch and shared read-only by every movement chunk.
    pub manpower: &'a TemplateManpower<'a>,
}

/// Template manpower cost per (owner, template slot). Templates and unit data
/// are fixed for a whole hours batch, so each cost is computed at most once and
/// every chunk of every hour reads the same value.
pub struct TemplateManpower<'a> {
    templates: &'a [Vec<DivisionTemplate>],
    units: &'a UnitData,
    slots: Vec<Vec<OnceLock<i64>>>,
}

impl<'a> TemplateManpower<'a> {
    pub fn new(templates: &'a [Vec<DivisionTemplate>], units: &'a UnitData) -> Self {
        let slots = templates.iter().map(|row| row.iter().map(|_| OnceLock::new()).collect()).collect();
        Self { templates, units, slots }
    }

    fn compute(&self, d: &Division) -> i64 {
        template_of(self.templates, d).map_or(10_000, |t| t.manpower_cost_from(self.units))
    }

    pub fn cost(&self, d: &Division) -> i64 {
        match self.slots.get(d.owner.index()).and_then(|row| row.get(d.template_id as usize)) {
            Some(slot) => *slot.get_or_init(|| self.compute(d)),
            None => self.compute(d),
        }
    }
}

pub struct MovementState<'a> {
    pub at_sea: &'a mut [bool],
    pub fought_hour: &'a [AtomicU32],
    pub engaged: &'a mut [u8],
    pub previous_front: &'a mut [u32],
    pub fought_day: &'a mut [u32],
    pub combat_hours: &'a mut [u32],
    pub named_equipment_hours: &'a mut [f64],
    pub equipment_hours: &'a mut [[f64; KINDS]],
    pub attrition_hours: &'a mut [f64],
    pub dmg_org: &'a [AtomicI32],
    pub dmg_str: &'a [AtomicI32],
    pub dmg_carry: &'a mut [(i32, i32)],
    pub combat_manpower: &'a mut [i64],
    pub lost_day: &'a mut [i32],
    pub land_equipment_losses: &'a mut Vec<LandEquipmentHourLoss>,
    pub trickle_rows: &'a mut [i64],
    pub prov_str: &'a mut [i32],
    pub prov_def: &'a mut [i32],
    pub prov_divs: &'a mut [u32],
    pub divs_moved: &'a AtomicBool,
    pub land_retreat_credit: &'a RefCell<Vec<(u32, u32, u16, u16, u16, u32)>>,
    pub hq_deaths: &'a mut Vec<(u32, u32, u32, u16)>,
}

/// Division rows are private to a contiguous batch. Global ids, damage
/// slots, movement inputs and random rolls always use the original index.
struct MovementBatch<'a> {
    start: usize,
    at_sea: &'a mut [bool],
    engaged: &'a mut [u8],
    previous_front: &'a mut [u32],
    fought_day: &'a mut [u32],
    combat_hours: &'a mut [u32],
    named_equipment_hours: &'a mut [f64],
    equipment_hours: &'a mut [[f64; KINDS]],
    attrition_hours: &'a mut [f64],
    dmg_carry: &'a mut [(i32, i32)],
    lost_day: &'a mut [i32],
    fought_hour: &'a [AtomicU32],
    dmg_org: &'a [AtomicI32],
    dmg_str: &'a [AtomicI32],
    output: MovementOutput,
}

impl MovementBatch<'_> {
    // Template definitions do not change across this hours batch.
    fn manpower_cost(&self, env: &MovementEnv<'_>, d: &Division) -> i64 {
        env.manpower.cost(d)
    }

    // Combat and air support have joined. Each moving division exclusively
    // owns its slots until this phase completes, so no locked swap is needed.
    fn take_damage(&self, i: usize) -> (i32, i32) {
        let take = |s: &AtomicI32| {
            let n = s.load(Relaxed);
            if n != 0 {
                s.store(0, Relaxed);
            }
            n
        };
        (self.dmg_org.get(i).map_or(0, take), self.dmg_str.get(i).map_or(0, take))
    }
}

#[derive(Default)]
struct MovementOutput {
    manpower: Vec<(usize, i64)>,
    trickle: Vec<(usize, i64)>,
    equipment_losses: Vec<LandEquipmentHourLoss>,
    retreat_credit: Vec<(u32, u32, u16, u16, u16, u32)>,
    hq_deaths: Vec<(u32, u32, u32, u16)>,
    province_changes: Vec<(usize, i32, i32, i32)>,
    moved: bool,
}

impl<'a> MovementState<'a> {
    fn take_batch(&mut self, start: usize, n: usize) -> MovementBatch<'a> {
        fn take<'a, T>(rows: &mut &'a mut [T], n: usize) -> &'a mut [T] {
            let n = n.min(rows.len());
            rows.split_off_mut(..n).unwrap_or_default()
        }

        MovementBatch {
            start,
            at_sea: take(&mut self.at_sea, n),
            engaged: take(&mut self.engaged, n),
            previous_front: take(&mut self.previous_front, n),
            fought_day: take(&mut self.fought_day, n),
            combat_hours: take(&mut self.combat_hours, n),
            named_equipment_hours: take(&mut self.named_equipment_hours, n),
            equipment_hours: take(&mut self.equipment_hours, n),
            attrition_hours: take(&mut self.attrition_hours, n),
            dmg_carry: take(&mut self.dmg_carry, n),
            lost_day: take(&mut self.lost_day, n),
            fought_hour: self.fought_hour,
            dmg_org: self.dmg_org,
            dmg_str: self.dmg_str,
            output: MovementOutput::default(),
        }
    }

    fn apply(&mut self, batch: MovementOutput) {
        for (c, amount) in batch.manpower {
            if let Some(slot) = self.combat_manpower.get_mut(c) {
                *slot = slot.saturating_add(amount);
            }
        }
        for (c, amount) in batch.trickle {
            if let Some(slot) = self.trickle_rows.get_mut(c) {
                *slot = slot.saturating_add(amount);
            }
        }
        for (p, strength, defense, count) in batch.province_changes {
            if let Some(slot) = self.prov_str.get_mut(p) {
                *slot += strength;
            }
            if let Some(slot) = self.prov_def.get_mut(p) {
                *slot += defense;
            }
            if let Some(slot) = self.prov_divs.get_mut(p) {
                *slot = slot.wrapping_add_signed(count);
            }
        }
        self.land_equipment_losses.extend(batch.equipment_losses);
        self.land_retreat_credit.borrow_mut().extend(batch.retreat_credit);
        self.hq_deaths.extend(batch.hq_deaths);
        if batch.moved {
            self.divs_moved.store(true, Relaxed);
        }
    }
}

pub fn run_movement_phase(env: &MovementEnv<'_>, divisions: &mut [Division], state: &mut MovementState<'_>) {
    use rayon::prelude::*;
    let workers = rayon::current_num_threads().min(8);
    if workers == 1 || !aoww_types::parallel::MOVEMENT_DIVISIONS.open(divisions.len()) {
        let batch = state.take_batch(0, divisions.len());
        state.apply(advance_batch(env, divisions, batch));
        return;
    }
    // Movement reads only the post-combat snapshot. Ordered collection
    // preserves casualties, retreat credit, HQ deaths and province deltas.
    // Large armies group similar orders together. Let idle workers steal
    // smaller contiguous ranges while keeping the original merge order.
    let parts = if aoww_types::parallel::MOVEMENT_FINE_DIVISIONS.open(divisions.len()) { workers * 4 } else { workers };
    let size = divisions.len().div_ceil(parts).max(96);
    let work: Vec<_> = divisions.chunks_mut(size).enumerate().map(|(i, chunk)| (state.take_batch(i * size, chunk.len()), chunk)).collect();
    let batches: Vec<_> = work.into_par_iter().with_max_len(1).map(|(batch, chunk)| advance_batch(env, chunk, batch)).collect();
    for batch in batches {
        state.apply(batch);
    }
}

fn advance_batch(env: &MovementEnv<'_>, divisions: &mut [Division], mut state: MovementBatch<'_>) -> MovementOutput {
    for (row, d) in divisions.iter_mut().enumerate() {
        let i = state.start + row;
        if env.airborne_mask.get(i).copied().unwrap_or(false) {
            if let Some(slot) = state.fought_hour.get(i) {
                slot.store(u32::MAX, Relaxed);
            }
            if let Some(slot) = state.engaged.get_mut(row) {
                *slot = 0;
            }
            if let Some(slot) = state.previous_front.get_mut(row) {
                *slot = u32::MAX;
            }
            continue;
        }
        let loc = d.loc as usize;
        let strength_before = d.strength;
        // Where it fought this hour (phase 1) becomes who holds the line next hour.
        let fought_at = state.fought_hour.get(i).map_or(u32::MAX, |slot| {
            let p = slot.load(Relaxed);
            if p != u32::MAX {
                slot.store(u32::MAX, Relaxed);
            }
            p
        });
        if let Some(slot) = state.engaged.get_mut(row) {
            *slot = (fought_at != u32::MAX && d.strength > 0) as u8;
        }
        if let Some(slot) = state.previous_front.get_mut(row) {
            *slot = if d.strength > 0 { fought_at } else { u32::MAX };
        }
        if fought_at != u32::MAX {
            if let Some(day) = state.fought_day.get_mut(row) {
                *day = (*day).min(fought_at);
            }
            if d.strength > 0 {
                if let Some(slot) = state.combat_hours.get_mut(row) {
                    *slot += 1;
                }
                if let Some(&(strength, held)) = env.issued_equipment.get(i) {
                    let factor = d.strength.clamp(0, strength.max(0)) as f64 / strength.max(1) as f64;
                    if let Some(slot) = state.named_equipment_hours.get_mut(row) {
                        *slot += factor;
                    }
                    if let Some(row) = state.equipment_hours.get_mut(row) {
                        for (h, n) in row.iter_mut().zip(held) {
                            *h += n.max(0) as f64 * factor;
                        }
                    }
                }
            }
        }
        if d.strength <= 0 {
            continue;
        }
        if state.at_sea.get(row).copied().unwrap_or(false) {
            settle_sea_division(row, d, env, &mut state);
            continue;
        }
        settle_land_division(row, loc, strength_before, fought_at, d, env, &mut state);
    }
    state.output
}

fn settle_sea_division(row: usize, d: &mut Division, env: &MovementEnv<'_>, state: &mut MovementBatch<'_>) {
    let i = state.start + row;
    let st = env.move_inputs.st;
    let n = env.move_inputs.controller.len();
    let absolute_hour = env.today * 24 + env.start_hour + to_u32(env.hour);
    // Own-index writes only, after the combat barrier.
    // Original-port ownership and attacks do not affect a voyage.
    let fresh = state.take_damage(i);
    if fresh.1 > 0 && d.owner.index() < st.n_countries {
        let manpower = state.manpower_cost(env, d);
        state.output.manpower.push((d.owner.index(), (fresh.1 as i64).saturating_mul(manpower)));
    }
    let Some(carry) = state.dmg_carry.get_mut(row) else { return };
    let total = (fresh.0 + carry.0, fresh.1 + carry.1);
    *carry = (total.0 % 1000, total.1 % 1000);
    // Casualties at sea settle like those on land: experience, returned men.
    if total.1 / 1000 > 0 && d.owner.index() < st.n_countries {
        let lost = (total.1 / 1000).min(d.strength.max(0));
        if let Some(slot) = state.lost_day.get_mut(row) {
            *slot += lost;
        }
        state.output.equipment_losses.push(LandEquipmentHourLoss {
            victim: to_u32(i),
            hour: absolute_hour,
            before: d.strength,
            after: d.strength - lost,
        });
        let support = support_companies::support_with_ability(
            env.tc
                .get(d.owner.index())
                .and_then(|t| t.get(d.template_id as usize))
                .copied()
                .flatten()
                .map_or_else(Default::default, |c| c.support),
            d.id,
            env.ability_combat,
        );
        let manpower = state.manpower_cost(env, d);
        let roll = rng::unit(
            Stream::LandMovement,
            &[u64::from(env.today), u64::from(env.start_hour) + env.hour as u64, u64::from(d.id), u64::from(d.owner.raw())],
        );
        let returned = settle_casualties(d, lost, &support, st.defines.experience_loss_factor, manpower, roll);
        if returned > 0 {
            state.output.trickle.push((d.owner.index(), returned));
        }
    }
    d.org = (d.org - total.0 / 1000).max(0);
    d.strength = (d.strength - total.1 / 1000).max(0);
    let target = env.sea_targets.get(i).copied().unwrap_or(NO_HOP) as usize;
    if d.strength > 0
        && d.org >= combat::ATTACK_MIN_ORG
        && env.sea_arrivals.iter().any(|&(j, _)| j == i)
        && target < n
        && env.landing_permitted.get(i).copied().unwrap_or(false)
    {
        d.loc = to_u32(target);
        d.next = NO_HOP;
        d.progress_m = 0;
        d.order = NO_HOP;
        d.order_slot = NO_SLOT;
        d.front = CountryId(NONE);
        d.entrenchment = 0;
        if let Some(slot) = state.at_sea.get_mut(row) {
            *slot = false;
        }
        let power = div_power(env.tc, env.named_combat, d, &st.defines);
        state.output.province_changes.push((target, power.0, power.1, 1));
        state.output.moved = true;
    }
}

fn settle_land_division(
    row: usize,
    loc: usize,
    strength_before: i32,
    fought_at: u32,
    d: &mut Division,
    env: &MovementEnv<'_>,
    state: &mut MovementBatch<'_>,
) {
    let i = state.start + row;
    let st = env.move_inputs.st;
    let controller = env.move_inputs.controller;
    let incoming = env.move_inputs.incoming;
    let supply = env.move_inputs.supply;
    let supply_ratio = env.move_inputs.supply_ratio;
    let weather = env.move_inputs.weather;
    let wars = env.move_inputs.wars;
    let passage = env.move_inputs.passage;
    let paradrops = env.move_inputs.paradrops;
    let absolute_hour = env.today * 24 + env.start_hour + to_u32(env.hour);

    let march = env
        .ability_march
        .binary_search_by_key(&d.id, |r| r.0)
        .ok()
        .and_then(|k| env.ability_march.get(k))
        .map_or_else(Default::default, |r| r.1);
    // An ability's `attrition` scales this hour's attrition sources.
    let attrition_scale = if march.attrition != 0.0 { (1.0 + march.attrition as f64).max(0.0) } else { 1.0 };
    if let Ok(p) = env.province_attrition.binary_search_by_key(&d.loc, |&(p, _)| p)
        && let Some(&(_, amount)) = env.province_attrition.get(p)
        && amount.is_finite()
        && amount > 0.0
        && let Some(slot) = state.attrition_hours.get_mut(row)
    {
        *slot += amount as f64 * attrition_scale;
    }
    if let Some(c) = combat::controller_penalty(env.controller_penalties, d.loc, d.owner.raw())
        && c.attrition.is_finite()
        && c.attrition > 0.0
        && let Some(slot) = state.attrition_hours.get_mut(row)
    {
        *slot += c.attrition as f64 * attrition_scale;
    }
    // The stack that won a province marches in, starting halfway (it
    // fought its way to the border), at some cost in organisation.
    let target = env.advance.get(loc).copied().unwrap_or(NO_HOP);
    let advancing = target != NO_HOP
        && controller.get(target as usize).copied() == Some(d.owner)
        && controller.get(loc).copied() == Some(d.owner)
        && d.org >= st.defines.advance_min_org
        && d.progress_m == 0;
    // This hour's battle damage, taken off below; the
    // accumulators start the next hour at zero.
    let fresh = state.take_damage(i);
    let in_battle = fresh != (0, 0);
    if fresh.1 > 0 && d.owner.index() < st.n_countries {
        let manpower = state.manpower_cost(env, d);
        let earned = (fresh.1 as i64).saturating_mul(manpower);
        state.output.manpower.push((d.owner.index(), earned));
    }
    // Whole points of damage now; the rest carries over.
    let Some(carry) = state.dmg_carry.get_mut(row) else { return };
    let total = (fresh.0 + carry.0, fresh.1 + carry.1);
    *carry = (total.0 % 1000, total.1 % 1000);
    let dmg = (total.0 / 1000, total.1 / 1000);
    // Positive local supply can still be below the division's
    // demand. Skip only when the hourly shortage/grace state
    // is already fully recovered as well as organisation.
    let idle = d.next == NO_HOP
        && d.org >= FULL
        && incoming.get(loc).copied().unwrap_or(0) == 0
        && !in_battle
        && controller.get(loc).copied() == Some(d.owner)
        && supply.get(loc).copied().unwrap_or(0) > 0
        && supply_ratio.get(loc).copied().unwrap_or(0) == aoww_types::cast::to_u16(FULL)
        && d.supply_lack == 0
        && d.supply_grace_left >= st.defines.supply_grace;
    if idle && !advancing && !acclimatization::needs_tick(d, weather.get(loc).copied().unwrap_or(WeatherCondition::Clear)) {
        return;
    }
    // The strength it loses now: the experienced soldiers among them are gone (a
    // field hospital saves some), and a share of the men returns to the pool.
    if dmg.1 > 0 && d.owner.index() < st.n_countries {
        let lost = dmg.1.min(d.strength.max(0));
        if let Some(slot) = state.lost_day.get_mut(row) {
            *slot += lost;
        }
        state.output.equipment_losses.push(LandEquipmentHourLoss {
            victim: to_u32(i),
            hour: absolute_hour,
            before: d.strength,
            after: d.strength - lost,
        });
        let support = support_companies::support_with_ability(
            env.tc
                .get(d.owner.index())
                .and_then(|t| t.get(d.template_id as usize))
                .copied()
                .flatten()
                .map_or_else(Default::default, |c| c.support),
            d.id,
            env.ability_combat,
        );
        let manpower = state.manpower_cost(env, d);
        let roll = rng::unit(
            Stream::LandMovement,
            &[u64::from(env.today), u64::from(env.start_hour) + env.hour as u64, u64::from(d.id), u64::from(d.owner.raw())],
        );
        let returned = settle_casualties(d, lost, &support, st.defines.experience_loss_factor, manpower, roll);
        if returned > 0 {
            state.output.trickle.push((d.owner.index(), returned));
        }
    }
    let combat = env
        .named_combat
        .get(&d.id)
        .copied()
        .or_else(|| env.tc.get(d.owner.index()).and_then(|t| t.get(d.template_id as usize)).copied().flatten());
    let before = combat::power_from_stats(combat.as_ref(), d, &st.defines);
    if advancing && d.next != target {
        d.next = target;
        d.progress_m = edge_length(st, d.loc, target) / 2;
        if !march.keep_dig_in {
            d.entrenchment = 0;
        }
        let cost = if d.directive == TacticalDirective::ForceAttack {
            st.defines.advance_org_cost * 150 / 100
        } else {
            st.defines.advance_org_cost
        };
        d.org = d.org * (100 - cost) / 100;
    }
    let fuel_ratio = env.division_fuel.get(i).copied().flatten().unwrap_or(1000);
    let belligerent = env
        .volunteer_belligerents
        .binary_search_by_key(&d.id, |r| r.0)
        .ok()
        .and_then(|k| env.volunteer_belligerents.get(k))
        .map_or(d.owner.raw(), |r| r.1);
    let retreating = combat::forced_retreat_required(st, controller, wars, passage, paradrops, d, belligerent);
    let command_speed = env.hq_speed.binary_search_by_key(&d.id, |r| r.0).ok().and_then(|k| env.hq_speed.get(k)).map_or(0.0, |r| r.1);
    let mods = env.country_mods.get(d.owner.index());
    combat::move_division(
        env.move_inputs,
        d,
        MoveUnit {
            dmg,
            in_battle,
            climate_in_battle: fought_at != u32::MAX,
            tc: combat,
            hour: absolute_hour,
            fuel_ratio,
            belligerent,
            hq_speed: command_speed,
            ability: AbilityMarch { heat_attrition: march.heat_attrition + mods.map_or(0.0, |m| m.heat_attrition), ..march },
            org_regain_factor: mods.map_or(0.0, |m| m.army_morale + m.army_org_regain + m.local_org_regain),
            marine_grace: mods.map_or(0, |m| aoww_types::cast::f32_to_u16(m.extra_marine_supply_grace.max(0.0))),
            special_forces_grace: mods.map_or(0, |m| aoww_types::cast::f32_to_u16(m.special_forces_no_supply_grace.max(0.0))),
            winter_attrition_factor: mods.map_or(0.0, |m| m.winter_attrition),
            low_org_loss_factor: mods.map_or(0.0, |m| m.org_loss_at_low_org),
            strength_factor: mods.map_or(0.0, |m| m.army_strength_factor)
                + division_bonus(env.unit_medals_awarded, env.medal_defs, d.id, mods.map_or(0.0, |m| m.unit_medal_effectiveness))[3],
            armor_speed_factor: mods.map_or(0.0, |m| m.army_armor_speed_factor),
            org_flat: mods.map_or(0.0, |m| m.army_org_flat),
            retreat_speed_factor: mods.map_or(0.0, |m| m.army_retreat_speed_factor),
        },
    );
    let loc_controller = controller.get(loc).copied().unwrap_or(CountryId(NONE));
    if retreating && d.strength > 0 && d.loc as usize != loc && wars.at_war(loc_controller.raw(), belligerent) {
        state.output.retreat_credit.push((absolute_hour, to_u32(loc), loc_controller.raw(), d.owner.raw(), belligerent, d.id));
    }
    if strength_before > 0 && d.strength <= 0 && template_of(env.templates, d).is_some_and(|t| t.is_army_hq) {
        let new_controller = controller.get(d.loc as usize).copied().unwrap_or(CountryId(NONE));
        state.output.hq_deaths.push((to_u32(i), absolute_hour, d.loc, new_controller.raw()));
    }
    let after = combat::power_from_stats(combat.as_ref(), d, &st.defines);
    if d.loc as usize != loc {
        state.output.province_changes.push((loc, -before.0, -before.1, -1));
        state.output.province_changes.push((d.loc as usize, after.0, after.1, 1));
        state.output.moved = true;
    } else {
        // A division destroyed in place leaves the index.
        if d.strength <= 0 {
            state.output.moved = true;
        }
        if after != before {
            state.output.province_changes.push((loc, after.0 - before.0, after.1 - before.1, 0));
        }
    }
}
