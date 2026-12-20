use super::{
    BTreeMap, BTreeSet, NavalEquipmentSnapshot, NavalPortRepairPolicy, NavalShipSnapshot, NavalWorkOrder, ResolvedDesign, ShipId, ShipRole,
    ShipStatus, SinkRequest, World,
};
use crate::air_navy::is_port_of;
use crate::carrier_aircraft::reconcile_carrier_air_wings;
use crate::carrier_platforms::mega_carrier_refit_check;
use crate::naval_condition::naval_ship_in_chase;
use crate::naval_construction::designs::player_naval_design;
use crate::naval_construction::naming_history::{automatic_naval_name, historical_naval_design};
use crate::naval_refit_voyages::{begin_naval_refit_voyage, finish_naval_refit_voyage, naval_refit_docked, prune_naval_refit_voyages};
use crate::naval_ships::{named_counts, synchronize_naval_counts};
use crate::naval_support::validate_naval_support_fit;
use crate::naval_transfer_voyages::prune_naval_transfer_voyages;
use crate::{NavalAirHost, NavalCommandError};
use aoww_economy::mio::MioProduction;
use aoww_types::CountryId;
use aoww_world::{Bin, OFFSITE_DOCK, naval_base_level, state_holder};

pub fn naval_mio_categories(w: &World, design: &ResolvedDesign) -> Vec<String> {
    let mut categories =
        BTreeSet::from(["naval".to_owned(), w.st.naval_catalog.archetype_of(&design.hull).unwrap_or(&design.hull).to_owned()]);
    if let Some(kind) = &design.ship_kind {
        categories.insert(kind.clone());
    }
    for module in design.modules.values().filter_map(|m| w.st.naval_catalog.modules.get(m)) {
        if let Some(kind) = &module.add_equipment_type {
            categories.insert(kind.clone());
        }
    }
    for class in w.st.naval_catalog.classes.values().filter(|cl| {
        cl.hull_need.as_deref().is_some_and(|h| w.st.naval_catalog.archetype_of(h) == w.st.naval_catalog.archetype_of(&design.hull))
    }) {
        categories.extend(class.categories.iter().cloned());
    }
    categories.into_iter().collect()
}

pub fn naval_dockyard_counts(w: &World) -> Vec<u32> {
    let mut out: Vec<_> = w.buildings.offsite_buildings.iter().map(|v| aoww_types::cast::to_u32(v[OFFSITE_DOCK].max(0))).collect();
    for (i, n) in w.buildings.state_dock.iter().enumerate() {
        if let Some(v) = out.get_mut(state_holder(w, i) as usize) {
            *v = v.saturating_add(aoww_types::cast::to_u32((*n).max(0)));
        }
    }
    out
}

pub fn naval_port_capacity(w: &World, host: &dyn NavalAirHost, owner: CountryId, port: u32) -> u32 {
    if is_port_of(w, host, port as usize, owner) { naval_base_level(w, port) as u32 } else { 0 }
}

pub fn naval_repair_limit(w: &World, owner: CountryId) -> u32 {
    let n = naval_dockyard_counts(w).get(owner.index()).copied().unwrap_or(0);
    match w.naval.repair_limits.get(owner.index()).copied().unwrap_or(0) {
        u32::MAX => aoww_types::cast::f32_to_u32(n as f32 * w.st.defines.naval_repair_ratio),
        limit => limit.min(n),
    }
}

pub fn naval_design_choices(w: &World, host: &dyn NavalAirHost, owner: CountryId) -> Vec<(String, Option<String>, String, f32, u32)> {
    let Some(tag) = w.st.tags.get(owner.index()) else {
        return Vec::new();
    };
    let mut keys = BTreeSet::new();
    for (country, hull, name) in w.st.naval_catalog.variants.keys() {
        if country == tag {
            keys.insert((hull.clone(), Some(name.clone())));
        }
    }
    if let Some(designs) = w.naval.designs.get(owner.index()) {
        for design in designs {
            if !design.retired && !design.obsolete {
                keys.insert((design.hull.clone(), Some(design.name.clone())));
            }
        }
    }
    if let Some(designs) = w.naval.historical_designs.get(owner.index()) {
        for design in designs {
            if !design.name.is_empty() && !design.retired && !design.obsolete {
                keys.insert((design.hull.clone(), Some(design.name.clone())));
            }
        }
    }
    for (hull, def) in &w.st.naval_catalog.hulls {
        if !def.is_archetype {
            keys.insert((hull.clone(), None));
        }
    }
    keys.into_iter()
        .filter_map(|(h, v)| {
            let mut d = resolve_naval_work_design(w, host, owner, &h, v.as_deref()).ok()?;
            if let Some(saved) = v.as_deref().and_then(|name| player_naval_design(w, owner, &h, name)) {
                d.stats.apply_equipment_bonus(&saved.snapshot.combined_bonus());
            } else if let Some(saved) = v.as_deref().and_then(|name| historical_naval_design(w, owner.raw(), &h, name)) {
                d.stats.apply_equipment_bonus(&saved.snapshot.combined_bonus());
            }
            Some((h.clone(), v.clone(), v.unwrap_or(h), d.stats.build_cost_ic, naval_work_cap(w, &d)))
        })
        .collect()
}

