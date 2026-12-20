//! Categorized command refusals for the naval and air domain errors.
//! The reason keeps the exact text the commands reported before the errors were typed.
use super::command_error::{CommandError, RejectionKind};
use crate::{NavalInvasionError, ParadropError};

fn refusal(kind: RejectionKind, reason: &'static str) -> CommandError {
    match kind {
        RejectionKind::Invalid => CommandError::Invalid(reason),
        RejectionKind::Forbidden => CommandError::Forbidden(reason),
        RejectionKind::Conflict => CommandError::Conflict(reason),
        _ => CommandError::Detailed { kind, reason: reason.to_owned() },
    }
}

impl From<ParadropError> for CommandError {
    fn from(error: ParadropError) -> Self {
        use ParadropError as E;
        let kind = match error {
            E::EmptySelection | E::TargetNotLand | E::UnresolvedTargetModifiers => RejectionKind::Invalid,
            E::DivisionUnavailable | E::TemplateUnavailable | E::PlanNotFound => RejectionKind::NotFound,
            E::InsufficientTransport | E::NoFuel | E::InsufficientCommandPower => RejectionKind::Insufficient,
            E::DivisionAssigned | E::Preparing => RejectionKind::Conflict,
            E::DivisionCap
            | E::PlanCap
            | E::TargetNotOwnedOrEnemy
            | E::TargetOccupied
            | E::DivisionAtSea
            | E::DivisionAtSeaCreation
            | E::DivisionCannotParadrop
            | E::NoAirSuperiority => RejectionKind::Forbidden,
        };
        refusal(kind, error.command_message())
    }
}

impl From<NavalInvasionError> for CommandError {
    fn from(error: NavalInvasionError) -> Self {
        use NavalInvasionError as E;
        let kind = match error {
            E::EmptySelection | E::TargetNotCoastalLand => RejectionKind::Invalid,
            E::DivisionUnavailable | E::PlanNotFound => RejectionKind::NotFound,
            E::InsufficientConvoys => RejectionKind::Insufficient,
            E::DivisionAssigned | E::Preparing => RejectionKind::Conflict,
            E::DivisionCap
            | E::PlanCap
            | E::TargetNotOwnedOrEnemy
            | E::DivisionNotCoastal
            | E::SourceNotFriendly
            | E::TargetNoLongerLegal
            | E::NoRoute
            | E::NoSeaControl
            | E::NoLaunchableDivisions => RejectionKind::Forbidden,
        };
        refusal(kind, error.command_message())
    }
}
