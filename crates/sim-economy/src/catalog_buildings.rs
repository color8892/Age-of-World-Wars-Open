//! Catalog-ID building stocks and paid projects, without extending BuildingKind discriminants.
use crate::{CommandError, EconomyHost};
use aoww_country::ai::{BuildingKind, MAX_FACTORIES_PER_PROJECT, Project};
use aoww_data::buildings::BuildingDef;
use aoww_data::modifiers::CountryMods;
use aoww_types::{CountryId, NONE};
pub use aoww_world::state::catalog_buildings::{CatalogBuilding, CatalogProject};
use aoww_world::{Bin, BuildingState, World, state_holder, state_of_province};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
const TYPED: &[BuildingKind] = &[
    BuildingKind::CivilFactory,
    BuildingKind::MilitaryFactory,
    BuildingKind::Dockyard,
    BuildingKind::AirBase,
    BuildingKind::Refinery,
    BuildingKind::Infrastructure,
    BuildingKind::LandFort,
    BuildingKind::CoastalFort,
    BuildingKind::Railway,
    BuildingKind::AntiAir,
    BuildingKind::Radar,
    BuildingKind::LandFacility,
    BuildingKind::AirFacility,
    BuildingKind::NavalFacility,
    BuildingKind::NuclearFacility,
    BuildingKind::NuclearReactor,
    BuildingKind::HeavyWaterReactor,
    BuildingKind::CommercialReactor,
    BuildingKind::NavalBase,
    BuildingKind::SupplyHub,
    BuildingKind::RocketSite,
    BuildingKind::EnergyInfrastructure,
    BuildingKind::IndustrialInfrastructure,
];
pub fn typed_catalog_kind(id: &str) -> Option<BuildingKind> {
    TYPED.iter().copied().find(|kind| kind.vanilla_id() == id)
}
pub fn geographic_state_modifier(w: &World, host: &dyn EconomyHost, state: usize, key: &str) -> f64 {
    host.direct_state_modifier(w, state, key) + catalog_state_modifier(w, state, key)
}
/// Source terrain limit plus the two exact modifier families, then source hard cap.
/// Existing above-limit historical stocks are never demolished by an admission rule.
pub fn catalog_building_limit(w: &World, host: &dyn EconomyHost, state: usize, province: u32, id: &str, hard: i32) -> i32 {
    let Some(physical) = w.st.states.get(state) else {
        return 0;
    };
    let province = if province == 0 { physical.capital } else { province };
    let Some(terrain) = w.st.map.defs.get(province as usize).map(|p| p.terrain.as_str()) else {
        return 0;
    };
    let source = w.st.terrain_building_limits.get(terrain).and_then(|m| m.get(id)).copied().unwrap_or(hard);
    aoww_types::cast::f64_to_i32(
        (f64::from(source)
            + geographic_state_modifier(w, host, state, &format!("state_{id}_max_level_terrain_limit"))
            + geographic_state_modifier(w, host, state, &format!("state_{id}_{terrain}_max_level_terrain_limit")))
        .floor()
        .clamp(0.0, f64::from(hard.max(0))),
    )
}
/// Built-in infrastructure and anti-air use five levels when no catalog cap is declared.
pub(crate) fn state_level_cap(w: &World, id: &str) -> i32 {
    w.st.buildings.defs.get(id).filter(|d| d.state_cap_known && !d.is_provincial).map_or(5, |d| d.state_max.max(0))
}
pub fn catalog_source_cap(w: &World, host: &dyn EconomyHost, state: usize, def: &BuildingDef) -> Result<i32, CommandError> {
    if def.is_provincial && def.province_cap_known {
        Ok(def.province_max)
    } else if !def.is_provincial && def.state_cap_known {
        Ok(def.state_max)
    } else if def.shares_slots {
        Ok(host.state_building_slots(w, state))
    } else {
        Err(CommandError::Forbidden(Cow::Borrowed("building has no reliable independent source level cap")))
    }
}
pub fn catalog_existing_levels(w: &World, state: usize, province: u32, id: &str) -> i32 {
    let Some(kind) = typed_catalog_kind(id) else {
        return w
            .buildings
            .catalog_buildings
            .iter()
            .filter(|r| r.state as usize == state && r.province == province && r.id == id)
            .map(|r| r.levels as i32)
            .sum();
    };
    let damage = w
        .strategic
        .nuclear_building_damage
        .iter()
        .filter(|r| r.state as usize == state && r.kind == kind && (province == 0 || r.province == province))
        .map(|r| r.levels as i32)
        .sum::<i32>();
    match kind {
        BuildingKind::CivilFactory => {
            w.buildings.state_civ.get(state).copied().unwrap_or(0) + w.buildings.state_civ_damage.get(state).copied().unwrap_or(0)
        }
        BuildingKind::MilitaryFactory => {
            w.buildings.state_mil.get(state).copied().unwrap_or(0) + w.buildings.state_mil_damage.get(state).copied().unwrap_or(0)
        }
        BuildingKind::Dockyard => w.buildings.state_dock.get(state).copied().unwrap_or(0) + damage,
        BuildingKind::Refinery => w.buildings.state_refinery.get(state).copied().unwrap_or(0) + damage,
        BuildingKind::AirBase => w.buildings.state_air_base.get(state).copied().map_or(0, i32::from) + damage,
        BuildingKind::AntiAir => w.buildings.state_anti_air.get(state).copied().map_or(0, i32::from) + damage,
        BuildingKind::Radar => w.buildings.state_radar.get(state).copied().map_or(0, i32::from) + damage,
        BuildingKind::Infrastructure => {
            w.st.states
                .get(state)
                .and_then(|s| {
                    s.provinces
                        .iter()
                        .map(|&p| {
                            w.st.infra.get(p as usize).copied().unwrap_or(0)
                                + w.buildings.infra_bonus.get(p as usize).copied().map_or(0, i32::from)
                        })
                        .max()
                })
                .unwrap_or(0)
        }
        BuildingKind::LandFort => {
            w.buildings.land_forts.get(province as usize).copied().unwrap_or(0) as i32
                + w.buildings.land_fort_damage.get(province as usize).copied().unwrap_or(0) as i32
        }
        BuildingKind::CoastalFort => w.buildings.coastal_forts.get(province as usize).copied().unwrap_or(0) as i32 + damage,
        BuildingKind::NavalBase => aoww_world::built_naval_base_level(w, province) as i32,
        BuildingKind::SupplyHub => aoww_world::built_supply_hub_level(w, province) as i32,
        BuildingKind::RocketSite => w.buildings.state_rocket_sites.get(state).copied().map_or(0, i32::from) + damage,
        BuildingKind::EnergyInfrastructure => w.buildings.state_energy_infrastructure.get(state).copied().map_or(0, i32::from) + damage,
        BuildingKind::IndustrialInfrastructure => {
            w.buildings.state_industrial_infrastructure.get(state).copied().map_or(0, i32::from) + damage
        }
        kind if kind.reactor_index().is_some() => {
            w.strategic.nuclear_reactors.iter().filter(|r| r.state as usize == state && r.building() == kind).map(|r| r.levels as i32).sum()
        }
        kind if kind.is_facility() => aoww_types::cast::to_i32(
            w.strategic
                .special_projects
                .sp_facilities
                .iter()
                .filter(|r| {
                    state_of_province(w, r.province) == Some(state)
                        && (province == 0 || r.province == province)
                        && w.st.special_projects.facility_specialization(kind.vanilla_id()) == Some(r.specialization)
                })
                .count(),
        ),
        _ => 0,
    }
}
pub fn catalog_construction_check(
    w: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    state: usize,
    province: u32,
    id: &str,
    repair: bool,
) -> Result<(), CommandError> {
    if typed_catalog_kind(id).is_some() {
        return Err(CommandError::Forbidden(Cow::Borrowed("typed building uses the existing typed command")));
    }
    catalog_location(w, host, owner, state, province, id, repair, false)?;
    let def = w.st.buildings.defs.get(id).ok_or(CommandError::Invalid(Cow::Borrowed("unknown catalog building id")))?;
    if repair {
        let damaged = w
            .buildings
            .catalog_buildings
            .iter()
            .find(|r| r.state as usize == state && r.province == province && r.id == id)
            .map_or(0, |r| r.damage_milli);
        let reserved = aoww_types::cast::to_u32(
            w.buildings
                .catalog_construction
                .iter()
                .filter(|r| r.state as usize == state && r.province == province && r.id == id && r.repair)
                .count(),
        ) * 1000;
        if damaged <= reserved {
            return Err(CommandError::Forbidden(Cow::Borrowed("no unreserved catalog building damage")));
        }
    } else {
        let hard = catalog_source_cap(w, host, state, def)?.clamp(0, u16::MAX as i32);
        let cap = catalog_building_limit(w, host, state, province, id, hard);
        let existing = catalog_existing_levels(w, state, province, id);
        let queued = aoww_types::cast::to_i32(
            w.buildings
                .catalog_construction
                .iter()
                .filter(|r| r.state as usize == state && r.province == province && r.id == id && !r.repair)
                .count(),
        );
        if existing + queued >= cap {
            return Err(CommandError::Forbidden(Cow::Borrowed("catalog building reached source/terrain limit")));
        }
        if def.shares_slots
            && host.state_used_slots(w, state)
                + catalog_reserved_slots(w, state)
                + aoww_types::cast::to_i32(
                    w.production
                        .build_queue
                        .iter()
                        .flatten()
                        .filter(|p| p.state as usize == state && p.kind.takes_slot() && !p.repair)
                        .count(),
                )
                >= host.state_building_slots(w, state)
        {
            return Err(CommandError::Forbidden(Cow::Borrowed("no shared building slot")));
        }
        if catalog_exclusive_conflict(w, state, id, true) {
            return Err(CommandError::Forbidden(Cow::Borrowed("catalog building is mutually exclusive with existing or queued stock")));
        }
        if !def.level_cap_group.is_empty() && catalog_group_levels(w, state, &def.level_cap_group, true) >= cap {
            return Err(CommandError::Forbidden(Cow::Borrowed("catalog building group is full")));
        }
    }
    Ok(())
}
pub fn check_queue_catalog_constructions(
    w: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    state: usize,
    province: u32,
    id: &str,
    repair: bool,
    count: u16,
) -> Result<(), CommandError> {
    if count == 0 || w.buildings.catalog_construction.iter().filter(|r| r.owner == owner).count() + count as usize > u16::MAX as usize {
        return Err(CommandError::Invalid(Cow::Borrowed("catalog construction queue count is invalid or exhausted")));
    }
    if count == 1 {
        return catalog_construction_check(w, host, owner, state, province, id, repair);
    }
    queue_catalog_constructions(&mut w.clone(), host, owner, state, province, id, repair, count)
}
pub fn catalog_project_cost(w: &World, row: &CatalogProject) -> Option<i64> {
    let def = w.st.buildings.defs.get(&row.id)?;
    if !def.base_cost_known || def.base_cost <= 0 {
        return None;
    }
    let controlled = w
        .buildings
        .catalog_buildings
        .iter()
        .filter(|r| r.id == row.id && state_holder(w, r.state as usize) == row.owner)
        .map(|r| r.levels as i64)
        .sum::<i64>();
    let cost = i64::from(def.base_cost).checked_add(controlled.checked_mul(i64::from(def.per_controlled_building_extra_cost))?)?.max(1);
    Some(if row.repair {
        let damage = w
            .buildings
            .catalog_buildings
            .iter()
            .find(|s| s.state == row.state && s.province == row.province && s.id == row.id)
            .map_or(0, |s| s.damage_milli.min(1000));
        aoww_types::cast::to_i64(((i128::from(cost) * i128::from(damage) + 1999) / 2000).clamp(1, i128::from(i64::MAX)))
    } else {
        cost
    })
}
/// Exactly the same shared-budget allocation used by actual queue execution.
pub fn catalog_build_allocation(w: &World, host: &dyn EconomyHost, owner: CountryId, civ: i64) -> Vec<i64> {
    if owner.index() >= w.st.n_countries {
        return Vec::new();
    }
    let typed = host.build_allocation(w, owner, civ).iter().sum::<i64>();
    catalog_allocation_from_budget(w, host, owner, host.construction_free_factories(w, owner, civ).saturating_sub(typed).max(0))
}

