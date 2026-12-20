use aoww_save::{Bin, Saveable};

/// The largest deadline the save validates, shared with the country-leader clocks:
/// 4294967295 days after hour 23.

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TimedUnitLeaderTrait {
    pub character: u32,
    pub name: String,
    pub due_hour: u64,
}

crate::serde_saveable!(TimedUnitLeaderTrait);
