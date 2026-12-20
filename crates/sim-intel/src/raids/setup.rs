use super::{ActiveRaid, RaidCargo, RaidContext, RaidUnit, WingExperience};
use crate::IntelHost;
use crate::raid_origins::{raid_origin_unit_matches, raid_ship_busy, raid_ship_origin};
use crate::raid_routes::RaidRoute;
use crate::raids::execution::{finish_raid, raid_distance, raid_travel};
use crate::world_view::IntelMut;
use aoww_country::ai::BuildingKind;
use aoww_data::map::{AirBaseLocation, KM_PER_PIXEL, ProvKind};
use aoww_data::raids::{RaidTarget, RaidType, UnitRequirement};
use aoww_logistics::equipment_types::EquipmentType;
use aoww_types::{CountryId, NONE, StateId};
use aoww_world::state::division_template::DivProfile;
use aoww_world::types::{AirMission, AirWing, AirWingType, Division};
use aoww_world::{KINDS, NO_HOP, World, template_of};
use std::collections::BTreeMap;

pub fn air_base_location(world: &World, state: usize) -> Option<AirBaseLocation> {
    aoww_world::shared_reads::air_base_location_static(&world.st, state)
}

pub fn raid_unit_profile(world: &World, d: &Division) -> DivProfile {
    world
        .countries
        .template_combat
        .get(d.owner.index())
        .and_then(|t| t.get(d.template_id as usize))
        .copied()
        .flatten()
        .map_or_else(|| DivProfile::fallback(d.kind), |t| t.profile)
}

pub fn raid_unit_recon(world: &World, d: &Division) -> f64 {
    template_of(&world.training_state.templates, d).map_or(0.0, |t| {
        t.sub_units()
            .iter()
            .filter(|(_, count)| *count > 0)
            .filter_map(|(id, _)| world.st.unit_data.sub_units.get(*id))
            .map(|u| u.recon as f64)
            .fold(0.0, f64::max)
    })
}

pub fn add_air_wing_experience(world: &mut World, host: &dyn IntelHost, wing: u32, gain: i32) {
    if !world.air.wings.iter().any(|w| w.id == wing) {
        return;
    }
    host.reconcile_air_wing_pilots(world);
    add_air_wing_experience_in(&mut crate::world_view::split(world).0, wing, gain);
}

/// Add raid experience to a wing whose pilots are already reconciled.
fn add_air_wing_experience_in(m: &mut IntelMut, wing: u32, gain: i32) {
    if let Some(entry) = m.air.wing_experience.iter_mut().find(|e| e.wing == wing) {
        entry.xp = aoww_types::cast::to_u16((entry.xp as i32).saturating_add(gain).clamp(0, 10_000));
        if ((gain < 0 && entry.xp == 0) || (gain > 0 && entry.xp == 10_000))
            && let Some(flight) = m.air.wing_flights.iter_mut().find(|r| r.wing == wing)
        {
            flight.xp_carry = 0;
        }
    } else if gain > 0 {
        m.air.wing_experience.push(WingExperience { wing, xp: aoww_types::cast::to_u16(gain.min(10_000)) });
        m.air.wing_experience.sort_by_key(|e| e.wing);
    }
}

pub fn raid_unit_busy(world: &World, unit: RaidUnit) -> bool {
    aoww_world::shared_reads::raid_unit_busy(&world.war.conflicts.active_raids, unit)
}

pub fn raid_reserved_command_power(world: &World, country: CountryId) -> i32 {
    world.war.conflicts.active_raids.iter().filter(|r| r.actor == country).fold(0i32, |n, r| n.saturating_add(r.command_power))
}

pub fn raid_reserved_convoys(world: &World, country: CountryId) -> i64 {
    world
        .war
        .conflicts
        .active_raids
        .iter()
        .filter(|r| r.actor == country)
        .flat_map(|r| &r.cargo)
        .filter(|c| c.equipment == "convoy")
        .map(|c| c.amount as i64)
        .sum()
}

