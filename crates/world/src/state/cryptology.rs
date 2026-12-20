use aoww_save::{Bin, Saveable};

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct CipherProgress {
    pub target: u16,
    /// Points in half-point units, so peace-time progress does not round away.
    pub points: u64,
    pub working: bool,
    pub active_days: u16,
    pub last_ratio: u16,
}

crate::serde_saveable!(CipherProgress);
