use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReconIntel {
    pub observer: u16,
    pub target: u16,
    pub pool_micro: [u64; 4],
    pub last_day: u32,
}

impl Saveable for ReconIntel {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.observer);
        b.num(&mut self.target);
        for value in &mut self.pool_micro {
            b.num(value);
        }
        b.num(&mut self.last_day);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReconSpot {
    pub observer: u16,
    pub target: u16,
    /// Province for land observations, engine fleet id for naval observations.
    pub location: u32,
    pub naval: bool,
    pub quality_micro: u32,
    pub last_day: u32,
}

impl Saveable for ReconSpot {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.observer);
        b.num(&mut self.target);
        b.num(&mut self.location);
        let mut naval = self.naval as u8;
        b.num(&mut naval);
        if naval > 1 {
            b.fail("invalid naval reconnaissance observation flag");
        } else {
            self.naval = naval != 0;
        }
        b.num(&mut self.quality_micro);
        b.num(&mut self.last_day);
    }
}

pub fn state_category(kind: &mut u8, b: &mut Bin) {
    b.num(kind);
}