pub fn raid_convoys_in_zone(world: &World, country: CountryId, zone: Option<u16>) -> Vec<(u32, u32)> {
    let mut convoys: Vec<_> = world
        .war
        .conflicts
        .active_raids
        .iter()
        .filter(|r| r.actor == country && r.launched.is_some())
        .filter(|r| {
            r.route.as_ref().is_some_and(|route| {
                route.mode == RaidRoute::SEA
                    && route.province().is_some_and(|p| {
                        world.st.map.defs.get(p as usize).is_some_and(|d| d.kind == ProvKind::Sea)
                            && zone.is_none_or(|z| world.st.prov_sea_zone.get(p as usize) == Some(&z))
                    })
            })
        })
        .filter_map(|r| {
            let n = r.cargo.iter().filter(|c| c.equipment == "convoy").fold(0u32, |n, c| n.saturating_add(c.amount));
            (n > 0).then_some((r.id, n))
        })
        .collect();
    convoys.sort_unstable_by_key(|&(id, _)| id);
    convoys
}

/// Actual transport losses also destroy the matching fraction of the
/// detached troop/gear ledger; no country stock is returned by this path.
pub fn damage_raid_convoys(world: &mut World, host: &dyn IntelHost, id: u32, losses: u32) -> bool {
    let Some(raid) = world.war.conflicts.active_raids.iter().find(|r| r.id == id) else {
        return false;
    };
    let total = raid.cargo.iter().filter(|c| c.equipment == "convoy").fold(0u32, |n, c| n.saturating_add(c.amount));
    let loss = losses.min(total);
    if loss == 0 {
        return false;
    }
    let equipment_transition = raid.division.as_ref().map(|d| {
        let mut surviving = *d;
        surviving.strength = aoww_types::cast::to_i32(d.strength as i64 * (total - loss) as i64 / total as i64);
        let mut old = host.division_equipment_required(world, d);
        let mut new = host.division_equipment_required(world, &surviving);
        if let Some(e) = &raid.division_deficit {
            for slot in 0..KINDS {
                if let (Some(o), Some(n), Some(&m)) = (old.get_mut(slot), new.get_mut(slot), e.missing.get(slot)) {
                    *o = (*o - m).max(0);
                    let missing = aoww_types::cast::to_i64(m as i128 * surviving.strength.max(0) as i128 / e.strength.max(1) as i128);
                    *n = (*n - missing).max(0);
                }
            }
        }
        (old, new)
    });
    let kinds = aoww_world::shared_reads::named_equipment_kinds(world);
    let Some(raid) = world.war.conflicts.raid_by_id_mut(id) else {
        return false;
    };
    let mut left = loss;
    for cargo in raid.cargo.iter_mut().filter(|c| c.equipment == "convoy") {
        let n = left.min(cargo.amount);
        cargo.amount -= n;
        left -= n;
    }
    // Ground cargo was already drawn from stock. Retain only the part
    // carried by surviving transports, so release cannot refund sunk gear.
    for cargo in raid.cargo.iter_mut().filter(|c| c.equipment != "convoy" && c.wing.is_none()) {
        let before = cargo.lots.clone();
        let previous = cargo.amount;
        cargo.amount = aoww_types::cast::to_u32(cargo.amount as u64 * (total - loss) as u64 / total as u64);
        for n in cargo.lots.0.values_mut() {
            *n = aoww_types::cast::to_i64(*n as i128 * (total - loss) as i128 / total as i128);
        }
        cargo.lots.0.retain(|_, n| *n > 0);
        cargo.lots.retain_origin_counts(&before);
        cargo.lots.retain_scalar_property_counts(&before, previous as i64, cargo.amount as i64);
    }
    raid.cargo.retain(|c| c.amount > 0);
    if let Some(d) = &mut raid.division {
        d.strength = aoww_types::cast::to_i32(d.strength as i64 * (total - loss) as i64 / total as i64);
        d.org = aoww_types::cast::to_i32(d.org as i64 * (total - loss) as i64 / total as i64);
        if let Some(a) = &mut raid.division_equipment {
            let before = a.lots.clone();
            for n in a.lots.0.values_mut() {
                *n = aoww_types::cast::to_i64(*n as i128 * d.strength.max(0) as i128 / a.strength.max(1) as i128);
            }
            a.lots.0.retain(|_, n| *n > 0);
            a.strength = d.strength;
            a.lots.retain_origin_counts(&before);
            if let Some((old, new)) = &equipment_transition {
                a.lots.retain_anonymous_counts(&before, &kinds, old, new);
            }
        }
        if let Some(e) = &mut raid.division_deficit {
            for n in &mut e.missing {
                *n = aoww_types::cast::to_i64(*n as i128 * d.strength.max(0) as i128 / e.strength.max(1) as i128);
            }
            e.strength = d.strength;
        }
        if d.strength <= 0 {
            raid.division_deficit = None;
        }
    }
    // The caller commits the national convoy debit before firing outcomes.
    total == loss
}

