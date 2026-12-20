//! Nuclear production buildings, their damage/repair ledger and daily weapon production.
//! Coefficients come from buildings, technologies and NRAID/NPROJECT defines. Production
//! modifier stacking is a data-derived interpretation pending native-game comparison.
use crate::{Bin, NavalAirHost, state_holder};
use aoww_country::ai::BuildingKind;
use aoww_types::CountryId;
use aoww_world::World;
use std::collections::BTreeSet;

pub use aoww_world::state::nuclear::{NuclearProduction, Reactor};

pub const NUCLEAR_PROGRESS_SCALE: u64 = 1_000_000_000_000;

/// A production gate is distinct from reactor output. Reactor contributions are summed
/// in stable state/kind order; national speed factors multiply that output once.
pub fn nuclear_daily_rate(w: &World, country: CountryId) -> [f64; 2] {
    let Some(mods) = w.countries.country_mods.get(country.index()) else { return [0.0; 2] };
    if w.alive.get(country.index()) != Some(&true) {
        return [0.0; 2];
    }
    let [scale0, scale1] = w.st.defines.nuclear_production_scale;
    let calc = |enable: f32, factor: f32, key: &str, scale: f64| -> f64 {
        if enable <= 0.0 {
            return 0.0;
        }
        let output = reactor_country_modifier(w, country, key);
        let rate = output * (1.0 + factor as f64).max(0.0) / scale;
        if rate.is_finite() { rate.max(0.0) } else { 0.0 }
    };
    [
        calc(mods.nuclear_production, mods.nuclear_production_factor, "nuclear_production_factor", scale0),
        calc(mods.thermonuclear_production, mods.thermonuclear_production_factor, "thermonuclear_production_factor", scale1),
    ]
}

/// Project- and specialization-specific speed bonuses are independent of the
/// global special_project_speed_factor already present in CountryMods.
pub fn special_project_country_speed(w: &World, host: &dyn NavalAirHost, country: CountryId, project: u16) -> f64 {
    let c = country.index();
    let Some(def) = w.st.special_projects.projects.get(project as usize) else { return 0.0 };
    let mut keys: BTreeSet<String> = def.tags.iter().map(|tag| format!("{tag}_speed_factor")).collect();
    keys.insert(format!("{}_speed_factor", def.id));
    if let Some(spec) = w.st.special_projects.specializations.get(def.specialization as usize) {
        keys.insert(format!("{spec}_speed_factor"));
    }
    let keys: Vec<String> = keys.into_iter().collect();
    let mut total = 0.0;
    let mut ideas: Vec<_> = w.politics.ideas.get(c).into_iter().flatten().collect();
    ideas.sort();
    let (advisor, balance) = host.advisor_and_balance_modifiers(w, country);
    let script_sums = host.special_project_script_key_sums(w, country, &keys);
    let researched = w.research.researched.get(c).map_or(&[][..], Vec::as_slice);
    let leader = w.people.country_leaders.get(c).and_then(Option::as_ref);
    let doctrine_progress = w.research.doctrines.doctrine_progress.get(c).map_or(&[][..], Vec::as_slice);
    for (idx, key) in keys.iter().enumerate() {
        total += reactor_country_modifier(w, country, key);
        for (tech, &researched) in w.st.tech.techs.iter().zip(researched) {
            if researched {
                total += tech.special_project_speed_modifiers.get(key).copied().unwrap_or(0.0);
            }
        }
        for id in &ideas {
            total += w.st.idea_data.ideas.get(id.as_str()).and_then(|d| d.modifiers.get(key)).copied().unwrap_or(0.0) as f64;
        }
        for (name, value) in &advisor {
            if name == key {
                total += *value as f64;
            }
        }
        for (name, value) in &balance {
            if name == key {
                total += *value;
            }
        }
        if let Some(leader) = leader {
            for name in &leader.traits {
                for (modifier, value) in w.st.leader_traits.get(name).into_iter().flatten() {
                    if modifier == key {
                        total += *value as f64;
                    }
                }
            }
        }
        for progress in doctrine_progress {
            total += w.st.doctrine_data.nodes.get(&progress.sub).and_then(|d| d.modifiers.get(key)).copied().unwrap_or(0.0) as f64;
        }
        total += script_sums.get(idx).copied().unwrap_or(0.0);
    }
    if total.is_finite() { total } else { 0.0 }
}

