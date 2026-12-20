//! Physical carrier bases for named aircraft. Sea-zone anchor positions follow
//! the existing fleet model; no anonymous aircraft acquire a carrier identity.
use crate::NavalAirHost;
use crate::air_wing_names::reconcile_air_wing_names;
use crate::air_wing_sizes::{
    air_wing_capacity, air_wing_native_capacity, aircraft_wing_base, native_aircraft_unit_spec, native_aircraft_wing_size,
};
use crate::carrier_platforms::{carrier_manifest_model, carrier_model_allowed_on, mega_aircraft_model, mega_carrier_platform};
use crate::carrier_recovery::{carrier_airborne_planes, carrier_recovery, carrier_recovery_busy};
use crate::naval_navigation::naval_fleet_province;
use crate::nuclear_strikes::military_hour;
use aoww_data::map::AirBaseLocation;
use aoww_logistics::equipment_types::EquipmentType;
use aoww_navy::naval_ship_catalog::ShipRole;
use aoww_navy::naval_ship_runtime::{ShipId, ShipStatus};
use aoww_types::CountryId;
use aoww_world::ledger::Asset;
use aoww_world::types::{AirMission, AirWing, AirWingType, NavalMission};
use aoww_world::{Bin, World};
use std::collections::BTreeSet;
use std::fmt;
use std::sync::OnceLock;

