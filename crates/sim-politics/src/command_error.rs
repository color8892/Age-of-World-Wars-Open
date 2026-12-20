//! Categorized command refusals for the politics and diplomacy domain errors.
//! The reason keeps the wording the dispatcher reported before the errors were typed.
use crate::{
    PoliticsCommandError,
    exile::{EquipExileError, ReinstateExileError},
    relations::RelationsError,
};
use aoww_types::command_error::{CommandError, RejectionKind};

fn refusal(kind: RejectionKind, prefix: &str, error: &impl std::fmt::Debug) -> CommandError {
    CommandError::Detailed { kind, reason: format!("{prefix}: {error:?}") }
}

impl From<RelationsError> for CommandError {
    fn from(error: RelationsError) -> Self {
        let kind = match error {
            RelationsError::Invalid => RejectionKind::Invalid,
            RelationsError::AtWar => RejectionKind::Forbidden,
            RelationsError::Already => RejectionKind::Conflict,
            RelationsError::NoPoliticalPower => RejectionKind::Insufficient,
        };
        refusal(kind, "cannot improve relations", &error)
    }
}

impl From<ReinstateExileError> for CommandError {
    fn from(error: ReinstateExileError) -> Self {
        let kind = match error {
            ReinstateExileError::NotHosted => RejectionKind::NotFound,
            ReinstateExileError::Capitulated => RejectionKind::Forbidden,
        };
        refusal(kind, "cannot reinstate", &error)
    }
}

impl From<EquipExileError> for CommandError {
    fn from(error: EquipExileError) -> Self {
        let kind = match error {
            EquipExileError::NotHosted => RejectionKind::NotFound,
            EquipExileError::Legitimacy => RejectionKind::Forbidden,
            EquipExileError::NothingNeeded => RejectionKind::Conflict,
        };
        refusal(kind, "cannot equip", &error)
    }
}

impl From<PoliticsCommandError> for CommandError {
    fn from(error: PoliticsCommandError) -> Self {
        use std::borrow::Cow;
        match error {
            PoliticsCommandError::Forbidden(Cow::Borrowed(s)) => CommandError::Forbidden(s),
            PoliticsCommandError::Forbidden(Cow::Owned(s)) => CommandError::forbidden(s),
            PoliticsCommandError::Insufficient(Cow::Borrowed(s)) => CommandError::Insufficient(s),
            PoliticsCommandError::Insufficient(Cow::Owned(s)) => CommandError::insufficient(s),
            PoliticsCommandError::Invalid(Cow::Borrowed(s)) => CommandError::Invalid(s),
            PoliticsCommandError::Invalid(Cow::Owned(s)) => CommandError::invalid(s),
        }
    }
}
