//! Air and naval checks for a covert naval air strike from intelligence operations.
//!
//! Moved unchanged from `aoww-sim-intel`'s `covert_source_error`, so intelligence asks one question
//! instead of a dozen air and naval host calls. The checks run in the same order with the same texts.

use crate::NavalAirHost;
use crate::air_operations::{air_mission_base_assessment, air_mission_order_error};
use crate::air_training::{air_flight_assessment, air_mission_fuel};
use crate::aircraft_designs::{aircraft_batch_payload, aircraft_coverage_fraction, aircraft_wing_batches, aircraft_wing_mission_supported};
use crate::airport_fuel::{air_fuel_available_micro, air_fuel_budget_key, airport_fuel_reach};
use crate::carrier_aircraft::aircraft_base_available;
use crate::naval_navigation::naval_fleet_province;
use crate::naval_physical_ports::named_ship_physical_port;
use crate::port_strike::naval_air_strike_fleets;
use aoww_navy::naval_ship_runtime::{FleetId, ShipStatus};
use aoww_types::CountryId;
use aoww_types::command_error::CommandError;
use aoww_world::types::{AirMission, CovertSourcePhase};
use aoww_world::{World, state_of_province};

/// The physical wing checks of a covert strike, after the caller has checked the mission, region and
/// countries.
#[allow(clippy::too_many_arguments)]
pub fn covert_strike_wing_error(
    world: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    target: u16,
    region: u16,
    wing: u32,
    order: AirMission,
    phase: CovertSourcePhase,
) -> Result<(), String> {
    if phase != CovertSourcePhase::Launch
        && let Some(error) =
            air_mission_order_error(world, host, owner, wing, order, Some(region)).map(|e| CommandError::from(e).to_string())
    {
        return Err(error);
    }
    let w = world.air.wings.iter().find(|w| w.id == wing && w.owner == owner).ok_or("physical wing missing")?;
    if w.count == 0 || w.mission != order || w.target_zone != Some(region) {
        return Err("selected wing must already fly the selected mission in this region".into());
    }
    if !aircraft_base_available(world, host, w) {
        return Err("base unavailable".into());
    }
    if !aircraft_wing_mission_supported(world, host, w).unwrap_or_else(|| aoww_world::shared_reads::air_mission_allowed(w.wing_type, order))
    {
        return Err("mission unavailable for this wing type".into());
    }
    let has_payload = aircraft_wing_batches(world, w).iter().any(|&(model, count)| {
        count > 0
            && aircraft_batch_payload(world, host, w, model, "naval_strike_attack") > 0.0
            && aircraft_batch_payload(world, host, w, model, "naval_strike_targetting") > 0.0
    });
    if !has_payload {
        return Err("selected physical aircraft have no naval strike payload".into());
    }
    if covert_target_provinces(world, target, region, order).iter().all(|&p| aircraft_coverage_fraction(world, host, w, p) <= 0.0) {
        return Err("no reachable physical target ship in the selected region".into());
    }
    if phase == CovertSourcePhase::Launch {
        return Ok(());
    }
    let a = if phase == CovertSourcePhase::Prepare {
        air_mission_base_assessment(world, host, w)
    } else {
        air_flight_assessment(world, host, w)
    };
    if let Some(error) = a.blocked.map(|e| e.text().to_owned()) {
        return Err(error);
    }
    if a.sorties == 0 {
        return Err("selected wing has no usable sorties".into());
    }
    let fuel = air_mission_fuel(world, host, w, a.sorties).ok_or("aircraft fuel data unavailable")?;
    let required = (fuel * 1_000_000.0 / 4.0).ceil();
    if !required.is_finite()
        || required > u64::MAX as f64
        || if phase == CovertSourcePhase::Prepare {
            let local = air_fuel_available_micro(world, host, w);
            let can_supply = air_fuel_budget_key(world, host, w).1.is_none_or(|p| {
                airport_fuel_reach(world, host).get(p as usize) == Some(&true)
                    && world.logistics.supply_ratio.get(p as usize).copied().unwrap_or(0) > 0
                    && world.st.defines.supply_routing.air_max_fuel_flow_mult > 0.0
            });
            let nat_avail = aoww_logistics::fuel::national_available(
                world.pools.fuel.get(owner.index()).copied().unwrap_or(0),
                world.air.fuel_carry.get(owner.index()).copied().unwrap_or(0),
            );
            local < aoww_types::cast::f64_to_u64(required.max(0.0))
                && (!can_supply || nat_avail < aoww_types::cast::f64_to_u64(required.max(0.0)) - local)
        } else {
            air_fuel_available_micro(world, host, w) < aoww_types::cast::f64_to_u64(required.max(0.0))
        }
    {
        return Err("insufficient fuel for additional covert flight".into());
    }
    Ok(())
}

/// Provinces of the target's available ships that a covert strike in `region` can hit.
pub fn covert_target_provinces(w: &World, target: u16, region: u16, order: AirMission) -> Vec<usize> {
    w.naval
        .runtime
        .ships()
        .filter(|ship| ship.owner == target && ship.hp > 0.0 && ship.status == ShipStatus::Available)
        .filter_map(|ship| {
            if order == AirMission::PortStrike {
                let p = named_ship_physical_port(w, ship.id.0)? as usize;
                let state = state_of_province(w, aoww_types::cast::to_u32(p))?;
                (w.st.state_air_zone.get(state) == Some(&region)).then(|| w.st.states.get(state).map(|s| s.capital as usize)).flatten()
            } else {
                let fleet = ship.fleet?;
                naval_strike_fleet_province(w, target, region, fleet).map(|p| p as usize)
            }
        })
        .collect()
}

fn naval_strike_fleet_province(w: &World, target: u16, region: u16, fleet: FleetId) -> Option<u32> {
    naval_air_strike_fleets(w, None, Some(target), region)
        .into_iter()
        .find(|(id, _)| *id == fleet)
        .and_then(|(id, _)| naval_fleet_province(w, id))
}
