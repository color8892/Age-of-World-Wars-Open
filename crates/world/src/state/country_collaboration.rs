use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CountryCollaboration {
    pub builder: u16,
    pub target: u16,
    pub raw: i64,
}

crate::serde_saveable!(CountryCollaboration);
