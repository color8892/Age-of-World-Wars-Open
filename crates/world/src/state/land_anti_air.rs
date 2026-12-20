use aoww_save::{Bin, Saveable};

#[derive(Clone, Default, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LandAaReceipt {
    pub owner: u16,
    pub wing: u32,
    pub model: Option<u32>,
    pub hour: u32,
    pub lost: u32,
}

crate::serde_saveable!(LandAaReceipt);

impl LandAaReceipt {
    pub fn actor(&self) -> (u16, u32, Option<u32>) {
        (self.owner, self.wing, self.model)
    }
}
