use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SupportScientist {
    pub scientist: u32,
    pub facility: u32,
    pub donor: u16,
    pub host: u16,
    pub project: u16,
}

crate::serde_saveable!(SupportScientist);
