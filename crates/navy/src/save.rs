//! Save encoding of navy identities and runtime tables, through `aoww-save`.

use crate::naval_ship_runtime::FleetId;
use aoww_save::{Bin, Saveable};

macro_rules! serde_saveable {
    ($($t:ty),+ $(,)?) => {
        $(impl aoww_save::Saveable for $t {
            fn state(&mut self, b: &mut aoww_save::Bin) { b.serde_inline(self) }
        })+
    };
}
pub(crate) use serde_saveable;

impl Saveable for FleetId {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.0);
    }
}
