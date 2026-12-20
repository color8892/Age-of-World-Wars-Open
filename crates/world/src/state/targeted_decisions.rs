use aoww_save::{Bin, Saveable};
use aoww_types::TargetId;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetedUse {
    pub category: String,
    pub decision: String,
    pub target: TargetId,
    pub launched_day: u32,
    pub ready_day: u32,
}

impl Saveable for TargetedUse {
    fn state(&mut self, b: &mut Bin) {
        b.string(&mut self.category);
        b.string(&mut self.decision);
        let mut kind = match self.target {
            TargetId::Country(_) => 0u8,
            TargetId::State(_) => 1u8,
        };
        let mut id = match self.target {
            TargetId::Country(id) => id as u32,
            TargetId::State(id) => id,
        };
        b.num(&mut kind);
        b.num(&mut id);
        if !b.writing() {
            self.target = match kind {
                0 => TargetId::Country(aoww_types::cast::to_u16(id)),
                1 => TargetId::State(id),
                _ => {
                    b.fail("invalid targeted use target kind");
                    TargetId::Country(0)
                }
            };
        }
        b.num(&mut self.launched_day);
        b.num(&mut self.ready_day);
    }
}