pub fn queue_named_ship(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    hull: &str,
    variant: Option<&str>,
    name: &str,
    port: u32,
    dockyards: u32,
) -> Result<u64, NavalCommandError> {
    queue_named_ship_with_mio(w, host, owner, hull, variant, name, port, dockyards, None, None)
}

pub fn queue_ship_refit(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    ship: u64,
    hull: &str,
    variant: Option<&str>,
    dockyards: u32,
) -> Result<u64, NavalCommandError> {
    queue_ship_refit_with_mio(w, host, owner, ship, hull, variant, dockyards, None, None)
}

pub fn set_naval_work_paused(w: &mut World, owner: CountryId, id: u64, paused: bool) -> Result<(), NavalCommandError> {
    let order = w
        .naval
        .work
        .iter_mut()
        .find(|work| work.id == id && work.owner == owner)
        .ok_or_else(|| NavalCommandError::not_found("unknown owned naval order"))?;
    if order.status == "completed" {
        return Err(NavalCommandError::conflict("order already completed"));
    }
    order.paused = paused;
    order.allocated = 0;
    order.status = if paused { "paused" } else { "queued" }.into();
    Ok(())
}

pub fn cancel_naval_work(w: &mut World, host: &dyn crate::NavalAirDesignHost, owner: CountryId, id: u64) -> Result<(), NavalCommandError> {
    let i = w
        .naval
        .work
        .iter()
        .position(|work| work.id == id && work.owner == owner)
        .ok_or_else(|| NavalCommandError::not_found("unknown owned naval order"))?;
    let order = w.naval.work.get(i).ok_or_else(|| NavalCommandError::not_found("unknown owned naval order"))?;
    if order.status == "completed" {
        return Err(NavalCommandError::forbidden("completed order cannot be cancelled"));
    }
    if order.ship.is_some() && order.progress / order.cost > w.st.defines.naval_refit_cancel_max {
        return Err(NavalCommandError::forbidden("refit passed cancellation progress limit"));
    }
    if let Some(ship) = order.ship {
        w.naval.runtime.set_dockyard_unavailable(owner.raw(), ShipId(ship), false).map_err(NavalCommandError::invalid)?;
        finish_naval_refit_voyage(w, ship, true);
    }
    let manufacturer = w.naval.work.remove(i).manufacturer;
    if let Some(org) = manufacturer {
        host.mio_manufacturer_callback(w, owner, org, false);
    }
    Ok(())
}

/// Explicitly destroy the refitting ship; the existing safe cancel path
/// continues refusing progress beyond SHIP_REFIT_MAX_PROGRESS_TO_CANCEL.
pub fn scuttle_naval_refit(w: &mut World, host: &dyn NavalAirHost, owner: CountryId, id: u64) -> Result<(), NavalCommandError> {
    let index = w
        .naval
        .work
        .iter()
        .position(|work| work.owner == owner && work.id == id && work.status != "completed")
        .ok_or_else(|| NavalCommandError::not_found("unknown active owned refit"))?;
    let ship =
        w.naval.work.get(index).and_then(|work| work.ship).ok_or_else(|| NavalCommandError::forbidden("scuttle requires a refit order"))?;
    let instance = w.naval.runtime.ship(ShipId(ship)).ok_or_else(|| NavalCommandError::not_found("refit ship missing"))?;
    if instance.owner != owner || instance.status == ShipStatus::Sunk {
        return Err(NavalCommandError::forbidden("scuttle requires a live owned ship"));
    }
    let before = named_counts(w);
    w.naval
        .runtime
        .mark_sunk(&[SinkRequest { ship: ShipId(ship), by: None }], w.day)
        .map_err(|e| e.to_string())
        .map_err(NavalCommandError::invalid)?;
    crate::repair_ship_fuel::reconcile_repair_ship_fuel(w, host);
    let manufacturer = w.naval.work.remove(index).manufacturer;
    prune_naval_refit_voyages(w);
    prune_naval_transfer_voyages(w);
    w.naval.repair_paused.remove(&ship);
    if let Some(org) = manufacturer {
        host.mio_manufacturer_callback(w, owner, org, false);
    }
    synchronize_naval_counts(w, host, &before);
    reconcile_carrier_air_wings(w, host);
    Ok(())
}

pub fn set_naval_repair_limit(w: &mut World, owner: CountryId, limit: u32) -> Result<(), NavalCommandError> {
    *w.naval.repair_limits.get_mut(owner.index()).ok_or_else(|| NavalCommandError::invalid("invalid owner"))? = limit;
    Ok(())
}

pub fn set_naval_port_repair_policy(
    w: &mut World,
    owner: CountryId,
    port: u32,
    priority: u8,
    enabled: bool,
) -> Result<(), NavalCommandError> {
    if !w.alive.get(owner.index()).copied().unwrap_or(false)
        || w.controller.get(port as usize).copied() != Some(owner)
        || aoww_world::helpers::built_naval_base_level(w, port) == 0
    {
        return Err(NavalCommandError::forbidden("repair policy requires a controlled naval base"));
    }
    if priority > 2 {
        return Err(NavalCommandError::invalid("repair priority must be low (0), medium (1), or high (2)"));
    }
    w.naval.port_repair_policies.insert(port, NavalPortRepairPolicy { owner: owner.raw(), priority, enabled });
    Ok(())
}

