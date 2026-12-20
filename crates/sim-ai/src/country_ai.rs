//! Country-level AI: construction, war declarations with guarantees, and
//! capitulation.
//!
//! Every decision is evaluated for all countries in parallel from the same
//! read-only view of the world, then applied sequentially in country order, so
//! results never depend on the number of threads.
//!
//! These are simplified rules written for this prototype, not the game's.

use crate::ai_air::{ai_air_supply, ai_form_air_wings, ai_peace_training};
use crate::ai_airborne::airborne_operations;
use crate::ai_build::ai_fort_heap;
use crate::ai_build::ai_infrastructure_project_in;
use crate::ai_build_strategy::ReservedSlots;
use crate::ai_joint_operations::ai_joint_operations;
use crate::ai_naval::naval_operations;
use crate::country_ai::diplomacy_war::ai_tactical_directives;
use crate::country_ai::diplomacy_war::check_capitulations;
use crate::country_ai::diplomacy_war::expire_truces;
use crate::country_ai::diplomacy_war::finish_justifications;
use crate::country_ai::diplomacy_war::justify_days;
use crate::country_ai::diplomacy_war::justify_tension;
use crate::country_ai::diplomacy_war::pick_war;
use crate::country_ai::diplomacy_war::use_wargoals;
use crate::national::{self, Outlook};
use crate::{AI_RULES_BUILD, AiHost};
pub use aoww_country::ai::{
    BuildingKind, CONSUMER_GOODS, CONVERSION_COST_SHARE, CONVERT_PROVINCE, Construction, Event, MAX_FACTORIES_PER_PROJECT, Project,
    WarRecord,
};
use aoww_country::ai::{
    CIVIL_WAR_INTERVENTION_TENSION, GUARANTEE_RANGE, GUARANTEE_TENSION, JUSTIFY_PP, JUSTIFY_TENSION_MAJOR, JUSTIFY_TENSION_MINOR,
    MAX_FACTORIES_PER_STATE, TRUCE_CHECK_DAYS, WAR_COOLDOWN_DAYS, WAR_EVAL_DAYS, WarCandidateInput, build_queue_allocation,
    declare_war_tension as pure_declare_war_tension, guarantee_join_tension as pure_guarantee_join_tension, justify_duration_days,
    justify_tension as pure_justify_tension, train_spoils_shares, war_candidate_score,
};
pub use aoww_country::politics::Ideology;
use aoww_data::modifiers::energy_scaled_positive_modifier;
use aoww_diplomacy::tension::TensionCause;
use aoww_types::{CountryId, NONE};
use aoww_world::World;
use rayon::prelude::*;

mod construction;

/// What one country decides today; applied later in country order.
#[derive(Default)]
pub(super) struct Decision {
    construction: Construction,
    build_queue: Option<Vec<Project>>,
    declare_on: Option<u16>,
}

pub fn construction_free_factories(w: &World, host: &dyn aoww_ai_api::AiConstructionHost, c: u16, civ: i64) -> i64 {
    // Use the same commitments as trade and intelligence queries: pending
    // operation preparation must not reuse its reserved factories in construction.
    host.free_civs(w, CountryId(c), civ).max(0)
}

/// Factories each project of a player's queue gets today: in order, at
/// most `MAX_FACTORIES_PER_PROJECT` each, until the free ones run out.
pub fn build_allocation(w: &World, host: &dyn AiHost, c: u16, civ: i64) -> Vec<i64> {
    let free = construction_free_factories(w, host, c, civ);
    build_queue_allocation(free, w.production.build_queue.get(c as usize).map_or(0, Vec::len))
}

/// Whether `builder` may start a construction in `state`: it owns the
/// state, or the state belongs to a subject whose tier allows the master
/// to build for it (vanilla `can_master_build_for_us`).
pub fn master_build_allowed(w: &World, builder: u16, state: u32) -> bool {
    let Some(&owner) = w.state_owner.get(state as usize) else { return false };
    // Building happens where the builder's or its subject's own troops hold the state.
    let holder = aoww_types::CountryId(aoww_world::state_holder(w, state as usize));
    if holder == builder {
        return true;
    }
    if holder != owner {
        return false;
    }
    if w.diplomacy.subjects.overlord.get(owner.index()).copied().flatten() != Some(builder) {
        return false;
    }
    w.diplomacy
        .subjects
        .autonomy_state
        .get(owner.index())
        .is_some_and(|tier| w.st.autonomy_states.iter().find(|t| t.id == *tier).is_some_and(|t| t.can_master_build_for_us))
}

/// Free building slots in a state, less what the queue will build there.
/// The overlord counts the subject states it may build in too.
pub fn free_slots(w: &World, host: &dyn AiHost, c: u16, state: u32, kind: BuildingKind) -> i32 {
    let s = state as usize;
    let queue = w.production.build_queue.iter().flatten();
    if c as usize >= w.production.build_queue.len() || !master_build_allowed(w, c, state) {
        return 0;
    }
    if !kind.takes_slot() {
        // Forts and infrastructure do not use the state's building slots.
        return 1;
    }
    let queued = aoww_types::cast::to_i32(queue.clone().filter(|p| p.state == state && p.kind.takes_slot() && !p.repair).count());
    let slots = state_building_slots(w, host, s) - state_used_slots(w, host, s) - queued - host.catalog_reserved_slots(w, s);
    if kind == BuildingKind::AirBase {
        let air_queued = aoww_types::cast::to_i32(queue.clone().filter(|p| p.state == state && p.kind == kind && !p.repair).count());
        let damaged: i32 =
            w.strategic.nuclear_building_damage.iter().filter(|d| d.state as usize == s && d.kind == kind).map(|d| d.levels as i32).sum();
        slots.min(10 - w.buildings.state_air_base.get(s).copied().unwrap_or(0) as i32 - damaged - air_queued)
    } else {
        slots
    }
}

