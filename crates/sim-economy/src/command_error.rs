use crate::EconomyCommandError;
use aoww_types::command_error::{CommandError, RejectionKind};
impl From<EconomyCommandError> for CommandError {
    fn from(error: EconomyCommandError) -> Self {
        use std::borrow::Cow;
        match error {
            EconomyCommandError::Forbidden(Cow::Borrowed(s)) => CommandError::Forbidden(s),
            EconomyCommandError::Forbidden(Cow::Owned(s)) => CommandError::forbidden(s),
            EconomyCommandError::Insufficient(Cow::Borrowed(s)) => CommandError::Insufficient(s),
            EconomyCommandError::Insufficient(Cow::Owned(s)) => CommandError::insufficient(s),
            EconomyCommandError::Conflict(Cow::Borrowed(s)) => CommandError::Conflict(s),
            EconomyCommandError::Conflict(Cow::Owned(s)) => CommandError::Detailed { kind: RejectionKind::Conflict, reason: s },
            EconomyCommandError::Invalid(Cow::Borrowed(s)) => CommandError::Invalid(s),
            EconomyCommandError::Invalid(Cow::Owned(s)) => CommandError::invalid(s),
            EconomyCommandError::NotFound(Cow::Borrowed(s)) => CommandError::NotFound(s),
            EconomyCommandError::NotFound(Cow::Owned(s)) => CommandError::not_found(s),
            EconomyCommandError::Stale(Cow::Borrowed(s)) => CommandError::Stale(s),
            EconomyCommandError::Stale(Cow::Owned(s)) => CommandError::Detailed { kind: RejectionKind::Stale, reason: s },
            EconomyCommandError::MissingTechnology { what, items } => CommandError::MissingTechnology { what, items },
            EconomyCommandError::Refusal(s) => CommandError::Detailed { kind: RejectionKind::Forbidden, reason: s },
        }
    }
}
impl From<crate::market::MarketError> for CommandError {
    fn from(error: crate::market::MarketError) -> Self {
        EconomyCommandError::from(error).into()
    }
}