pub fn set_named_repair_paused(w: &mut World, owner: CountryId, ship: u64, paused: bool) -> Result<(), NavalCommandError> {
    if w.naval.work.iter().any(|work| work.ship == Some(ship) && work.status != "completed") {
        return Err(NavalCommandError::forbidden("refitting ship cannot change repair policy"));
    }
    let s = w.naval.runtime.ship(ShipId(ship)).ok_or_else(|| NavalCommandError::not_found("unknown ship"))?;
    if s.owner != owner || s.status == ShipStatus::Sunk {
        return Err(NavalCommandError::forbidden("ship unavailable or foreign"));
    }
    if paused {
        w.naval.repair_paused.insert(ship);
        w.naval.runtime.set_dockyard_unavailable(owner.raw(), ShipId(ship), false).map_err(NavalCommandError::invalid)?;
    } else {
        w.naval.repair_paused.remove(&ship);
    }
    Ok(())
}

pub fn queue_named_ship_with_mio(
    world: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    hull: &str,
    variant: Option<&str>,
    name: &str,
    port: u32,
    dockyards: u32,
    design_mio: Option<u32>,
    manufacturer: Option<u32>,
) -> Result<u64, NavalCommandError> {
    let mut design = resolve_naval_work_design(world, host, owner, hull, variant)?;
    let (snapshot, manufacturer_org, xp) = naval_work_mio_assignment(world, host, owner, &design, design_mio, manufacturer)?;
    if world.experience.navy_experience.get(owner.index()).copied().unwrap_or(0) < xp {
        return Err(NavalCommandError::insufficient("not enough naval experience for MIO design"));
    }
    design.stats.apply_equipment_bonus(&snapshot.combined_bonus());
    validate_naval_support_fit(world, &design).map_err(|e| NavalCommandError::invalid(e.0))?;
    if !design.stats.build_cost_ic.is_finite()
        || design.stats.build_cost_ic <= 0.0
        || !design.stats.max_strength.is_finite()
        || design.stats.max_strength <= 0.0
    {
        return Err(NavalCommandError::invalid("invalid MIO ship stats"));
    }
    if naval_port_capacity(world, host, owner, port) == 0 {
        return Err(NavalCommandError::forbidden("requires an operational controlled port"));
    }
    if dockyards == 0 || dockyards > naval_work_cap(world, &design) {
        return Err(NavalCommandError::forbidden("dockyard assignment exceeds design line limit"));
    }
    let automatic = if name.trim().is_empty() { Some(automatic_naval_name(world, host, owner, &design)?) } else { None };
    let ship_name = automatic.as_ref().map_or_else(|| name.trim().to_owned(), |record| record.name.clone());
    let id = world.naval.fleet_registry.next_naval_work_id;
    let next = id.checked_add(1).ok_or_else(|| NavalCommandError::invalid("naval work id overflow"))?;
    world.naval.work.push(NavalWorkOrder {
        id,
        owner: owner.raw(),
        hull: hull.into(),
        variant: variant.map(str::to_owned),
        name: ship_name,
        port,
        dockyards,
        cost: design.stats.build_cost_ic,
        status: "queued".into(),
        design_org: snapshot.design_org,
        equipment_bonus: snapshot.equipment_bonus,
        equipment_rewards: snapshot.rewards,
        manufacturer: manufacturer_org,
        ..Default::default()
    });
    if let Some(reservation) = automatic {
        world.naval.name_reservations.push(reservation);
        world.naval.name_reservations.sort_by(|a, b| (a.owner, &a.group, a.number).cmp(&(b.owner, &b.group, b.number)));
    }
    world.naval.fleet_registry.next_naval_work_id = next;
    world.experience.spend_navy_experience(owner.index(), xp);
    if design_mio.is_some()
        && !variant.is_some_and(|name| {
            player_naval_design(world, owner, hull, name).is_some() || historical_naval_design(world, owner.raw(), hull, name).is_some()
        })
        && let Some(org) = world.naval.work.last().and_then(|w| w.design_org)
    {
        host.assigned_variant_mio(world, owner, org);
    }
    if let Some(org) = manufacturer_org {
        host.mio_manufacturer_callback(world, owner, org, true);
    }
    Ok(id)
}

pub fn queue_ship_refit_with_mio(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    ship: u64,
    hull: &str,
    variant: Option<&str>,
    dockyards: u32,
    design_mio: Option<u32>,
    manufacturer: Option<u32>,
) -> Result<u64, NavalCommandError> {
    let mut next = w.clone();
    let result = queue_ship_refit_committed(&mut next, host, owner, ship, hull, variant, dockyards, design_mio, manufacturer)?;
    *w = next;
    Ok(result)
}

pub fn set_naval_manufacturer(
    world: &mut World,
    host: &dyn crate::NavalAirDesignHost,
    owner: CountryId,
    id: u64,
    manufacturer: Option<u32>,
) -> Result<(), String> {
    let i = world
        .naval
        .work
        .iter()
        .position(|w| w.id == id && w.owner == owner && w.status != "completed")
        .ok_or("unknown active owned naval order")?;
    let work = world.naval.work.get(i).ok_or("unknown active owned naval order")?;
    let design = naval_order_design(world, work)?;
    let old = work.manufacturer;
    let new = manufacturer
        .map(|m| {
            let categories = naval_mio_categories(world, &design);
            if !host.mio_can_design_model(world, owner, &design.hull, &categories, m) {
                return Err("MIO cannot manufacture this ship".to_owned());
            }
            let org = world.production.mio.mios.get(m as usize).ok_or_else(|| "unknown MIO".to_owned())?.org;
            if !host.mio_task_room(world, m, old == Some(org)) {
                return Err("MIO task capacity reached".to_owned());
            }
            Ok(org)
        })
        .transpose()?;
    if old == new {
        return Ok(());
    }
    if let Some(work) = world.naval.work.get_mut(i) {
        work.manufacturer = new;
    }
    if let Some(org) = old {
        host.mio_manufacturer_callback(world, owner, org, false);
    }
    if let Some(org) = new {
        host.mio_manufacturer_callback(world, owner, org, true);
    }
    Ok(())
}