pub fn finish_sunk_raids(world: &mut World, host: &dyn IntelHost, ids: &[u32]) {
    for &id in ids {
        if world.war.conflicts.active_raids.iter().any(|r| r.id == id) {
            finish_raid(world, host, id);
        }
    }
}

pub fn raid_context(_world: &World, raid: &ActiveRaid) -> RaidContext {
    RaidContext {
        id: Some(raid.id),
        actor: raid.actor,
        victim: raid.victim,
        target: raid.target,
        source: raid.source,
        unit: raid.unit,
        target_leader: raid.target_leader,
        target_capture: raid.target_capture,
        origin_ship: raid.origin_ship,
    }
}

pub fn raid_division(world: &World, ctx: RaidContext) -> Option<Division> {
    if ctx.unit.kind != RaidUnit::DIVISION {
        return None;
    }
    world
        .divisions
        .iter()
        .find(|d| d.id == ctx.unit.id && d.owner == ctx.actor)
        .copied()
        .or_else(|| world.war.conflicts.active_raids.iter().find(|r| Some(r.id) == ctx.id).and_then(|r| r.division))
}

pub fn raid_air_equipment_type(equipment: &str) -> Option<AirWingType> {
    match equipment {
        "transport_plane_equipment" => Some(AirWingType::Transport),
        "fighter_equipment" => Some(AirWingType::Fighter),
        "CAS_equipment" => Some(AirWingType::CAS),
        "strat_bomber_equipment" | "tac_bomber_equipment" => Some(AirWingType::StrategicBomber),
        _ => None,
    }
}

pub fn raid_building_level(world: &World, province: u32, building: &str) -> u32 {
    let p = province as usize;
    let Some(&state) = world.st.state_for_province.get(p) else { return 0 };
    let s = state.index();
    if s >= world.st.states.len() {
        return 0;
    }
    if let Some(spec) = world.st.special_projects.facility_specialization(building) {
        return u32::from(
            world.strategic.special_projects.sp_facilities.iter().any(|f| f.province == province && f.specialization == spec),
        );
    }
    if let Some(kind) = BuildingKind::reactor_from_id(building) {
        return world
            .strategic
            .nuclear_reactors
            .iter()
            .find(|r| r.state as usize == s && r.building() == kind)
            .map_or(0, |r| r.working() as u32);
    }
    match building {
        "arms_factory" => aoww_types::cast::to_u32(world.buildings.state_mil.get(s).copied().unwrap_or(0).max(0)),
        "industrial_complex" => aoww_types::cast::to_u32(world.buildings.state_civ.get(s).copied().unwrap_or(0).max(0)),
        "dockyard" => aoww_types::cast::to_u32(world.buildings.state_dock.get(s).copied().unwrap_or(0).max(0)),
        "energy_infrastructure" => world.buildings.state_energy_infrastructure.get(s).copied().unwrap_or(0) as u32,
        "industrial_infrastructure" => world.buildings.state_industrial_infrastructure.get(s).copied().unwrap_or(0) as u32,
        "air_base" => {
            if air_base_location(world, s).is_some_and(|b| b.province == province) {
                world.buildings.state_air_base.get(s).copied().unwrap_or(0) as u32
            } else {
                0
            }
        }
        "rocket_site" => {
            if aoww_world::shared_reads::missile_site_location(world, s).is_some_and(|b| b.province == province) {
                aoww_world::shared_reads::missile_site_level(world, s)
            } else {
                0
            }
        }
        "anti_air_building" => world.buildings.state_anti_air.get(s).copied().unwrap_or(0) as u32,
        "radar_station" => world.buildings.state_radar.get(s).copied().unwrap_or(0) as u32,
        "infrastructure" => aoww_types::cast::to_u32(world.buildings.infra_eff.get(p).copied().unwrap_or(0).max(0)),
        "bunker" => world.buildings.land_forts.get(p).copied().unwrap_or(0) as u32,
        "coastal_bunker" => world.buildings.coastal_forts.get(p).copied().unwrap_or(0) as u32,
        "naval_base" => aoww_world::naval_base_level(world, province) as u32,
        "supply_node" => aoww_world::supply_hub_level(world, province) as u32,
        "synthetic_refinery" => aoww_types::cast::to_u32(world.buildings.state_refinery.get(s).copied().unwrap_or(0).max(0)),
        _ => 0,
    }
}