/// How many levels may be added at this exact map location, accounting
/// for projects already queued there as well as completed levels.
pub fn queueable_levels(w: &World, host: &dyn AiHost, c: u16, state: u32, province: u32, kind: BuildingKind) -> i32 {
    let available = queueable_levels_base(w, host, c, state, province, kind);
    if available <= 0 || kind == BuildingKind::Railway {
        return available;
    }
    let s = state as usize;
    if host.catalog_exclusive_conflict(w, s, province, kind.vanilla_id()) {
        return 0;
    }
    let hard = match kind {
        BuildingKind::LandFort | BuildingKind::CoastalFort | BuildingKind::AirBase | BuildingKind::NavalBase => 10,
        BuildingKind::Infrastructure => 5,
        BuildingKind::AntiAir | BuildingKind::Radar => 15,
        BuildingKind::SupplyHub | BuildingKind::EnergyInfrastructure | BuildingKind::IndustrialInfrastructure => 1,
        _ => {
            w.st.buildings
                .defs
                .get(kind.vanilla_id())
                .filter(|d| d.state_cap_known)
                .map_or(MAX_FACTORIES_PER_STATE, |def| def.state_max.max(0))
        }
    };
    let limit = host.catalog_building_limit(w, s, province, kind.vanilla_id(), hard);
    let existing = host.catalog_existing_levels(w, s, province, kind.vanilla_id());
    let queued = aoww_types::cast::to_i32(
        w.production
            .build_queue
            .iter()
            .flatten()
            .filter(|p| p.state == state && p.kind == kind && !p.repair && (province == 0 || p.province == province))
            .count(),
    );
    available.min(limit - existing - queued).max(0)
}

/// Damaged levels that still need a repair project. This is the number
/// shown on the player's action button, so repeated clicks show zero.
pub fn unqueued_repair_levels(w: &World, host: &dyn AiHost, c: u16) -> usize {
    let queued = w.production.build_queue.get(c as usize).map_or(0, |queue| queue.iter().filter(|p| p.repair).count());
    damaged_building_levels(w, host, c).saturating_sub(queued).saturating_add(host.catalog_repair_projects_count(w, CountryId(c), None))
}

pub fn queue_state_repairs_check(w: &World, host: &dyn AiHost, c: u16, state: u16) -> Result<(), String> {
    if w.alive.get(c as usize) != Some(&true)
        || state as usize >= w.st.states.len()
        || aoww_types::CountryId(aoww_world::state_holder(w, state as usize)) != c
    {
        return Err("state is not controlled by this country".into());
    }
    let count = repair_projects_in(w, host, c, Some(state)).len() + host.catalog_repair_projects_count(w, CountryId(c), Some(state));
    if count == 0 {
        return Err("no unqueued damaged buildings in this state".into());
    }
    if w.production.build_queue.get(c as usize).is_none_or(|q| q.len().saturating_add(count) > u16::MAX as usize + 1) {
        return Err("construction queue identity exhausted".into());
    }
    Ok(())
}

/// Civilian factories free for construction (after consumer goods) and
/// the construction speed multiplier.
pub fn construction_budget(w: &World, host: &dyn AiHost, c: u16, civ: i64) -> (i64, f64) {
    (construction_free_factories(w, host, c, civ), construction_speed_at_energy(w, c, host.energy_class_coverage(w, CountryId(c))))
}

/// Damaged levels under this country's control, including ones already
/// queued for repair. The live counters are what production and combat use.
pub fn damaged_building_levels(w: &World, host: &dyn aoww_ai_api::AiConstructionHost, c: u16) -> usize {
    let buildings: usize =
        w.st.states
            .iter()
            .enumerate()
            .filter(|(s, _)| aoww_types::CountryId(aoww_world::state_holder(w, *s)) == c)
            .map(|(s, state)| {
                let forts: usize = state
                    .provinces
                    .iter()
                    .filter(|&&p| w.controller.get(p as usize).copied() == Some(CountryId(c)))
                    .map(|&p| w.buildings.land_fort_damage.get(p as usize).copied().unwrap_or(0) as usize)
                    .sum();
                aoww_types::cast::to_usize(w.buildings.state_civ_damage.get(s).copied().unwrap_or(0).max(0))
                    + aoww_types::cast::to_usize(w.buildings.state_mil_damage.get(s).copied().unwrap_or(0).max(0))
                    + forts
            })
            .sum();
    buildings
        + host.repairable_railway_segments(w, CountryId(c)).iter().map(|&(_, _, _, damage)| damage as usize).sum::<usize>()
        + w.strategic
            .special_projects
            .sp_facilities
            .iter()
            .filter(|f| f.damage > 0 && w.controller.get(f.province as usize) == Some(&CountryId(c)))
            .count()
        + w.strategic
            .nuclear_reactors
            .iter()
            .filter(|r| aoww_types::CountryId(aoww_world::state_holder(w, r.state as usize)) == c)
            .map(|r| r.damaged as usize + usize::from(r.damage_fraction > 0))
            .sum::<usize>()
        + w.strategic
            .nuclear_building_damage
            .iter()
            .filter(|d| {
                if host.nuclear_damage_is_provincial(d.kind) {
                    w.controller.get(d.province as usize) == Some(&CountryId(c))
                } else {
                    aoww_types::CountryId(aoww_world::state_holder(w, d.state as usize)) == c
                }
            })
            .map(|d| d.levels as usize)
            .sum::<usize>()
}

