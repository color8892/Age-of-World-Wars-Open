//! Identical error categories for simulation dispatch and client preflight.
use crate::NavalCommandError;
use crate::air_operations::AirMissionOrderError;
use crate::air_volunteers::AirVolunteerError;
use crate::air_wing_reorganization::AirReorgError;
use crate::carrier_aircraft::CarrierEmbarkError;
use crate::carrier_battle::CarrierBattleError;
use crate::missiles::MissileError;
use crate::missiles_strikes::MissileStrikeError;
use crate::naval_engagement_policy::NavalEngagementError;
use crate::naval_hold::NavalHoldError;
use crate::naval_organization::NavalOrganizationError;
use crate::naval_repair_return::RepairPolicyError;
use crate::naval_transfer_commands::NavalTransferError;
use crate::paradrop::ParadropCommandError;
use crate::sam_defence::SamDefenceError;
use crate::sea_refuel::SeaRefuelError;
use aoww_types::command_error::CommandError;
impl From<AirMissionOrderError> for CommandError {
    fn from(e: AirMissionOrderError) -> Self {
        match e {
            AirMissionOrderError::Conflict(m) => CommandError::Conflict(m),
            AirMissionOrderError::Forbidden(m) => CommandError::Forbidden(m),
            AirMissionOrderError::NotFound(m) => CommandError::not_found(m),
            AirMissionOrderError::Invalid(m) => CommandError::Invalid(m),
        }
    }
}
impl From<AirReorgError> for CommandError {
    fn from(e: AirReorgError) -> Self {
        match e {
            AirReorgError::Invalid(m) => CommandError::Invalid(m),
            AirReorgError::Forbidden(m) => CommandError::forbidden(m),
            AirReorgError::Conflict(m) => CommandError::Conflict(m),
            AirReorgError::NotFound(m) => CommandError::not_found(m),
        }
    }
}
impl From<AirVolunteerError> for CommandError {
    fn from(e: AirVolunteerError) -> Self {
        match e {
            AirVolunteerError::Forbidden(m) => CommandError::Forbidden(m),
            AirVolunteerError::NotFound(m) => CommandError::not_found(m),
        }
    }
}
impl From<CarrierBattleError> for CommandError {
    fn from(e: CarrierBattleError) -> Self {
        match e {
            CarrierBattleError::Invalid(m) => CommandError::Invalid(m),
            CarrierBattleError::NotFound(m) => CommandError::not_found(m),
        }
    }
}
impl From<CarrierEmbarkError> for CommandError {
    fn from(e: CarrierEmbarkError) -> Self {
        match e {
            CarrierEmbarkError::Conflict(m) => CommandError::Conflict(m),
            CarrierEmbarkError::NotFound(m) => CommandError::not_found(m),
            CarrierEmbarkError::Forbidden(m) => CommandError::Forbidden(m),
            CarrierEmbarkError::Invalid(m) => CommandError::Invalid(m),
            CarrierEmbarkError::InvalidOwned(m) => CommandError::invalid(m),
            CarrierEmbarkError::Insufficient(m) => CommandError::insufficient(m),
        }
    }
}
impl From<MissileError> for CommandError {
    fn from(e: MissileError) -> Self {
        match e {
            MissileError::Invalid(m) => CommandError::Invalid(m),
            MissileError::Forbidden(m) => CommandError::Forbidden(m),
            MissileError::Conflict(m) => CommandError::Conflict(m),
            MissileError::NotFound(m) => CommandError::not_found(m),
            MissileError::Insufficient(m) => CommandError::insufficient(m),
        }
    }
}
impl From<MissileStrikeError> for CommandError {
    fn from(e: MissileStrikeError) -> Self {
        match e {
            MissileStrikeError::Invalid(m) => CommandError::Invalid(m),
            MissileStrikeError::Forbidden(m) => CommandError::forbidden(m),
            MissileStrikeError::NotFound(m) => CommandError::not_found(m),
            MissileStrikeError::Insufficient(m) => CommandError::insufficient(m),
        }
    }
}
impl From<NavalCommandError> for CommandError {
    fn from(err: NavalCommandError) -> Self {
        match err {
            NavalCommandError::Invalid(m) => CommandError::invalid(m),
            NavalCommandError::Forbidden(m) => CommandError::forbidden(m),
            NavalCommandError::Conflict(m) => CommandError::conflict(m),
            NavalCommandError::Insufficient(m) => CommandError::insufficient(m),
            NavalCommandError::NotFound(m) => CommandError::not_found(m),
        }
    }
}
impl From<NavalEngagementError> for CommandError {
    fn from(e: NavalEngagementError) -> Self {
        match e {
            NavalEngagementError::Invalid(m) => CommandError::Invalid(m),
            NavalEngagementError::Forbidden(m) => CommandError::Forbidden(m),
            NavalEngagementError::Conflict(m) => CommandError::Conflict(m),
        }
    }
}
impl From<NavalHoldError> for CommandError {
    fn from(e: NavalHoldError) -> Self {
        match e {
            NavalHoldError::Invalid(m) => CommandError::Invalid(m),
            NavalHoldError::Forbidden(m) => CommandError::Forbidden(m),
            NavalHoldError::Conflict(m) => CommandError::Conflict(m),
            NavalHoldError::NotFound(m) => CommandError::not_found(m),
            NavalHoldError::Insufficient(m) => CommandError::insufficient(m),
            NavalHoldError::Other(m) => CommandError::forbidden(m),
        }
    }
}
impl From<NavalOrganizationError> for CommandError {
    fn from(e: NavalOrganizationError) -> Self {
        match e {
            NavalOrganizationError::Invalid(m) => CommandError::Invalid(m),
            NavalOrganizationError::Forbidden(m) => CommandError::Forbidden(m),
            NavalOrganizationError::NotFound(m) => CommandError::not_found(m),
        }
    }
}
impl From<NavalTransferError> for CommandError {
    fn from(e: NavalTransferError) -> Self {
        match e {
            NavalTransferError::Invalid(m) => CommandError::Invalid(m),
            NavalTransferError::InvalidOwned(m) => CommandError::invalid(m),
            NavalTransferError::Forbidden(m) => CommandError::Forbidden(m),
            NavalTransferError::Conflict(m) => CommandError::Conflict(m),
            NavalTransferError::NotFound(m) => CommandError::not_found(m),
            NavalTransferError::Stale(m) => CommandError::Stale(m),
        }
    }
}
impl From<ParadropCommandError> for CommandError {
    fn from(err: ParadropCommandError) -> Self {
        match err {
            ParadropCommandError::NotFound(msg) => CommandError::not_found(msg),
            ParadropCommandError::Invalid(msg) => CommandError::Invalid(msg),
            ParadropCommandError::Forbidden(msg) => CommandError::forbidden(msg),
            ParadropCommandError::Paradrop(e) => CommandError::from(e),
        }
    }
}
impl From<RepairPolicyError> for CommandError {
    fn from(e: RepairPolicyError) -> Self {
        match e {
            RepairPolicyError::Conflict(m) => CommandError::Conflict(m),
            RepairPolicyError::Invalid(m) => CommandError::Invalid(m),
            RepairPolicyError::Forbidden(m) => CommandError::Forbidden(m),
        }
    }
}
impl From<SamDefenceError> for CommandError {
    fn from(e: SamDefenceError) -> Self {
        match e {
            SamDefenceError::Invalid(m) => CommandError::invalid(m),
            SamDefenceError::Forbidden(m) => CommandError::Forbidden(m),
            SamDefenceError::NotFound(m) => CommandError::not_found(m),
        }
    }
}
impl From<SeaRefuelError> for CommandError {
    fn from(e: SeaRefuelError) -> Self {
        match e {
            SeaRefuelError::Invalid(m) => CommandError::Invalid(m),
            SeaRefuelError::Forbidden(m) => CommandError::Forbidden(m),
            SeaRefuelError::ForbiddenOwned(m) => CommandError::forbidden(m),
            SeaRefuelError::Conflict(m) => CommandError::Conflict(m),
            SeaRefuelError::NotFound(m) => CommandError::not_found(m),
            SeaRefuelError::Insufficient(m) => CommandError::insufficient(m),
            SeaRefuelError::InsufficientOwned(m) => CommandError::insufficient(m),
            SeaRefuelError::Stale(m) => CommandError::Stale(m),
        }
    }
}
