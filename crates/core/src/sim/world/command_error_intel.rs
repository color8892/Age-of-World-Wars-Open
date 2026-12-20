//! Categorized command refusals for the intelligence, raid and operations domain errors.
//! The reason keeps the wording the dispatcher reported before the errors were typed.
use super::command_error::CommandError;
pub(crate) use aoww_sim_intel::intel_refusal;
/// Categorizes an advisor appointment refusal from `World::advisor_error`, keeping its text.
pub(crate) fn advisor_refusal(reason: &'static str) -> CommandError {
    match reason {
        "not enough political power" => CommandError::Insufficient("political power"),
        "advisor entry is already in use" | "character already holds an advisor office" => CommandError::Conflict(reason),
        "character does not exist" | "advisor role does not exist" | "invalid advisor seat" => CommandError::Invalid(reason),
        _ => CommandError::Forbidden(reason),
    }
}

/// Keeps a special-project refusal's category while prefixing the command context
/// (owner, facility, project or scientist) the dispatcher reported before typing.
pub(crate) fn with_context(context: std::fmt::Arguments<'_>, error: CommandError) -> CommandError {
    CommandError::Detailed { kind: error.kind(), reason: format!("{context}: {error}") }
}