pub fn state_naval_work(world: &mut World, b: &mut Bin) {
    b.vec(&mut world.naval.work);
    b.num(&mut world.naval.fleet_registry.next_naval_work_id);
    b.vec_len(&mut world.naval.repair_limits, world.st.n_countries);
    let mut paused: Vec<u64> = world.naval.repair_paused.iter().copied().collect();
    b.vec(&mut paused);
    if !b.writing() {
        world.naval.repair_paused = paused.into_iter().collect();
        world.naval.dockyards_used.fill(0);
    }
    let mut ids = BTreeSet::new();
    let mut refits = BTreeSet::new();
    for w in &world.naval.work {
        if w.id == 0
            || w.id >= world.naval.fleet_registry.next_naval_work_id
            || !ids.insert(w.id)
            || w.owner as usize >= world.st.n_countries
            || w.port as usize >= world.controller.len()
            || !w.cost.is_finite()
            || w.cost <= 0.0
            || !w.progress.is_finite()
            || w.progress < 0.0
            || w.progress > w.cost
            || w.dockyards == 0
            || w.equipment_bonus.values().any(|v| !v.is_finite())
            || [w.design_org, w.manufacturer].into_iter().flatten().any(|org| org as usize >= world.st.mio.organizations.len())
        {
            b.fail("invalid naval work order");
            return;
        }
        if w.status != "completed"
            && let Some(id) = w.ship
            && !refits.insert(id)
        {
            b.fail("duplicate active naval refit");
            return;
        }
    }
    let mut values: Vec<_> = if b.writing() {
        world.naval.equipment_snapshots.iter().map(|(&ship, snapshot)| NavalShipSnapshot { ship, snapshot: snapshot.clone() }).collect()
    } else {
        Vec::new()
    };
    b.vec(&mut values);
    if !b.is_err() {
        if values.windows(2).any(|p| matches!(p, [a, b] if a.ship >= b.ship))
            || values.iter().any(|p| {
                world.naval.runtime.ship(ShipId(p.ship)).is_none()
                    || p.snapshot.equipment_bonus.values().any(|v| !v.is_finite())
                    || p.snapshot.design_org.is_some_and(|org| org as usize >= world.st.mio.organizations.len())
            })
        {
            b.fail("invalid naval ship MIO snapshot");
            return;
        }
        if !b.writing() {
            world.naval.equipment_snapshots = values.into_iter().map(|p| (p.ship, p.snapshot)).collect();
        }
    }
}

pub fn naval_mio_assignment(
    w: &World,
    host: &dyn crate::NavalAirDesignHost,
    owner: CountryId,
    design: &ResolvedDesign,
    design_mio: Option<u32>,
    manufacturer: Option<u32>,
) -> Result<(NavalEquipmentSnapshot, Option<u16>, i32), NavalCommandError> {
    let categories = naval_mio_categories(w, design);
    let mut snapshot = NavalEquipmentSnapshot::default();
    let mut xp = 0;
    snapshot.rewards = host.equipment_reward_snapshot(w, owner, &design.hull, &categories, None, true);
    if let Some(m) = design_mio {
        if !host.mio_can_design_model(w, owner, &design.hull, &categories, m) {
            return Err(NavalCommandError::forbidden("MIO cannot design this ship"));
        }
        xp = host.mio_design_change_xp(w, m);
        snapshot.design_org = Some(w.production.mio.mios.get(m as usize).ok_or_else(|| NavalCommandError::not_found("unknown MIO"))?.org);
        snapshot.equipment_bonus = host.mio_model_equipment_bonus(w, m, &design.hull, &categories);
        if snapshot.equipment_bonus.values().any(|v| !v.is_finite()) {
            return Err(NavalCommandError::invalid("invalid naval MIO equipment bonus"));
        }
    }
    let manufacturer = manufacturer
        .map(|m| {
            if !host.mio_can_design_model(w, owner, &design.hull, &categories, m) {
                return Err(NavalCommandError::forbidden("MIO cannot manufacture this ship"));
            }
            if !host.mio_task_room(w, m, false) {
                return Err(NavalCommandError::forbidden("MIO task capacity reached"));
            }
            Ok(w.production.mio.mios.get(m as usize).ok_or_else(|| NavalCommandError::not_found("unknown MIO"))?.org)
        })
        .transpose()?;
    Ok((snapshot, manufacturer, xp))
}