pub fn queue_catalog_construction(
    w: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    state: usize,
    province: u32,
    id: &str,
    repair: bool,
) -> Result<(), CommandError> {
    catalog_construction_check(w, host, owner, state, province, id, repair)?;
    w.buildings.catalog_construction.push(CatalogProject {
        owner: owner.raw(),
        state: aoww_types::cast::to_u32(state),
        province,
        id: id.into(),
        repair,
        progress: 0,
    });
    Ok(())
}

pub fn queue_catalog_constructions(
    w: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    state: usize,
    province: u32,
    id: &str,
    repair: bool,
    count: u16,
) -> Result<(), CommandError> {
    if count == 0 || w.buildings.catalog_construction.iter().filter(|r| r.owner == owner).count() + count as usize > u16::MAX as usize {
        return Err(CommandError::Invalid(Cow::Borrowed("catalog construction queue count is invalid or exhausted")));
    }
    let before = w.buildings.catalog_construction.clone();
    for _ in 0..count {
        if let Err(error) = queue_catalog_construction(w, host, owner, state, province, id, repair) {
            w.buildings.catalog_construction = before;
            return Err(error);
        }
    }
    Ok(())
}

pub fn cancel_catalog_construction(w: &mut World, owner: CountryId, index: u16) -> Result<(), CommandError> {
    let (mut econ, read) = crate::world_view::split(w);
    cancel_catalog_construction_in(&mut econ, &read, owner, index)
}

