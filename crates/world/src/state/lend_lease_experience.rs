use crate::state::air_recon;
use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NamedLendLeaseXpCarry {
    pub sender: u16,
    pub kind: u8,
    pub carry: u32,
}

impl Saveable for NamedLendLeaseXpCarry {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.sender);
        air_recon::state_category(&mut self.kind, b);
        b.num(&mut self.carry);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LendLeaseOrigin {
    pub sender: u16,
    pub ppm: u32,
    /// Millionths of XP, below one hundredth, retained across delivery cancellation and saves.
    pub carry: u32,
}

crate::serde_saveable!(LendLeaseOrigin);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LendLeasePool {
    pub receiver: u16,
    pub kind: u8,
    pub held: i64,
    pub origins: Vec<LendLeaseOrigin>,
}

impl Saveable for LendLeasePool {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.receiver);
        air_recon::state_category(&mut self.kind, b);
        b.num(&mut self.held);
        b.vec(&mut self.origins);
    }
}
