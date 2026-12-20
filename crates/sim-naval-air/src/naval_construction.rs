//! Named single-ship construction, declared hull conversions and a shared daily dockyard budget.
use crate::NavalAirHost;
use crate::carrier_aircraft::reconcile_carrier_air_wings;
use crate::naval_construction::designs::player_naval_design;
use crate::naval_construction::work_orders::{
    naval_design_class, naval_order_design, naval_order_production, naval_order_resources, naval_refit_available, naval_work_cap,
    purge_unavailable_naval_refits,
};
use crate::naval_mines::reconcile_naval_mine_runtime;
use crate::naval_refit_voyages::{finish_naval_refit_voyage, naval_refit_docked, prune_naval_refit_voyages};
use crate::naval_repair_return::prune_naval_repair_returns;
use crate::naval_ships::{named_counts, synchronize_naval_counts};
use crate::naval_support::{reconcile_naval_support_crews, validate_naval_support_fit};
use crate::naval_transfer_voyages::prune_naval_transfer_voyages;
use aoww_data::modifiers::energy_scaled_positive_modifier;
use aoww_data::resources as res;
pub use aoww_economy::naval_designs::{
    NavalDesign, NavalEquipmentSnapshot, NavalHistoricalDesign, NavalNameReservation, NavalPortRepairPolicy, NavalWorkOrder,
};
pub use aoww_economy::naval_designs::{NavalPortRepairEntry, NavalShipSnapshot};
use aoww_navy::naval_repair_scheduler as repair;
use aoww_navy::naval_ship_catalog::{DlcSet, ResolvedDesign, ShipRole};
use aoww_navy::naval_ship_runtime::{RepairAssignment, RepairPlan, ShipDraft, ShipId, ShipStatus, SinkRequest};
use aoww_types::CountryId;
use aoww_world::World;
use std::collections::{BTreeMap, BTreeSet};

fn naval_roman(mut number: u32) -> String {
    let mut text = String::new();
    for (value, symbol) in [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while number >= value {
            text.push_str(symbol);
            number -= value;
        }
    }
    text
}
pub fn naval_format_ship_name(prefix: &str, format: &str, number: u32) -> Result<String, String> {
    let mut text = prefix.to_owned();
    let mut chars = format.chars();
    while let Some(ch) = chars.next() {
        if ch != '%' {
            text.push(ch);
            continue;
        }
        match chars.next() {
            Some('d') => text.push_str(&number.to_string()),
            Some('s') => text.push_str(&naval_roman(number)),
            Some('%') => text.push('%'),
            _ => return Err("unsupported naval name format".into()),
        }
    }
    if text.trim().is_empty() {
        return Err("empty automatic naval name".into());
    }
    Ok(text)
}
pub fn naval_name_format_number(prefix: &str, format: &str, name: &str) -> Option<u32> {
    let body = name.strip_prefix(prefix)?;
    let (start, end, roman) = if let Some((start, end)) = format.split_once("%d") {
        (start, end, false)
    } else {
        let (start, end) = format.split_once("%s")?;
        (start, end, true)
    };
    let numeral = body.strip_prefix(&start.replace("%%", "%"))?.strip_suffix(&end.replace("%%", "%"))?;
    let number = if roman {
        let mut total = 0u32;
        let mut previous = 0u32;
        for ch in numeral.chars().rev() {
            let value = match ch {
                'I' => 1,
                'V' => 5,
                'X' => 10,
                'L' => 50,
                'C' => 100,
                'D' => 500,
                'M' => 1000,
                _ => return None,
            };
            if value < previous {
                total = total.checked_sub(value)?;
            } else {
                total = total.checked_add(value)?;
                previous = value;
            }
        }
        if naval_roman(total) != numeral {
            return None;
        }
        total
    } else {
        numeral.parse().ok()?
    };
    (number > 0).then_some(number)
}