pub use aoww_world::state::carrier_aircraft::{CarrierAirWing, CarrierTargetBatch};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CarrierEmbarkError {
    Conflict(&'static str),
    NotFound(&'static str),
    Forbidden(&'static str),
    Invalid(&'static str),
    InvalidOwned(String),
    Insufficient(&'static str),
}

impl fmt::Display for CarrierEmbarkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Conflict(m) | Self::NotFound(m) | Self::Forbidden(m) | Self::Invalid(m) | Self::Insufficient(m) => f.write_str(m),
            Self::InvalidOwned(m) => f.write_str(m),
        }
    }
}

pub use aoww_world::shared_reads::carrier_air_wing_ship;

pub use aoww_world::shared_reads::is_carrier_air_wing;

pub fn carrier_deck_capacity(w: &World, _host: &dyn NavalAirHost, ship: u64) -> u32 {
    let Some(s) = w.naval.runtime.ship(ShipId(ship)).filter(|s| s.status != ShipStatus::Sunk) else {
        return 0;
    };
    let Ok(design) = crate::naval_construction::designs::shared_service_design(w, s) else {
        return 0;
    };
    let submarine = s.role == ShipRole::Submarine;
    if !submarine && design.ship_kind.as_deref() != Some("carrier") {
        return 0;
    }
    let mut stats = design.stats.clone();
    if let Some(bonus) = w.naval.equipment_snapshots.get(&ship) {
        stats.apply_equipment_bonus(&bonus.combined_bonus());
    }
    let (size, increment) = if submarine {
        (stats.submarine_carrier_size, w.st.defines.submarine_carrier_size_increment)
    } else {
        (stats.carrier_size, w.st.defines.carrier_size_increment)
    };
    // Truncate the CURRENT stat before multiplying the
    // integer increment. A fractional deck is not a fraction of ten
    // additional places. Keep the existing current-stat/MIO projection;
    // do not invent a usable physical capacity outside signed-i32 math.
    let whole = (size as f64).trunc();
    if !whole.is_finite() || whole <= 0.0 || whole > i32::MAX as f64 || increment < 1 {
        return 0;
    }
    aoww_types::cast::f64_to_i32(whole).checked_mul(increment).filter(|n| *n > 0).map_or(0, aoww_types::cast::to_u32)
}

pub fn carrier_naval_air_capable(w: &World, host: &dyn NavalAirHost, ship: u64) -> bool {
    w.naval.runtime.ship(ShipId(ship)).is_some_and(|s| s.role != ShipRole::Submarine) && carrier_deck_capacity(w, host, ship) > 0
}

fn wing_by_id(world: &World, id: u32) -> Option<&AirWing> {
    world.air.wings.get(crate::air_operations::wing_slot(world, id)?)
}

pub fn carrier_deck_planes(w: &World, ship: u64) -> u64 {
    w.naval
        .carrier_air_wings
        .iter()
        .filter(|r| r.ship == Some(ship))
        .filter_map(|r| wing_by_id(w, r.wing))
        .map(|wing| wing.count as u64)
        .sum()
}

/// A named fleet's physical navigation province is the actual carrier base.
/// A docked legacy fleet without a route retains its real home port.
pub fn carrier_location(w: &World, host: &dyn NavalAirHost, ship: u64) -> Option<AirBaseLocation> {
    let s = w.naval.runtime.ship(ShipId(ship))?;
    if s.status != ShipStatus::Available || w.naval.repair_returns.contains_key(&ship) || w.naval.transfer_voyages.contains_key(&ship) {
        return None;
    }
    let province = if let Some(fid) = s.fleet {
        naval_fleet_province(w, fid).or_else(|| {
            // Only a fleet without a navigation position needs its registry row.
            let fleet = w
                .naval
                .fleets
                .iter()
                .find(|(_, id)| **id == fid)
                .and_then(|(&id, _)| w.naval.fleet_registry.fleets.iter().find(|f| f.id == id));
            fleet.filter(|f| f.mission == NavalMission::Hold).map(|f| f.base_prov)
        })?
    } else {
        s.home_port?
    };
    if w.st.land.get(province as usize).copied() == Some(true)
        && !crate::air_navy::is_port_of(w, host, province as usize, CountryId(s.owner))
    {
        return None;
    }
    Some(AirBaseLocation { province, position: *w.st.map.centroid.get(province as usize)? })
}

pub fn carrier_embark_check(w: &World, host: &dyn NavalAirHost, owner: CountryId, wing: u32, ship: u64) -> Result<(), CarrierEmbarkError> {
    if carrier_recovery_busy(w, wing) {
        return Err(CarrierEmbarkError::Conflict("wing has aircraft awaiting carrier recovery"));
    }
    let air_wing = *w
        .air
        .wings
        .iter()
        .find(|air_wing| air_wing.id == wing && air_wing.owner == owner)
        .ok_or(CarrierEmbarkError::NotFound("owned wing not found"))?;
    if host.raid_wing_busy(w, wing) {
        return Err(CarrierEmbarkError::Forbidden("wing assigned to raid"));
    }
    let s =
        w.naval.runtime.ship(ShipId(ship)).filter(|s| s.owner == owner).ok_or(CarrierEmbarkError::NotFound("owned carrier not found"))?;
    if s.status != ShipStatus::Available {
        return Err(CarrierEmbarkError::Forbidden("carrier unavailable"));
    }
    let capacity = carrier_deck_capacity(w, host, ship);
    let location = carrier_location(w, host, ship).ok_or(CarrierEmbarkError::Forbidden("carrier location unavailable"))?;
    if carrier_air_wing_ship(w, wing) == Some(ship) {
        return Ok(());
    }
    if air_wing.count == 0
        || crate::aircraft_designs::aircraft_wing_batches(w, &air_wing)
            .iter()
            .any(|&(id, n)| n > 0 && id.is_none_or(|id| !carrier_model_allowed_on(w, host, ship, id)))
    {
        return Err(CarrierEmbarkError::Forbidden("carrier requires identified carrier-capable aircraft"));
    }
    let base = aircraft_wing_base(w, host, Some(ship)).map_err(CarrierEmbarkError::InvalidOwned)?;
    let mut unit_size = None;
    for (model, n) in crate::aircraft_designs::aircraft_wing_batches(w, &air_wing) {
        if n == 0 {
            continue;
        }
        if let Some(spec) = native_aircraft_unit_spec(w, host, model.ok_or(CarrierEmbarkError::NotFound("carrier model missing"))?, base)
            .map_err(CarrierEmbarkError::InvalidOwned)?
        {
            if unit_size.as_ref().is_some_and(|old| old != &spec) {
                return Err(CarrierEmbarkError::Forbidden("mixed native carrier air units"));
            }
            unit_size = Some(spec);
        } else if !w.st.unit_data.air_wings.units.is_empty() {
            return Err(CarrierEmbarkError::Forbidden("carrier model has no verified native unit"));
        }
    }
    if air_wing.count > w.st.defines.air_wing_max_size {
        return Err(CarrierEmbarkError::Forbidden("wing exceeds global air wing maximum"));
    }
    if unit_size.as_ref().is_some_and(|spec| air_wing.count > spec.size) {
        return Err(CarrierEmbarkError::Forbidden("wing exceeds native carrier wing size"));
    }
    if carrier_deck_planes(w, ship) + air_wing.count as u64 > capacity as u64 {
        return Err(CarrierEmbarkError::Insufficient("insufficient carrier deck capacity"));
    }
    let transfer = AirWing { mission: AirMission::None, ..air_wing };
    if crate::aircraft_designs::aircraft_coverage_fraction(w, host, &transfer, location.province as usize) < 1.0 {
        return Err(CarrierEmbarkError::Forbidden("carrier outside transfer range"));
    }
    Ok(())
}

pub fn embark_air_wing(w: &mut World, host: &dyn NavalAirHost, owner: CountryId, wing: u32, ship: u64) -> Result<(), CarrierEmbarkError> {
    carrier_embark_check(w, host, owner, wing, ship)?;
    if carrier_air_wing_ship(w, wing) == Some(ship) {
        return Ok(());
    }
    let air_wing = *w.air.wings.iter().find(|air_wing| air_wing.id == wing).ok_or(CarrierEmbarkError::NotFound("wing not found"))?;
    let mut models: Vec<_> = crate::aircraft_designs::aircraft_wing_batches(w, &air_wing)
        .into_iter()
        .filter_map(|(id, count)| id.map(|model| CarrierTargetBatch { model, count }))
        .collect();
    if let [only] = models.as_mut_slice()
        && let Some(size) = native_aircraft_wing_size(
            w,
            host,
            only.model,
            aircraft_wing_base(w, host, Some(ship)).map_err(CarrierEmbarkError::InvalidOwned)?,
        )
        .map_err(CarrierEmbarkError::InvalidOwned)?
    {
        only.count = size;
    }
    let hour = military_hour(w);
    // NAir's 48h embargo is specifically land <-> carrier transfer.
    // A deck-to-deck move preserves any original land-transfer deadline.
    let embargo = if carrier_air_wing_ship(w, wing).is_some() {
        w.naval.carrier_air_wings.iter().find(|r| r.wing == wing).map_or(0, |r| r.reinforce_after)
    } else {
        hour.saturating_add(w.st.defines.carrier_transfer_reinforce_hours as u64)
    };
    let mega_carrier = mega_carrier_platform(w, host, ship);
    if let Some(r) = w.naval.carrier_air_wings.iter_mut().find(|r| r.wing == wing) {
        r.ship = Some(ship);
        r.reinforce_after = embargo;
        r.models = models;
        r.mega_carrier = mega_carrier;
    } else {
        w.naval.carrier_air_wings.push(CarrierAirWing { wing, ship: Some(ship), reinforce_after: embargo, models, mega_carrier });
    }
    w.naval.carrier_air_wings.sort_by_key(|r| r.wing);
    if let Some(air_wing) = w.air.wings.iter_mut().find(|air_wing| air_wing.id == wing) {
        air_wing.days_in_zone = 0;
    }
    crate::air_operations::refresh_air_wing_efficiency(w, host, wing);
    Ok(())
}

pub fn carrier_model_capable(w: &World, host: &dyn NavalAirHost, model: u32) -> bool {
    host.equipment_design_any(w, model)
        .and_then(|d| crate::aircraft_designs::aircraft_catalog(w).and_then(|c| c.resolve_airframe(&d.plan.equipment).ok()))
        .is_some_and(|a| a.stats.get("carrier_capable").is_some_and(|v| v == "yes"))
}

/// A loaded physical binding needs a fitted platform, not current free
/// capacity. Truncation or a frozen bonus may leave a real deck with zero
/// usable slots; retain its aircraft so they can still be saved or landed.
fn carrier_has_fitted_deck(w: &World, _host: &dyn NavalAirHost, ship: u64) -> bool {
    let Some(s) = w.naval.runtime.ship(ShipId(ship)).filter(|s| s.status != ShipStatus::Sunk) else {
        return false;
    };
    let Ok(design) = crate::naval_construction::designs::shared_service_design(w, s) else {
        return false;
    };
    let size = if s.role == ShipRole::Submarine {
        design.stats.submarine_carrier_size
    } else if design.ship_kind.as_deref() == Some("carrier") {
        design.stats.carrier_size
    } else {
        return false;
    };
    size.is_finite() && size > 0.0
}

/// Submarine aircraft execute regional missions, not their mother's naval battle.
pub fn submarine_aircraft_platform(w: &World, ship: u64) -> bool {
    w.naval.runtime.ship(ShipId(ship)).is_some_and(|s| s.role == ShipRole::Submarine)
}

/// A diversion cannot bypass the destination platform's declared unit size.
pub fn carrier_return_batches_fit(w: &World, host: &dyn NavalAirHost, ship: u64, batches: &[(u32, u32)]) -> bool {
    let Ok(base) = aircraft_wing_base(w, host, Some(ship)) else {
        return false;
    };
    let mut unit = None;
    let mut count = 0u64;
    for &(model, n) in batches {
        if n == 0 || !carrier_model_allowed_on(w, host, ship, model) {
            return false;
        }
        count += n as u64;
        match native_aircraft_unit_spec(w, host, model, base) {
            Ok(Some(spec)) => {
                if unit.as_ref().is_some_and(|old| old != &spec) {
                    return false;
                }
                unit = Some(spec);
            }
            Ok(None) => {}
            Err(_) => return false,
        }
    }
    count > 0 && count <= w.st.defines.air_wing_max_size as u64 && unit.is_none_or(|spec| count <= spec.size as u64)
}

pub fn aircraft_base_location(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> Option<AirBaseLocation> {
    match carrier_air_wing_ship(w, wing.id) {
        Some(ship) => carrier_location(w, host, ship),
        None => aoww_world::shared_reads::air_base_location_static(&w.st, wing.base_state as usize),
    }
}

pub fn aircraft_base_available(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> bool {
    if let Some(id) = carrier_air_wing_ship(w, wing.id) {
        w.naval.runtime.ship(ShipId(id)).is_some_and(|s| s.owner == wing.owner)
            && carrier_deck_capacity(w, host, id) > 0
            && carrier_location(w, host, id).is_some()
            && crate::aircraft_designs::aircraft_wing_batches(w, wing)
                .iter()
                .all(|&(model, n)| n == 0 || model.is_some_and(|m| carrier_model_allowed_on(w, host, id, m)))
    } else {
        crate::air_navy::is_air_base_of(w, host, wing.base_state as usize, CountryId(wing.owner))
    }
}

pub fn aircraft_base_key(w: &World, wing: &AirWing) -> (u16, bool, u64) {
    carrier_air_wing_ship(w, wing.id).map_or((wing.owner, false, wing.base_state as u64), |s| (wing.owner, true, s))
}

/// Precompute `base_state -> total land-based planes` in a single `O(W)` pass
/// so batch assessment avoids `O(W^2)` crowding scans. Each wing's carrier
/// test runs once; the table spans every air base state and every land
/// wing's base, so a lookup past its end is a base no land wing uses (0).
pub fn air_base_plane_totals(world: &World) -> Vec<u64> {
    let mut totals = vec![0u64; world.buildings.state_air_base.len()];
    for w in &world.air.wings {
        if is_carrier_air_wing(world, w.id) {
            continue;
        }
        let base = usize::from(w.base_state);
        if base >= totals.len() {
            totals.resize(base.saturating_add(1), 0);
        }
        if let Some(total) = totals.get_mut(base) {
            *total += u64::from(w.count);
        }
    }
    totals
}

/// Where land-base crowding reads a base's plane total. Every variant gives
/// the exact integer sum of the per-call scan for one unchanged World: the
/// table is `air_base_plane_totals` of that World, the same wing set, the
/// same carrier test and the same `base_state` key.
#[derive(Clone, Copy)]
pub enum BasePlaneTotals<'a> {
    /// Scan every wing on each call.
    Scan,
    /// `air_base_plane_totals` of this same unchanged World.
    Ready(&'a [u64]),
    /// Built on first use by whichever caller (or Rayon job) needs it first
    /// and then shared read-only. Every caller sharing one cell must pass
    /// the same World, unchanged since the cell was created.
    Lazy(&'a OnceLock<Vec<u64>>),
}

pub fn aircraft_base_crowding(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> f64 {
    aircraft_base_crowding_with_totals(w, host, wing, BasePlaneTotals::Scan)
}

pub fn aircraft_base_crowding_with_totals(world: &World, host: &dyn NavalAirHost, wing: &AirWing, base_totals: BasePlaneTotals<'_>) -> f64 {
    if let Some(ship) = carrier_air_wing_ship(world, wing.id) {
        let planes = carrier_deck_planes(world, ship);
        let capacity = carrier_deck_capacity(world, host, ship) as u64;
        // A reduced refitted deck cannot silently mint additional sorties.
        // The overload curve is an explicit approximation pending full deck rules.
        let raw = if planes == 0 { 1.0 } else { (capacity as f64 / planes as f64).min(1.0) };
        // `carrier_capacity_penalty_reduction` shrinks what overcrowding costs; `carrier_traffic` lets
        // more planes fly from the deck (never above full).
        let m = world.countries.country_mods.get(wing.owner as usize).copied().unwrap_or_default();
        let relieved = 1.0 - (1.0 - raw) * (1.0 - f64::from(m.carrier_capacity_penalty_reduction)).clamp(0.0, 1.0);
        // At night the carrier's `carrier_night_traffic` joins its `carrier_traffic`.
        let night = crate::air_hour_runtime::air_hour_now(world).is_some_and(|h| {
            carrier_location(world, host, ship)
                .is_some_and(|b| crate::air_operations::is_night(&world.st.map, b.province as usize, aoww_types::cast::to_u32(h)))
        });
        // At night the deck's traffic is -100%; the country's `carrier_night_traffic` offsets it.
        let traffic = m.carrier_traffic + if night { -1.0 + m.carrier_night_traffic } else { 0.0 };
        (relieved * (1.0 + f64::from(traffic)).max(0.0)).min(1.0)
    } else {
        let base_totals = match base_totals {
            BasePlaneTotals::Scan => None,
            BasePlaneTotals::Ready(totals) => Some(totals),
            BasePlaneTotals::Lazy(cell) => Some(cell.get_or_init(|| air_base_plane_totals(world)).as_slice()),
        };
        let planes: u64 = if let Some(totals) = base_totals {
            totals.get(wing.base_state as usize).copied().unwrap_or(0)
        } else {
            world
                .air
                .wings
                .iter()
                .filter(|w| !is_carrier_air_wing(world, w.id) && w.base_state == wing.base_state)
                .map(|w| w.count as u64)
                .sum()
        };
        let capacity = world.buildings.state_air_base.get(wing.base_state as usize).copied().unwrap_or(0) as u64 * 200;
        if planes <= capacity { 1.0 } else { (1.0 - 2.0 * (planes as f64 / capacity.max(1) as f64 - 1.0)).clamp(0.0, 1.0) }
    }
}

pub fn carrier_reinforcement_blocked(w: &World, wing: u32) -> bool {
    carrier_recovery_busy(w, wing)
        || w.naval
            .carrier_air_wings
            .iter()
            .find(|r| r.wing == wing)
            .is_some_and(|r| r.ship.is_some() || military_hour(w) < r.reinforce_after)
}

pub fn update_carrier_composition(world: &mut World, host: &dyn NavalAirHost, wing: u32) {
    let Some(w) = wing_by_id(world, wing) else {
        return;
    };
    let mut models: Vec<_> = crate::aircraft_designs::aircraft_wing_batches(world, w)
        .into_iter()
        .filter_map(|(id, count)| id.map(|model| CarrierTargetBatch { model, count }))
        .collect();
    if let [only] = models.as_mut_slice()
        && let Ok(Some(size)) = air_wing_native_capacity(world, host, w)
    {
        only.count = size;
    }
    let mega = carrier_air_wing_ship(world, wing).is_some_and(|ship| mega_carrier_platform(world, host, ship));
    if let Some(r) = world.naval.carrier_air_wings.iter_mut().find(|r| r.wing == wing && r.ship.is_some()) {
        r.models = models;
        r.mega_carrier = mega;
    }
}

pub fn reinforce_carrier_air_wings(world: &mut World, host: &dyn NavalAirHost) {
    let hour = military_hour(world);
    for r in world.naval.carrier_air_wings.clone() {
        let Some(ship) = r.ship else {
            continue;
        };
        if hour < r.reinforce_after
            || carrier_location(world, host, ship).is_none()
            || carrier_recovery_busy(world, r.wing)
            || host.raid_wing_busy(world, r.wing)
        {
            continue;
        }
        let Some(w) = wing_by_id(world, r.wing).copied() else {
            continue;
        };
        let Ok(capacity) = air_wing_capacity(world, host, &w) else {
            continue;
        };
        let target_models: Vec<(u32, u32)> = r.models.iter().map(|m| (m.model, m.count)).collect();
        let available = (carrier_deck_capacity(world, host, ship) as u64)
            .saturating_sub(carrier_deck_planes(world, ship))
            .min(5)
            .min(capacity.saturating_sub(w.count) as u64) as u32;
        let reinforce_from_stock = |world: &mut World, mut available: u32| -> Option<(u32, bool)> {
            let role = crate::aircraft_service::service_role(w.wing_type)?;
            let native = crate::air_wing_sizes::air_wing_native_spec(world, host, &w).ok()?;
            let base = crate::air_wing_sizes::aircraft_wing_base(world, host, Some(ship)).ok()?;
            let target = native.as_ref().map_or_else(
                || aoww_types::cast::to_u32(target_models.iter().map(|m| m.1 as u64).sum::<u64>().min(capacity as u64)),
                |s| s.size,
            );
            available = available.min(target.saturating_sub(w.count));
            let src = crate::aircraft_service::ledger_source(world, host);
            let mut draws = Vec::new();
            let stock = world.air.air_service.aircraft_service.country_stock(w.owner).cloned().unwrap_or_default();
            for (&model, &count) in &stock.named {
                if available == 0 {
                    break;
                }
                if !crate::carrier_platforms::carrier_model_allowed_on(world, host, ship, model)
                    || !crate::air_reinforcement::air_reinforcement_accepts(world, w.id, CountryId(w.owner), Some(model))
                {
                    continue;
                }
                if !aoww_air_service::ServiceModelSource::resolve_model(&src, model).ok().flatten().is_some_and(|m| m.role == role) {
                    continue;
                }
                let Ok(spec) = crate::air_wing_sizes::native_aircraft_unit_spec(world, host, model, base) else {
                    continue;
                };
                if spec != native {
                    continue;
                }
                let gap = if native.is_none() {
                    let held =
                        world.air.air_service.aircraft_service.wing_assignment(w.id).and_then(|a| a.batch_of(Some(model))).unwrap_or(0);
                    target_models.iter().find(|m| m.0 == model).map_or(0, |m| m.1.saturating_sub(held))
                } else {
                    available
                };
                let n = count.min(available).min(gap);
                if n > 0 {
                    draws.push((Some(model), n));
                    available -= n;
                }
            }
            if draws.is_empty() {
                return None;
            }
            let mut ledger = world.air.air_service.aircraft_service.clone();
            ledger.assign(&src, w.owner, w.id, role, &draws).ok()?;
            let n = draws.iter().map(|(_, n)| *n).sum::<u32>();
            crate::aircraft_service::commit_aircraft_service_with_crew(world, host, ledger, true).ok()?;
            Some((n, native.is_some()))
        };
        if let Some((n, is_native)) = reinforce_from_stock(world, available) {
            if let Some(w) = world.air.wings.iter_mut().find(|w| w.id == r.wing) {
                w.count = w.count.saturating_add(n);
            }
            if is_native {
                update_carrier_composition(world, host, r.wing);
            }
        }
    }
}

pub fn land_carrier_air_wing(w: &mut World, wing: u32) {
    let hour = military_hour(w);
    if let Some(r) = w.naval.carrier_air_wings.iter_mut().find(|r| r.wing == wing && r.ship.is_some()) {
        r.ship = None;
        r.reinforce_after = hour.saturating_add(w.st.defines.carrier_transfer_reinforce_hours as u64);
    }
}

/// Aircraft on a sunk/captured hull are real losses, never reserve returns.
pub fn reconcile_carrier_air_wings(world: &mut World, host: &dyn NavalAirHost) {
    // Engine rule (docs/air.md#carrier-transfer): a wing wholly on the deck
    // of a live carrier that changed hands goes with the ship, keeping its
    // models, origins and reliability batches. Airborne or rearming wings
    // keep the existing landing/loss handling below.
    let moving: Vec<(u32, u16, u16)> = world
        .naval
        .carrier_air_wings
        .iter()
        .filter_map(|r| {
            let w = wing_by_id(world, r.wing)?;
            let ship = world.naval.runtime.ship(ShipId(r.ship?))?;
            (ship.status != ShipStatus::Sunk
                && ship.owner != w.owner
                && world.alive.get(ship.owner as usize) == Some(&true)
                && carrier_airborne_planes(world, host, w.id) == 0
                && host.carrier_raid_airborne_count(world, w.id) == 0
                && carrier_recovery(world, w.id).is_none())
            .then_some((w.id, w.owner, ship.owner))
        })
        .collect();
    for (wing, from, to) in moving {
        let Some(w) = world.air.wings.iter_mut().find(|w| w.id == wing) else { continue };
        w.owner = to;
        let (count, kind) = (w.count, w.wing_type);
        let mut moved = crate::aircraft_service::transfers::move_service_wings_to(world, &[wing], to);
        if moved.iter().all(|&n| n == 0) {
            let index = match kind {
                AirWingType::Fighter => 0,
                AirWingType::CAS => 1,
                AirWingType::StrategicBomber => 2,
                AirWingType::Scout => 3,
                AirWingType::Transport => 4,
            };
            if let Some(slot) = moved.get_mut(index) {
                *slot = count as i64;
            }
        }
        for (totals, &n) in world.pools.air_columns_mut().into_iter().zip(moved.iter()) {
            let amt = aoww_types::cast::to_i32(n.min(i32::MAX as i64));
            if let Some(slot) = totals.get_mut(from as usize) {
                *slot = slot.saturating_sub(amt).max(0);
            }
            if let Some(slot) = totals.get_mut(to as usize) {
                *slot = slot.saturating_add(amt);
            }
        }
    }
    let lost: Vec<_> = world
        .naval
        .carrier_air_wings
        .iter()
        .filter_map(|r| {
            let w = wing_by_id(world, r.wing)?;
            let id = r.ship?;
            world.naval.runtime.ship(ShipId(id)).is_none_or(|s| s.status == ShipStatus::Sunk || s.owner != w.owner).then_some(*w)
        })
        .collect();
    for w in lost {
        let airborne = carrier_airborne_planes(world, host, w.id).min(w.count);
        if let Some(a) = world.air.air_service.aircraft_service.wing_assignment(w.id) {
            let mut losses: Vec<_> = a
                .named
                .iter()
                .filter_map(|(&id, &n)| {
                    let flying = if host.carrier_raid_airborne_count(world, w.id) > 0 {
                        n
                    } else {
                        carrier_recovery(world, w.id)
                            .and_then(|r| r.models.iter().find(|(model, _)| *model == id))
                            .map_or(0, |(_, count)| *count)
                    };
                    (n > flying).then_some((Some(id), n.saturating_sub(flying)))
                })
                .collect();
            if a.anonymous > 0 {
                losses.push((None, a.anonymous));
            }
            // An entirely airborne wing loses nothing with its hull; it still loses the deck.
            if !losses.is_empty() && world.air.air_service.aircraft_service.apply_losses(w.owner, w.id, &losses).is_err() {
                continue;
            }
        }
        let total = world.pools.count_mut(Asset::from(w.wing_type), w.owner as usize);
        if let Some(total) = total {
            *total = total.saturating_sub(aoww_types::cast::to_i32(w.count.saturating_sub(airborne).min(i32::MAX as u32))).max(0);
        }
        if airborne == 0 {
            world.air.wings.retain(|a| a.id != w.id);
            reconcile_air_wing_names(world);
            world.air.wing_flights.retain(|a| a.wing != w.id);
            world.air.wing_experience.retain(|a| a.wing != w.id);
        } else if let Some(wing) = world.air.wings.iter_mut().find(|a| a.id == w.id) {
            wing.count = airborne;
            if let Some(binding) = world.naval.carrier_air_wings.iter_mut().find(|a| a.wing == w.id) {
                // Loss of the deck is not a landing. Recovery/raid reservations
                // block reinforcement until the actual destination is known.
                binding.ship = None;
            }
        }
    }
    let hour = military_hour(world);
    let airborne: BTreeSet<_> = world.air.wings.iter().filter(|w| carrier_airborne_planes(world, host, w.id) > 0).map(|w| w.id).collect();
    world.naval.carrier_air_wings.retain(|r| {
        (r.ship.is_some() || r.reinforce_after > hour || airborne.contains(&r.wing)) && world.air.wings.iter().any(|w| w.id == r.wing)
    });
    crate::carrier_battle::reconcile_carrier_battle_decks(world, host);
}

pub fn state_carrier_air_wings(w: &mut World, host: &dyn NavalAirHost, b: &mut Bin) {
    b.vec(&mut w.naval.carrier_air_wings);
    if w.naval.carrier_air_wings.windows(2).any(|r| matches!(r, [a, b] if a.wing >= b.wing))
        || w.naval.carrier_air_wings.iter().any(|r| carrier_assignment_invalid(w, host, r))
    {
        b.fail("invalid carrier aircraft assignments");
    }
}

fn carrier_assignment_invalid(world: &World, host: &dyn NavalAirHost, r: &CarrierAirWing) -> bool {
    let Some(w) = wing_by_id(world, r.wing) else {
        return true;
    };
    let kind = match w.wing_type {
        AirWingType::Fighter => EquipmentType::Fighter,
        AirWingType::CAS => EquipmentType::Cas,
        AirWingType::StrategicBomber => EquipmentType::Bomber,
        AirWingType::Scout => EquipmentType::Scout,
        AirWingType::Transport => EquipmentType::Transport,
    };
    carrier_model_manifest_invalid(world, host, r, kind) || r.ship.is_some_and(|id| carrier_live_deck_invalid(world, host, r, w, id))
}

fn carrier_model_manifest_invalid(w: &World, host: &dyn NavalAirHost, r: &CarrierAirWing, kind: EquipmentType) -> bool {
    r.models.windows(2).any(|m| matches!(m, [a, b] if a.model >= b.model))
        || r.models.is_empty()
        || r.models.iter().map(|m| m.count as u64).sum::<u64>() > u32::MAX as u64
        || r.models.iter().any(|m| {
            m.count == 0
                || !(carrier_model_capable(w, host, m.model) || r.mega_carrier && mega_aircraft_model(w, host, m.model))
                || host.equipment_design_any(w, m.model).and_then(|d| d.kind) != Some(kind)
        })
}

fn carrier_live_deck_invalid(world: &World, host: &dyn NavalAirHost, r: &CarrierAirWing, w: &AirWing, id: u64) -> bool {
    world.naval.runtime.ship(ShipId(id)).is_none_or(|s| s.status == ShipStatus::Sunk || s.owner != w.owner)
        || !carrier_has_fitted_deck(world, host, id)
        || crate::aircraft_designs::aircraft_wing_batches(world, w)
            .iter()
            .any(|&(id, n)| id.is_none_or(|id| !r.models.iter().any(|m| m.model == id && m.count >= n)))
        || crate::aircraft_designs::aircraft_wing_batches(world, w)
            .iter()
            .any(|&(id, n)| n > 0 && id.is_none_or(|id| !carrier_manifest_model(world, host, w.id, id)))
}