pub fn cancel_catalog_construction_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    owner: CountryId,
    index: u16,
) -> Result<(), CommandError> {
    let i = catalog_project_index(econ.buildings, read.alive, owner, index)?;
    econ.buildings.catalog_construction.remove(i);
    Ok(())
}

pub fn move_catalog_construction(w: &mut World, owner: CountryId, index: u16, up: bool) -> Result<(), CommandError> {
    let (mut econ, read) = crate::world_view::split(w);
    move_catalog_construction_in(&mut econ, &read, owner, index, up)
}

pub fn move_catalog_construction_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    owner: CountryId,
    index: u16,
    up: bool,
) -> Result<(), CommandError> {
    let i = catalog_project_index(econ.buildings, read.alive, owner, index)?;
    let other = if up {
        econ.buildings.catalog_construction.get(..i).unwrap_or_default().iter().rposition(|p| p.owner == owner)
    } else {
        econ.buildings.catalog_construction.iter().enumerate().skip(i + 1).find(|(_, p)| p.owner == owner).map(|(i, _)| i)
    }
    .ok_or(CommandError::Conflict(Cow::Borrowed("catalog project is already at queue boundary")))?;
    econ.buildings.catalog_construction.swap(i, other);
    Ok(())
}

pub fn initialize_catalog_building_entry(
    w: &mut World,
    host: &dyn EconomyHost,
    state: usize,
    province: u32,
    id: &str,
    levels: u16,
    allowed: Option<&aoww_script::Script>,
) {
    let holder = state_holder(w, state);
    if allowed.is_some_and(|rule| host.trigger_allowed(w, rule, CountryId(holder)) != Some(true)) {
        return;
    }
    if typed_catalog_kind(id).is_some() {
        return;
    }
    if !w.st.buildings.defs.contains_key(id) || province != 0 && w.st.states.get(state).is_none_or(|s| !s.provinces.contains(&province)) {
        host.note_reward_failure(w, CountryId(state_holder(w, state)), &format!("catalog_history:{id}:unresolved_id_or_location"));
        return;
    }
    w.buildings.catalog_buildings.push(CatalogBuilding {
        state: aoww_types::cast::to_u32(state),
        province,
        id: id.into(),
        levels,
        damage_milli: 0,
        repair_speed_millionths: 0,
    });
}

pub fn finalize_catalog_buildings(w: &mut World) {
    let (mut econ, _) = crate::world_view::split(w);
    finalize_catalog_buildings_in(&mut econ)
}

pub fn finalize_catalog_buildings_in(econ: &mut crate::world_view::EconomyMut<'_>) {
    econ.buildings.catalog_buildings.sort_by(|a, b| (a.state, a.province, &a.id).cmp(&(b.state, b.province, &b.id)));
}