pub fn raid_target_matches(world: &World, host: &dyn IntelHost, actor: u16, def: &RaidType, target: u32) -> bool {
    let p = target as usize;
    let Some(&victim) = world.controller.get(p) else {
        return false;
    };
    if actor as usize >= world.st.n_countries || !world.st.is_land(p) || victim == NONE || victim == actor {
        return false;
    }
    let s = world.st.state_for_province.get(p).copied().unwrap_or(StateId::NONE).index();
    let ctx = RaidContext {
        id: None,
        actor,
        victim: victim.raw(),
        target: aoww_types::cast::to_u32(p),
        source: world.capital.get(actor as usize).map_or(0, |c| c.raw()),
        unit: RaidUnit::default(),
        target_leader: None,
        target_capture: None,
        origin_ship: None,
    };
    def.targets.iter().any(|target| match target {
        RaidTarget::Province(ids) => ids.is_empty() || ids.contains(&aoww_types::cast::to_u32(p)),
        RaidTarget::State(trigger) => s < world.st.states.len() && host.raid_state_trigger(world, trigger, ctx, s) == Some(true),
        RaidTarget::Building { types, tags, levels, coastal } => {
            if coastal.is_some_and(|coast| world.st.map.defs.get(p).is_none_or(|d| d.coastal != coast)) {
                return false;
            }
            let mut names = types.clone();
            for (id, building) in &world.st.buildings.defs {
                if tags.iter().any(|tag| building.tags.contains(tag)) || types.contains(&building.name) {
                    names.push(id.clone());
                }
            }
            // Synthetic worlds need no BuildingData to identify project facilities.
            if tags.iter().any(|t| t == "facility") {
                names.extend(world.st.special_projects.facilities.iter().map(|(id, _)| id.clone()));
            }
            names.iter().any(|name| {
                let level = raid_building_level(world, aoww_types::cast::to_u32(p), name);
                level > 0 && levels.contains(level as f64)
            })
        }
        RaidTarget::CapturedLeader => false,
    })
}

pub fn raid_wing_requirement(world: &World, actor: u16, wing: &AirWing, requirement: &UnitRequirement) -> bool {
    if !requirement.battalions.is_empty() || requirement.equipment_types.is_empty() || !requirement.amount.contains(wing.count as f64) {
        return false;
    }
    let matches = |equipment: &str, modules: &BTreeMap<String, String>| {
        let types = world.st.equipment.equipment_types(equipment);
        requirement.equipment_types.iter().any(|t| t == equipment || types.contains(t))
            && requirement.modules.iter().all(|m| modules.values().any(|fitted| fitted == m))
    };
    if let Some(assignment) = world.air.air_service.aircraft_service.wing_assignment(wing.id) {
        if assignment.named.keys().any(|&id| {
            aoww_world::shared_reads::equipment_design_any(world, id).is_none_or(|d| !matches(&d.plan.equipment, &d.plan.modules))
        }) {
            return false;
        }
        if assignment.anonymous == 0 {
            return !assignment.named.is_empty();
        }
    }
    // Anonymous batches retain their recorded aggregate role; use the same representative
    // model as ordinary air combat, and require declared modules rather than inventing a fit.
    let Some(researched) = world.research.researched.get(actor as usize) else {
        return false;
    };
    world.st.equipment.aircraft.representative_model_shared(&world.st.tech, researched, wing.wing_type).is_some_and(|(equipment, _)| {
        world
            .st
            .equipment
            .resolve_design(&equipment, None, &Default::default(), &Default::default())
            .is_ok_and(|plan| matches(&equipment, &plan.modules))
    })
}

