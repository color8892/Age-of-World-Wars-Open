use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CarrierAirWing {
    pub wing: u32,
    pub ship: Option<u64>,
    /// Original NAir land/carrier transfer reinforcement embargo, in hours.
    pub reinforce_after: u64,
    /// Desired composition is preserved when its physical batches take losses.
    pub models: Vec<CarrierTargetBatch>,
    /// Last observed mega-carrier admission; survives temporary landing and hull loss.
    pub mega_carrier: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CarrierTargetBatch {
    pub model: u32,
    pub count: u32,
}

crate::serde_saveable!(CarrierTargetBatch);

impl Saveable for CarrierAirWing {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.wing);
        b.item(&mut self.ship);
        b.num(&mut self.reinforce_after);
        b.vec(&mut self.models);
        let mut flag = self.mega_carrier as u8;
        b.num(&mut flag);
        if flag > 1 {
            b.fail("invalid mega-carrier provenance flag");
            return;
        }
        self.mega_carrier = flag == 1;
    }
}
