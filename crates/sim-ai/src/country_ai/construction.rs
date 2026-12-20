//! Construction rule bodies, delegated from World without changing execution order.
use super::{BuildingKind, NONE, Project, World};
use crate::AiHost;
use crate::country_ai::{construction_speed_at_energy, has_free_slot_for, state_building_slots, state_used_slots};
use aoww_types::CountryId;

pub(super) fn run_build_queue_with_cp(world: &mut World, host: &dyn AiHost, c: u16, budget: i64, cp_per_factory: f64, coverage: f32) {
    let speed = construction_speed_at_energy(world, c, coverage);
    let alloc = aoww_country::ai::build_queue_allocation(budget, world.production.build_queue.get(c as usize).map_or(0, Vec::len));
    let catalog_factories = budget.saturating_sub(alloc.iter().sum::<i64>()).max(0);
    let mut queue = world.production.take_build_queue(c as usize);
    let mut i = 0;
    let mut subject_points = vec![0i64; world.st.n_countries];
    queue.retain_mut(|p| {
        let f = alloc.get(i).copied().unwrap_or(0);
        i += 1;
        let s = p.state as usize;
        let owner = world.state_owner.get(s).copied().unwrap_or(CountryId(NONE));
        let province_repair = p.repair && (host.nuclear_damage_is_provincial(p.kind) || p.kind.is_facility());
        let allowed = if province_repair {
            world.controller.get(p.province as usize) == Some(&CountryId(c))
        } else {
            crate::country_ai::master_build_allowed(world, c, p.state)
        };
        if !allowed {
            return false;
        }
        let geographic = host.direct_state_construction_factor(world, s, p.kind, p.repair);
        let geographic = if p.kind == BuildingKind::Railway {
            aoww_world::helpers::state_of_province(world, p.target_province)
                .filter(|&other| other != s)
                .map_or(geographic, |other| (geographic + host.direct_state_construction_factor(world, other, p.kind, p.repair)) / 2.0)
        } else {
            geographic
        };
        let local = (1.0 + host.reactor_state_modifier(world, s, "state_production_speed_buildings_factor")).max(0.0) * geographic;
        let infrastructure = if (p.kind.reactor_index().is_some()
            || matches!(p.kind, BuildingKind::EnergyInfrastructure | BuildingKind::IndustrialInfrastructure))
            && world.st.buildings.defs.get(p.kind.vanilla_id()).is_some_and(|d| d.infrastructure_construction_effect)
        {
            world.st.states.get(s).map_or(1.0, |st| {
                1.0 + st
                    .provinces
                    .iter()
                    .map(|&province| {
                        let p = province as usize;
                        (world.st.infra.get(p).copied().unwrap_or(0) + world.buildings.infra_bonus.get(p).copied().unwrap_or(0) as i32
                            - world.buildings.infra_damage.get(p).copied().unwrap_or(0) as i32)
                            .max(0) as f64
                    })
                    .fold(0.0, f64::max)
                    * 0.2
            })
        } else {
            1.0
        };
        // The `industry_repair_factor` of the country speeds up repairs only.
        let repair = if p.repair {
            (1.0 + world.countries.country_mods.get(c as usize).map_or(0.0, |m| f64::from(m.industry_repair))).max(0.0)
        } else {
            1.0
        };
        // `production_speed_facility_factor` speeds up the special-project facilities only.
        let facility = if p.kind.is_facility() {
            (1.0 + world.countries.country_mods.get(c as usize).map_or(0.0, |m| f64::from(m.facility_build_speed))).max(0.0)
        } else {
            1.0
        };
        let added = aoww_types::cast::f64_to_i64(f as f64 * cp_per_factory * speed * local * infrastructure * repair * facility);
        p.progress = p.progress.saturating_add(added);
        if owner != c
            && added > 0
            && !province_repair
            && let Some(slot) = subject_points.get_mut(owner.index())
        {
            *slot += added;
        }
        if p.progress < host.construction_project_cost(world, CountryId(c), p) {
            return true;
        }
        // A project whose level is already capped drops out rather than
        // sitting at 100% forever.
        complete_project(world, host, c, *p);
        false
    });
    world.production.set_build_queue(c as usize, queue);
    host.run_catalog_build_queue(world, CountryId(c), catalog_factories, cp_per_factory, speed);
    for (subject, &points) in subject_points.iter().enumerate() {
        if points == 0 {
            continue;
        }
        let Some(auto_state) = world.diplomacy.subjects.autonomy_state.get(subject) else {
            continue;
        };
        let Some(tier) = world.st.autonomy_states.iter().find(|t| t.id == *auto_state) else {
            continue;
        };
        let Some(&mods) = world.countries.country_mods.get(subject) else {
            continue;
        };
        let global = (aoww_types::cast::f64_to_f32(tier.autonomy_gain_global_factor) + mods.autonomy_gain_global_factor).max(-1.0);
        let delta = points as f64 / 100.0 * world.st.defines.master_build_autonomy_factor as f64 * (1.0 + global as f64);
        host.add_autonomy_score(world, CountryId(aoww_types::cast::to_u16(subject)), delta);
    }
}