/// Port controller pays for allied repair work; the view stays read-only.
pub fn naval_ship_repair_supplier(w: &World, host: &dyn NavalAirHost, ship: u64) -> Option<u16> {
    let instance = w.naval.runtime.ship(ShipId(ship))?;
    if instance.status == ShipStatus::Sunk || w.naval.refit_voyages.contains_key(&ship) {
        return None;
    }
    let port = crate::naval_physical_ports::named_ship_physical_port(w, ship)?;
    (crate::naval_construction::work_orders::naval_port_capacity(w, host, CountryId(instance.owner), port) > 0)
        .then(|| w.controller.get(port as usize).map(|c| c.raw()))
        .flatten()
        .filter(|&owner| (owner as usize) < w.st.n_countries)
}
/// A single national projection avoids scheduling every fleet once per row.
pub fn naval_repair_projection(w: &World, host: &dyn NavalAirHost, owner: CountryId) -> Vec<(u64, u32, String)> {
    let docks = crate::naval_construction::work_orders::naval_dockyard_counts(w)
        .into_iter()
        .map(|n| aoww_types::cast::to_i32(n))
        .collect::<Vec<_>>();
    let schedule = naval_repair_schedule(w, host, &docks);
    w.naval
        .runtime
        .active_ships()
        .filter(|s| s.owner == owner)
        .map(|s| {
            if w.naval.repair_paused.contains(&s.id.0) {
                return (s.id.0, 0, "paused".into());
            }
            if w.naval.work.iter().any(|work| work.ship == Some(s.id.0) && work.status != "completed") {
                return (s.id.0, 0, "refit".into());
            }
            if let Some(a) = schedule.assignments.iter().find(|a| a.ship == s.id) {
                return (s.id.0, a.dockyards_used, "repairing".into());
            }
            (
                s.id.0,
                0,
                schedule
                    .waiting
                    .iter()
                    .find(|wait| wait.ship == s.id)
                    .map_or_else(|| "unavailable".into(), |wait| format!("{:?}", wait.reason)),
            )
        })
        .collect()
}

pub fn apply_instant_naval_equipment_rewards(world: &mut World, host: &dyn NavalAirHost, owner: CountryId) -> Result<(), String> {
    let c = owner.index();
    let mut player = Vec::new();
    let mut history = Vec::new();
    let mut ships = Vec::new();
    let mut work = Vec::new();
    if let Some(designs) = world.naval.designs.get(c) {
        for (i, d) in designs.iter().enumerate().filter(|(_, d)| !d.retired) {
            let raw = world.st.naval_catalog.compose_design(&d.hull, &d.modules, &d.upgrades, true).map_err(|e| format!("{e:?}"))?;
            player.push((
                i,
                host.equipment_reward_snapshot(
                    world,
                    owner,
                    &d.hull,
                    &crate::naval_construction::work_orders::naval_mio_categories(world, &raw),
                    Some(&d.snapshot.rewards),
                    true,
                ),
            ));
        }
    }
    if let Some(hist) = world.naval.historical_designs.get(c) {
        for (i, d) in hist.iter().enumerate().filter(|(_, d)| !d.retired && !d.pending) {
            let raw = world.st.naval_catalog.compose_design(&d.hull, &d.modules, &d.upgrades, false).map_err(|e| format!("{e:?}"))?;
            history.push((
                i,
                host.equipment_reward_snapshot(
                    world,
                    owner,
                    &d.hull,
                    &crate::naval_construction::work_orders::naval_mio_categories(world, &raw),
                    Some(&d.snapshot.rewards),
                    true,
                ),
            ));
        }
    }
    for ship in world.naval.runtime.active_ships().filter(|ship| ship.owner == owner) {
        let mut raw = crate::naval_construction::designs::resolve_naval_service_design(world, ship).map_err(|e| e.to_string())?;
        let mut snapshot = world.naval.equipment_snapshots.get(&ship.id.0).cloned().unwrap_or_default();
        let rewards = host.equipment_reward_snapshot(
            world,
            owner,
            &raw.hull,
            &crate::naval_construction::work_orders::naval_mio_categories(world, &raw),
            Some(&snapshot.rewards),
            true,
        );
        if rewards == snapshot.rewards {
            continue;
        }
        snapshot.rewards = rewards;
        raw.stats.apply_equipment_bonus(&snapshot.combined_bonus());
        validate_naval_support_fit(world, &raw).map_err(|e| e.0.to_owned())?;
        if !raw.stats.max_strength.is_finite() || raw.stats.max_strength <= 0.0 {
            return Err("invalid instant naval equipment strength".into());
        }
        ships.push((ship.id, snapshot, raw.stats.max_strength));
    }
    let tag = world.st.tags.get(c).map(String::as_str).unwrap_or("");
    for (i, w) in world.naval.work.iter().enumerate().filter(|(_, w)| w.owner == owner && w.status != "completed") {
        let raw = crate::naval_construction::designs::resolve_naval_reference(world, tag, &w.hull, w.variant.as_deref())
            .map_err(|e| e.to_string())?;
        let rewards = host.equipment_reward_snapshot(
            world,
            owner,
            &w.hull,
            &crate::naval_construction::work_orders::naval_mio_categories(world, &raw),
            Some(&w.equipment_rewards),
            true,
        );
        if rewards == w.equipment_rewards {
            continue;
        }
        let base = 1.0 + w.equipment_bonus.get("build_cost_ic").copied().unwrap_or(0.0);
        let old = (base + w.equipment_rewards.bonus("build_cost_ic")).max(0.0);
        let new = (base + rewards.bonus("build_cost_ic")).max(0.0);
        let cost = if w.ship.is_some() {
            if old > 0.0 { w.cost as f64 * new / old } else { w.cost as f64 }
        } else {
            raw.stats.build_cost_ic as f64 * new
        };
        if !cost.is_finite() || cost <= 0.0 || cost > f32::MAX as f64 {
            return Err("invalid instant naval equipment cost".into());
        }
        work.push((i, rewards, aoww_types::cast::f64_to_f32(cost)));
    }
    for (i, rewards) in player {
        if let Some(d) = world.naval.designs.get_mut(c).and_then(|v| v.get_mut(i)) {
            d.snapshot.rewards = rewards;
        }
    }
    for (i, rewards) in history {
        if let Some(d) = world.naval.historical_designs.get_mut(c).and_then(|v| v.get_mut(i)) {
            d.snapshot.rewards = rewards;
        }
    }
    for (id, snapshot, max) in ships {
        world.naval.runtime.update_equipment_strength(id, max)?;
        if snapshot.has_equipment_bonus() {
            world.naval.equipment_snapshots.insert(id.0, snapshot);
        }
    }
    for (i, rewards, cost) in work {
        if let Some(w) = world.naval.work.get_mut(i) {
            w.equipment_rewards = rewards;
            w.cost = cost;
            w.progress = w.progress.min(cost);
        }
    }
    reconcile_naval_support_crews(world, host);
    Ok(())
}

