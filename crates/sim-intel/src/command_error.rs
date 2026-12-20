use aoww_types::command_error::{CommandError, RejectionKind};
/// Categorizes a reason produced by the shared raid, covert preparation and supply
/// validators, which report plain text to the AI, the query layer and the commands alike.
/// The category follows the reason's wording; the reason itself is kept verbatim.
pub fn intel_refusal(reason: impl Into<String>) -> CommandError {
    let reason = reason.into();
    let low = reason.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| low.contains(w));
    let kind = if has(&["not found", "no longer exists", "does not exist", "no such", "missing"]) {
        RejectionKind::NotFound
    } else if has(&["not enough", "insufficient", "cannot afford", "no usable", "no available"]) {
        RejectionKind::Insufficient
    } else if has(&["already", "duplicate", "would change nothing", "busy", "in progress"]) {
        RejectionKind::Conflict
    } else if has(&["stale", "out of date"]) {
        RejectionKind::Stale
    } else if has(&["unknown", "invalid", "malformed", "unresolved", "out of range", "exhausted", "unsupported", "not finite"]) {
        RejectionKind::Invalid
    } else {
        RejectionKind::Forbidden
    };
    CommandError::Detailed { kind, reason }
}

impl From<crate::IntelCommandError> for CommandError {
    fn from(error: crate::IntelCommandError) -> Self {
        use crate::IntelCommandError as E;
        use std::borrow::Cow;
        match error {
            E::Forbidden(Cow::Borrowed(s)) => CommandError::Forbidden(s),
            E::Forbidden(Cow::Owned(s)) => CommandError::forbidden(s),
            E::Insufficient(Cow::Borrowed(s)) => CommandError::Insufficient(s),
            E::Insufficient(Cow::Owned(s)) => CommandError::insufficient(s),
            E::Conflict(Cow::Borrowed(s)) => CommandError::Conflict(s),
            E::Conflict(Cow::Owned(s)) => CommandError::Detailed { kind: RejectionKind::Conflict, reason: s },
            E::Invalid(Cow::Borrowed(s)) => CommandError::Invalid(s),
            E::Invalid(Cow::Owned(s)) => CommandError::invalid(s),
            E::NotFound(Cow::Borrowed(s)) => CommandError::NotFound(s),
            E::NotFound(Cow::Owned(s)) => CommandError::not_found(s),
            E::Refusal(s) => intel_refusal(s),
        }
    }
}