pub fn naval_work_mio_assignment(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    design: &ResolvedDesign,
    design_mio: Option<u32>,
    manufacturer: Option<u32>,
) -> Result<(NavalEquipmentSnapshot, Option<u16>, i32), NavalCommandError> {
    if let Some((_, name)) = &design.variant
        && let Some(saved) = player_naval_design(w, owner, &design.hull, name)
    {
        if design_mio.is_some_and(|m| {
            w.production.mio.mios.get(m as usize).map(|m| m.org) != saved.snapshot.design_org
                || !host.mio_can_design_model(w, owner, &design.hull, &naval_mio_categories(w, design), m)
        }) {
            return Err(NavalCommandError::forbidden("create a new variant to change its naval design team"));
        }
        let (_, manufacturer, _) = naval_mio_assignment(w, host, owner, design, None, manufacturer)?;
        return Ok((saved.snapshot.clone(), manufacturer, 0));
    }
    if let Some((source, name)) = &design.variant
        && let Some(c) = w.st.tags.iter().position(|tag| tag == source)
        && let Some(saved) = historical_naval_design(w, aoww_types::cast::to_u16(c), &design.hull, name)
    {
        if design_mio.is_some_and(|m| w.production.mio.mios.get(m as usize).map(|m| m.org) != saved.snapshot.design_org) {
            return Err(NavalCommandError::forbidden("create a new variant to change its historical naval design team"));
        }
        let (_, manufacturer, _) = naval_mio_assignment(w, host, owner, design, None, manufacturer)?;
        return Ok((saved.snapshot.clone(), manufacturer, 0));
    }
    naval_mio_assignment(w, host, owner, design, design_mio, manufacturer)
}

pub fn naval_order_design(world: &World, w: &NavalWorkOrder) -> Result<ResolvedDesign, String> {
    let tag = world.st.tags.get(w.owner as usize).ok_or_else(|| "unknown owner tag".to_owned())?;
    let mut design = crate::naval_construction::designs::resolve_naval_reference(world, tag, &w.hull, w.variant.as_deref())
        .map_err(|e| e.to_string())?;
    design.stats.apply_equipment_bonus(&w.equipment_rewards.combined(&w.equipment_bonus));
    if !design.stats.max_strength.is_finite()
        || design.stats.max_strength <= 0.0
        || !design.stats.build_cost_ic.is_finite()
        || design.stats.build_cost_ic <= 0.0
    {
        return Err("invalid frozen naval equipment stats".into());
    }
    Ok(design)
}

pub fn naval_order_resources(world: &World, w: &NavalWorkOrder, design: &ResolvedDesign) -> Result<BTreeMap<String, f64>, String> {
    let factor = (1.0 + w.equipment_bonus.get("resources").copied().unwrap_or(0.0) + w.equipment_rewards.bonus("resources")).max(0.0);
    let mut target: BTreeMap<_, _> = world
        .st
        .naval_catalog
        .design_resources(design)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|(key, amount)| (key, (amount as f64 * factor).max(0.0)))
        .collect();
    if let Some(id) = w.ship {
        let ship = world.naval.runtime.ship(ShipId(id)).ok_or("refit source ship missing")?;
        let source = crate::naval_construction::designs::resolve_naval_service_design(world, ship).map_err(|e| e.to_string())?;
        let old_factor = (1.0
            + world
                .naval
                .equipment_snapshots
                .get(&id)
                .map(|s| s.equipment_bonus.get("resources").copied().unwrap_or(0.0) + s.rewards.bonus("resources"))
                .unwrap_or(0.0))
        .max(0.0);
        let old = world.st.naval_catalog.design_resources(&source).map_err(|e| e.to_string())?;
        for (key, amount) in &mut target {
            let previous = old.get(key).copied().unwrap_or(0) as f64 * old_factor;
            *amount = (*amount - previous).max(*amount * world.st.defines.naval_refit_resource_min as f64).max(0.0);
        }
    }
    Ok(target)
}

pub fn naval_order_production(
    world: &World,
    host: &dyn crate::NavalAirDesignHost,
    w: &NavalWorkOrder,
    design: &ResolvedDesign,
) -> (Option<u32>, MioProduction) {
    let Some(org) = w.manufacturer else {
        return (None, Default::default());
    };
    let Ok(m) = world.production.mio.mios.binary_search_by_key(&(w.owner, org), |m| (m.country, m.org)) else {
        return (None, Default::default());
    };
    let m = aoww_types::cast::to_u32(m);
    let categories = naval_mio_categories(world, design);
    if !host.mio_can_design_model(world, CountryId(w.owner), &w.hull, &categories, m) {
        return (None, Default::default());
    }
    (Some(m), host.mio_model_production(world, m, &w.hull, &categories, !w.equipment_bonus.is_empty()))
}

