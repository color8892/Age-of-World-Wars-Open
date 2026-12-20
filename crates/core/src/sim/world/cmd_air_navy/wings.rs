use super::super::command_error::CommandError;
use super::super::{AirNavyCommand, AirWingType, CountryId, World, raids};
use crate::sim::air_navy::is_air_base_of;
use crate::sim::air_navy::new_wing;
use crate::sim::air_operations::refresh_air_wing_efficiency;
use crate::sim::air_transport::air_supply_activation_cost;
use crate::sim::air_volunteers::is_air_volunteer_wing;
use crate::sim::carrier_aircraft::land_carrier_air_wing;
use crate::sim::carrier_recovery::carrier_recovery_busy;
use crate::sim::exile_air::disband_exile_air_crew;

pub(super) fn check_wing_locks(world: &World, cmd: &AirNavyCommand) -> Result<(), CommandError> {
    let wing = match cmd {
        AirNavyCommand::SetAirMission { wing_id, .. }
        | AirNavyCommand::RebaseAirWing { wing_id, .. }
        | AirNavyCommand::DisbandAirWing { wing_id, .. }
        | AirNavyCommand::AssignAircraftModels { wing_id, .. }
        | AirNavyCommand::SplitAirWing { wing_id, .. }
        | AirNavyCommand::EmbarkAirWing { wing_id, .. } => Some(*wing_id),
        _ => None,
    };
    if wing.is_some_and(|id| {
        crate::sim::raids::setup::raid_unit_busy(world, raids::RaidUnit { kind: raids::RaidUnit::WING, id })
            || carrier_recovery_busy(world, id)
            || world.air.airborne_runtime.flights.iter().any(|flight| flight.wings.iter().any(|wing| wing.wing == id && wing.phase != 3))
    }) {
        return Err(CommandError::Conflict("wing is reserved by a raid, carrier recovery, or airborne flight"));
    }
    let volunteer_locked = matches!(
        cmd,
        AirNavyCommand::DisbandAirWing { .. }
            | AirNavyCommand::SplitAirWing { .. }
            | AirNavyCommand::EmbarkAirWing { .. }
            | AirNavyCommand::AssignAircraftModels { .. }
    );
    if volunteer_locked && wing.is_some_and(|id| is_air_volunteer_wing(world, id)) {
        return Err(CommandError::Conflict("wing is on loan as air volunteers"));
    }
    Ok(())
}

pub(super) fn apply_air_wing_command(world: &mut World, cmd: &AirNavyCommand) -> Result<(), CommandError> {
    match cmd {
        AirNavyCommand::DeployAirWing { owner, base_state, wing_type, count } => {
            crate::sim::air_wing_sizes::air_deploy_count_check(world, *count)?;
            if !is_air_base_of(world, *base_state as usize, CountryId((*owner).raw())) {
                return Err(CommandError::Forbidden("air base is not controlled by this country"));
            }
            let o = owner.index();
            let reserves = crate::sim::air_navy::reserves(world);
            let Some(res) = reserves.get(o) else {
                return Err(CommandError::InvalidOwner(*owner));
            };
            let available = match wing_type {
                AirWingType::Fighter => u32::try_from(res.fighters).unwrap_or(0),
                AirWingType::CAS => u32::try_from(res.cas).unwrap_or(0),
                AirWingType::StrategicBomber => u32::try_from(res.bombers).unwrap_or(0),
                AirWingType::Scout => u32::try_from(res.scouts).unwrap_or(0),
                AirWingType::Transport => u32::try_from(res.transports).unwrap_or(0),
            };
            if *count <= available {
                let wing = new_wing(world, CountryId((*owner).raw()), *base_state, *wing_type, *count);
                world.air.wings.push(wing);
            }
        }
        AirNavyCommand::SetAirMission { owner, wing_id, mission, target_zone } => {
            if let Some(reason) =
                crate::sim::air_operations::air_mission_order_error(world, CountryId((*owner).raw()), *wing_id, *mission, *target_zone)
            {
                return Err(reason);
            }
            let cost = air_supply_activation_cost(world, CountryId((*owner).raw()), *wing_id, *mission);
            if world.experience.command_power.get(owner.index()).copied().unwrap_or(0) < cost {
                return Err(CommandError::Insufficient("command power for air supply activation"));
            }
            if let Some(cp) = world.experience.command_power.get_mut(owner.index()) {
                *cp -= cost;
            }
            if let Some(w) = crate::sim::air_operations::owned_wing_slot(world, *owner, *wing_id).and_then(|i| world.air.wings.get_mut(i)) {
                let changed = w.mission != *mission || target_zone.is_some_and(|z| Some(z) != w.target_zone);
                // A new target region is a region change: the efficiency
                // penalty restarts (see `region_recovery`). The same region
                // with another mission, or a repeated order, keeps progress.
                if target_zone.is_some() && *target_zone != w.target_zone {
                    w.days_in_zone = 0;
                }
                w.mission = *mission;
                if let Some(tz) = target_zone {
                    w.target_zone = Some(*tz);
                }
                if changed {
                    refresh_air_wing_efficiency(world, *wing_id);
                }
            }
        }
        AirNavyCommand::RebaseAirWing { owner, wing_id, new_base_state } => {
            if !is_air_base_of(world, *new_base_state as usize, CountryId((*owner).raw())) {
                return Err(CommandError::Forbidden("air base is not controlled by this country"));
            }
            let Some(pos) = crate::sim::air_operations::owned_wing_slot(world, *owner, *wing_id) else {
                return Err(CommandError::NotFound("owned air wing"));
            };
            if let Some(w) = world.air.wings.get_mut(pos) {
                // Rebasing to the base it is already at changes nothing.
                if w.base_state != *new_base_state || world.naval.carrier_air_wings.iter().any(|r| r.wing == *wing_id && r.ship.is_some()) {
                    w.base_state = *new_base_state;
                    w.days_in_zone = 0;
                    land_carrier_air_wing(world, *wing_id);
                    refresh_air_wing_efficiency(world, *wing_id);
                }
            }
        }
        AirNavyCommand::DisbandAirWing { owner, wing_id } => {
            let Some(pos) = crate::sim::air_operations::owned_wing_slot(world, *owner, *wing_id) else {
                return Err(CommandError::NotFound("owned air wing"));
            };
            disband_exile_air_crew(world, *wing_id)?;
            // The planes go back to the reserve.
            world.air.wings.remove(pos);
            crate::sim::air_wing_names::reconcile_air_wing_names(world);
            world.air.wing_flights.retain(|r| r.wing != *wing_id);
            world.air.wing_experience.retain(|r| r.wing != *wing_id);
            world.naval.carrier_air_wings.retain(|r| r.wing != *wing_id);
        }
        _ => unreachable!("routed by `World::apply_air_navy`"),
    }
    Ok(())
}
