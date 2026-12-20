use super::{NONE, World};
use crate::sim::CountryId;
use crate::sim::air_hour_runtime::clear_air_hour_country;
use crate::sim::captured_army_leaders::reconcile_captured_army_leaders;
use crate::sim::civil_war::civil_war_between;
use crate::sim::civil_war::inherit_civil_war_loser;
use crate::sim::intel_preparation::retire_country_intelligence;
use crate::sim::naval_organization::reconcile_naval_organization;
use crate::sim::naval_ships::reconcile_naval_runtime;
use crate::sim::sea_refuel::clear_sea_refuel_country;
use crate::sim::state_recruitment::inherit_recruitment_country;
use crate::sim::world_autonomy::autonomy_rank;
use crate::sim::world_autonomy::set_subject_autonomy;
use crate::sim::world_map_state::province_has_core;

pub use aoww_world::inspection::{releasable_countries, releasable_states};

pub(crate) fn transfer_state(w: &mut World, i: usize, to: u16) {
    transfer_state_ending_wars(w, i, to, None);
}

/// A limited treaty changes ownership without erasing an occupation still
/// justified by a war outside that treaty. Ordinary script transfers retain
/// their existing unconditional control semantics.
pub(crate) fn transfer_state_ending_wars(w: &mut World, i: usize, to: u16, ending: Option<&[(u16, u16)]>) {
    if std::env::var_os("AOWW_TRACE").is_some()
        && let (Some(st), Some(tag)) = (w.st.states.get(i), w.st.tags.get(to as usize))
    {
        diag!("day {} transfer state {} to {}", w.day, st.id, tag);
    }
    let provinces = w.st.states.get(i).map(|s| s.provinces.clone()).unwrap_or_default();
    for p in provinces {
        let holder = w.controller.get(p as usize).copied().unwrap_or(aoww_types::CountryId::NONE);
        let keep = ending.is_some_and(|pairs| {
            holder != NONE
                && holder != to
                && w.wars.at_war(holder.raw(), to)
                && pairs.binary_search(&(holder.min(aoww_types::CountryId(to)).raw(), holder.max(aoww_types::CountryId(to)).raw())).is_err()
        });
        if w.st.is_land(p as usize)
            && !keep
            && let Some(slot) = w.controller.get_mut(p as usize)
        {
            *slot = aoww_types::CountryId(to);
        }
    }
    if let Some(slot) = w.state_owner.get_mut(i) {
        *slot = aoww_types::CountryId(to);
    }
    if let Some(slot) = w.occupation.state_compliance_owner.get_mut(i) {
        *slot = to;
    }
    let has_core = crate::sim::world_map_state::state_has_core(w, CountryId(to), i);
    if let Some(slot) = w.occupation.state_compliance.get_mut(i) {
        *slot = if has_core { 10_000 } else { 0 };
    }
    reconcile_captured_army_leaders(w);
}

/// `owner` gives `target` back the states it holds that are `target`'s
/// cores. A country that no longer exists comes back with them (its
/// capital the most valuable core province it now holds); `puppet` makes
/// it a subject of `owner`. Returns whether anything was released.
pub(crate) fn release_country(w: &mut World, owner: CountryId, target: u16, puppet: bool) -> bool {
    let states = crate::script::territory::releasable_states(w, owner, target);
    if states.is_empty() {
        return false;
    }
    for &i in &states {
        transfer_state(w, i, target);
    }
    let t = target as usize;
    if let Some(alive_slot) = w.alive.get_mut(t)
        && !*alive_slot
    {
        *alive_slot = true;
        if let Some(cap) = w.capital.get_mut(t) {
            *cap = aoww_types::ProvinceId(u32::MAX);
        }
    }
    // The capital: the most valuable core province the country holds.
    let held_cores =
        |p: usize| w.st.is_land(p) && w.controller.get(p).is_some_and(|&ctrl| ctrl == target) && province_has_core(w, CountryId(target), p);
    let capital_ok = w.capital.get(t).is_some_and(|&cap| cap != u32::MAX && held_cores(cap.index()));
    if !capital_ok {
        let new_cap = aoww_types::ProvinceId(
            (0..w.controller.len())
                .filter(|&p| held_cores(p))
                .max_by_key(|&p| (crate::sim::value_flags::vp_of(w, p), std::cmp::Reverse(p)))
                .map_or(u32::MAX, aoww_types::cast::to_u32),
        );
        if let Some(cap) = w.capital.get_mut(t) {
            *cap = new_cap;
        }
    }
    if puppet {
        let freedom = autonomy_rank(w, "autonomy_puppet").unwrap_or(0.0);
        set_subject_autonomy(w, CountryId(target), owner, "autonomy_puppet", freedom);
    }
    true
}