/// Queue every unqueued damaged level in state/province order. Repairs
/// precede new construction, but each existing project's progress stays
/// with that project when it moves down the queue.
pub fn queue_repairs(w: &mut World, host: &dyn AiHost, c: u16) -> usize {
    queue_repairs_in(w, host, c, None)
}

pub fn queue_state_repairs(w: &mut World, host: &dyn AiHost, c: u16, state: u16) -> usize {
    if queue_state_repairs_check(w, host, c, state).is_err() {
        return 0;
    }
    queue_repairs_in(w, host, c, Some(state))
}

/// One day of a player's construction queue; finished factories are
/// added to their state. Projects in a subject's territory build for the
/// subject (vanilla `can_master_build_for_us` tiers) and cost the subject
/// autonomy: `MASTER_BUILD_AUTONOMY_FACTOR` points per 100 construction
/// points invested.
pub fn run_build_queue(w: &mut World, host: &dyn AiHost, c: u16, civ: i64) {
    let total = host.economy(w).get(c as usize).map_or(civ, |e| e.1);
    let coverage = host.civilian_construction_coverage_for(w, CountryId(c), total);
    let cp_per_factory = w.st.defines.factory_speeds_at_energy(coverage)[0];
    let budget = construction_free_factories(w, host, c, civ);
    run_build_queue_with_cp(w, host, c, budget, cp_per_factory, coverage);
}

/// Shared AI/player executor; daily country AI supplies one energy snapshot for all queues.
pub(super) fn run_build_queue_with_cp(w: &mut World, host: &dyn AiHost, c: u16, budget: i64, cp_per_factory: f64, coverage: f32) {
    construction::run_build_queue_with_cp(w, host, c, budget, cp_per_factory, coverage)
}

/// Finishes one project: raises the level of what it was building. Every
/// kind has a real effect — factories and dockyards produce, air bases
/// take wings, refineries make oil and rubber, infrastructure carries
/// supply, forts defend. A provincial project builds in its province; a
/// state one in every province or in the state's counters. Returns
/// whether the level could still be raised.
pub fn complete_project(w: &mut World, host: &dyn AiHost, c: u16, p: Project) -> bool {
    construction::complete_project(w, host, c, p)
}

pub(super) fn queueable_levels_base(w: &World, host: &dyn AiHost, c: u16, state: u32, province: u32, kind: BuildingKind) -> i32 {
    construction::queueable_levels_base(w, host, c, state, province, kind)
}

/// The daily country-level AI step.
pub fn country_ai(w: &mut World, host: &dyn AiHost) {
    let _ = try_country_ai(w, host);
}