/// The native refit tooltip specifies capture only at the occupied base.
/// An outbound ship remains at its actual sea position when a port falls.
pub fn settle_naval_refit_port_captures(world: &mut World, host: &dyn NavalAirHost) {
    let captures: Vec<_> = world
        .naval
        .work
        .iter()
        .filter(|w| w.status != "completed")
        .filter_map(|w| {
            let ship = w.ship?;
            if !naval_refit_docked(world, ship, w.port) {
                return None;
            }
            let &to = world.controller.get(w.port as usize)?;
            (world.alive.get(to.index()) == Some(&true)
                && world.wars.at_war(w.owner, to.raw())
                && world.naval.runtime.ship(ShipId(ship)).is_some_and(|s| s.owner == w.owner && s.status != ShipStatus::Sunk && s.hp > 0.0))
            .then_some((ship, to))
        })
        .collect();
    if captures.is_empty() {
        return;
    }
    let before = named_counts(world);
    for (ship, to) in captures {
        let _ = world.naval.runtime.capture_ship(ShipId(ship), to.raw());
    }
    // Prune the now-foreign detachments before reconciling physical counts.
    prune_naval_refit_voyages(world);
    prune_naval_transfer_voyages(world);
    purge_unavailable_naval_refits(world, host);
    synchronize_naval_counts(world, host, &before);
    host.reconcile_unit_fuel_buffers(world);
    reconcile_carrier_air_wings(world, host);
    reconcile_naval_mine_runtime(world);
}