pub(super) fn complete_project(world: &mut World, host: &dyn AiHost, c: u16, p: Project) -> bool {
    let s = p.state as usize;
    if p.repair {
        match p.kind {
            BuildingKind::Infrastructure => {
                if host.repair_nuclear_building(world, CountryId(c), p.state, p.province, p.kind) {
                    return true;
                }
                let province = p.province as usize;
                if !world.st.states.get(s).is_some_and(|st| st.provinces.contains(&p.province))
                    || world.controller.get(province) != Some(&CountryId(c))
                    || world.buildings.infra_damage.get(province).copied().unwrap_or(0) == 0
                {
                    return false;
                }
                world.buildings.repair_infra_damage(province);
                host.refresh_infra_at(world, province);
                return true;
            }
            kind if host.nuclear_damage_kind(kind) => return host.repair_nuclear_building(world, CountryId(c), p.state, p.province, kind),
            kind if kind.reactor_index().is_some() => return host.repair_reactor(world, CountryId(c), s, kind),
            kind if kind.is_facility() => {
                let spec = world.st.special_projects.facility_specialization(kind.vanilla_id());
                if world.controller.get(p.province as usize) != Some(&aoww_types::CountryId(c)) {
                    return false;
                }
                if world.strategic.special_projects.repair_damaged_facility(p.province, spec) {
                    return true;
                }
            }
            BuildingKind::CivilFactory if world.buildings.state_civ_damage.get(s).copied().unwrap_or(0) > 0 => {
                world.buildings.repair_factory(s, false);
                return true;
            }
            BuildingKind::MilitaryFactory if world.buildings.state_mil_damage.get(s).copied().unwrap_or(0) > 0 => {
                world.buildings.repair_factory(s, true);
                return true;
            }
            BuildingKind::LandFort
                if world.st.states.get(s).is_some_and(|st| st.provinces.contains(&p.province))
                    && world.controller.get(p.province as usize).copied() == Some(aoww_types::CountryId(c))
                    && world.buildings.land_fort_damage.get(p.province as usize).copied().unwrap_or(0) > 0 =>
            {
                let prov = p.province as usize;
                let limit = host.catalog_building_limit(world, s, p.province, p.kind.vanilla_id(), 10);
                if world.buildings.land_forts.get(prov).is_none_or(|&n| i32::from(n) >= limit) {
                    return false;
                }
                world.buildings.repair_land_fort(prov);
                return true;
            }
            BuildingKind::Railway => {
                let owner = world.controller.get(p.province as usize).copied().unwrap_or(CountryId(NONE));
                if owner == NONE
                    || !host.railway_build_allowed(world, CountryId(c), p.province, owner)
                    || !host.railway_build_allowed(world, CountryId(c), p.target_province, owner)
                {
                    return false;
                }
                return host.repair_railway_edge(world, p.province, p.target_province);
            }
            _ => return false,
        }
    }
    if p.is_conversion() {
        // The factory of the other kind goes away and the new one takes its place in the state.
        let to_military = p.kind == BuildingKind::MilitaryFactory;
        let from = if to_military { &world.buildings.state_civ } else { &world.buildings.state_mil };
        if from.get(s).copied().unwrap_or(0) <= 0 || world.state_owner.get(s).is_none_or(|&o| o != c) {
            return false;
        }
        world.buildings.convert_factory(s, to_military);
        return true;
    }
    match p.kind {
        BuildingKind::EnergyInfrastructure => {
            if crate::country_ai::queueable_levels(world, host, c, p.state, p.province, p.kind) <= 0 {
                return false;
            }
            world.buildings.add_state_building(s, p.kind);
            true
        }
        BuildingKind::IndustrialInfrastructure => {
            if crate::country_ai::queueable_levels(world, host, c, p.state, p.province, p.kind) <= 0 {
                return false;
            }
            world.buildings.add_state_building(s, p.kind);
            true
        }
        BuildingKind::NavalBase | BuildingKind::SupplyHub => host.complete_logistics_building(world, CountryId(c), p),
        BuildingKind::RocketSite => {
            if host.rocket_site_build_levels(world, CountryId(c), s, false) <= 0 {
                return false;
            }
            world.buildings.add_state_building(s, p.kind);
            true
        }
        kind if kind.reactor_index().is_some() => {
            host.reactor_build_levels(world, CountryId(c), s, kind, false) > 0 && host.change_reactor_levels(world, s, kind, 1)
        }
        kind if kind.is_facility() => {
            world.st.states.get(s).is_some_and(|st| st.provinces.contains(&p.province))
                && world
                    .controller
                    .get(p.province as usize)
                    .is_some_and(|&controller| controller == c || world.state_owner.get(s).is_some_and(|&o| controller == o))
                && host.add_special_project_facility(world, p.province, kind)
        }
        BuildingKind::AntiAir | BuildingKind::Radar => {
            if host.queueable_air_defense_level(world, CountryId(c), s, p.kind) <= 0 {
                return false;
            }
            world.buildings.add_state_building(s, p.kind);
            true
        }
        BuildingKind::CivilFactory
        | BuildingKind::MilitaryFactory
        | BuildingKind::Dockyard
        | BuildingKind::AirBase
        | BuildingKind::Refinery => {
            if !has_free_slot_for(world, host, c, s, p.kind)
                || (p.kind == BuildingKind::AirBase
                    && world.buildings.state_air_base.get(s).copied().unwrap_or(0) as u16
                        + world
                            .strategic
                            .nuclear_building_damage
                            .iter()
                            .filter(|d| d.state as usize == s && d.kind == p.kind)
                            .map(|d| d.levels)
                            .sum::<u16>()
                        >= 10)
            {
                return false;
            }
            world.buildings.add_state_building(s, p.kind);
            true
        }
        BuildingKind::Infrastructure => {
            let Some(provinces) = world.st.states.get(s).map(|st| st.provinces.clone()) else {
                return false;
            };
            let mut raised = false;
            for &q in &provinces {
                let q = q as usize;
                if world.buildings.infra_damage.get(q).copied().unwrap_or(0) > 0 {
                    // Sabotaged levels are rebuilt first.
                    world.buildings.repair_infra_damage(q);
                    host.consume_nuclear_damage_level(world, p.state, aoww_types::cast::to_u32(q), BuildingKind::Infrastructure);
                    raised = true;
                } else if world.buildings.infra_bonus.get(q).copied().unwrap_or(0) as i32 + world.st.infra.get(q).copied().unwrap_or(0) < 5
                {
                    world.buildings.raise_infra_bonus(q);
                    raised = true;
                }
            }
            if raised {
                // Supply and march speed read the derived arrays (only this state's provinces changed).
                for &q in &provinces {
                    host.refresh_infra_at(world, q as usize);
                }
            }
            raised
        }
        BuildingKind::LandFort | BuildingKind::CoastalFort => {
            let q = p.province as usize;
            let controller = world.controller.get(q).copied();
            if !world.st.states.get(s).is_some_and(|st| st.provinces.contains(&p.province))
                || !matches!(controller, Some(p) if p == c || Some(p) == world.state_owner.get(s).copied())
            {
                return false;
            }
            let limit = host.catalog_building_limit(world, s, p.province, p.kind.vanilla_id(), 10);
            let coastal = p.kind != BuildingKind::LandFort;
            let forts = if coastal { &world.buildings.coastal_forts } else { &world.buildings.land_forts };
            let damaged = if coastal { 0 } else { world.buildings.land_fort_damage.get(q).copied().unwrap_or(0) };
            if forts.get(q).is_none_or(|&n| i32::from(n) + i32::from(damaged) >= limit) {
                return false;
            }
            world.buildings.add_fort_level(q, coastal);
            true
        }
        BuildingKind::Railway => {
            let a = p.province;
            let b = p.target_province;
            let owner = world.controller.get(a as usize).copied().unwrap_or(CountryId(NONE));
            if owner == NONE
                || !host.railway_build_allowed(world, CountryId(c), a, owner)
                || !host.railway_build_allowed(world, CountryId(c), b, owner)
                || host.railway_edge_level(world, a, b).saturating_add(host.railway_edge_damage(world, a, b))
                    >= world.st.defines.max_railway_level
            {
                return false;
            }
            host.raise_railway_path(world, &[a, b], 1)
        }
        _ => false,
    }
}

