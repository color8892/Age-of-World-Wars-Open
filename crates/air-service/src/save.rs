//! Save encoding of the service ledger records, through the shared `aoww-save` codec.

use crate::{ServiceOriginEntry, ServicePropertyEntry, ServiceRole, StockEntry, WingEntry};
use aoww_save::{Bin, Saveable};

impl Saveable for ServiceRole {
    fn state(&mut self, b: &mut Bin) {
        let mut n = match self {
            Self::Fighter => 0u8,
            Self::Cas => 1,
            Self::Bomber => 2,
            Self::Scout => 3,
            Self::Transport => 4,
        };
        b.num(&mut n);
        match n {
            0 => *self = Self::Fighter,
            1 => *self = Self::Cas,
            2 => *self = Self::Bomber,
            3 => *self = Self::Scout,
            4 => *self = Self::Transport,
            _ => b.fail("invalid aircraft role"),
        }
    }
}

impl Saveable for StockEntry {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.owner);
        b.item(&mut self.role);
        b.item(&mut self.model);
        b.num(&mut self.count);
    }
}

impl Saveable for ServicePropertyEntry {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.owner);
        b.item(&mut self.role);
        b.item(&mut self.wing);
        b.item(&mut self.model);
        b.item(&mut self.sender);
        b.num(&mut self.reliability_delta_ppm);
        b.num(&mut self.count);
    }
}

impl Saveable for WingEntry {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.wing);
        b.num(&mut self.owner);
        b.item(&mut self.role);
        b.vec(&mut self.batches);
    }
}

impl Saveable for ServiceOriginEntry {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}