pub fn raid_unit_matches(world: &World, host: &dyn IntelHost, actor: u16, def: &RaidType, source: u32, unit: RaidUnit) -> bool {
    match unit.kind {
        RaidUnit::MISSILE_LAUNCHER => host.missile_raid_unit_matches(world, CountryId(actor), def, source, unit, None),
        RaidUnit::DIVISION => world
            .divisions
            .iter()
            .find(|d| d.id == unit.id && d.owner == actor && d.strength > 0)
            .and_then(|d| template_of(&world.training_state.templates, d).map(|t| (d, t)))
            .is_some_and(|(d, template)| {
                d.loc == source
                    && !world.logistics.transit.sailings.iter().any(|s| s.division == d.id)
                    && !world.logistics.transit.paradrops.iter().any(|p| p.division == d.id)
                    && def.unit_requirements.iter().any(|r| {
                        r.equipment_types.is_empty()
                            && !r.battalions.is_empty()
                            && r.battalions.iter().all(|(id, range)| {
                                range.contains(template.sub_units().iter().find(|(name, _)| *name == id).map_or(0, |(_, n)| *n) as f64)
                            })
                    })
            }),
        RaidUnit::WING => world.air.wings.iter().find(|w| w.id == unit.id && w.owner == actor && w.count > 0).is_some_and(|w| {
            !aoww_world::shared_reads::is_carrier_air_wing(world, w.id)
                && world.st.state_for_province.get(source as usize).copied() == Some(StateId(w.base_state as u32))
                && air_base_location(world, w.base_state as usize).is_some_and(|b| b.province == source)
                && def.unit_requirements.iter().any(|r| raid_wing_requirement(world, actor, w, r))
        }),
        _ => false,
    }
}

pub fn captured_leader_raid_context(
    world: &World,
    actor: u16,
    character: u32,
    capture_id: u64,
    source: u32,
    unit: RaidUnit,
) -> Result<RaidContext, String> {
    let capture = aoww_world::inspection::captured_army_leader(world, character)
        .filter(|c| c.owner == actor && c.id == capture_id)
        .ok_or("captured leader identity changed or is not yours")?;
    Ok(RaidContext {
        id: None,
        actor,
        victim: capture.captor,
        target: capture.province,
        source,
        unit,
        target_leader: Some(character),
        target_capture: Some(capture_id),
        origin_ship: None,
    })
}

pub fn raid_target_context_matches(world: &World, host: &dyn IntelHost, def: &RaidType, ctx: RaidContext) -> bool {
    match (ctx.target_leader, ctx.target_capture) {
        (None, None) => {
            !def.targets.iter().any(|t| matches!(t, RaidTarget::CapturedLeader))
                && raid_target_matches(world, host, ctx.actor, def, ctx.target)
        }
        (Some(character), Some(id)) => {
            def.targets.iter().any(|t| matches!(t, RaidTarget::CapturedLeader))
                && aoww_world::inspection::captured_army_leader(world, character).is_some_and(|c| {
                    c.id == id
                        && c.owner == ctx.actor
                        && c.captor == ctx.victim
                        && c.province == ctx.target
                        && world.alive.get(c.captor as usize) == Some(&true)
                        && world.controller.get(c.province as usize) == Some(&CountryId(c.captor))
                        && host.army_leader_visible(world, CountryId(ctx.actor), character) == Some(true)
                })
        }
        _ => false,
    }
}

pub fn raid_create_error(
    world: &World,
    host: &dyn IntelHost,
    actor: u16,
    raid_type: u16,
    target: u32,
    source: u32,
    unit: RaidUnit,
    risk: u8,
) -> Option<String> {
    raid_create_context_error(
        world,
        host,
        raid_type,
        RaidContext {
            id: None,
            actor,
            victim: world.controller.get(target as usize).copied().unwrap_or(CountryId(NONE)).raw(),
            target,
            source,
            unit,
            target_leader: None,
            target_capture: None,
            origin_ship: None,
        },
        risk,
    )
}

