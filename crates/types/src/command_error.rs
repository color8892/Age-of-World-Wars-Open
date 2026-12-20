//! Command outcomes are runtime metadata, not part of the save format.
use crate::CountryId;
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandError {
    InvalidOwner(CountryId),
    WrongDomain(&'static str),
    /// The named object no longer exists or does not belong to the owner.
    NotFound(&'static str),
    /// The owner lacks the named resource.
    Insufficient(&'static str),
    /// The player's view is out of date; the text says what to refresh.
    Stale(&'static str),
    /// An argument is malformed, out of range or names nothing usable.
    Invalid(&'static str),
    /// The rules, relations or the object's state forbid the action.
    Forbidden(&'static str),
    /// The action duplicates something that already exists or is pending.
    Conflict(&'static str),
    /// A design needs research the owner lacks; `what` names the kind
    /// (equipment, module, upgrade) and `items` the missing entries.
    MissingTechnology {
        what: &'static str,
        items: Vec<String>,
    },
    /// A categorized refusal whose reason names specific values (amounts, names, ids).
    /// Built through [`CommandError::invalid`] and the other constructors, so every
    /// dynamic reason states its kind explicitly.
    Detailed {
        kind: RejectionKind,
        reason: String,
    },
}

/// The category of a refusal, so the App and CLI can branch without parsing text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RejectionKind {
    InvalidOwner,
    WrongDomain,
    NotFound,
    Insufficient,
    Stale,
    Invalid,
    Forbidden,
    Conflict,
    MissingTechnology,
    /// A file or save operation failed.
    Io,
}

impl CommandError {
    pub fn kind(&self) -> RejectionKind {
        match self {
            Self::InvalidOwner(_) => RejectionKind::InvalidOwner,
            Self::WrongDomain(_) => RejectionKind::WrongDomain,
            Self::NotFound(_) => RejectionKind::NotFound,
            Self::Insufficient(_) => RejectionKind::Insufficient,
            Self::Stale(_) => RejectionKind::Stale,
            Self::Invalid(_) => RejectionKind::Invalid,
            Self::Forbidden(_) => RejectionKind::Forbidden,
            Self::Conflict(_) => RejectionKind::Conflict,
            Self::MissingTechnology { .. } => RejectionKind::MissingTechnology,
            Self::Detailed { kind, .. } => *kind,
        }
    }

    fn detailed(kind: RejectionKind, reason: impl Into<String>) -> Self {
        Self::Detailed { kind, reason: reason.into() }
    }

    /// The named object no longer exists or does not belong to the owner.
    pub fn not_found(reason: impl Into<String>) -> Self {
        Self::detailed(RejectionKind::NotFound, reason)
    }

    /// The owner lacks a resource; the reason states the amounts.
    pub fn insufficient(reason: impl Into<String>) -> Self {
        Self::detailed(RejectionKind::Insufficient, reason)
    }

    /// The player's view is out of date.
    pub fn stale(reason: impl Into<String>) -> Self {
        Self::detailed(RejectionKind::Stale, reason)
    }

    /// An argument is malformed, out of range or names nothing usable.
    pub fn invalid(reason: impl Into<String>) -> Self {
        Self::detailed(RejectionKind::Invalid, reason)
    }

    /// The rules, relations or the object's state forbid the action.
    pub fn forbidden(reason: impl Into<String>) -> Self {
        Self::detailed(RejectionKind::Forbidden, reason)
    }

    /// A file or save operation failed; the reason carries the system message.
    pub fn io(reason: impl Into<String>) -> Self {
        Self::detailed(RejectionKind::Io, reason)
    }

    /// The action duplicates something that exists, or would change nothing.
    pub fn conflict(reason: impl Into<String>) -> Self {
        Self::detailed(RejectionKind::Conflict, reason)
    }
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Detailed { reason, .. } => f.write_str(reason),
            Self::InvalidOwner(owner) => write!(f, "invalid command owner: {owner}"),
            Self::WrongDomain(domain) => write!(f, "expected a {domain} command"),
            Self::NotFound(what) => write!(f, "{what} not found"),
            Self::Insufficient(what) => write!(f, "not enough {what}"),
            Self::Stale(reason) | Self::Invalid(reason) | Self::Forbidden(reason) | Self::Conflict(reason) => f.write_str(reason),
            Self::MissingTechnology { what, items } => write!(f, "design awaits {what} technology: {}", items.join(", ")),
        }
    }
}

impl std::error::Error for CommandError {}

impl From<CommandError> for String {
    fn from(error: CommandError) -> Self {
        error.to_string()
    }
}

/// Best-effort batches continue after a refusal. Callers needing rejection
/// handling inspect the indexed errors; a batch does not promise rollback.
/// Tests that assert the resulting state (including expected refusals), fixtures,
/// and best-effort AI orders may explicitly discard this with `let _ = ...`.
#[must_use = "inspect rejected commands, or explicitly discard a best-effort batch with let _"]
#[derive(Debug, Default)]
pub struct CommandBatchOutcome {
    pub attempted: usize,
    pub rejected: Vec<(usize, CommandError)>,
}

use crate::outcomes::{MissionCompletionError, NapBreakRefusal};

impl From<NapBreakRefusal> for CommandError {
    fn from(error: NapBreakRefusal) -> Self {
        let kind = match error {
            NapBreakRefusal::NoPact => RejectionKind::NotFound,
            NapBreakRefusal::TooFewForces { .. } => RejectionKind::Insufficient,
            NapBreakRefusal::Unbreakable { .. } | NapBreakRefusal::NoCommonBorder => RejectionKind::Forbidden,
        };
        Self::Detailed { kind, reason: format!("cannot break the pact: {error:?}") }
    }
}

impl From<MissionCompletionError> for CommandError {
    fn from(error: MissionCompletionError) -> Self {
        let kind = match error {
            MissionCompletionError::InvalidCountry | MissionCompletionError::InvalidMission | MissionCompletionError::Unknown => {
                RejectionKind::Invalid
            }
            MissionCompletionError::NotActive => RejectionKind::NotFound,
            MissionCompletionError::Cancelled | MissionCompletionError::Expired => RejectionKind::Stale,
            MissionCompletionError::NotSelectable | MissionCompletionError::Unavailable => RejectionKind::Forbidden,
        };
        Self::Detailed { kind, reason: format!("mission cannot be completed: {error:?}") }
    }
}