pub fn resolve_naval_work_design(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    hull: &str,
    variant: Option<&str>,
) -> Result<ResolvedDesign, NavalCommandError> {
    let c = owner.index();
    if !w.alive.get(c).copied().unwrap_or(false) {
        return Err(NavalCommandError::invalid("invalid or inactive owner"));
    }
    if variant.is_some_and(|name| {
        player_naval_design(w, owner, hull, name).is_some_and(|d| d.retired || d.obsolete)
            || historical_naval_design(w, owner.raw(), hull, name).is_some_and(|d| d.retired || d.obsolete)
    }) {
        return Err(NavalCommandError::forbidden("naval design is retired or obsolete"));
    }
    let tag = w.st.tags.get(c).ok_or_else(|| NavalCommandError::not_found("unknown owner tag"))?;
    let mut design = crate::naval_construction::designs::resolve_naval_reference(w, tag, hull, variant)?;
    // A deck's broad capital category must not erase its carrier subtype.
    // Keep heavy cruiser battery promotion for other hulls.
    if design.ship_kind.as_deref() != Some("carrier")
        && design
            .modules
            .values()
            .any(|m| w.st.naval_catalog.modules.get(m).is_some_and(|m| m.add_equipment_type.as_deref() == Some("capital_ship")))
    {
        design.ship_kind = Some("capital_ship".into());
    }
    if design.dangling_variant.is_some() {
        return Err(NavalCommandError::forbidden("undefined historical design cannot be selected for production"));
    }
    let issues = w.st.naval_catalog.validate_fit(hull, &design.modules, &design.upgrades);
    if !issues.is_empty() {
        return Err(NavalCommandError::invalid(format!("invalid naval module layout: {issues:?}")));
    }
    for (name, &level) in &design.upgrades {
        if let Some(upgrade) = w.st.naval_catalog.upgrades.get(name) {
            for (_, condition) in upgrade.level_requirements.range(..=level) {
                if host.script_trigger(w, condition, owner) != Some(true) {
                    return Err(NavalCommandError::forbidden(format!("upgrade `{name}` awaits its level requirement")));
                }
            }
        }
    }
    if !matches!(design.ship_kind.as_deref(), Some("capital_ship" | "carrier" | "screen_ship" | "submarine" | "support_ship")) {
        return Err(NavalCommandError::forbidden("this hull is outside named warship production"));
    }
    // Existing starting variants remain buildable. Real-data hulls with
    // no known technology source must not silently become free unlocks.
    let historical =
        variant.is_some() && w.naval.runtime.ships().any(|s| s.owner == owner && s.hull == hull && s.variant == design.variant);
    let licensed =
        variant.and_then(|name| player_naval_design(w, owner, hull, name)).is_some_and(|d| host.has_licensed_naval_origin(w, owner, d.id));
    if !historical
        && !licensed
        && !host.design_type_unlocked(w, owner, hull)
        && (!w.st.equipment.is_empty() || w.st.tech.techs.iter().any(|t| t.enables.iter().any(|e| e == hull)))
    {
        return Err(NavalCommandError::forbidden("hull technology not researched"));
    }
    if w.st.installed_dlcs.contains("Man the Guns")
        && !historical
        && !licensed
        && w.research.researched.get(c).is_some_and(|r| design.modules.values().any(|m| !w.st.tech.module_unlocked(r, m)))
    {
        return Err(NavalCommandError::forbidden("module technology not researched"));
    }
    if !design.stats.build_cost_ic.is_finite()
        || design.stats.build_cost_ic <= 0.0
        || !design.stats.max_strength.is_finite()
        || design.stats.max_strength <= 0.0
    {
        return Err(NavalCommandError::forbidden("design has no valid cost or strength"));
    }
    if design.ship_kind.as_deref() == Some("support_ship")
        && (!design.stats.manpower.is_finite()
            || design.stats.manpower <= 0.0
            || design.stats.manpower > 1_000_000.0
            || !design.stats.naval_general_support.is_finite()
            || !design.stats.naval_repair_support.is_finite()
            || design.stats.naval_general_support < 0.0
            || design.stats.naval_repair_support < 0.0
            || (design.stats.naval_general_support == 0.0 && design.stats.naval_repair_support == 0.0))
    {
        return Err(NavalCommandError::forbidden("support hull lacks a valid native crew/capacity source"));
    }
    Ok(design)
}

pub fn naval_design_class(w: &World, design: &ResolvedDesign) -> String {
    let role = match design.ship_kind.as_deref() {
        Some("capital_ship" | "carrier") => ShipRole::Capital,
        Some("screen_ship") => ShipRole::Screen,
        Some("submarine") => ShipRole::Submarine,
        _ => ShipRole::Other,
    };
    let family = w.st.naval_catalog.archetype_of(&design.hull);
    w.st.naval_catalog
        .classes
        .values()
        .find(|cl| {
            aoww_navy::naval_ship_catalog::role_of_categories(&cl.categories) == role
                && cl.hull_need.as_deref().is_some_and(|h| w.st.naval_catalog.archetype_of(h) == family)
        })
        .map(|cl| cl.name.clone())
        .unwrap_or_else(|| design.hull.clone())
}

pub fn naval_work_cap(w: &World, design: &ResolvedDesign) -> u32 {
    if design.ship_kind.as_deref().is_some_and(|s| s == "capital_ship" || s == "carrier") {
        w.st.defines.naval_capital_line_max
    } else {
        w.st.defines.naval_line_max
    }
}