pub fn captured_leader_raid_create_error(
    world: &World,
    host: &dyn IntelHost,
    actor: u16,
    raid_type: u16,
    character: u32,
    capture_id: u64,
    source: u32,
    unit: RaidUnit,
    risk: u8,
) -> Option<String> {
    match captured_leader_raid_context(world, actor, character, capture_id, source, unit) {
        Ok(ctx) => raid_create_context_error(world, host, raid_type, ctx, risk),
        Err(error) => Some(error),
    }
}

pub fn raid_create_context_error(world: &World, host: &dyn IntelHost, raid_type: u16, ctx: RaidContext, risk: u8) -> Option<String> {
    let RaidContext { actor, target, source, unit, .. } = ctx;
    let Some(def) = world.st.raids.types.get(raid_type as usize) else { return Some("unknown raid type".into()) };
    if actor as usize >= world.st.n_countries || !world.alive.get(actor as usize).copied().unwrap_or(false) || risk > 2 {
        return Some("invalid country or risk setting".into());
    }
    if !raid_target_context_matches(world, host, def, ctx) {
        return Some("target does not match raid type or captured leader identity".into());
    }
    if let Some(ship) = ctx.origin_ship {
        if let Err(error) = raid_ship_origin(world, host, CountryId(actor), raid_type, ship) {
            return Some(error);
        }
        if raid_ship_busy(world, ship) {
            return Some("ship assigned to raid".into());
        }
    } else if !raid_source_matches(world, actor, def, source) {
        return Some("no permitted starting point".into());
    }
    let Some(category) = world.st.raids.categories.get(def.category as usize) else {
        return Some("unknown raid category".into());
    };
    for (name, trigger) in [
        ("category hidden", &category.visible),
        ("category unavailable", &category.available),
        ("raid not allowed", &def.allowed),
        ("raid hidden", &def.visible),
        ("target hidden", &def.show_target),
        ("raid unavailable", &def.available),
    ] {
        if trigger.as_ref().is_some_and(|s| host.raid_trigger(world, s, ctx) != Some(true)) {
            return Some(name.into());
        }
    }
    if raid_unit_busy(world, unit) || !raid_origin_unit_matches(world, host, actor, def, source, unit, ctx.origin_ship) {
        return Some("unit unavailable or does not meet requirements".into());
    }
    if world.war.conflicts.active_raids.iter().any(|r| {
        r.actor == actor
            && r.raid_type == raid_type
            && r.target == target
            && r.target_leader == ctx.target_leader
            && r.target_capture == ctx.target_capture
    }) {
        return Some("target already has this raid".into());
    }
    if world.war.conflicts.raid_history.iter().any(|r| {
        r.actor == actor
            && r.raid_type == raid_type
            && (def.fire_only_once
                || r.target_leader == ctx.target_leader
                    && (ctx.target_leader.is_some() || r.target == target)
                    && world.day.saturating_sub(r.day) < def.cooldown_days.unwrap_or(world.st.defines.raid_target_cooldown_days))
    }) {
        return Some("raid is on cooldown or already fired".into());
    }
    if world.experience.command_power.get(actor as usize).copied().unwrap_or(0)
        < aoww_types::cast::f64_to_i32((def.command_power * 100.0).round())
    {
        return Some("not enough available command power".into());
    }
    if unit.kind == RaidUnit::DIVISION
        && def.arrow == "air"
        && def.max_distance.is_some_and(|max| raid_distance(world, source, target) / KM_PER_PIXEL > max)
    {
        return Some("target beyond maximum distance".into());
    }
    if (unit.kind == RaidUnit::WING || def.arrow != "air")
        && let Err(error) = raid_travel(world, host, actor, def, source, target, unit, &[])
    {
        return Some(error);
    }
    for (id, &amount) in &def.essential_equipment {
        match raid_equipment_available(world, host, actor, id, def.thermonuclear) {
            Ok(n) if n >= amount => {}
            Ok(_) => return Some(format!("not enough {id}")),
            Err(e) => return Some(e),
        }
    }
    // Validate additional equipment even before collection so unknown archetypes are visible.
    for id in def.additional_equipment.keys() {
        if let Err(e) = raid_equipment_available(world, host, actor, id, def.thermonuclear) {
            return Some(e);
        }
    }
    None
}