pub fn catalog_state_modifier(w: &World, state: usize, key: &str) -> f64 {
    let first = w.buildings.catalog_buildings.partition_point(|row| (row.state as usize) < state);
    w.buildings
        .catalog_buildings
        .get(first..)
        .unwrap_or_default()
        .iter()
        .take_while(|row| row.state as usize == state)
        .filter(|row| row.province == 0 || w.controller.get(row.province as usize).copied() == Some(CountryId(state_holder(w, state))))
        .map(|row| {
            w.st.buildings.defs.get(&row.id).and_then(|def| def.state_modifiers.get(key)).copied().unwrap_or(0.0)
                * (row.levels as f64 - row.damage_milli as f64 / 1000.0).max(0.0)
        })
        .sum()
}

fn catalog_control_site(w: &World, state: usize, province: u32) -> Option<u32> {
    if province == 0 { w.st.states.get(state).map(|s| s.capital) } else { Some(province) }
}

fn catalog_holder(w: &World, state: usize, province: u32) -> u16 {
    catalog_control_site(w, state, province).and_then(|p| w.controller.get(p as usize)).map_or(NONE, |c| c.raw())
}

/// A state-wide site follows the state capital. A provincial site follows
/// its own province, including when the rest of the state has not changed.
pub fn catalog_modifier_control(w: &World) -> BTreeSet<(u32, CountryId)> {
    w.buildings
        .catalog_buildings
        .iter()
        .filter_map(|row| {
            let def = w.st.buildings.defs.get(&row.id)?;
            if !def.country_modifiers.keys().any(|key| CountryMods::supports(key)) {
                return None;
            }
            let p = catalog_control_site(w, row.state as usize, row.province)?;
            Some((p, *w.controller.get(p as usize)?))
        })
        .collect()
}

pub fn add_catalog_country_modifiers(w: &World, owner: CountryId, out: &mut CountryMods) {
    if w.buildings.catalog_buildings.is_empty() {
        return;
    }
    let mut sums = BTreeMap::<&str, f64>::new();
    for row in &w.buildings.catalog_buildings {
        let holder = catalog_holder(w, row.state as usize, row.province);
        if holder != owner {
            continue;
        }
        let Some(def) = w.st.buildings.defs.get(&row.id) else {
            continue;
        };
        if !def.enabled_controllers.is_empty() && !def.enabled_controllers.iter().any(|tag| w.st.tag_lookup.get(tag) == Some(&owner.raw()))
        {
            continue;
        }
        let working = (row.levels as f64 - row.damage_milli as f64 / 1000.0).max(0.0);
        for (key, value) in &def.country_modifiers {
            if CountryMods::supports(key) {
                *sums.entry(key.as_str()).or_default() += value * working;
            }
        }
    }
    for (key, value) in sums {
        out.add(key, aoww_types::cast::f64_to_f32(value.clamp(-f64::from(f32::MAX), f64::from(f32::MAX))));
    }
}

pub fn catalog_used_slots(w: &World, state: usize) -> i32 {
    w.buildings
        .catalog_buildings
        .iter()
        .filter(|row| row.state as usize == state && w.st.buildings.defs.get(&row.id).is_some_and(|d| d.shares_slots))
        .map(|row| row.levels as i32)
        .sum()
}

pub fn catalog_reserved_slots(w: &World, state: usize) -> i32 {
    aoww_types::cast::to_i32(
        w.buildings
            .catalog_construction
            .iter()
            .filter(|row| row.state as usize == state && !row.repair && w.st.buildings.defs.get(&row.id).is_some_and(|d| d.shares_slots))
            .count()
            .min(i32::MAX as usize),
    )
}

pub fn catalog_modifier_key(w: &World, key: &str) -> bool {
    for (id, def) in &w.st.buildings.defs {
        if !def.base_cost_known && typed_catalog_kind(id).is_none() {
            continue;
        }
        if key == format!("state_production_speed_{id}_factor")
            || key == format!("state_repair_speed_{id}_factor")
            || key == format!("state_{id}_max_level_terrain_limit")
        {
            return true;
        }
        if w.st.terrain_building_limits.keys().any(|terrain| key == format!("state_{id}_{terrain}_max_level_terrain_limit")) {
            return true;
        }
    }
    false
}

fn check_catalog_site(
    w: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    state: usize,
    province: u32,
    id: &str,
) -> Result<(), CommandError> {
    let def = w.st.buildings.defs.get(id).ok_or(CommandError::Invalid(Cow::Borrowed("unknown catalog building id")))?;
    let physical = w.st.states.get(state).ok_or(CommandError::Invalid(Cow::Borrowed("unknown building state")))?;
    if w.alive.get(owner.index()) != Some(&true) || !host.master_build_allowed(w, owner, aoww_types::cast::to_u32(state)) {
        return Err(CommandError::Forbidden(Cow::Borrowed("builder does not control or have subject construction permission")));
    }
    if def.is_provincial && (province == 0 || !physical.provinces.contains(&province)) || !def.is_provincial && province != 0 {
        return Err(CommandError::Invalid(Cow::Borrowed("building requires its exact state/province location type")));
    }
    let location = if province == 0 { physical.capital } else { province };
    if w.controller.get(location as usize).copied() != Some(CountryId(state_holder(w, state))) {
        return Err(CommandError::Forbidden(Cow::Borrowed("building location is held by a different actor")));
    }
    Ok(())
}

