use aoww_save::{Bin, Saveable};

/// The tactic a country prefers: its weight when the tactic is drawn is multiplied by `PREFERRED_TACTIC_WEIGHT`.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PreferredTactic {
    pub country: u16,
    pub tactic: String,
}
crate::serde_saveable!(PreferredTactic);