pub fn try_country_ai(w: &mut World, host: &dyn AiHost) -> Result<(), String> {
    let _profile = host.profile_phase("call.country_ai");
    let _runtime = host.hot_profile_named("call.country_ai");
    {
        let _profile = host.profile_phase("country_ai.expire_decisions");
        let _runtime = host.hot_profile_named("country_ai.expire_decisions");
        host.expire_decisions(w);
    }
    {
        let _profile = host.profile_phase("country_ai.targeted_decisions");
        let _runtime = host.hot_profile_named("country_ai.targeted_decisions");
        host.ai_targeted_decisions(w);
    }
    // World tension no longer rises by itself: focuses and events
    // (`add_named_threat`), justifications and wars raise it, as in the game.
    {
        let _profile = host.profile_phase("country_ai.capitulations");
        let _runtime = host.hot_profile_named("country_ai.capitulations");
        check_capitulations(w, host);
    }
    {
        let _profile = host.profile_phase("country_ai.justifications");
        let _runtime = host.hot_profile_named("country_ai.justifications");
        host.expire_wargoals(w);
        finish_justifications(w, host);
    }
    {
        let _profile = host.profile_phase("country_ai.wargoals");
        let _runtime = host.hot_profile_named("country_ai.wargoals");
        use_wargoals(w, host);
    }
    let outlook = {
        let _runtime = host.hot_profile_named("country_ai.national_strategy");
        national::assess(w, host)
    };
    {
        // Before the tactical directives: a war declared today frees the exercising divisions today.
        let _runtime = host.hot_profile_named("country_ai.peace training");
        ai_peace_training(w, host);
    }
    {
        let _profile = host.profile_phase("country_ai.tactical");
        let _runtime = host.hot_profile_named("country_ai.tactical");
        ai_tactical_directives(w, host, &outlook);
    }
    {
        let _profile = host.profile_phase("country_ai.naval");
        let _runtime = host.hot_profile_named("country_ai.naval");
        {
            let _t = host.hot_profile_named("country_ai.naval: airborne strategy");
            airborne_operations(w, host, &outlook);
            host.ai_railway_guns(w);
        }
        {
            let _t = host.hot_profile_named("country_ai.naval: naval invasions");
            naval_operations(w, host, &outlook);
        }
        {
            let _t = host.hot_profile_named("country_ai.naval: air wings");
            ai_form_air_wings(w, host);
            ai_air_supply(w, host);
        }
        {
            let _t = host.hot_profile_named("country_ai.naval: joint operations");
            ai_joint_operations(w, host);
        }
    }
    if w.day.is_multiple_of(TRUCE_CHECK_DAYS) {
        let _profile = host.profile_phase("country_ai.truces");
        let _runtime = host.hot_profile_named("country_ai.truces");
        expire_truces(w, host);
    }
    // Daily/monthly tension decay (approx 0.1% per month = 1 per mille / 10 days)
    if w.day.is_multiple_of(10) && w.statecraft.world_tension.tension > 0 {
        w.statecraft.ease_world_tension();
    }

    let st = w.st.clone();
    let nc = st.n_countries;
    let economy = {
        let _profile = host.profile_phase("country_ai.economy");
        let _runtime = host.hot_profile_named("country_ai.economy");
        host.economy(w)
    };
    // Reserve costs and consumer goods against the same start-of-phase
    // snapshot for all countries. Earlier completions affect tomorrow's budget.
    let budgets = host.free_civs_by_country(w, &economy);
    let civilian_coverage = {
        let _profile = host.profile_phase("country_ai.energy");
        let _runtime = host.hot_profile_named("country_ai.energy");
        host.civilian_construction_coverages(w, &economy)?
    };
    let cp_rates: Vec<f64> = civilian_coverage.iter().map(|&r| st.defines.factory_speeds_at_energy(r)[0]).collect();
    let power = {
        let _profile = host.profile_phase("country_ai.military_power");
        let _runtime = host.hot_profile_named("country_ai.military_power");
        outlook.iter().zip(&economy).map(|(view, e)| view.power(e.0)).collect::<Vec<_>>()
    };
    let states_of = {
        let _profile = host.profile_phase("country_ai.states");
        let _runtime = host.hot_profile_named("country_ai.states");
        states_by_owner(w)
    };
    let mut land_provinces_by_controller: Vec<Vec<u32>> = vec![Vec::new(); nc];
    for (p, &c) in w.controller.iter().enumerate() {
        if c != NONE
            && c.index() < nc
            && st.is_land(p)
            && let Some(slot) = land_provinces_by_controller.get_mut(c.index())
        {
            slot.push(aoww_types::cast::to_u32(p));
        }
    }
    let neighbours = {
        let _profile = host.profile_phase("country_ai.borders");
        let _runtime = host.hot_profile_named("country_ai.borders");
        if w.day.is_multiple_of(WAR_EVAL_DAYS) { land_neighbours(w) } else { vec![Vec::new(); nc] }
    };

    let this = &*w;
    let decisions: Vec<Decision> = {
        let _profile = host.profile_phase("country_ai.plan");
        let _runtime = host.hot_profile_named("country_ai.plan");
        let reserved = ReservedSlots::new(this.state_owner.len(), &this.production.build_queue);
        (0..aoww_types::cast::to_u16(nc))
            .into_par_iter()
            .map(|c| {
                let ci = c as usize;
                let view = outlook.get(ci).copied().unwrap_or_default();
                let free = budgets.get(ci).copied().unwrap_or(0).max(0);
                let default_con = this.countries.construction.get(ci).copied().unwrap_or_default();
                if this.alive.get(ci) != Some(&true) {
                    return Decision { construction: default_con, ..Default::default() };
                }
                // A player's own queue is run below, in order.
                let (construction, build_queue) = if this.production.build_manual.get(ci) == Some(&true) {
                    (default_con, None)
                } else {
                    let econ = economy.get(ci).copied().unwrap_or_default();
                    let states = states_of.get(ci).map(Vec::as_slice).unwrap_or(&[]);
                    let provs = land_provinces_by_controller.get(ci).map(Vec::as_slice).unwrap_or(&[]);
                    let (construction, queue) = plan_ai_build_queue(this, host, c, econ, free, &view, states, provs, &reserved);
                    (construction, Some(queue))
                };
                let declare_on = pick_war(this, host, c, &view, &power, neighbours.get(ci).map(Vec::as_slice).unwrap_or(&[]));
                Decision { construction, build_queue, declare_on }
            })
            .collect()
    };

    let _profile = host.profile_phase("country_ai.apply");
    let _runtime = host.hot_profile_named("country_ai.apply");
    for (c, d) in decisions.into_iter().enumerate() {
        w.countries.set_construction(c, d.construction);
        if let Some(queue) = d.build_queue {
            w.production.set_build_queue(c, queue);
        }
        if w.alive.get(c) == Some(&true)
            && let (Some(&free), Some(&cp_rate), Some(&cov)) = (budgets.get(c), cp_rates.get(c), civilian_coverage.get(c))
        {
            run_build_queue_with_cp(w, host, aoww_types::cast::to_u16(c), free.max(0), cp_rate, cov);
        }
        // No war straight away: first a war goal is justified, which takes
        // months, costs political power and alarms the world.
        if let Some(target) = d.declare_on
            && w.statecraft.war_goals.justifying.get(c).is_some_and(Option::is_none)
            && w.politics.political_power.get(c).is_some_and(|&pp| pp >= JUSTIFY_PP)
        {
            w.politics.spend_political_power(c, JUSTIFY_PP);
            let due = w.day + justify_days(w, CountryId(aoww_types::cast::to_u16(c)), target);
            w.statecraft.war_goals.set_justifying(c, Some((target, due)));
            let is_major = w.st.major.get(c).copied().unwrap_or(false);
            let tension_add = justify_tension(
                w,
                CountryId(aoww_types::cast::to_u16(c)),
                target,
                if is_major { JUSTIFY_TENSION_MAJOR } else { JUSTIFY_TENSION_MINOR },
            );
            host.add_tension(w, tension_add, TensionCause::Justify, CountryId(aoww_types::cast::to_u16(c)), target);
            w.event_queue.log_event(Event::Justify { country: aoww_types::cast::to_u16(c), target, day: w.day });
        }

        // A country with no AI controller must not spend political power.
        if w.alive.get(c) != Some(&true) || w.session.human_country == Some(aoww_types::cast::to_u16(c)) {
            continue;
        }
        let owner = CountryId(aoww_types::cast::to_u16(c));
        let can_mobilize = w.wars.any(owner.raw())
            || matches!(w.politics.ideology.get(c), Some(Ideology::Fascism | Ideology::Communism))
            || w.statecraft.world_tension.tension >= 200;
        if can_mobilize
            && w.pools.manpower.get(c).is_some_and(|&mp| mp < 250_000)
            && let Some(next_law) = w.pools.conscription_law.get(c).and_then(|l| l.next())
            && host.enact_conscription(w, owner, next_law)
        {
            continue;
        }
        // Revisit vacancies with the strategic review, keeping a mobilization
        // and a diplomatic action in reserve. Never churn an occupied office.
        let reserve = JUSTIFY_PP.saturating_add(w.st.defines.conscription_upgrade_cost_pp.max(0));
        if w.day.is_multiple_of(WAR_EVAL_DAYS)
            && let Some(&pp) = w.politics.political_power.get(c)
            && pp > reserve
        {
            host.fill_advisor_vacancy(w, owner, pp - reserve);
        }
    }
    Ok(())
}