pub fn create_raid(
    world: &mut World,
    host: &dyn IntelHost,
    actor: u16,
    raid_type: u16,
    target: u32,
    source: u32,
    unit: RaidUnit,
    risk: u8,
) -> Result<u32, String> {
    create_raid_in_context(
        world,
        host,
        raid_type,
        RaidContext {
            id: None,
            actor,
            victim: world.controller.get(target as usize).copied().unwrap_or(CountryId(NONE)).raw(),
            target,
            source,
            unit,
            target_leader: None,
            target_capture: None,
            origin_ship: None,
        },
        risk,
    )
}

pub fn create_captured_leader_raid(
    world: &mut World,
    host: &dyn IntelHost,
    actor: u16,
    raid_type: u16,
    character: u32,
    capture_id: u64,
    source: u32,
    unit: RaidUnit,
    risk: u8,
) -> Result<u32, String> {
    let ctx = captured_leader_raid_context(world, actor, character, capture_id, source, unit)?;
    create_raid_in_context(world, host, raid_type, ctx, risk)
}

pub fn create_raid_in_context(world: &mut World, host: &dyn IntelHost, raid_type: u16, ctx: RaidContext, risk: u8) -> Result<u32, String> {
    if let Some(error) = raid_create_context_error(world, host, raid_type, ctx, risk) {
        return Err(error);
    }
    let RaidContext { actor, target, source, unit, .. } = ctx;
    let mut staged = world.clone();
    let def = staged.st.raids.types.get(raid_type as usize).ok_or("unknown raid type")?.clone();
    let id = staged.war.conflicts.next_raid_id;
    staged.war.conflicts.next_raid_id = id.checked_add(1).ok_or("raid id exhausted")?;
    let victim = staged.controller.get(target as usize).map_or(NONE, |c| c.raw());
    let mut raid = ActiveRaid {
        id,
        actor,
        victim,
        raid_type,
        target,
        source,
        unit,
        risk,
        created: staged.day,
        command_power: aoww_types::cast::f64_to_i32((def.command_power * 100.0).round()),
        target_leader: ctx.target_leader,
        target_capture: ctx.target_capture,
        origin_ship: ctx.origin_ship,
        return_enabled: unit.kind != RaidUnit::MISSILE_LAUNCHER,
        ..Default::default()
    };
    for (equipment, &amount) in &def.essential_equipment {
        collect_raid_equipment(&mut staged, host, &mut raid, equipment, amount, true)?;
    }
    for (equipment, amount) in def.equipment_needed() {
        collect_raid_equipment(&mut staged, host, &mut raid, &equipment, amount, false)?;
    }
    if raid.cargo.iter().any(|c| c.wing.is_some()) {
        raid_travel(&staged, host, actor, &def, source, target, unit, &raid.cargo)?;
    }
    if unit.kind == RaidUnit::WING
        && let Some(wing) = staged.air.wings.iter_mut().find(|w| w.id == unit.id)
    {
        raid.previous_air_mission = wing.mission;
        wing.mission = AirMission::None;
    }
    if unit.kind == RaidUnit::DIVISION
        && let Some(division) = staged.divisions.iter_mut().find(|d| d.id == unit.id)
    {
        raid.preparation_orders = Some(*division);
        division.manual = true;
        division.order = NO_HOP;
        division.front = CountryId(NONE);
        division.next = NO_HOP;
        division.progress_m = 0;
    }
    if let Some(cp) = staged.experience.command_power.get_mut(actor as usize) {
        *cp -= raid.command_power;
    }
    staged.war.conflicts.active_raids.push(raid);
    *world = staged;
    Ok(id)
}

pub fn raid_land_equipment_slot(w: &World, equipment: &str) -> Option<usize> {
    w.st.equipment.kind_of(equipment).and_then(EquipmentType::stock_slot).or(match equipment {
        "infantry_equipment" => Some(0),
        "support_equipment" => Some(1),
        "artillery_equipment" => Some(2),
        "motorized_equipment" => Some(4),
        _ => None,
    })
}