fn catalog_location(
    w: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    state: usize,
    province: u32,
    id: &str,
    repair: bool,
    scripted: bool,
) -> Result<(), CommandError> {
    check_catalog_site(w, host, owner, state, province, id)?;
    let def = w.st.buildings.defs.get(id).ok_or(CommandError::Invalid(Cow::Borrowed("unknown catalog building id")))?;
    let physical = w.st.states.get(state).ok_or(CommandError::Invalid(Cow::Borrowed("unknown building state")))?;
    let location = if province == 0 { physical.capital } else { province };
    if !def.base_cost_known || def.base_cost <= 0 {
        return Err(CommandError::Forbidden(Cow::Borrowed("catalog building has no reliable positive source cost")));
    }
    if def.disabled_in_dmz && w.state_grid.state_demilitarized.get(state) == Some(&true) {
        return Err(CommandError::Forbidden(Cow::Borrowed("building is disabled in demilitarized zone")));
    }
    if def.only_coastal && w.st.map.defs.get(location as usize).is_none_or(|d| !d.coastal) {
        return Err(CommandError::Forbidden(Cow::Borrowed("building requires an actual coastal province")));
    }
    if def.dlc_allowed.as_ref().is_some_and(|s| host.trigger_allowed(w, s, owner) != Some(true)) {
        return Err(CommandError::Invalid(Cow::Borrowed("building DLC gate is unavailable or unresolved")));
    }
    if !repair {
        if !def.is_buildable && !scripted {
            return Err(CommandError::Forbidden(Cow::Borrowed("catalog building is source-marked non-buildable")));
        }
        // Fixed scripted monuments/dams require an explicit province. No
        // automatic capital fallback or arbitrary UI admission is introduced.
        if !def.is_buildable {
            let historical =
                w.buildings.catalog_buildings.iter().any(|r| r.state as usize == state && r.province == province && r.id == id);
            let placed = def
                .spawn_point
                .as_ref()
                .and_then(|key| w.st.map.building_spawn_points.get(key))
                .and_then(|sites| sites.get(&physical.id))
                .is_some_and(|sites| sites.iter().any(|site| site.province == province));
            if province == 0 || !historical && !placed {
                return Err(CommandError::Invalid(Cow::Borrowed("fixed building requires its exact proven historical/spawn province")));
            }
        }
        if def.hide_if_missing_tech
            && w.research.researched.get(owner.index()).is_none_or(|researched| {
                !w.st
                    .tech
                    .techs
                    .iter()
                    .zip(researched)
                    .any(|(t, &done)| done && t.enables_buildings.iter().any(|(key, n)| key == id && *n > 0))
            })
        {
            return Err(CommandError::Forbidden(Cow::Borrowed("building technology is not researched")));
        }
        if let Some(requirements) = &def.building_prerequisite {
            for item in &requirements.items {
                if item.key.as_deref() != Some("building_dependency") {
                    return Err(CommandError::Invalid(Cow::Borrowed("unresolved catalog building prerequisite form")));
                }
                let b = item.value.as_block().ok_or(CommandError::Invalid(Cow::Borrowed("invalid building dependency")))?;
                let required = b.get_str("building").ok_or(CommandError::Invalid(Cow::Borrowed("missing prerequisite id")))?;
                let level = b
                    .get("level")
                    .and_then(|v| v.as_f64())
                    .filter(|n| n.is_finite() && *n >= 0.0 && n.fract() == 0.0)
                    .ok_or(CommandError::Invalid(Cow::Borrowed("invalid prerequisite level")))?;
                if catalog_existing_levels(w, state, province, required) < aoww_types::cast::f64_to_i32(level) {
                    return Err(CommandError::Forbidden(Cow::Owned(format!("building prerequisite absent: {required}"))));
                }
            }
        }
    }
    Ok(())
}

pub fn catalog_exclusive_conflict(w: &World, state: usize, id: &str, include_queue: bool) -> bool {
    let Some(def) = w.st.buildings.defs.get(id) else {
        return false;
    };
    w.st.buildings
        .defs
        .iter()
        .filter(|(other, d)| other.as_str() != id && (def.exclusive_with == other.as_str() || d.exclusive_with == id))
        .any(|(other, d)| {
            let present = if d.is_provincial {
                w.st.states
                    .get(state)
                    .is_some_and(|s| s.provinces.iter().any(|&province| catalog_existing_levels(w, state, province, other) > 0))
            } else {
                catalog_existing_levels(w, state, 0, other) > 0
            };
            present
                || include_queue
                    && (w.buildings.catalog_construction.iter().any(|p| p.state as usize == state && !p.repair && p.id == *other)
                        || w.production
                            .build_queue
                            .iter()
                            .flatten()
                            .any(|p| p.state as usize == state && !p.repair && p.kind.vanilla_id() == other.as_str()))
        })
}

fn catalog_group_levels(w: &World, state: usize, group: &str, include_queue: bool) -> i32 {
    if group.is_empty() {
        return 0;
    }
    let same = |id: &str| w.st.buildings.defs.get(id).is_some_and(|d| d.level_cap_group == group);
    let existing =
        w.st.buildings
            .defs
            .iter()
            .filter(|(_, d)| d.level_cap_group == group)
            .map(|(id, d)| {
                if d.is_provincial {
                    w.st.states
                        .get(state)
                        .map_or(0, |s| s.provinces.iter().map(|&province| catalog_existing_levels(w, state, province, id)).sum::<i32>())
                } else {
                    catalog_existing_levels(w, state, 0, id)
                }
            })
            .sum::<i32>();
    let queued = if include_queue {
        w.buildings.catalog_construction.iter().filter(|p| p.state as usize == state && !p.repair && same(&p.id)).count()
            + w.production
                .build_queue
                .iter()
                .flatten()
                .filter(|p| p.state as usize == state && !p.repair && same(p.kind.vanilla_id()))
                .count()
    } else {
        0
    };
    existing.saturating_add(aoww_types::cast::to_i32(queued.min(i32::MAX as usize)))
}

