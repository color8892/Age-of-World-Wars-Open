use crate::LandCommandError;
impl From<LandCommandError> for aoww_types::command_error::CommandError {
    fn from(error: LandCommandError) -> Self {
        match error {
            LandCommandError::Forbidden(std::borrow::Cow::Borrowed(msg)) => Self::Forbidden(msg),
            LandCommandError::Forbidden(msg) => Self::forbidden(msg),
            LandCommandError::Insufficient(msg) => Self::insufficient(msg),
            LandCommandError::Conflict(msg) => Self::conflict(msg),
            LandCommandError::Invalid(std::borrow::Cow::Borrowed(msg)) => Self::Invalid(msg),
            LandCommandError::Invalid(msg) => Self::invalid(msg),
            LandCommandError::InvalidOwner(country) => Self::InvalidOwner(country),
            LandCommandError::NotFound(std::borrow::Cow::Borrowed(msg)) => Self::NotFound(msg),
            LandCommandError::NotFound(msg) => Self::not_found(msg),
            LandCommandError::Refusal(msg) => Self::invalid(msg),
        }
    }
}
