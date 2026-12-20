use aoww_save::{Bin, Saveable};

#[derive(Clone, Default, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EventSource {
    pub queue: u8,
    pub country: u16,
    pub index: u32,
    pub state: u32,
}
crate::serde_saveable!(EventSource);
impl EventSource {
    pub fn key(&self) -> (u8, u16, u32) {
        (self.queue, self.country, self.index)
    }
}