pub fn initialize_reactors<'a>(w: &mut World, states_reactors: impl Iterator<Item = (usize, &'a [(String, u8)])>) {
    w.strategic.nuclear_reactors = states_reactors
        .flat_map(|(state, reactors)| {
            reactors.iter().filter_map(move |(id, levels)| {
                let kind = BuildingKind::reactor_from_id(id)?.reactor_index()?;
                Some(Reactor { state: aoww_types::cast::to_u32(state), kind, levels: *levels, ..Default::default() })
            })
        })
        .collect();
    w.strategic.nuclear_reactors.sort_by_key(|r| (r.state, r.kind));
    assert!(nuclear_state_valid(w), "invalid historical nuclear reactor buildings");
}

pub fn reactor_country_modifier(w: &World, country: CountryId, key: &str) -> f64 {
    w.strategic
        .nuclear_reactors
        .iter()
        .filter(|r| state_holder(w, r.state as usize) == country)
        .map(|r| {
            w.st.buildings.defs.get(r.building().vanilla_id()).and_then(|def| def.country_modifiers.get(key)).copied().unwrap_or(0.0)
                * r.working() as f64
        })
        .sum()
}

pub fn reactor_state_modifier(w: &World, state: usize, key: &str) -> f64 {
    w.strategic
        .nuclear_reactors
        .iter()
        .filter(|r| r.state as usize == state)
        .map(|r| {
            w.st.buildings.defs.get(r.building().vanilla_id()).and_then(|def| def.state_modifiers.get(key)).copied().unwrap_or(0.0)
                * r.working() as f64
        })
        .sum()
}

pub fn reactor_used_slots(w: &World, state: usize) -> i32 {
    w.strategic
        .nuclear_reactors
        .iter()
        .filter(|r| r.state as usize == state)
        .filter(|r| w.st.buildings.defs.get(r.building().vanilla_id()).is_some_and(|def| def.shares_slots))
        .map(|r| r.levels as i32)
        .sum()
}

/// Completed levels include damage: rebuilding a damaged reactor requires a repair,
/// and a different reactor in its cap group cannot occupy the same reserved level.
pub fn reactor_build_levels(w: &World, host: &dyn NavalAirHost, country: CountryId, state: usize, kind: BuildingKind, queued: bool) -> i32 {
    if kind.reactor_index().is_none()
        || state >= w.st.states.len()
        || !host.master_build_allowed(w, country, aoww_types::cast::to_u32(state))
    {
        return 0;
    }
    let Some(def) = w.st.buildings.defs.get(kind.vanilla_id()).filter(|d| d.is_nuclear_reactor) else { return 0 };
    if def.disabled_in_dmz && w.state_grid.state_demilitarized.get(state).copied().unwrap_or(false)
        || def.only_coastal
            && !w
                .st
                .states
                .get(state)
                .is_some_and(|st| st.provinces.iter().any(|&p| w.st.map.defs.get(p as usize).is_some_and(|d| d.coastal)))
        || def.dlc_allowed.as_ref().is_some_and(|t| host.script_trigger(w, t, country) != Some(true))
    {
        return 0;
    }
    let source_cap = aoww_types::cast::to_u8(def.state_max.clamp(0, 255));
    let researched = w.research.researched.get(country.index()).map_or(&[][..], Vec::as_slice);
    if def.hide_if_missing_tech
        && !w
            .st
            .tech
            .techs
            .iter()
            .zip(researched)
            .any(|(t, &done)| done && t.enables_buildings.iter().any(|(id, level)| id == kind.vanilla_id() && *level > 0))
    {
        return 0;
    }
    let cap = host.catalog_building_limit(
        w,
        state,
        0,
        kind.vanilla_id(),
        w.st.tech.building_level_cap(researched, kind.vanilla_id(), source_cap) as i32,
    );
    let same_group = |other: BuildingKind| {
        other == kind
            || !def.level_cap_group.is_empty()
                && w.st.buildings.defs.get(other.vanilla_id()).is_some_and(|d| d.level_cap_group == def.level_cap_group)
    };
    let existing: i32 = w
        .strategic
        .nuclear_reactors
        .iter()
        .filter(|r| r.state as usize == state && same_group(r.building()))
        .map(|r| r.levels as i32)
        .sum();
    let reserved = if queued {
        aoww_types::cast::to_i32(
            w.production.build_queue.iter().flatten().filter(|p| p.state as usize == state && !p.repair && same_group(p.kind)).count(),
        )
    } else {
        0
    };
    let slots = if def.shares_slots {
        let queued_slots = if queued {
            aoww_types::cast::to_i32(
                w.production.build_queue.iter().flatten().filter(|p| p.state as usize == state && !p.repair && p.kind.takes_slot()).count(),
            )
        } else {
            0
        };
        host.state_building_slot_free(w, state) - queued_slots
    } else {
        i32::MAX
    };
    (cap - existing - reserved).min(slots).max(0)
}

