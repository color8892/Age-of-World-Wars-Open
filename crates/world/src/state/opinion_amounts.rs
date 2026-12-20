use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OpinionAmount {
    pub from: u16,
    pub to: u16,
    pub id: String,
    pub raw: i64,
}

crate::serde_saveable!(OpinionAmount);
