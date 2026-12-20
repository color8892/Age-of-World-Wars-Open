use aoww_save::{Bin, Saveable};

/// One resource concession; active only while its grantor controls the state.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ResourceRight {
    pub grantor: u16,
    pub receiver: u16,
    pub state: u32,
    pub resources: u8,
}

crate::serde_saveable!(ResourceRight, TimedResourceChange);

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct TimedResourceChange {
    pub state: u32,
    pub resource: u8,
    pub amount: i32,
    /// Exclusive game-day boundary.
    pub until: u32,
}
