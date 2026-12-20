use aoww_save::{Bin, Saveable};

pub const CONTRIBUTION_SCALE: f64 = 1_000_000.0;

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TheaterMasteryCarry {
    pub recipient: u16,
    pub track: String,
    pub micro: u32,
}

crate::serde_saveable!(TheaterMasteryCarry);
