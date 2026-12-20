use aoww_save::{Bin, Saveable};

/// A running civil war: `revolter` (a dynamic country) split from `parent`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct CivilWar {
    pub parent: u16,
    pub revolter: u16,
    pub start_day: u32,
}

crate::serde_saveable!(CivilWar);
