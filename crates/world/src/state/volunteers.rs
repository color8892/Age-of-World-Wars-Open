use crate::types::Division;
use aoww_save::{Bin, Saveable};

#[derive(Clone, Default)]
pub struct VolunteerDeployment {
    pub sender: u16,
    pub receiver: u16,
    pub phase: u8,
    pub due_hour: u64,
    pub ids: Vec<u32>,
    pub cargo: Vec<Division>,
    pub home: Vec<(u32, u32)>,
}

impl Saveable for VolunteerDeployment {
    fn state(&mut self, b: &mut Bin) {
        b.item(&mut self.sender);
        b.item(&mut self.receiver);
        b.item(&mut self.phase);
        b.item(&mut self.due_hour);
        b.vec(&mut self.ids);
        b.vec(&mut self.cargo);
        b.vec(&mut self.home);
    }
}