fn catalog_project_index(buildings: &BuildingState, alive: &[bool], owner: CountryId, index: u16) -> Result<usize, CommandError> {
    if alive.get(owner.index()) != Some(&true) {
        return Err(CommandError::Forbidden(Cow::Borrowed("catalog operation requires living country")));
    }
    buildings
        .catalog_construction
        .iter()
        .enumerate()
        .filter(|(_, p)| p.owner == owner)
        .nth(index as usize)
        .map(|(i, _)| i)
        .ok_or_else(|| CommandError::NotFound(Cow::Owned("catalog project no longer exists".into())))
}

pub fn catalog_repair_projects(w: &World, host: &dyn EconomyHost, owner: CountryId, selected: Option<u16>) -> Vec<CatalogProject> {
    let mut repairs = Vec::new();
    for row in &w.buildings.catalog_buildings {
        if state_holder(w, row.state as usize) != owner || selected.is_some_and(|s| s as u32 != row.state) {
            continue;
        }
        let reserved = w
            .buildings
            .catalog_construction
            .iter()
            .filter(|p| p.owner == owner && p.state == row.state && p.province == row.province && p.id == row.id && p.repair)
            .count();
        let needed = aoww_types::cast::to_usize(row.damage_milli.div_ceil(1000));
        for _ in reserved..needed {
            if catalog_location(w, host, owner, row.state as usize, row.province, &row.id, true, false).is_ok() {
                repairs.push(CatalogProject {
                    owner: owner.raw(),
                    state: row.state,
                    province: row.province,
                    id: row.id.clone(),
                    repair: true,
                    progress: 0,
                });
            }
        }
    }
    repairs
}

pub fn queue_catalog_repairs(w: &mut World, host: &dyn EconomyHost, owner: CountryId, selected: Option<u16>) -> usize {
    let mut repairs = catalog_repair_projects(w, host, owner, selected);
    let count = repairs.len();
    repairs.append(&mut w.buildings.catalog_construction);
    w.buildings.catalog_construction = repairs;
    count
}

fn catalog_allocation_from_budget(w: &World, host: &dyn EconomyHost, owner: CountryId, mut free: i64) -> Vec<i64> {
    w.buildings
        .catalog_construction
        .iter()
        .filter(|p| p.owner == owner)
        .map(|p| {
            if catalog_location(w, host, owner, p.state as usize, p.province, &p.id, p.repair, false).is_err()
                || catalog_project_cost(w, p).is_none()
            {
                return 0;
            }
            let count = free.clamp(0, MAX_FACTORIES_PER_PROJECT);
            free -= count;
            count
        })
        .collect()
}

pub fn run_catalog_build_queue(w: &mut World, host: &dyn EconomyHost, owner: CountryId, factories: i64, cp: f64, country_speed: f64) {
    let allocations = catalog_allocation_from_budget(w, host, owner, factories);
    let mut allocation = allocations.into_iter();
    let mut queue = std::mem::take(&mut w.buildings.catalog_construction);
    let mut affected_holders: Vec<u16> = Vec::new();
    queue.retain_mut(|row| {
        if row.owner != owner {
            return true;
        }
        let allocated = allocation.next().unwrap_or(0);
        let state = row.state as usize;
        if catalog_location(w, host, owner, state, row.province, &row.id, row.repair, false).is_err() {
            return false;
        }
        let Some(cost) = catalog_project_cost(w, row) else {
            return false;
        };
        let key =
            if row.repair { format!("state_repair_speed_{}_factor", row.id) } else { format!("state_production_speed_{}_factor", row.id) };
        let factor = if row.repair {
            w.st.buildings.defs.get(&row.id).map_or(1.0, |d| d.repair_speed_factor)
                * (1.0 + geographic_state_modifier(w, host, state, &key)).max(0.0)
                * (1.0
                    + w.buildings
                        .catalog_buildings
                        .iter()
                        .find(|s| s.state == row.state && s.province == row.province && s.id == row.id)
                        .map_or(0.0, |s| s.repair_speed_millionths as f64 / 1_000_000.0))
                .max(0.0)
        } else {
            (1.0 + geographic_state_modifier(w, host, state, "state_production_speed_buildings_factor")
                + geographic_state_modifier(w, host, state, &key))
            .max(0.0)
        };
        row.progress = row.progress.saturating_add(aoww_types::cast::f64_to_i64(
            (allocated as f64 * cp * country_speed * factor).floor().clamp(0.0, i64::MAX as f64),
        ));
        if row.progress < cost {
            return true;
        }
        if row.repair {
            if let Some(stock) =
                w.buildings.catalog_buildings.iter_mut().find(|s| s.state == row.state && s.province == row.province && s.id == row.id)
            {
                stock.damage_milli = stock.damage_milli.saturating_sub(1000);
                if stock.damage_milli == 0 {
                    stock.repair_speed_millionths = 0;
                }
            }
        } else {
            let Some(def) = w.st.buildings.defs.get(&row.id) else {
                return false;
            };
            let Ok(hard) = catalog_source_cap(w, host, state, def) else {
                return false;
            };
            let cap = catalog_building_limit(w, host, state, row.province, &row.id, hard);
            if catalog_existing_levels(w, state, row.province, &row.id) >= cap
                || def.shares_slots && host.state_used_slots(w, state) >= host.state_building_slots(w, state)
                || catalog_exclusive_conflict(w, state, &row.id, false)
                || !def.level_cap_group.is_empty() && catalog_group_levels(w, state, &def.level_cap_group, false) >= cap
            {
                return false;
            }
            install_catalog_level(w, state, row.province, &row.id, 1);
        }
        let holder = catalog_holder(w, state, row.province);
        if holder != NONE && (holder as usize) < w.st.n_countries && !affected_holders.contains(&holder) {
            affected_holders.push(holder);
        }
        false
    });
    w.buildings.catalog_construction = queue;
    for holder in affected_holders {
        host.refresh_country_mods_of(w, CountryId(holder));
    }
}