fn raid_equipment_available(w: &World, host: &dyn IntelHost, actor: u16, equipment: &str, thermonuclear: bool) -> Result<u32, String> {
    let c = actor as usize;
    if equipment == "nukes" {
        return Ok(w.strategic.nuclear_stock.get(c).and_then(|s| s.get(usize::from(thermonuclear))).copied().unwrap_or(0));
    }
    if equipment == "convoy" {
        return Ok(aoww_types::cast::f64_to_u32(host.convoys_for_lend_lease(w, CountryId(actor)).floor().clamp(0.0, u32::MAX as f64)));
    }
    if let Some(slot) = raid_land_equipment_slot(w, equipment) {
        return Ok(aoww_types::cast::to_u32(
            w.equipment.stockpiles.get(c).and_then(|s| s.get(slot)).copied().unwrap_or(0).clamp(0, u32::MAX as i64),
        ));
    }
    if let Some(kind) = raid_air_equipment_type(equipment) {
        let reserves = aoww_world::shared_reads::reserves(w).get(c).copied().unwrap_or_default();
        return Ok(aoww_types::cast::to_u32(
            match kind {
                AirWingType::Fighter => reserves.fighters,
                AirWingType::CAS => reserves.cas,
                AirWingType::StrategicBomber => reserves.bombers,
                AirWingType::Transport => reserves.transports,
                AirWingType::Scout => reserves.scouts,
            }
            .max(0),
        ));
    }
    Err(format!("unsupported raid equipment {equipment}"))
}

pub fn collect_raid_equipment(
    w: &mut World,
    host: &dyn IntelHost,
    raid: &mut ActiveRaid,
    equipment: &str,
    wanted: u32,
    essential: bool,
) -> Result<(), String> {
    let def = w.st.raids.types.get(raid.raid_type as usize).ok_or("unknown raid type")?;
    let thermonuclear = def.thermonuclear;
    let available = raid_equipment_available(w, host, raid.actor, equipment, thermonuclear)?;
    let collected = raid.cargo.iter().filter(|c| c.equipment == equipment).fold(0u32, |n, c| n.saturating_add(c.amount));
    // Current preparation is temporarily outside active_raids, so its
    // previously collected transports must still be subtracted here.
    let available = if equipment == "convoy" { available.saturating_sub(collected) } else { available };
    let need = wanted.saturating_sub(collected);
    if essential && available < need {
        return Err(format!("not enough {equipment}"));
    }
    let amount = available.min(need);
    if amount == 0 {
        return Ok(());
    }
    let c = raid.actor as usize;
    let mut cargo = RaidCargo { equipment: equipment.to_string(), amount, ..Default::default() };
    if equipment == "nukes" {
        w.strategic.draw_nuclear_stock(c, thermonuclear, amount);
    } else if let Some(slot) = raid_land_equipment_slot(w, equipment) {
        let (drawn, lots) = host.draw_equipment_named(w, c, slot, amount as i64, false);
        if drawn != amount as i64 {
            return Err("raid stock changed during reservation".into());
        }
        cargo.lots = lots;
    } else if let Some(kind) = raid_air_equipment_type(equipment) {
        let state = aoww_types::cast::to_u16(w.st.state_for_province.get(raid.source as usize).copied().unwrap_or(StateId::NONE).raw());
        let mut wing = host.new_wing(w, CountryId(raid.actor), state, kind, amount);
        wing.mission = AirMission::None;
        cargo.wing = Some(wing.id);
        w.air.add_raid_cargo_wing(wing);
    }
    if let Some(existing) = raid.cargo.iter_mut().find(|x| x.equipment == equipment && x.wing.is_none() && cargo.wing.is_none()) {
        existing.amount += amount;
        existing.lots.merge(cargo.lots);
    } else {
        raid.cargo.push(cargo);
    }
    host.synchronize_aircraft_service(w)?;
    Ok(())
}

pub fn raid_source_matches(w: &World, actor: u16, def: &RaidType, source: u32) -> bool {
    let p = source as usize;
    let Some(&controller) = w.controller.get(p) else { return false };
    let friendly =
        controller == actor || def.allow_faction_buildings && controller != NONE && aoww_world::same_faction(w, actor, controller.raw());
    friendly && w.st.is_land(p) && def.starting_types.iter().chain(&def.starting_buildings).any(|b| raid_building_level(w, source, b) > 0)
}