pub(super) fn states_by_owner(w: &World) -> Vec<Vec<u32>> {
    let mut out = vec![Vec::new(); w.st.n_countries];
    for (i, o) in (0..w.state_owner.len()).map(|i| (i, aoww_types::CountryId(aoww_world::state_holder(w, i)))) {
        if o != NONE
            && let Some(slot) = out.get_mut(o.index())
        {
            slot.push(aoww_types::cast::to_u32(i));
        }
    }
    out
}

/// Countries sharing a land border, per country (sorted).
pub fn land_neighbours(w: &World) -> Vec<Vec<u16>> {
    let st = &*w.st;
    let controller = &w.controller;
    let mut pairs: Vec<(u16, u16)> = (0..controller.len())
        .into_par_iter()
        .with_min_len(512)
        .flat_map_iter(|p| {
            let a = controller.get(p).map_or(NONE, |c| c.raw());
            let valid = st.is_land(p) && a != NONE;
            st.map.neighbors(p).iter().filter_map(move |&q| {
                let b = controller.get(q as usize).map_or(NONE, |c| c.raw());
                (valid && st.is_land(q as usize) && b != NONE && b != a).then(|| (a.min(b), a.max(b)))
            })
        })
        .collect();
    pairs.par_sort_unstable();
    pairs.dedup();
    let mut out = vec![Vec::new(); st.n_countries];
    for (a, b) in pairs {
        if let Some(row) = out.get_mut(a as usize) {
            row.push(b);
        }
        if let Some(row) = out.get_mut(b as usize) {
            row.push(a);
        }
    }
    out
}

pub(super) fn construction_speed_at_energy(w: &World, c: u16, coverage: f32) -> f64 {
    let m = w.countries.country_mods.get(c as usize).copied().unwrap_or_default();
    let civ_speed = w.research.tech_civ_speed.get(c as usize).copied().unwrap_or(0.0);
    let bonus = (civ_speed + m.construction_speed + m.construction_powered_speed) as f64;
    (1.0 + energy_scaled_positive_modifier(bonus, coverage)).max(0.1)
}

/// Civilian factories occupied by an agency job, as defined by the game.
pub fn agency_factory_use(w: &World, host: &dyn AiHost, c: u16) -> i64 {
    let Some(agency) = w.people.agency.get(c as usize).and_then(Option::as_ref) else {
        return 0;
    };
    if !agency.created {
        // Transferred operatives may have a holding roster without a creation job.
        return if host.operative_holding_agency(w, CountryId(c)) { 0 } else { w.st.defines.agency_creation_factories as i64 };
    }
    agency
        .building
        .and_then(|(upgrade, _)| w.st.intel_data.upgrades.get(upgrade as usize))
        .map_or(0, |upgrade| upgrade.factories_per_day.max(0) as i64)
}

/// Whether a slot-consuming building still fits in the state (civ, mil,
/// dockyard, air base and refinery share the state's slots, as in the game).
pub fn has_free_slot_for(w: &World, host: &dyn AiHost, _c: u16, s: usize, kind: BuildingKind) -> bool {
    !kind.takes_slot() || state_used_slots(w, host, s) < state_building_slots(w, host, s)
}