fn install_catalog_level(w: &mut World, state: usize, province: u32, id: &str, change: i32) {
    let (mut econ, _) = crate::world_view::split(w);
    install_catalog_level_in(&mut econ, state, province, id, change)
}

fn install_catalog_level_in(econ: &mut crate::world_view::EconomyMut<'_>, state: usize, province: u32, id: &str, change: i32) {
    if let Some(row) =
        econ.buildings.catalog_buildings.iter_mut().find(|r| r.state as usize == state && r.province == province && r.id == id)
    {
        row.levels = aoww_types::cast::to_u16((i32::from(row.levels) + change).clamp(0, i32::from(u16::MAX)));
        row.damage_milli = row.damage_milli.min(u32::from(row.levels) * 1000);
    } else if change > 0 {
        econ.buildings.catalog_buildings.push(CatalogBuilding {
            state: aoww_types::cast::to_u32(state),
            province,
            id: id.into(),
            levels: aoww_types::cast::to_u16(change.min(i32::from(u16::MAX))),
            damage_milli: 0,
            repair_speed_millionths: 0,
        });
    }
    econ.buildings.catalog_buildings.retain(|r| r.levels > 0);
    econ.buildings.catalog_buildings.sort_by(|a, b| (a.state, a.province, &a.id).cmp(&(b.state, b.province, &b.id)));
}

pub fn scripted_catalog_construction(
    w: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    state: usize,
    province: u32,
    id: &str,
    amount: i32,
    instant: bool,
) -> Result<(), String> {
    let Some(kind) = typed_catalog_kind(id) else {
        if amount < 0 {
            check_catalog_site(w, host, owner, state, province, id).map_err(|e| e.to_string())?;
            let present = catalog_existing_levels(w, state, province, id);
            if i64::from(amount.unsigned_abs()) > i64::from(present) {
                return Err("removal exceeds physical catalog stock".into());
            }
            install_catalog_level(w, state, province, id, amount);
            let holder = catalog_holder(w, state, province);
            if usize::from(holder) < w.st.n_countries {
                host.refresh_country_mods_of(w, CountryId(holder));
            }
            return Ok(());
        }
        catalog_location(w, host, owner, state, province, id, false, instant).map_err(|e| e.to_string())?;
        if !instant {
            let before = w.buildings.catalog_construction.clone();
            for _ in 0..amount {
                if let Err(error) = queue_catalog_construction(w, host, owner, state, province, id, false) {
                    w.buildings.catalog_construction = before;
                    return Err(error.to_string());
                }
            }
            return Ok(());
        }
        let def = w.st.buildings.defs.get(id).ok_or_else(|| "unknown catalog building id".to_string())?;
        let hard = catalog_source_cap(w, host, state, def).map_err(|e| e.to_string())?;
        let existing = catalog_existing_levels(w, state, province, id);
        let limit = catalog_building_limit(w, host, state, province, id, hard);
        let queued = || {
            w.buildings
                .catalog_construction
                .iter()
                .filter(|p| !p.repair && p.state as usize == state && p.province == province && p.id == id)
                .count()
        };
        if existing.saturating_add(amount) > limit {
            return Err(format!(
                "scripted catalog building exceeds source/terrain cap | id={id} state_index={state} province={province} requested={amount} available={} existing={existing} queued={} limit={limit} source_cap={hard}",
                limit.saturating_sub(existing).max(0),
                queued()
            ));
        }
        if def.shares_slots {
            let used = host.state_used_slots(w, state);
            let slots = host.state_building_slots(w, state);
            if used.saturating_add(amount) > slots {
                return Err(format!(
                    "scripted catalog building has no physical slot | id={id} state_index={state} province={province} requested={amount} available={} existing={existing} queued={} slots_used={used} slots={slots}",
                    slots.saturating_sub(used).max(0),
                    queued()
                ));
            }
        }
        if catalog_exclusive_conflict(w, state, id, true)
            || !def.level_cap_group.is_empty() && catalog_group_levels(w, state, &def.level_cap_group, true).saturating_add(amount) > hard
        {
            return Err("scripted catalog building violates source group/exclusive cap".into());
        }
        install_catalog_level(w, state, province, id, amount);
        let holder = catalog_holder(w, state, province);
        if holder != NONE && (holder as usize) < w.st.n_countries {
            host.refresh_country_mods_of(w, CountryId(holder));
        }
        return Ok(());
    };
    if amount < 0 {
        return remove_typed_catalog_levels(w, state, province, kind, amount.checked_neg().ok_or("invalid removal amount")?);
    }
    let available = host.queueable_levels(w, owner, aoww_types::cast::to_u32(state), province, kind);
    // Instant infrastructure and anti-air awards can grant multiple levels even
    // in developed states. Saturate at the physical cap without taking
    // queued capacity, overriding a location refusal or clipping factories.
    let amount = if instant
        && matches!(kind, BuildingKind::Infrastructure | BuildingKind::AntiAir)
        && province == 0
        && amount > 0
        && w.st.states.get(state).is_some_and(|s| !s.provinces.is_empty())
        && host.master_build_allowed(w, owner, aoww_types::cast::to_u32(state))
    {
        let existing = catalog_existing_levels(w, state, province, id);
        let queued = aoww_types::cast::to_i32(
            w.production.build_queue.iter().flatten().filter(|p| !p.repair && p.state as usize == state && p.kind == kind).count(),
        );
        amount.min(state_level_cap(w, id).saturating_sub(existing).saturating_sub(queued).max(0))
    } else {
        amount
    };
    if amount > available {
        let existing = catalog_existing_levels(w, state, province, id);
        let queued = w
            .production
            .build_queue
            .iter()
            .flatten()
            .filter(|p| !p.repair && p.state as usize == state && p.kind == kind && (province == 0 || p.province == province))
            .count();
        return Err(format!(
            "typed building exceeds current construction admission | id={id} state_index={state} province={province} requested={amount} available={available} existing={existing} queued={queued}"
        ));
    }
    let project = Project { state: aoww_types::cast::to_u32(state), province, kind, ..Default::default() };
    if instant {
        let mut staged = (amount > 1).then(|| w.clone());
        for _ in 0..amount {
            if !host.complete_project(staged.as_mut().unwrap_or(w), owner, project) {
                return Err("typed instantaneous construction failed".into());
            }
        }
        if let Some(committed) = staged {
            *w = committed;
        }
    } else {
        let Some(queue) = w.production.build_queue.get_mut(owner.index()) else {
            return Err("typed construction queue unavailable".into());
        };
        for _ in 0..amount {
            queue.push(project);
        }
    }
    Ok(())
}