pub(super) fn queueable_levels_base(world: &World, host: &dyn AiHost, c: u16, state: u32, province: u32, kind: BuildingKind) -> i32 {
    let s = state as usize;
    if kind == BuildingKind::Railway {
        return 0;
    }
    if !crate::country_ai::master_build_allowed(world, c, state) {
        return 0;
    }
    if kind == BuildingKind::RocketSite {
        return host.rocket_site_build_levels(world, CountryId(c), s, true);
    }
    if matches!(kind, BuildingKind::EnergyInfrastructure | BuildingKind::IndustrialInfrastructure) {
        let Some(def) = world.st.buildings.defs.get(kind.vanilla_id()) else {
            return 0;
        };
        if def.disabled_in_dmz && world.state_grid.state_demilitarized.get(s).copied().unwrap_or(false)
            || def.only_coastal
                && !world
                    .st
                    .states
                    .get(s)
                    .is_some_and(|st| st.provinces.iter().any(|&p| world.st.map.defs.get(p as usize).is_some_and(|d| d.coastal)))
            || !host.building_dlc_allowed(world, CountryId(c), kind)
        {
            return 0;
        }
        let researched = world.research.researched.get(c as usize).map(Vec::as_slice).unwrap_or(&[]);
        if def.hide_if_missing_tech
            && !world
                .st
                .tech
                .techs
                .iter()
                .zip(researched)
                .any(|(t, &done)| done && t.enables_buildings.iter().any(|(id, n)| id == kind.vanilla_id() && *n > 0))
        {
            return 0;
        }
        let cap =
            world.st.tech.building_level_cap(researched, kind.vanilla_id(), aoww_types::cast::to_u8(def.state_max.clamp(0, 255))) as i32;
        let same_group = |other: BuildingKind| {
            other == kind
                || !def.level_cap_group.is_empty()
                    && world.st.buildings.defs.get(other.vanilla_id()).is_some_and(|d| d.level_cap_group == def.level_cap_group)
        };
        let queued = aoww_types::cast::to_i32(
            world.production.build_queue.iter().flatten().filter(|p| p.state == state && same_group(p.kind) && !p.repair).count(),
        );
        let queued_slots = aoww_types::cast::to_i32(
            world.production.build_queue.iter().flatten().filter(|p| p.state == state && p.kind.takes_slot() && !p.repair).count(),
        );
        let damaged = world
            .strategic
            .nuclear_building_damage
            .iter()
            .filter(|d| d.state == state && same_group(d.kind))
            .map(|d| d.levels as i32)
            .sum::<i32>();
        let completed = [
            (BuildingKind::EnergyInfrastructure, world.buildings.state_energy_infrastructure.get(s).copied().unwrap_or(0)),
            (BuildingKind::IndustrialInfrastructure, world.buildings.state_industrial_infrastructure.get(s).copied().unwrap_or(0)),
        ]
        .into_iter()
        .filter(|(other, _)| same_group(*other))
        .map(|(_, n)| n as i32)
        .sum::<i32>();
        let slots = if def.shares_slots {
            state_building_slots(world, host, s) - state_used_slots(world, host, s) - queued_slots
        } else {
            i32::MAX
        };
        return (cap - completed - damaged - queued).min(slots).max(0);
    }
    if kind.reactor_index().is_some() {
        return host.reactor_build_levels(world, CountryId(c), s, kind, true);
    }
    if kind.is_facility() {
        if !world.st.states.get(s).is_some_and(|st| st.provinces.contains(&province))
            || !matches!(world.controller.get(province as usize).copied(), Some(p) if p == c || Some(p) == world.state_owner.get(s).copied())
        {
            return 0;
        }
        if !host.facility_build_location_allowed(world, province, kind) {
            return 0;
        }
        let queued = world.production.build_queue.iter().flatten().any(|p| p.state == state && p.kind.is_facility() && !p.repair);
        return i32::from(!queued);
    }
    if kind.takes_slot() {
        return crate::country_ai::free_slots(world, host, c, state, kind).max(0);
    }
    let Some(queue) = world.production.build_queue.get(c as usize) else { return 0 };
    if matches!(kind, BuildingKind::AntiAir | BuildingKind::Radar) {
        let available = host.queueable_air_defense_level(world, CountryId(c), s, kind);
        let queued = aoww_types::cast::to_i32(queue.iter().filter(|p| p.state == state && p.kind == kind && !p.repair).count());
        return (available - queued).max(0);
    }
    if kind == BuildingKind::Infrastructure {
        let remaining =
            world.st.states.get(s).map_or(0, |st| {
                st.provinces
                    .iter()
                    .filter_map(|&p| {
                        let p = p as usize;
                        world.st.infra.get(p).zip(world.buildings.infra_bonus.get(p)).map(|(&base, &bonus)| {
                            5 - base - bonus as i32 + world.buildings.infra_damage.get(p).copied().unwrap_or(0) as i32
                        })
                    })
                    .max()
                    .unwrap_or(0)
            });
        let queued = aoww_types::cast::to_i32(queue.iter().filter(|p| p.state == state && p.kind == kind).count());
        return (remaining - queued).max(0);
    }
    if !world.st.states.get(s).is_some_and(|st| st.provinces.contains(&province))
        || !matches!(world.controller.get(province as usize).copied(), Some(p) if p == c || Some(p) == world.state_owner.get(s).copied())
    {
        return 0;
    }
    if matches!(kind, BuildingKind::NavalBase | BuildingKind::SupplyHub) {
        if kind == BuildingKind::NavalBase && !world.st.map.defs.get(province as usize).is_some_and(|d| d.coastal) {
            return 0;
        }
        let (maximum, current) = if kind == BuildingKind::NavalBase {
            (10, aoww_world::helpers::built_naval_base_level(world, province) as i32)
        } else {
            (1, aoww_world::helpers::built_supply_hub_level(world, province) as i32)
        };
        let queued = aoww_types::cast::to_i32(
            world.production.build_queue.iter().flatten().filter(|p| p.kind == kind && p.province == province && !p.repair).count(),
        );
        return (maximum - current - queued).max(0);
    }
    let current = match kind {
        BuildingKind::LandFort => world
            .buildings
            .land_forts
            .get(province as usize)
            .copied()
            .and_then(|level| level.checked_add(world.buildings.land_fort_damage.get(province as usize).copied().unwrap_or(0))),
        BuildingKind::CoastalFort => world.buildings.coastal_forts.get(province as usize).copied().map(|levels| {
            levels.saturating_add(
                world
                    .strategic
                    .nuclear_building_damage
                    .iter()
                    .filter(|d| d.kind == kind && d.province == province)
                    .map(|d| aoww_types::cast::to_u8(d.levels))
                    .sum::<u8>(),
            )
        }),
        _ => None,
    }
    .unwrap_or(10) as i32;
    let queued = aoww_types::cast::to_i32(queue.iter().filter(|p| p.kind == kind && p.province == province && !p.repair).count());
    (host.catalog_building_limit(world, s, province, kind.vanilla_id(), 10) - current - queued).max(0)
}