fn repair_candidates(world: &World, host: &dyn NavalAirHost, refits: &BTreeSet<u64>) -> Vec<repair::RepairCandidate> {
    use rayon::prelude::*;
    // The first matching initial order has the same precedence as the
    // individual query. Never cache a ship's port across a world mutation.
    let mut orders = BTreeMap::new();
    for fleet in &world.naval.fleet_registry.fleets {
        if let Some(&id) = world.naval.fleets.get(&fleet.id) {
            orders.entry((fleet.owner, id)).or_insert(fleet);
        }
    }
    let ships: Vec<_> = world
        .naval
        .runtime
        .active_ships()
        .filter(|s| {
            !refits.contains(&s.id.0) && !world.naval.refit_voyages.contains_key(&s.id.0) && !world.naval.repair_paused.contains(&s.id.0)
        })
        .collect();
    let candidate = |s: &aoww_navy::naval_ship_runtime::ShipInstance| {
        let dock = crate::naval_physical_ports::physical_port(world, s, |owner, id| orders.get(&(owner, id)).copied());
        #[cfg(feature = "test-support")]
        assert_eq!(dock, crate::naval_physical_ports::named_ship_physical_port(world, s.id.0));
        let access = dock.is_some_and(|p| work_orders::naval_port_capacity(world, host, CountryId(s.owner), p) > 0);
        repair::RepairCandidate {
            // Runtime IDs begin at zero; the standalone scheduler reserves zero.
            ship: ShipId(s.id.0.saturating_add(1)),
            owner: s.owner,
            port: dock.or(s.home_port),
            hp: s.hp,
            hp_max: s.hp_max,
            location: if dock.is_some() { repair::RepairLocation::InPort } else { repair::RepairLocation::AtSea },
            access: if access { repair::PortAccess::Allowed } else { repair::PortAccess::Denied },
        }
    };
    if aoww_types::parallel::REPAIR_SHIPS.open(ships.len()) && rayon::current_num_threads() > 1 {
        ships.into_par_iter().with_min_len(64).map(candidate).collect()
    } else {
        ships.into_iter().map(candidate).collect()
    }
}

pub fn naval_repair_schedule(world: &World, host: &dyn NavalAirHost, dockyards: &[i32]) -> repair::RepairSchedule {
    let refits: BTreeSet<_> =
        world.naval.work.iter().filter(|w| w.ship.is_some() && w.status != "completed").filter_map(|w| w.ship).collect();
    let candidates = repair_candidates(world, host, &refits);
    let countries: Vec<_> = dockyards
        .iter()
        .enumerate()
        .map(|(c, n)| {
            let n = if world.alive.get(c).copied().unwrap_or(false) { aoww_types::cast::to_u32((*n).max(0)) } else { 0 };
            repair::CountryBudget {
                owner: aoww_types::cast::to_u16(c),
                available_dockyards: n,
                repair_limit: match world.naval.repair_limits.get(c).copied().unwrap_or(u32::MAX) {
                    u32::MAX => aoww_types::cast::f32_to_u32(n as f32 * world.st.defines.naval_repair_ratio),
                    v => v.min(n),
                },
            }
        })
        .collect();
    let port_ids: BTreeSet<_> = host.naval_base_provinces(world).into_iter().chain(candidates.iter().filter_map(|c| c.port)).collect();
    let ports: Vec<_> = port_ids
        .into_iter()
        .map(|p| repair::PortBudget {
            port: p,
            available_slots: if world
                .naval
                .port_repair_policies
                .get(&p)
                .is_some_and(|policy| world.controller.get(p as usize) == Some(&aoww_types::CountryId(policy.owner)) && !policy.enabled)
            {
                0
            } else {
                aoww_world::naval_base_level(world, p) as u32
            },
        })
        .collect();
    let policy = repair::RepairPolicy {
        dockyard_owners: ports
            .iter()
            .filter_map(|port| {
                world
                    .controller
                    .get(port.port as usize)
                    .copied()
                    .filter(|&owner| owner.index() < world.st.n_countries)
                    .map(|owner| (port.port, owner.raw()))
            })
            .collect(),
        port_priorities: world
            .naval
            .port_repair_policies
            .iter()
            .filter(|(port, policy)| {
                world.controller.get(**port as usize) == Some(&aoww_types::CountryId(policy.owner))
                    && ports.iter().any(|budget| budget.port == **port)
            })
            .map(|(&port, policy)| (port, policy.priority))
            .collect(),
        daily_hp_fractions: world
            .countries
            .country_mods
            .iter()
            .enumerate()
            .map(|(country, mods)| {
                (
                    aoww_types::cast::to_u16(country),
                    (world.st.defines.naval_repair_strength * (1.0 + mods.ship_repair_speed_factor).max(0.0)).clamp(0.0, 1.0),
                )
            })
            .collect(),
    };
    let Ok(mut schedule) = repair::schedule_repairs_with_policy(
        world.day,
        &candidates,
        &countries,
        &ports,
        repair::ScheduleRules { dockyards_per_ship: 1, port_slots_per_ship: 1, daily_hp_fraction: world.st.defines.naval_repair_strength },
        &policy,
    ) else {
        return repair::RepairSchedule {
            day: world.day,
            assignments: Vec::new(),
            waiting: Vec::new(),
            countries: countries
                .iter()
                .map(|c| repair::CountryAllocation {
                    owner: c.owner,
                    available_dockyards: c.available_dockyards,
                    repair_ceiling: c.repair_limit.min(c.available_dockyards),
                    repair_used: 0,
                    production_available: c.available_dockyards,
                })
                .collect(),
            ports: Vec::new(),
        };
    };
    // Return the original persisted IDs before any runtime mutation or projection.
    for assignment in &mut schedule.assignments {
        assignment.ship.0 -= 1;
    }
    for waiting in &mut schedule.waiting {
        waiting.ship.0 -= 1;
    }
    schedule
}