/// Slots a state's buildings already use.
pub fn state_used_slots(w: &World, host: &dyn aoww_ai_api::AiConstructionHost, s: usize) -> i32 {
    host.catalog_used_slots(w, s)
        + w.buildings.state_civ.get(s).copied().unwrap_or(0)
        + w.buildings.state_civ_damage.get(s).copied().unwrap_or(0)
        + w.buildings.state_mil.get(s).copied().unwrap_or(0)
        + w.buildings.state_mil_damage.get(s).copied().unwrap_or(0)
        + w.buildings.state_dock.get(s).copied().unwrap_or(0)
        + w.buildings.state_air_base.get(s).copied().unwrap_or(0) as i32
        + w.buildings.state_refinery.get(s).copied().unwrap_or(0)
        + host.reactor_used_slots(w, s)
        + w.buildings.state_rocket_sites.get(s).copied().unwrap_or(0) as i32
        + w.buildings.state_energy_infrastructure.get(s).copied().unwrap_or(0) as i32
        + w.buildings.state_industrial_infrastructure.get(s).copied().unwrap_or(0) as i32
        + w.strategic
            .nuclear_building_damage
            .iter()
            .filter(|d| d.state as usize == s && d.kind.takes_slot())
            .map(|d| d.levels as i32)
            .sum::<i32>()
}

/// Political power a guarantee costs `owner`: 2500, scaled by its `guarantee_cost` (never below zero).
pub fn guarantee_cost(w: &World, owner: CountryId) -> i32 {
    let factor = w.countries.country_mods.get(owner.index()).map_or(0.0, |m| f64::from(m.guarantee_cost));
    aoww_types::cast::f64_to_i32((2_500.0 * (1.0 + factor).max(0.0)).round())
}

pub fn state_building_slots(w: &World, host: &dyn aoww_ai_api::AiConstructionHost, s: usize) -> i32 {
    // The live total already includes history and subsequent script grants.
    let extra = f64::from(w.buildings.state_extra_slots.get(s).copied().unwrap_or_default());
    let added = extra
        + w.countries
            .country_mods
            .get(aoww_types::CountryId(aoww_world::state_holder(w, s)).index())
            .map_or(0.0, |m| f64::from(m.global_building_slots_add));
    aoww_types::cast::f64_to_i32(
        ((MAX_FACTORIES_PER_STATE as f64 + added + host.geographic_state_modifier(w, s, "local_building_slots")).max(0.0)
            * (1.0
                + host.reactor_state_modifier(w, s, "local_building_slots_factor")
                + host.geographic_state_modifier(w, s, "local_building_slots_factor")
                + w.countries
                    .country_mods
                    .get(aoww_types::CountryId(aoww_world::state_holder(w, s)).index())
                    .map_or(0.0, |m| f64::from(m.global_building_slots)))
            .max(0.0))
        .floor()
        .clamp(0.0, i32::MAX as f64),
    )
}