pub fn change_reactor_levels(w: &mut World, state: usize, kind: BuildingKind, change: i32) -> bool {
    let Some(index) = kind.reactor_index() else { return false };
    let Some(def) = w.st.buildings.defs.get(kind.vanilla_id()).filter(|d| d.is_nuclear_reactor) else { return false };
    if state >= w.st.states.len() {
        return false;
    }
    let other: i32 = w
        .strategic
        .nuclear_reactors
        .iter()
        .filter(|r| r.state as usize == state && r.kind != index)
        .filter(|r| {
            !def.level_cap_group.is_empty()
                && w.st.buildings.defs.get(r.building().vanilla_id()).is_some_and(|d| d.level_cap_group == def.level_cap_group)
        })
        .map(|r| r.levels as i32)
        .sum();
    let cap = (def.state_max - other).clamp(0, 255);
    let position = w.strategic.nuclear_reactors.iter().position(|r| r.state as usize == state && r.kind == index);
    let before = position.and_then(|i| w.strategic.nuclear_reactors.get(i)).map_or(0, |r| i32::from(r.levels));
    let after = aoww_types::cast::to_u8(before.saturating_add(change).clamp(0, cap));
    if before == i32::from(after) {
        return false;
    }
    if after == 0 {
        if let Some(i) = position {
            w.strategic.nuclear_reactors.remove(i);
        }
    } else if let Some(reactor) = position.and_then(|i| w.strategic.nuclear_reactors.get_mut(i)) {
        reactor.levels = after;
        reactor.damaged = reactor.damaged.min(after);
        if reactor.damaged == after {
            reactor.damage_fraction = 0;
        }
    } else {
        w.strategic.nuclear_reactors.push(Reactor {
            state: aoww_types::cast::to_u32(state),
            kind: index,
            levels: after,
            ..Default::default()
        });
        w.strategic.nuclear_reactors.sort_by_key(|r| (r.state, r.kind));
    }
    true
}

pub fn damage_reactor(w: &mut World, state: usize, kind: BuildingKind, damage: f64) -> bool {
    if !damage.is_finite() || damage <= 0.0 {
        return false;
    }
    let Some(r) = w.strategic.nuclear_reactors.iter_mut().find(|r| r.state as usize == state && Some(r.kind) == kind.reactor_index())
    else {
        return false;
    };
    let damage = aoww_types::cast::f64_to_u64((damage * 1000.0).round());
    let total = (r.damage_fraction as u64).saturating_add(damage).min(r.working() as u64 * 1000);
    r.damaged = r.damaged.saturating_add(aoww_types::cast::to_u8(total / 1000)).min(r.levels);
    r.damage_fraction = aoww_types::cast::to_u16(total % 1000);
    true
}

