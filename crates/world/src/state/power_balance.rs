use aoww_save::{Bin, Saveable};

/// A country's active balance; the value itself is `World::power_balance`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PowerBalance {
    /// Index into `BopData::defs`.
    pub def: u16,
    /// The sides shown at each end (indices into the definition's sides).
    pub left: u16,
    pub right: u16,
    /// The range the value is in, whose modifiers apply.
    pub range: Option<u16>,
    /// Static modifiers (`common/modifiers` ids) added by `add_power_balance_modifier`, sorted.
    pub modifiers: Vec<String>,
}

impl Saveable for PowerBalance {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.def);
        b.num(&mut self.left);
        b.num(&mut self.right);
        let mut range = self.range.unwrap_or(u16::MAX);
        b.num(&mut range);
        self.range = (range != u16::MAX).then_some(range);
        b.vec(&mut self.modifiers);
    }
}
