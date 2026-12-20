use crate::operative_recruitment_pool::RecruitmentError;
use crate::operative_recruitment_runtime::PlayerRecruitError;
use aoww_types::command_error::{CommandError, RejectionKind};

impl From<RecruitmentError> for CommandError {
    fn from(error: RecruitmentError) -> Self {
        let kind = match error {
            RecruitmentError::AgencyNotCreated => RejectionKind::Forbidden,
            RecruitmentError::CandidateNotFound(_) => RejectionKind::NotFound,
            RecruitmentError::NoAvailableSlot { .. } => RejectionKind::Insufficient,
        };
        CommandError::Detailed { kind, reason: format!("{error:?}") }
    }
}

impl From<PlayerRecruitError> for CommandError {
    fn from(error: PlayerRecruitError) -> Self {
        let kind = match error {
            PlayerRecruitError::AgencyNotCreated => RejectionKind::Forbidden,
            PlayerRecruitError::CandidateNotFound(_) => RejectionKind::NotFound,
            PlayerRecruitError::NoAvailableSlot { .. } => RejectionKind::Insufficient,
            PlayerRecruitError::PoolTake(_) => RejectionKind::Conflict,
        };
        CommandError::Detailed { kind, reason: format!("operative recruitment refused: {error:?}") }
    }
}