/// `to` takes over everything `from` holds; `from` leaves the game.
pub(crate) fn annex(w: &mut World, to: u16, from: u16) {
    let mut staged = w.clone();
    if annex_staged(&mut staged, to, from) {
        *w = staged;
    }
}

pub(crate) fn annex_staged(w: &mut World, to: u16, from: u16) -> bool {
    if std::env::var_os("AOWW_TRACE").is_some()
        && let (Some(from_tag), Some(to_tag)) = (w.st.tags.get(from as usize), w.st.tags.get(to as usize))
    {
        diag!("day {} script annex {} by {}", w.day, from_tag, to_tag);
    }
    if to == from || w.alive.get(from as usize) != Some(&true) || w.alive.get(to as usize) != Some(&true) {
        return false;
    }
    // A civil war ends with this annexation: the before-annexation hook
    // runs while the loser still owns everything (wiki: ROOT winner, FROM
    // the annexed country), the war-end hook after on_annex below.
    let civil_war = civil_war_between(w, to, from).is_some();
    if civil_war {
        crate::sim::world_decisions::fire_on_action(w, "on_civil_war_end_before_annexation", to, from);
    }
    if !civil_war {
        clear_sea_refuel_country(w, CountryId(from));
    }
    retire_country_intelligence(w, CountryId(from));
    for c in w.controller.iter_mut() {
        if *c == from {
            *c = aoww_types::CountryId(to);
        }
    }
    for (i, owner) in w.state_owner.iter_mut().enumerate() {
        if *owner == from {
            *owner = aoww_types::CountryId(to);
            if let Some(slot) = w.occupation.state_compliance_owner.get_mut(i) {
                *slot = to;
            }
            let has_core = w.state_grid.state_cores.get(i).is_some_and(|cores| cores.binary_search(&to).is_ok());
            if let Some(slot) = w.occupation.state_compliance.get_mut(i) {
                *slot = if has_core { 10_000 } else { 0 };
            }
        }
    }
    // A civil war ends with the winner taking the loser's forces as its
    // own: divisions keep their templates and unit leaders, wings, fleets,
    // stocks and manpower transfer. Nothing between the two sides of one
    // country counts as captured kit. (Not a civil war: no-op, and the
    // loser's divisions are disbanded below as before.)
    if civil_war {
        if !inherit_civil_war_loser(w, to, from) {
            return false;
        }
    } else {
        if crate::sim::occupation::release_country_garrison(w, CountryId(from)).is_err() {
            return false;
        }
        if inherit_recruitment_country(w, from, to).is_err() {
            return false;
        }
    }
    w.wars.end_all(from);
    crate::sim::war_goal_origins::clear_war_goal_origins_of(w, CountryId(from));
    if let Some(slot) = w.alive.get_mut(from as usize) {
        *slot = false;
    }
    reconcile_naval_organization(w);
    clear_air_hour_country(w, from);
    for d in w.divisions.iter_mut().filter(|d| d.owner == from) {
        d.strength = 0;
    }
    w.event_queue.events.push(crate::country_ai::Event::Capitulation { country: from, annexed_by: to, day: w.day });
    crate::sim::world_decisions::fire_on_action(w, "on_capitulation", from, to);
    crate::sim::world_decisions::fire_on_action(w, "on_annex", to, from);
    if civil_war {
        crate::sim::world_decisions::fire_on_action(w, "on_civil_war_end", to, from);
    }
    reconcile_naval_runtime(w);
    crate::sim::unit_fuel::buffers::reconcile_unit_fuel_buffers(w);
    true
}