pub fn queue_ship_refit_committed(
    world: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    ship: u64,
    hull: &str,
    variant: Option<&str>,
    dockyards: u32,
    design_mio: Option<u32>,
    manufacturer: Option<u32>,
) -> Result<u64, NavalCommandError> {
    if host.raid_ship_busy(world, ship) {
        return Err(NavalCommandError::forbidden("raid origin ship cannot refit until the raid returns"));
    }
    if world.naval.transfer_voyages.contains_key(&ship) || naval_ship_in_chase(world, ship) {
        return Err(NavalCommandError::forbidden("ship must finish its physical operation before refitting"));
    }
    if world.naval.repair_returns.contains_key(&ship) {
        return Err(NavalCommandError::forbidden("ship must finish its repair voyage before refitting"));
    }
    if world.naval.refit_voyages.contains_key(&ship) {
        return Err(NavalCommandError::forbidden("ship must finish its refit return before another refit"));
    }
    let now = world.naval.navigation_runtime.fleets.iter().map(|r| r.last_hour).max().unwrap_or(0).max(world.day as u64 * 24);
    if naval_ship_in_chase(world, ship)
        || world.naval.engagements.values().any(|e| {
            e.last_hour.is_some_and(|last| last.saturating_add(1) >= aoww_types::cast::to_u32(now.min(u32::MAX as u64)))
                && e.participants.iter().flatten().any(|&id| id == ship)
        })
    {
        return Err(NavalCommandError::forbidden("ship must leave its active naval engagement before refitting"));
    }
    let mut new = resolve_naval_work_design(world, host, owner, hull, variant)?;
    let (snapshot, manufacturer_org, xp) = naval_work_mio_assignment(world, host, owner, &new, design_mio, manufacturer)?;
    if world.experience.navy_experience.get(owner.index()).copied().unwrap_or(0) < xp {
        return Err(NavalCommandError::insufficient("not enough naval experience for MIO design"));
    }
    new.stats.apply_equipment_bonus(&snapshot.combined_bonus());
    validate_naval_support_fit(world, &new).map_err(|e| NavalCommandError::invalid(e.0))?;
    if !new.stats.build_cost_ic.is_finite()
        || new.stats.build_cost_ic <= 0.0
        || !new.stats.max_strength.is_finite()
        || new.stats.max_strength <= 0.0
    {
        return Err(NavalCommandError::invalid("invalid MIO ship stats"));
    }
    let s = world.naval.runtime.ship(ShipId(ship)).ok_or_else(|| NavalCommandError::not_found("unknown ship"))?.clone();
    if s.owner != owner || s.status == ShipStatus::Sunk {
        return Err(NavalCommandError::forbidden("refit requires a live owned ship"));
    }
    mega_carrier_refit_check(world, host, ship, &new).map_err(NavalCommandError::invalid)?;
    if !world.st.naval_catalog.can_convert_hull(&s.hull, hull) {
        return Err(NavalCommandError::forbidden("source hull is not permitted by the conversion target"));
    }
    if world.naval.work.iter().any(|w| w.ship == Some(ship) && w.status != "completed") {
        return Err(NavalCommandError::conflict("ship already has a refit order"));
    }
    let port = s.home_port.ok_or_else(|| NavalCommandError::forbidden("ship has no port"))?;
    if naval_port_capacity(world, host, owner, port) == 0 {
        return Err(NavalCommandError::forbidden("ship port unavailable"));
    }
    let mut old = crate::naval_construction::designs::resolve_naval_service_design(world, &s)?;
    if let Some(snapshot) = world.naval.equipment_snapshots.get(&ship) {
        old.stats.apply_equipment_bonus(&snapshot.combined_bonus());
    }
    let refit_factor = (1.0 + world.countries.country_mods.get(owner.index()).map_or(0.0, |m| m.refit_ic_cost)).max(0.05);
    let cost = world.st.naval_catalog.refit_cost(&old, &new, world.st.defines.naval_refit_base_cost).map_err(NavalCommandError::invalid)?
        * aoww_types::cast::f64_to_f32((1.0 + snapshot.combined_bonus().get("build_cost_ic").copied().unwrap_or(0.0)).max(0.0))
        * refit_factor;
    if !cost.is_finite() || cost <= 0.0 {
        return Err(NavalCommandError::invalid("invalid MIO refit cost"));
    }
    if dockyards == 0 || dockyards > naval_work_cap(world, &new) {
        return Err(NavalCommandError::forbidden("dockyard assignment exceeds design line limit"));
    }
    let id = world.naval.fleet_registry.next_naval_work_id;
    let next = id.checked_add(1).ok_or_else(|| NavalCommandError::invalid("naval work id overflow"))?;
    begin_naval_refit_voyage(world, host, owner, ship, id, port).map_err(NavalCommandError::invalid)?;
    if naval_refit_docked(world, ship, port) {
        world.naval.runtime.set_dockyard_unavailable(owner.raw(), ShipId(ship), true).map_err(NavalCommandError::invalid)?;
    }
    world.naval.work.push(NavalWorkOrder {
        id,
        owner: owner.raw(),
        ship: Some(ship),
        hull: hull.into(),
        variant: variant.map(str::to_owned),
        name: s.name,
        port,
        dockyards,
        cost,
        status: "queued".into(),
        design_org: snapshot.design_org,
        equipment_bonus: snapshot.equipment_bonus,
        equipment_rewards: snapshot.rewards,
        manufacturer: manufacturer_org,
        ..Default::default()
    });
    world.naval.fleet_registry.next_naval_work_id = next;
    world.experience.spend_navy_experience(owner.index(), xp);
    if design_mio.is_some()
        && !variant.is_some_and(|name| {
            player_naval_design(world, owner, hull, name).is_some() || historical_naval_design(world, owner.raw(), hull, name).is_some()
        })
        && let Some(org) = world.naval.work.last().and_then(|w| w.design_org)
    {
        host.assigned_variant_mio(world, owner, org);
    }
    if let Some(org) = manufacturer_org {
        host.mio_manufacturer_callback(world, owner, org, true);
    }
    Ok(id)
}