pub fn naval_resource_need(world: &World, host: &dyn NavalAirHost) -> Vec<[i32; res::N]> {
    // Only production orders consume resources. Actual repairs still run
    // later in the day even if today's resource forecast is empty.
    if !world.naval.work.iter().any(|w| !w.paused && w.status != "completed") {
        return vec![[0; res::N]; world.st.n_countries];
    }
    let docks: Vec<_> =
        crate::naval_construction::work_orders::naval_dockyard_counts(world).into_iter().map(|n| aoww_types::cast::to_i32(n)).collect();
    let schedule = naval_repair_schedule(world, host, &docks);
    let mut available: Vec<_> = schedule.countries.iter().map(|c| c.production_available).collect();
    let mut out = vec![[0i32; res::N]; world.st.n_countries];
    for w in world.naval.work.iter().filter(|w| !w.paused && w.status != "completed") {
        if crate::naval_construction::work_orders::naval_port_capacity(world, host, CountryId(w.owner), w.port) == 0
            || !naval_refit_available(world, w)
        {
            continue;
        }
        let Ok(d) = naval_order_design(world, w) else {
            continue;
        };
        let c = w.owner as usize;
        let (manufacturer, production) = naval_order_production(world, host, w, &d);
        if w.manufacturer.is_some() && manufacturer.is_none() {
            continue;
        }
        let Some(avail_slot) = available.get_mut(c) else {
            continue;
        };
        let n = w.dockyards.min(naval_work_cap(world, &d)).min(*avail_slot);
        *avail_slot -= n;
        let factor = (1.0 + production.resource_need as f64).max(0.0);
        if let Ok(resources) = naval_order_resources(world, w, &d)
            && let Some(out_row) = out.get_mut(c)
        {
            for (key, v) in resources {
                if let Some(r) = res::NAMES.iter().position(|k| *k == key)
                    && let Some(slot) = out_row.get_mut(r)
                {
                    *slot = slot.saturating_add(aoww_types::cast::f64_to_i32((v * n as f64 * factor).ceil().clamp(0.0, i32::MAX as f64)));
                }
            }
        }
    }
    out
}

/// Repair reserves first, then stable order IDs; unused capacity goes to existing convoy production.
pub fn naval_work_day(w: &mut World, host: &dyn NavalAirHost, dockyards: &[i32]) -> Vec<(u32, i64)> {
    let energy = host.energy_naval_coverages(w);
    naval_work_day_with_energy(w, host, dockyards, &energy)
}

