//! Explicit native Hold / Ctrl-Hold intent. Port distance/ties and completing
//! an entered edge before turning are engine policies, not native measurements.
use crate::{Bin, NavalAirHost};
use aoww_data::map::ProvKind;
use aoww_navy::naval_navigation::FleetNavigation;
use aoww_types::{CountryId, NONE};
use aoww_world::types::NavalMission;
use aoww_world::{World, military_hour};
use std::collections::HashSet;
use std::fmt;

pub use aoww_navy::naval_hold::NavalHoldOrder;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavalHoldError {
    Invalid(&'static str),
    Forbidden(&'static str),
    Conflict(&'static str),
    NotFound(&'static str),
    Insufficient(&'static str),
    Other(String),
}

impl fmt::Display for NavalHoldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(m) | Self::Forbidden(m) | Self::Conflict(m) | Self::NotFound(m) | Self::Insufficient(m) => f.write_str(m),
            Self::Other(m) => f.write_str(m),
        }
    }
}

pub fn fleet_hold_order_check(w: &World, host: &dyn NavalAirHost, owner: CountryId, id: u32, stay: bool) -> Result<(), NavalHoldError> {
    fleet_hold_plan(w, host, owner, id, stay).map(|_| ())
}

/// Same planner for public preflight and actual command. Anonymous fleets
/// have no proved physical cursor, so cannot acquire a fabricated one.
fn fleet_hold_plan(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    id: u32,
    stay: bool,
) -> Result<(FleetNavigation, NavalHoldOrder), NavalHoldError> {
    if w.alive.get(owner.index()) != Some(&true) {
        return Err(NavalHoldError::Forbidden("Hold requires a living country"));
    }
    host.player_fleet_available(w, owner, id)?;
    let fleet = w
        .naval
        .fleet_registry
        .fleets
        .iter()
        .find(|f| f.id == id && f.owner == owner)
        .ok_or(NavalHoldError::NotFound("your fleet was not found"))?;
    let runtime = w.naval.fleets.get(&id).ok_or(NavalHoldError::Forbidden("fleet physical position is unknown"))?;
    let position = crate::naval_transfer_voyages::fleet_transfer_position(w, id)
        .ok_or(NavalHoldError::Forbidden("fleet physical position is unknown or newer than command time"))?;
    let from = position.province().ok_or(NavalHoldError::Forbidden("fleet physical position is unknown"))?;
    if !crate::naval_repair_return::repair_navigation_valid(w, &position.route, position.leg, position.progress_mm) {
        return Err(NavalHoldError::Invalid("invalid physical Hold departure"));
    }
    let mut row = FleetNavigation {
        fleet: runtime.0,
        owner: owner.raw(),
        last_hour: military_hour(w),
        route: if position.progress_mm > 0 {
            vec![from, *position.route.get(position.leg as usize + 1).ok_or(NavalHoldError::Invalid("invalid entered edge"))?]
        } else {
            vec![from]
        },
        leg: 0,
        progress_mm: position.progress_mm,
        destination_zone: None,
    };
    let mut order = NavalHoldOrder { owner: owner.raw(), stay, port: None };
    let fleet_owner = fleet.owner;
    plan_hold_return(w, host, CountryId(fleet_owner), &mut row, &mut order);
    Ok((row, order))
}

pub fn set_fleet_hold(w: &mut World, host: &dyn NavalAirHost, owner: CountryId, id: u32, stay: bool) -> Result<(), NavalHoldError> {
    let (row, order) = fleet_hold_plan(w, host, owner, id, stay)?;
    let rows = &mut w.naval.navigation_runtime.fleets;
    match rows.binary_search_by_key(&row.fleet, |r| r.fleet) {
        Ok(i) => {
            if let Some(slot) = rows.get_mut(i) {
                *slot = row;
            }
        }
        Err(i) => rows.insert(i, row),
    }
    w.naval.hold_orders.insert(id, order);
    if let Some(fleet) = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == id && f.owner == owner) {
        fleet.mission = NavalMission::Hold;
    }
    w.naval.search_runtime.invalidate_fleet(id);
    Ok(())
}

/// Re-evaluate access/building loss from the actual cursor. Never restore
/// an unentered cancelled mission route or teleport to the configured base.
fn plan_hold_return(w: &World, host: &dyn NavalAirHost, owner: CountryId, row: &mut FleetNavigation, order: &mut NavalHoldOrder) {
    if order.stay {
        return;
    }
    let Some(from) = row.province() else {
        order.port = None;
        return;
    };
    let endpoint = if row.progress_mm > 0 { row.route.get(row.leg as usize + 1).copied().unwrap_or(from) } else { from };
    let route = if row.progress_mm > 0 && !crate::sea_access::sea_edge_allowed(w, host, owner, from, endpoint, true) {
        None
    } else {
        crate::naval_transfer_voyages::transfer_nearest_port(w, host, owner, endpoint)
    };
    order.port = route.as_ref().and_then(|r| r.last().copied());
    let suffix = route.unwrap_or_else(|| vec![endpoint]);
    row.route = if row.progress_mm > 0 { std::iter::once(from).chain(suffix).collect() } else { suffix };
    row.leg = 0;
    row.destination_zone = None;
}

pub fn prepare_fleet_hold_navigation(
    w: &mut World,
    host: &dyn NavalAirHost,
    fleet_id: u32,
    fleet_owner: u16,
    row: &mut FleetNavigation,
) -> bool {
    let Some(mut order) = w.naval.hold_orders.get(&fleet_id).cloned() else {
        return false;
    };
    plan_hold_return(w, host, CountryId(fleet_owner), row, &mut order);
    w.naval.hold_orders.insert(fleet_id, order);
    true
}

pub fn cancel_fleet_hold_order(w: &mut World, id: u32) {
    if w.naval.hold_orders.remove(&id).is_none() {
        return;
    }
    let now = military_hour(w);
    if let Some(fid) = w.naval.fleets.get(&id)
        && let Some(row) = w.naval.navigation_runtime.fleets.iter_mut().find(|r| r.fleet == fid.0)
        && let Some(from) = row.province()
    {
        row.route = if row.progress_mm > 0 {
            row.route.get(row.leg as usize + 1).copied().map_or_else(|| vec![from], |next| vec![from, next])
        } else {
            vec![from]
        };
        row.leg = 0;
        row.destination_zone = None;
        row.last_hour = row.last_hour.max(now);
    }
}

pub fn prune_naval_hold_orders(w: &mut World) {
    if w.naval.hold_orders.is_empty() {
        return;
    }
    // Ownership changes cancel manual intent; the real navigation cursor is
    // retained by reconcile_naval_navigation, rather than moving the fleet.
    let valid_holds: HashSet<(u32, u16)> = w
        .naval
        .fleet_registry
        .fleets
        .iter()
        .filter(|f| f.mission == NavalMission::Hold && w.alive.get(f.owner as usize) == Some(&true))
        .map(|f| (f.id, f.owner))
        .collect();
    w.naval.hold_orders.retain(|id, o| {
        valid_holds.contains(&(*id, o.owner))
            && w.naval.fleets.get(id).and_then(|r| w.naval.runtime.fleet(*r)).is_some_and(|f| f.owner == o.owner)
    });
}

pub fn validate_naval_hold_orders(w: &World) -> bool {
    w.naval.hold_orders.iter().all(|(id, o)| {
        w.alive.get(o.owner as usize) == Some(&true)
            && w.naval.fleet_registry.fleets.iter().any(|f| f.id == *id && f.owner == o.owner && f.mission == NavalMission::Hold)
            && w.naval.fleets.get(id).and_then(|fid| w.naval.runtime.fleet(*fid)).is_some_and(|f| f.owner == o.owner)
            && w.naval.fleets.get(id).is_some_and(|fid| {
                w.naval.navigation_runtime.fleets.iter().any(|r| {
                    r.fleet == fid.0
                        && r.owner == o.owner
                        && if o.stay || o.port.is_none() {
                            r.leg == 0 && r.route.len() == if r.progress_mm > 0 { 2 } else { 1 }
                        } else {
                            r.destination_zone.is_none() && r.route.last().copied() == o.port
                        }
                })
            })
            && (!o.stay || o.port.is_none())
            && o.port.is_none_or(|p| {
                w.st.map.defs.get(p as usize).is_some_and(|d| d.kind != ProvKind::Sea)
                    && w.st.coastal_sea_zone.get(p as usize).is_some_and(|&z| z != NONE)
            })
    })
}

pub fn state_naval_hold_orders(world: &mut World, b: &mut Bin) {
    let mut rows = world.naval.hold_orders.iter().map(|(&id, o)| (id, o.clone())).collect::<Vec<_>>();
    b.vec(&mut rows);
    if rows.windows(2).any(|w| matches!(w, [a, b] if a.0 >= b.0)) {
        b.fail("unordered or duplicate naval Hold orders");
        return;
    }
    if !b.writing() && !b.is_err() {
        world.naval.hold_orders = rows.into_iter().collect();
    }
}