/// What one air strike's hull settlements know, between two of its hulls, about the
/// `synchronize_naval_counts` that ends every hull settlement. It starts false in every strike,
/// so a desync left by earlier work of the hour (or written directly by a test) is still repaired
/// by the strike's first settled hull; a caller outside a strike passes a fresh default.
///
/// The synchronization only drops navigation rows, hold orders, support wear and crew rows and
/// search contacts, and stores navigation owners, crew pending owners, the ship and submarine
/// pools and the fleet registry counts. Each step reads nothing a later step writes except the
/// search, which reads the registry counts the step before it stored, so a second run over the
/// same inputs repeats the first one's verdicts and stores equal values. The pools move by the
/// active-ship counts taken around the hull change, which a surviving hull leaves equal.
///
/// Between two hulls of one strike the world changes only by: the hull's hit points, which the
/// synchronization reads only as `hp > 0`, true for every hull left above the sinking threshold;
/// docked refit progress and a sunk hull's score and crew losses, which it never reads;
/// `reconcile_repair_ship_fuel`, whose fuel rows it never reads and whose transfer voyage pruning
/// drops only voyages of missing, sunk, wrecked or ownerless hulls (whose contacts the search
/// drops before it looks at a voyage) and of hulls in a fleet (whose contacts read the fleet's
/// zone, never a voyage), and otherwise edits a voyage's owner and target, never its route
/// position; and `reconcile_carrier_air_wings`, which writes air wings, air pools, the aircraft
/// service, wing names, flights and experience, and carrier deck rows, none of them read.
/// So after one synchronization in a strike, a later hull that sinks nothing would only repeat it.
#[derive(Default)]
pub struct NavalStrikeSync {
    /// The strike's last hull settlement ran `synchronize_naval_counts`.
    synchronized: bool,
}

/// Actual port strikes reduce engineering progress only for a docked refit. A hull that survives
/// skips `synchronize_naval_counts` when `sync` says this strike already ran it (see
/// `NavalStrikeSync`); a sinking hull, or the strike's first settled one, always runs it.
pub fn apply_named_naval_port_damage(
    world: &mut World,
    host: &dyn NavalAirHost,
    ship: u64,
    hp_loss: f32,
    sync: &mut NavalStrikeSync,
) -> Result<(), String> {
    if !hp_loss.is_finite() || hp_loss < 0.0 {
        return Err("invalid port strike damage".into());
    }
    let instance = world.naval.runtime.ship(ShipId(ship)).ok_or("unknown port strike ship")?;
    if instance.status == ShipStatus::Sunk {
        return Err("port strike ship already sunk".into());
    }
    if hp_loss == 0.0 {
        return Ok(());
    }
    let docked_order =
        world.naval.work.iter().position(|w| w.ship == Some(ship) && w.status != "completed" && naval_refit_docked(world, ship, w.port));
    if let Some(index) = docked_order
        && let Some(order) = world.naval.work.get_mut(index)
    {
        // Normalized strength loss -> normalized production progress is
        // a documented unit mapping, pending original executable checks.
        let progress_loss = (hp_loss / instance.hp_max).max(0.0) * order.cost * world.st.defines.naval_refit_damage_progress;
        order.progress = (order.progress - progress_loss).max(0.0);
        return Ok(());
    }
    let after = (instance.hp - hp_loss).max(0.0);
    let before = named_counts(world);
    let applied = world.naval.runtime.apply_combat_outcomes(&[(ShipId(ship), after)], world.day).map_err(|e| format!("{e:?}"))?;
    if sync.synchronized && applied.sunk == 0 {
        // Only this surviving hull's hit points changed since the strike's last synchronization.
    } else {
        synchronize_naval_counts(world, host, &before);
        sync.synchronized = true;
    }
    crate::repair_ship_fuel::reconcile_repair_ship_fuel(world, host);
    reconcile_carrier_air_wings(world, host);
    Ok(())
}

pub fn naval_refit_available(world: &World, w: &NavalWorkOrder) -> bool {
    w.ship.is_none_or(|id| {
        world.naval.runtime.ship(ShipId(id)).is_some_and(|s| {
            s.owner == w.owner
                && s.status != ShipStatus::Sunk
                && world.st.naval_catalog.can_convert_hull(&s.hull, &w.hull)
                && naval_refit_docked(world, id, w.port)
        })
    })
}

pub fn purge_unavailable_naval_refits(world: &mut World, host: &dyn crate::NavalAirDesignHost) {
    let lost: BTreeSet<_> = world
        .naval
        .work
        .iter()
        .filter(|w| {
            w.status != "completed"
                && w.ship.is_some_and(|id| {
                    world.naval.runtime.ship(ShipId(id)).is_none_or(|s| s.status == ShipStatus::Sunk || s.owner != w.owner)
                })
        })
        .map(|w| w.id)
        .collect();
    if lost.is_empty() {
        return;
    }
    let removed: Vec<_> = world.naval.work.iter().filter(|w| lost.contains(&w.id)).cloned().collect();
    world.naval.work.retain(|w| !lost.contains(&w.id));
    for order in removed {
        if let Some(id) = order.ship {
            world.naval.repair_paused.remove(&id);
            if let Some(ship) = world.naval.runtime.ship(ShipId(id))
                && ship.status != ShipStatus::Sunk
            {
                let _ = world.naval.runtime.set_dockyard_unavailable(ship.owner, ShipId(id), false);
            }
        }
        if let Some(org) = order.manufacturer {
            host.mio_manufacturer_callback(world, CountryId(order.owner), org, false);
        }
    }
}
