//! Manual named-fleet changes preserve physical location and carried oil.
//! Busy-operation exclusion is an engine consistency policy, not proof of
//! native manual-command permission or exact merge scheduling.
use crate::NavalAirHost;
use crate::naval_physical_ports::named_ship_physical_port;
use crate::nuclear_strikes::military_hour;
use aoww_navy::naval_navigation::FleetNavigation;
use aoww_navy::naval_ship_catalog::ShipRole;
use aoww_navy::naval_ship_runtime::{ShipId, ShipStatus, TransferPlan, TransferStep};
use aoww_types::{CountryId, NONE};
use aoww_world::World;
use aoww_world::types::{Fleet, NavalMission};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavalTransferError {
    Invalid(&'static str),
    InvalidOwned(String),
    Forbidden(&'static str),
    Conflict(&'static str),
    NotFound(&'static str),
    Stale(&'static str),
}

impl fmt::Display for NavalTransferError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(m) | Self::Forbidden(m) | Self::Conflict(m) | Self::NotFound(m) | Self::Stale(m) => f.write_str(m),
            Self::InvalidOwned(m) => f.write_str(m),
        }
    }
}

pub fn named_ship_manual_transfer_available(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    ship: u64,
) -> Result<(), NavalTransferError> {
    let s = w
        .naval
        .runtime
        .ship(ShipId(ship))
        .filter(|s| s.owner == owner && s.hp > 0.0 && s.status == ShipStatus::Available)
        .ok_or(NavalTransferError::Forbidden("requires an available owned ship"))?;
    if w.alive.get(owner.index()) != Some(&true) {
        return Err(NavalTransferError::Forbidden("country is unavailable"));
    }
    if w.naval.transfer_voyages.contains_key(&ship)
        || w.naval.repair_returns.contains_key(&ship)
        || w.naval.refit_voyages.contains_key(&ship)
        || host.raid_ship_busy(w, ship)
        || crate::naval_condition::naval_ship_in_chase(w, ship)
        || w.naval.work.iter().any(|work| work.status != "completed" && work.ship == Some(ship))
    {
        return Err(NavalTransferError::Conflict("ship remains reserved by an active operation"));
    }
    let position =
        crate::naval_transfer_voyages::naval_transfer_position(w, s.id.0).ok_or(NavalTransferError::Invalid("ship position is unknown"))?;
    if position.last_hour > military_hour(w) {
        return Err(NavalTransferError::Stale("ship position is newer than command hour"));
    }
    Ok(())
}

pub fn named_reserve_deploy_candidates(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    base: u32,
    submarines: bool,
    limit: usize,
) -> Vec<ShipId> {
    if !crate::air_navy::is_port_of(w, host, base as usize, owner)
        || crate::naval_construction::work_orders::naval_port_capacity(w, host, owner, base) == 0
    {
        return Vec::new();
    }
    w.naval
        .runtime
        .active_ships()
        .filter(|s| {
            s.owner == owner
                && s.fleet.is_none()
                && if submarines { s.role == ShipRole::Submarine } else { matches!(s.role, ShipRole::Capital | ShipRole::Screen) }
        })
        .filter(|s| {
            named_ship_physical_port(w, s.id.0) == Some(base) && named_ship_manual_transfer_available(w, host, owner, s.id.0).is_ok()
        })
        .take(limit)
        .map(|s| s.id)
        .collect()
}

pub fn can_create_named_fleet(w: &World, host: &dyn NavalAirHost, owner: CountryId, base: u32, ships: &[ShipId]) -> Result<(), String> {
    create_named_fleet_in_place(&mut w.clone(), host, owner, base, &ships.iter().map(|s| s.0).collect::<Vec<_>>())
        .map(|_| ())
        .map_err(|error| error.to_string())
}

pub fn transfer_named_ships_in_place(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    ships: &[u64],
    target: Option<u32>,
) -> Result<(), NavalTransferError> {
    if ships.is_empty() {
        return Err(NavalTransferError::Invalid("select at least one ship"));
    }
    let unique: BTreeSet<_> = ships.iter().copied().collect();
    if unique.len() != ships.len() {
        return Err(NavalTransferError::Invalid("duplicate ship selection"));
    }
    for &ship in &unique {
        named_ship_manual_transfer_available(w, host, owner, ship)?;
    }
    let runtime = if let Some(engine) = target {
        if !w.naval.fleet_registry.fleets.iter().any(|f| f.id == engine && f.owner == owner)
            || crate::naval_refit_voyages::refit_fleet_locked(w, engine)
        {
            return Err(NavalTransferError::Forbidden("target fleet is unavailable"));
        }
        let runtime = *w.naval.fleets.get(&engine).ok_or(NavalTransferError::Invalid("target is not a named fleet"))?;
        for &ship in &w.naval.runtime.fleet(runtime).ok_or(NavalTransferError::NotFound("target fleet is missing"))?.members {
            named_ship_manual_transfer_available(w, host, owner, ship)?;
        }
        Some(runtime)
    } else {
        None
    };
    let target_position = target
        .map(|id| {
            crate::naval_transfer_voyages::fleet_transfer_position(w, id).ok_or(NavalTransferError::Invalid("target position is unknown"))
        })
        .transpose()?;
    let mut direct = Vec::new();
    let mut voyages = Vec::new();
    let mut docked = Vec::new();
    let mut origins = BTreeMap::<u32, (u64, Vec<u64>)>::new();
    let mut detach = Vec::new();
    for &id in &unique {
        let s = w.naval.runtime.ship(ShipId(id)).ok_or(NavalTransferError::NotFound("ship not found"))?;
        if runtime.is_some() && s.fleet == runtime {
            continue;
        }
        if target.is_none() && s.fleet.is_none() {
            return Err(NavalTransferError::Conflict("ship is already in reserve"));
        }
        let position = crate::naval_transfer_voyages::naval_transfer_position(w, id)
            .ok_or(NavalTransferError::Invalid("departure position is unknown"))?;
        if target_position.as_ref().is_some_and(|p| crate::naval_transfer_voyages::naval_transfer_positions_equal(w, &position, p)) {
            direct.push(id);
        } else if target.is_none()
            && let Some(port) = named_ship_physical_port(w, id)
                .filter(|&p| crate::naval_construction::work_orders::naval_port_capacity(w, host, owner, p) > 0)
        {
            docked.push((id, port));
        } else {
            voyages.push(
                crate::naval_transfer_voyages::plan_naval_transfer_voyage(w, host, owner, id, target, military_hour(w))
                    .map_err(NavalTransferError::InvalidOwned)?,
            );
        }
        if let Some(source) = s.fleet {
            let engine = w
                .naval
                .fleets
                .iter()
                .find(|(_, r)| **r == source)
                .map(|(&id, _)| id)
                .ok_or(NavalTransferError::Invalid("source fleet mapping is unknown"))?;
            let f = w
                .naval
                .fleet_registry
                .fleets
                .iter()
                .find(|f| f.id == engine && f.owner == owner)
                .ok_or(NavalTransferError::Forbidden("source fleet is unavailable"))?;
            let base = host.fleet_detach_base_micro(w, f);
            origins.entry(engine).or_insert_with(|| (base, Vec::new())).1.push(id);
            detach.push(TransferStep::ToReserve { ship: ShipId(id) });
        }
    }
    if !detach.is_empty() {
        w.naval
            .runtime
            .apply_transfer(&TransferPlan { owner: owner.raw(), steps: detach })
            .map_err(|e| NavalTransferError::InvalidOwned(format!("{e:?}")))?;
    }
    for (&origin, (base, ids)) in &origins {
        crate::repair_ship_fuel::detach_repair_ship_fuel(w, host, owner, origin, ids, *base);
        w.naval.search_runtime.invalidate_fleet(origin);
    }
    // Install independent records before any count reconciliation can drop
    // an empty source cursor. Every record already owns its real departure.
    for voyage in voyages {
        crate::naval_transfer_voyages::apply_naval_transfer_voyage(w, voyage).map_err(NavalTransferError::InvalidOwned)?;
    }
    for (ship, port) in docked {
        w.naval.runtime.set_ship_port(owner.raw(), ShipId(ship), Some(port)).map_err(NavalTransferError::InvalidOwned)?;
    }
    if let Some(runtime) = runtime
        && !direct.is_empty()
    {
        w.naval
            .runtime
            .apply_transfer(&TransferPlan {
                owner: owner.raw(),
                steps: direct.iter().map(|&ship| TransferStep::ToFleet { ship: ShipId(ship), fleet: runtime }).collect(),
            })
            .map_err(|e| NavalTransferError::InvalidOwned(format!("{e:?}")))?;
        let port = w.naval.runtime.fleet(runtime).and_then(|f| f.base_prov);
        for &ship in &direct {
            w.naval.runtime.set_ship_port(owner.raw(), ShipId(ship), port).map_err(NavalTransferError::InvalidOwned)?;
        }
    }
    crate::naval_ships::refresh_naval_roster(w, host);
    for ship in direct {
        crate::repair_ship_fuel::join_repair_ship_fuel(w, host, ship, target);
    }
    if let Some(target) = target {
        w.naval.search_runtime.invalidate_fleet(target);
    }
    host.reconcile_unit_fuel_buffers(w);
    Ok(())
}

pub fn create_named_fleet_in_place(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    base: u32,
    ships: &[u64],
) -> Result<u32, NavalTransferError> {
    if !crate::air_navy::is_port_of(w, host, base as usize, owner) || ships.is_empty() {
        return Err(NavalTransferError::Forbidden("requires a usable port and at least one ship"));
    }
    if ships.iter().copied().collect::<BTreeSet<_>>().len() != ships.len() {
        return Err(NavalTransferError::Invalid("duplicate ship selection"));
    }
    for &ship in ships {
        named_ship_manual_transfer_available(w, host, owner, ship)?;
    }
    // Stable identity selects the physical anchor, independently of picker order.
    let &anchor = ships.iter().min().ok_or(NavalTransferError::Invalid("requires at least one ship"))?;
    let position = crate::naval_transfer_voyages::naval_transfer_position(w, anchor)
        .ok_or(NavalTransferError::Invalid("anchor position is unknown"))?;
    let id = w.naval.fleet_registry.next_fleet_id;
    let next = id.checked_add(1).ok_or(NavalTransferError::Invalid("fleet id overflow"))?;
    let runtime = w.naval.runtime.peek_next_fleet_id();
    w.naval
        .runtime
        .apply_transfer(&TransferPlan {
            owner: owner.raw(),
            steps: vec![TransferStep::CreateFleet { fleet: runtime, name: format!("Task force {id}"), base: Some(base) }],
        })
        .map_err(|e| NavalTransferError::InvalidOwned(format!("{e:?}")))?;
    w.naval.fleets.insert(id, runtime);
    w.naval.fleet_registry.next_fleet_id = next;
    w.naval.fleet_registry.fleets.push(Fleet {
        id,
        owner: owner.raw(),
        base_prov: base,
        target_zone: w.st.coastal_sea_zone.get(base as usize).copied().filter(|&z| z != NONE),
        mission: NavalMission::Hold,
        capitals: 0,
        screens: 0,
        submarines: 0,
        mission_efficiency: 100,
    });
    let p = position.province().ok_or(NavalTransferError::Invalid("anchor cursor is invalid"))?;
    let mut route = vec![p];
    if position.progress_mm > 0 {
        route.push(*position.route.get(position.leg as usize + 1).ok_or(NavalTransferError::Invalid("anchor entered edge is missing"))?);
    }
    w.naval.navigation_runtime.fleets.push(FleetNavigation {
        fleet: runtime.0,
        owner: owner.raw(),
        last_hour: military_hour(w),
        route,
        leg: 0,
        progress_mm: position.progress_mm,
        destination_zone: None,
    });
    w.naval.navigation_runtime.fleets.sort_by_key(|r| r.fleet);
    transfer_named_ships_in_place(w, host, owner, ships, Some(id))?;
    Ok(id)
}