pub fn repair_reactor(w: &mut World, country: CountryId, state: usize, kind: BuildingKind) -> bool {
    if state >= w.st.states.len() || state_holder(w, state) != country {
        return false;
    }
    let Some(r) = w.strategic.nuclear_reactors.iter_mut().find(|r| r.state as usize == state && Some(r.kind) == kind.reactor_index())
    else {
        return false;
    };
    if r.damaged > 0 {
        r.damaged -= 1;
        true
    } else if r.damage_fraction > 0 {
        r.damage_fraction = 0;
        true
    } else {
        false
    }
}

pub fn tick_nuclear_production(w: &mut World) {
    for country in 0..w.st.n_countries {
        if w.strategic.nuclear_production.get(country).is_none_or(|p| p.last_day == Some(w.day)) {
            continue;
        }
        let rate = nuclear_daily_rate(w, CountryId(aoww_types::cast::to_u16(country)));
        if !rate.iter().any(|v| *v > 0.0) {
            continue;
        }
        let Some(production) = w.strategic.nuclear_production.get_mut(country) else {
            continue;
        };
        let Some(stock) = w.strategic.nuclear_stock.get_mut(country) else {
            continue;
        };
        production.last_day = Some(w.day);
        for ((prog, stock_slot), daily) in production.progress.iter_mut().zip(stock.iter_mut()).zip(rate) {
            let total = prog.saturating_add(aoww_types::cast::f64_to_u64((daily * NUCLEAR_PROGRESS_SCALE as f64).round()));
            *stock_slot = stock_slot.saturating_add(aoww_types::cast::to_u32((total / NUCLEAR_PROGRESS_SCALE).min(u64::from(u32::MAX))));
            *prog = total % NUCLEAR_PROGRESS_SCALE;
        }
    }
}

pub fn state_nuclear(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.strategic.nuclear_reactors);
    b.vec_len(&mut w.strategic.nuclear_production, w.st.n_countries);
    if !b.is_err() && !nuclear_state_valid(w) {
        b.fail("invalid nuclear production or reactor state");
    }
}

fn nuclear_state_valid(w: &World) -> bool {
    w.strategic.nuclear_production.len() == w.st.n_countries
        && w.strategic
            .nuclear_production
            .iter()
            .all(|p| p.progress.iter().all(|v| *v < NUCLEAR_PROGRESS_SCALE) && p.last_day.is_none_or(|d| d <= w.day))
        && w.strategic.nuclear_reactors.iter().enumerate().all(|(i, r)| {
            if r.state as usize >= w.st.states.len()
                || r.kind as usize >= BuildingKind::REACTORS.len()
                || r.levels == 0
                || r.damaged > r.levels
                || r.damage_fraction >= 1000
                || r.working() == 0 && r.damage_fraction > 0
                || i.checked_sub(1)
                    .and_then(|prev| w.strategic.nuclear_reactors.get(prev))
                    .is_some_and(|prev| (prev.state, prev.kind) >= (r.state, r.kind))
            {
                return false;
            }
            let Some(def) = w.st.buildings.defs.get(r.building().vanilla_id()).filter(|d| d.is_nuclear_reactor) else {
                return false;
            };
            let group: u32 = w
                .strategic
                .nuclear_reactors
                .iter()
                .filter(|other| other.state == r.state)
                .filter(|other| (other.kind as usize) < BuildingKind::REACTORS.len())
                .filter(|other| {
                    other.kind == r.kind
                        || !def.level_cap_group.is_empty()
                            && w.st
                                .buildings
                                .defs
                                .get(other.building().vanilla_id())
                                .is_some_and(|d| d.level_cap_group == def.level_cap_group)
                })
                .map(|other| other.levels as u32)
                .sum();
            group <= aoww_types::cast::to_u32(def.state_max.max(0))
        })
}