pub(super) fn repair_projects_in(w: &World, host: &dyn aoww_ai_api::AiConstructionHost, c: u16, selected: Option<u16>) -> Vec<Project> {
    let ci = c as usize;
    let Some(build_queue) = w.production.build_queue.get(ci) else {
        return Vec::new();
    };
    let mut repairs = Vec::new();
    for (s, state) in w.st.states.iter().enumerate() {
        if aoww_types::CountryId(aoww_world::state_holder(w, s)) != c || selected.is_some_and(|wanted| wanted as usize != s) {
            continue;
        }
        for (kind, damaged) in [
            (BuildingKind::CivilFactory, w.buildings.state_civ_damage.get(s).copied().unwrap_or(0)),
            (BuildingKind::MilitaryFactory, w.buildings.state_mil_damage.get(s).copied().unwrap_or(0)),
        ] {
            let queued = build_queue.iter().filter(|p| p.repair && p.state == aoww_types::cast::to_u32(s) && p.kind == kind).count();
            for _ in queued..aoww_types::cast::to_usize(damaged.max(0)) {
                repairs.push(Project {
                    state: aoww_types::cast::to_u32(s),
                    province: 0,
                    target_province: 0,
                    rail_level: 0,
                    kind,
                    repair: true,
                    progress: 0,
                });
            }
        }
        for &province in &state.provinces {
            if w.controller.get(province as usize).copied() != Some(aoww_types::CountryId(c)) {
                continue;
            }
            let queued =
                build_queue.iter().filter(|p| p.repair && p.kind == BuildingKind::Infrastructure && p.province == province).count();
            for _ in queued..w.buildings.infra_damage.get(province as usize).copied().unwrap_or(0) as usize {
                repairs.push(Project {
                    state: aoww_types::cast::to_u32(s),
                    province,
                    kind: BuildingKind::Infrastructure,
                    repair: true,
                    ..Default::default()
                });
            }
            let queued = build_queue.iter().filter(|p| p.repair && p.kind == BuildingKind::LandFort && p.province == province).count();
            for _ in queued..w.buildings.land_fort_damage.get(province as usize).copied().unwrap_or(0) as usize {
                repairs.push(Project {
                    state: aoww_types::cast::to_u32(s),
                    province,
                    target_province: 0,
                    rail_level: 0,
                    kind: BuildingKind::LandFort,
                    repair: true,
                    progress: 0,
                });
            }
        }
    }
    for (state, a, b, damaged) in host.repairable_railway_segments(w, CountryId(c)) {
        if selected.is_some_and(|wanted| wanted as u32 != state) {
            continue;
        }
        let queued = build_queue
            .iter()
            .filter(|p| {
                p.repair
                    && p.kind == BuildingKind::Railway
                    && ((p.province == a && p.target_province == b) || (p.province == b && p.target_province == a))
            })
            .count();
        let rail_level = host.railway_edge_level(w, a, b).saturating_add(damaged);
        for _ in queued..damaged as usize {
            repairs.push(Project {
                state,
                province: a,
                target_province: b,
                rail_level,
                kind: BuildingKind::Railway,
                repair: true,
                progress: 0,
            });
        }
    }
    for facility in &w.strategic.special_projects.sp_facilities {
        if facility.damage == 0 || w.controller.get(facility.province as usize) != Some(&aoww_types::CountryId(c)) {
            continue;
        }
        let Some((id, _)) = w.st.special_projects.facilities.iter().find(|(_, spec)| *spec == facility.specialization) else {
            continue;
        };
        let Some(kind) = BuildingKind::facility_from_id(id) else { continue };
        let Some(state) = aoww_world::helpers::state_of_province(w, facility.province) else { continue };
        if selected.is_some_and(|wanted| wanted as usize != state) {
            continue;
        }
        if !build_queue.iter().any(|p| p.repair && p.province == facility.province && p.kind == kind) {
            repairs.push(Project {
                state: aoww_types::cast::to_u32(state),
                province: facility.province,
                kind,
                repair: true,
                ..Default::default()
            });
        }
    }
    for reactor in &w.strategic.nuclear_reactors {
        if selected.is_some_and(|wanted| wanted as u32 != reactor.state) {
            continue;
        }
        if aoww_types::CountryId(aoww_world::state_holder(w, reactor.state as usize)) != c {
            continue;
        }
        let damaged = reactor.damaged as usize + usize::from(reactor.damage_fraction > 0);
        let queued = build_queue.iter().filter(|p| p.repair && p.state == reactor.state && p.kind == reactor.building()).count();
        for _ in queued..damaged {
            repairs.push(Project { state: reactor.state, kind: reactor.building(), repair: true, ..Default::default() });
        }
    }
    for damage in &w.strategic.nuclear_building_damage {
        if damage.kind == BuildingKind::Infrastructure {
            continue;
        }
        if selected.is_some_and(|wanted| wanted as u32 != damage.state) {
            continue;
        }
        if if host.nuclear_damage_is_provincial(damage.kind) {
            w.controller.get(damage.province as usize) != Some(&CountryId(c))
        } else {
            aoww_types::CountryId(aoww_world::state_holder(w, damage.state as usize)) != c
        } {
            continue;
        }
        let queued = build_queue
            .iter()
            .filter(|p| p.repair && p.kind == damage.kind && p.state == damage.state && p.province == damage.province)
            .count();
        for _ in queued..damage.levels as usize {
            repairs.push(Project { state: damage.state, province: damage.province, kind: damage.kind, repair: true, ..Default::default() });
        }
    }
    repairs
}

pub(super) fn queue_repairs_in(w: &mut World, host: &dyn AiHost, c: u16, selected: Option<u16>) -> usize {
    let ci = c as usize;
    let repairs = repair_projects_in(w, host, c, selected);
    let added = repairs.len() + host.queue_catalog_repairs(w, CountryId(c), selected);
    if added > 0 {
        if let Some(((state, kind), progress)) = w.countries.take_construction_target(ci)
            && w.production
                .push_build_project(ci, Project { state, province: 0, target_province: 0, rail_level: 0, kind, repair: false, progress })
        {
            w.countries.clear_construction_progress(ci);
        }
        w.production.prepend_build_projects(ci, repairs);
        w.production.set_build_manual(ci, true);
    }
    added
}