fn remove_typed_catalog_levels(w: &mut World, state: usize, _province: u32, kind: BuildingKind, amount: i32) -> Result<(), String> {
    let (mut econ, _) = crate::world_view::split(w);
    remove_typed_catalog_levels_in(&mut econ, state, _province, kind, amount)
}

fn remove_typed_catalog_levels_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    state: usize,
    _province: u32,
    kind: BuildingKind,
    amount: i32,
) -> Result<(), String> {
    let slot = match kind {
        BuildingKind::CivilFactory => econ.buildings.state_civ.get_mut(state),
        BuildingKind::MilitaryFactory => econ.buildings.state_mil.get_mut(state),
        BuildingKind::Dockyard => econ.buildings.state_dock.get_mut(state),
        _ => return Err("typed removal requires its existing domain operation".into()),
    }
    .ok_or_else(|| "unknown building state".to_string())?;
    if *slot < amount {
        return Err("removal exceeds physical typed stock".into());
    }
    *slot -= amount;
    Ok(())
}

pub fn damage_catalog_stock(
    w: &mut World,
    host: &dyn EconomyHost,
    state: usize,
    province: Option<u32>,
    id: &str,
    damage: u32,
    repair_speed_millionths: i32,
) -> Result<(), String> {
    if typed_catalog_kind(id).is_some() {
        return Err("typed building damage uses its existing physical damage operation".into());
    }
    if !w.st.buildings.defs.contains_key(id) {
        return Err("unknown damaged catalog building".into());
    }
    let indices = w
        .buildings
        .catalog_buildings
        .iter()
        .enumerate()
        .filter(|(_, r)| r.state as usize == state && r.id == id && province.is_none_or(|p| r.province == p))
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    if indices.is_empty() {
        return Err("no actual catalog building at damage location".into());
    }
    let mut holders = BTreeSet::new();
    for i in indices {
        if let Some(row) = w.buildings.catalog_buildings.get(i) {
            holders.insert(catalog_holder(w, state, row.province));
        }
        if let Some(row) = w.buildings.catalog_buildings.get_mut(i) {
            row.damage_milli = row.damage_milli.saturating_add(damage).min(u32::from(row.levels) * 1000);
            if row.damage_milli > 0 {
                row.repair_speed_millionths = repair_speed_millionths;
            }
        }
    }
    for holder in holders {
        if holder != NONE && (holder as usize) < w.st.n_countries {
            host.refresh_country_mods_of(w, CountryId(holder));
        }
    }
    Ok(())
}

pub fn state_catalog_buildings(w: &mut World, b: &mut Bin) {
    let (mut econ, read) = crate::world_view::split(w);
    state_catalog_buildings_in(&mut econ, &read, b)
}

pub fn state_catalog_buildings_in(econ: &mut crate::world_view::EconomyMut<'_>, read: &crate::world_view::EconomyRead<'_>, b: &mut Bin) {
    b.serde(&mut econ.buildings.catalog_buildings);
    b.serde(&mut econ.buildings.catalog_construction);
    let valid = |state: u32, province: u32, id: &str| {
        read.st.states.get(state as usize).is_some_and(|s| province == 0 || s.provinces.contains(&province))
            && read.st.buildings.defs.contains_key(id)
            && typed_catalog_kind(id).is_none()
    };
    if econ.buildings.catalog_buildings.iter().enumerate().any(|(i, r)| {
        !valid(r.state, r.province, &r.id)
            || r.levels == 0
            || r.damage_milli > r.levels as u32 * 1000
            || r.repair_speed_millionths.unsigned_abs() > 1_000_000_000
            || r.damage_milli == 0 && r.repair_speed_millionths != 0
            || i > 0
                && econ
                    .buildings
                    .catalog_buildings
                    .get(i - 1)
                    .is_some_and(|prev| (prev.state, prev.province, &prev.id) >= (r.state, r.province, &r.id))
    }) || econ
        .buildings
        .catalog_construction
        .iter()
        .any(|r| !valid(r.state, r.province, &r.id) || r.owner as usize >= read.st.n_countries || r.progress < 0)
    {
        b.fail("invalid geographic catalog building stock/project");
    }
}
