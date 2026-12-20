//! Saved explicit naval Hold / Ctrl-Hold intent state and binary codec.

use aoww_save::{Bin, Saveable};

/// Explicit fleet Hold (`stay = true`) or return-to-port (`stay = false`) order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NavalHoldOrder {
    pub owner: u16,
    pub stay: bool,
    pub port: Option<u32>,
}

impl Saveable for NavalHoldOrder {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.owner);
        let mut stay = self.stay as u8;
        b.num(&mut stay);
        let mut present = self.port.is_some() as u8;
        b.num(&mut present);
        if stay > 1 || present > 1 {
            b.fail("invalid naval Hold mode or port flag");
            return;
        }
        self.stay = stay == 1;
        if present == 1 {
            let mut port = self.port.unwrap_or(0);
            b.num(&mut port);
            self.port = Some(port);
        } else {
            self.port = None;
        }
    }
}