/// Fill enough AI projects to use the available factories, at most 15 per
/// project. The old single-project state is moved into the shared queue so
/// saves made before this change keep their construction progress.
pub(super) fn plan_ai_build_queue(
    w: &World,
    host: &dyn AiHost,
    c: u16,
    (mil, civ, _): (i64, i64, i64),
    free: i64,
    view: &Outlook,
    states: &[u32],
    land_provinces: &[u32],
    reserved: &ReservedSlots,
) -> (Construction, Vec<Project>) {
    let st = &*w.st;
    let mut con = w.countries.construction.get(c as usize).copied().unwrap_or_default();
    let mut queue = w.production.build_queue.get(c as usize).cloned().unwrap_or_default();
    let mut inherited_slot = None;
    if let Some((state, kind)) = con.target.take()
        && (state as usize) < w.st.states.len()
        && aoww_types::CountryId(aoww_world::state_holder(w, state as usize)) == c
    {
        inherited_slot = kind.takes_slot().then_some(state);
        queue.insert(0, Project { state, province: 0, target_province: 0, rail_level: 0, kind, repair: false, progress: con.progress });
    }
    con.progress = 0;

    let wanted = aoww_types::cast::to_usize(((free + MAX_FACTORIES_PER_PROJECT - 1) / MAX_FACTORIES_PER_PROJECT).max(0));
    let mut slots: Vec<aoww_country::ai::StateBuildSlot> = states
        .iter()
        .copied()
        .map(|s| {
            let used = reserved.used(s, inherited_slot);
            aoww_country::ai::StateBuildSlot {
                state: s,
                free_slots: state_building_slots(w, host, s as usize)
                    - state_used_slots(w, host, s as usize)
                    - used
                    - host.catalog_reserved_slots(w, s as usize),
                has_core: aoww_world::helpers::state_has_core(w, CountryId(c), s as usize),
                infra: st.states.get(s as usize).map_or(0, |st_def| st_def.infra),
            }
        })
        .collect();
    let (mut queued_civ, mut queued_mil) = queue.iter().filter(|p| !p.repair).fold((0i64, 0i64), |(a, b), p| match p.kind {
        BuildingKind::MilitaryFactory => (a, b + 1),
        BuildingKind::CivilFactory => (a + 1, b),
        _ => (a, b),
    });
    let ideology = w.politics.ideology.get(c as usize).copied().unwrap_or(Ideology::Neutrality);
    let threatened = aoww_country::ai::is_ai_threatened(w.wars.any(c), w.statecraft.world_tension.tension, ideology);
    let new_ai = st.defines.ai_build_defences && st.ai_legacy.get(c as usize).copied().unwrap_or(0) & AI_RULES_BUILD == 0;
    let at_war = w.wars.any(c);
    let fort_cap = (wanted / 3).max(1);
    let mut forts = queue.iter().filter(|p| p.kind == BuildingKind::LandFort && !p.repair).count();
    let mut fort_heap = (new_ai && threatened && queue.len() < wanted && forts < fort_cap)
        .then(|| ai_fort_heap(w, host, c, at_war, &queue, land_provinces));
    let strategy = (st.ai_legacy.get(c as usize).copied().unwrap_or(0) & AI_RULES_BUILD == 0).then(|| host.build_strategy(w, CountryId(c)));
    let autonomous = st.ai_legacy.get(c as usize).copied().unwrap_or(0) & AI_RULES_BUILD == 0 && w.session.human_country != Some(c);
    let mut consider_recovery = autonomous && !view.capital_threat;
    while queue.len() < wanted {
        if let Some(strategy) = strategy.as_ref().filter(|s| !s.builds.is_empty() || !s.targets.is_empty())
            && let Some(p) = crate::ai_build_strategy::ai_strategy_project(w, host, c, states, &queue, strategy, queue.len() as u64)
        {
            if let Some(slot) = slots.iter_mut().find(|s| s.state == p.state)
                && p.kind.takes_slot()
            {
                slot.free_slots -= 1;
            }
            match p.kind {
                BuildingKind::MilitaryFactory => queued_mil += 1,
                BuildingKind::CivilFactory => queued_civ += 1,
                _ => {}
            }
            if p.kind == BuildingKind::LandFort {
                forts += 1;
            }
            queue.push(p);
            continue;
        }
        if new_ai {
            // Cheap defences first when there is reason to fear a border: at most a third of the
            // queue (at least one) goes to forts, and one infrastructure project is kept going.
            if threatened
                && forts < fort_cap
                && let Some(heap) = fort_heap.as_mut()
                && let Some(std::cmp::Reverse(((level, neg_vp, p), rem))) = heap.pop()
            {
                if rem > 1 {
                    heap.push(std::cmp::Reverse(((level + 1, neg_vp, p), rem - 1)));
                }
                queue.push(Project {
                    state: aoww_world::helpers::state_of_province(w, p).map_or(u32::MAX, |s| aoww_types::cast::to_u32(s)),
                    province: p,
                    target_province: 0,
                    rail_level: 0,
                    kind: BuildingKind::LandFort,
                    repair: false,
                    progress: 0,
                });
                forts += 1;
                continue;
            }
        }
        if consider_recovery {
            consider_recovery = false;
            if let Some(project) = national::recovery_project(w, host, CountryId(c), view, &mut slots, &queue) {
                queue.push(project);
                continue;
            }
        }
        if new_ai
            && !queue.iter().any(|p| p.kind == BuildingKind::Infrastructure)
            && !queue.is_empty()
            && let Some(p) = ai_infrastructure_project_in(w, host, c, states, &queue)
        {
            queue.push(p);
            continue;
        }
        let Some((state, kind)) = aoww_country::ai::pick_factory_slot_and_kind(&mut slots, threatened, civ, mil, queued_civ, queued_mil)
        else {
            break;
        };
        // At severe sustained input loss, keep at most one extra civilian
        // project ahead of new arms lines until the economy reaches parity.
        let kind = if autonomous && view.strained && !view.capital_threat && queued_civ == 0 && civ < mil + queued_mil {
            BuildingKind::CivilFactory
        } else {
            kind
        };
        queue.push(Project { state, province: 0, target_province: 0, rail_level: 0, kind, repair: false, progress: 0 });
        if kind == BuildingKind::MilitaryFactory { queued_mil += 1 } else { queued_civ += 1 }
    }
    (con, queue)
}

#[path = "country_ai/capitulation.rs"]
pub mod capitulation;
#[path = "country_ai/diplomacy_war.rs"]
pub mod diplomacy_war;