pub fn naval_work_day_with_energy(
    world: &mut World,
    host: &dyn NavalAirHost,
    dockyards: &[i32],
    energy_coverages: &[f32],
) -> Vec<(u32, i64)> {
    prune_naval_repair_returns(world);
    settle_naval_refit_port_captures(world, host);
    prune_naval_refit_voyages(world);
    prune_naval_transfer_voyages(world);
    purge_unavailable_naval_refits(world, host);
    let mut mio_ic = Vec::new();
    let schedule = naval_repair_schedule(world, host, dockyards);
    world.naval.dockyards_used = schedule.countries.iter().map(|c| c.repair_used).collect();
    let mut available: Vec<_> = schedule.countries.iter().map(|c| c.production_available).collect();
    // Clear stale repairing state when no current work allocation exists.
    let refits: BTreeSet<_> = world.naval.work.iter().filter(|w| w.status != "completed").filter_map(|w| w.ship).collect();
    let released: Vec<_> = world
        .naval
        .runtime
        .active_ships()
        .filter(|s| s.status == ShipStatus::Repairing && !refits.contains(&s.id.0))
        .map(|s| (s.owner, s.id))
        .collect();
    for (owner, id) in released {
        let _ = world.naval.runtime.set_dockyard_unavailable(owner, id, false);
    }
    for a in &schedule.assignments {
        let plan = RepairPlan {
            owner: a.owner,
            day: world.day,
            assignments: vec![RepairAssignment { ship: a.ship, hp_repaired: a.hp_repaired, capability_used: a.dockyards_used as f32 }],
            skipped: vec![],
        };
        let _ = world.naval.runtime.apply_repair(&plan);
    }
    let before = named_counts(world);
    for i in 0..world.naval.work.len() {
        let Some(w) = world.naval.work.get(i).cloned() else {
            continue;
        };
        if let Some(slot) = world.naval.work.get_mut(i) {
            slot.allocated = 0;
        }
        if w.status == "completed" {
            continue;
        }
        if w.paused {
            if let Some(slot) = world.naval.work.get_mut(i) {
                slot.status = "paused".into();
            }
            continue;
        }
        if crate::naval_construction::work_orders::naval_port_capacity(world, host, CountryId(w.owner), w.port) == 0 {
            if let Some(slot) = world.naval.work.get_mut(i) {
                slot.status = "port unavailable".into();
            }
            continue;
        }
        if !naval_refit_available(world, &w) {
            if let Some(slot) = world.naval.work.get_mut(i) {
                slot.status = "refit ship unavailable".into();
            }
            continue;
        }
        let design = match naval_order_design(world, &w) {
            Ok(d) => d,
            Err(e) => {
                if let Some(slot) = world.naval.work.get_mut(i) {
                    slot.status = e;
                }
                continue;
            }
        };
        let c = w.owner as usize;
        let (manufacturer, production) = naval_order_production(world, host, &w, &design);
        if w.manufacturer.is_some() && manufacturer.is_none() {
            if let Some(slot) = world.naval.work.get_mut(i) {
                slot.status = "manufacturer unavailable".into();
            }
            continue;
        }
        let n = w.dockyards.min(naval_work_cap(world, &design)).min(available.get(c).copied().unwrap_or(0));
        if n == 0 {
            if let Some(slot) = world.naval.work.get_mut(i) {
                slot.status = "waiting for dockyards".into();
            }
            continue;
        }
        if let Some(slot) = available.get_mut(c) {
            *slot -= n;
        }
        if let Some(slot) = world.naval.dockyards_used.get_mut(c) {
            *slot += n;
        }
        if let Some(slot) = world.naval.work.get_mut(i) {
            slot.allocated = n;
        }
        let resources = match naval_order_resources(world, &w, &design) {
            Ok(resources) => resources,
            Err(error) => {
                if let Some(slot) = world.naval.work.get_mut(i) {
                    slot.status = error;
                }
                continue;
            }
        };
        let resource_need = (1.0 + production.resource_need as f64).max(0.0);
        let missing: f32 = resources
            .iter()
            .filter(|(_, amount)| **amount * resource_need > 0.0)
            .filter_map(|(key, _)| res::NAMES.iter().position(|r| r == key))
            .map(|r| {
                world.commerce.trade.res_shortage.get(c).and_then(|row| row.get(r)).copied().unwrap_or(0.0)
                    * world.commerce.trade.res_need.get(c).and_then(|row| row.get(r)).copied().unwrap_or(0) as f32
            })
            .sum();
        let resource_factor = (1.0
            + missing * world.st.defines.production_resource_lack_penalty * (1.0 + production.resource_penalty).max(0.0))
        .clamp(0.0, 1.0);
        let license_speed = aoww_types::cast::f64_to_f32(
            w.variant
                .as_deref()
                .and_then(|name| player_naval_design(world, CountryId(w.owner), &w.hull, name))
                .map_or(1.0, |design| host.licensed_naval_production_speed(world, CountryId(w.owner), design.id)),
        );
        let mods = world.countries.country_mods.get(c).copied().unwrap_or_default();
        let energy_c = energy_coverages.get(c).copied().unwrap_or(0.0);
        let dockyard_bonus = mods.dockyard_output + mods.dockyard_powered_output;
        let energy_bonus = aoww_types::cast::f64_to_f32(energy_scaled_positive_modifier(dockyard_bonus as f64, energy_c));
        let ic = n as f32
            * aoww_types::cast::f64_to_f32(world.st.defines.factory_speeds_at_energy(energy_c)[2])
            * resource_factor
            * license_speed
            * (1.0 + production.capacity).max(0.0)
            * (1.0 + energy_bonus + if w.ship.is_some() { mods.ship_refit_speed_factor } else { 0.0 }).max(0.0);
        // Ships use refit_speed. Generic equipment conversion bonuses do not apply.
        let progress = ic / (1.0 + production.cost).max(0.01);
        let new_progress = (w.progress + progress).min(w.cost);
        if let Some(slot) = world.naval.work.get_mut(i) {
            slot.status = if resource_factor == 0.0 {
                "resource blocked"
            } else if resource_factor < 1.0 {
                "resource shortage"
            } else {
                "working"
            }
            .into();
            slot.progress = new_progress;
        }
        if let Some(m) = manufacturer {
            let actual = ic * if progress > 0.0 { ((w.cost - w.progress) / progress).clamp(0.0, 1.0) } else { 0.0 };
            if actual > 0.0 {
                mio_ic.push((m, aoww_types::cast::f64_to_i64((actual as f64 * 100.0).round())));
            }
        }
        if new_progress < w.cost {
            continue;
        }
        let target_class = naval_design_class(world, &design);
        let result = if let Some(id) = w.ship {
            world.naval.runtime.finish_refit_with_catalog(w.owner, ShipId(id), &design, &target_class, &world.st.naval_catalog).map(|_| ())
        } else {
            let role = match design.ship_kind.as_deref() {
                Some("capital_ship" | "carrier") => ShipRole::Capital,
                Some("screen_ship") => ShipRole::Screen,
                Some("submarine") => ShipRole::Submarine,
                _ => ShipRole::Other,
            };
            let family = world.st.naval_catalog.archetype_of(&w.hull);
            let class = world
                .st
                .naval_catalog
                .classes
                .values()
                .find(|cl| {
                    aoww_navy::naval_ship_catalog::role_of_categories(&cl.categories) == role
                        && cl.hull_need.as_deref().is_some_and(|h| world.st.naval_catalog.archetype_of(h) == family)
                })
                .map(|cl| cl.name.clone())
                .unwrap_or_else(|| w.hull.clone());
            world
                .naval
                .runtime
                .register(ShipDraft {
                    owner: w.owner,
                    class,
                    role,
                    hull: w.hull,
                    variant: design.variant,
                    name: w.name,
                    fleet: None,
                    home_port: Some(w.port),
                    hp: design.stats.max_strength,
                    hp_max: design.stats.max_strength,
                    experience: 0.0,
                    pride: false,
                })
                .map(|id| {
                    if w.design_org.is_some() || !w.equipment_bonus.is_empty() || !w.equipment_rewards.is_empty() {
                        world.naval.equipment_snapshots.insert(
                            id.0,
                            NavalEquipmentSnapshot {
                                design_org: w.design_org,
                                equipment_bonus: w.equipment_bonus.clone(),
                                rewards: w.equipment_rewards.clone(),
                            },
                        );
                    }
                })
                .map_err(|e| e.to_string())
        };
        let new_status = match result {
            Ok(()) => {
                if let Some(ship) = w.ship {
                    if w.design_org.is_some() || !w.equipment_bonus.is_empty() || !w.equipment_rewards.is_empty() {
                        world.naval.equipment_snapshots.insert(
                            ship,
                            NavalEquipmentSnapshot {
                                design_org: w.design_org,
                                equipment_bonus: w.equipment_bonus.clone(),
                                rewards: w.equipment_rewards.clone(),
                            },
                        );
                    } else {
                        world.naval.equipment_snapshots.remove(&ship);
                    }
                }
                "completed".into()
            }
            Err(e) => e,
        };
        let completed = new_status == "completed";
        if let Some(slot) = world.naval.work.get_mut(i) {
            slot.status = new_status;
        }
        if completed && let Some(org) = w.manufacturer {
            host.mio_manufacturer_callback(world, CountryId(w.owner), org, false);
        }
        if completed && let Some(ship) = w.ship {
            finish_naval_refit_voyage(world, ship, false);
        }
    }
    synchronize_naval_counts(world, host, &before);
    reconcile_naval_support_crews(world, host);
    mio_ic
}

pub mod designs;
#[path = "naval_construction/naming_history.rs"]
pub mod naming_history;
#[path = "naval_construction/work_orders.rs"]
pub mod work_orders;
