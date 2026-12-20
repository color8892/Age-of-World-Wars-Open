//! Save encoding of the per-battle tactic state, through the shared `aoww-save` codec.

use crate::land_tactics_runtime::{BattleTacticState, PhaseName};
use aoww_save::{Bin, Saveable};

impl Saveable for PhaseName {
    fn state(&mut self, b: &mut Bin) {
        let mut kind = matches!(self, Self::Named(_)) as u8;
        b.num(&mut kind);
        match kind {
            0 => {
                if !b.writing() {
                    *self = Self::Standard;
                }
            }
            1 => {
                let mut id = match self {
                    Self::Named(id) => id.clone(),
                    _ => String::new(),
                };
                b.string(&mut id);
                if !b.writing() {
                    *self = Self::Named(id);
                }
            }
            _ => b.fail("invalid tactic phase"),
        }
    }
}

impl Saveable for BattleTacticState {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.attacker_country);
        b.num(&mut self.defender_country);
        b.item(&mut self.phase);
        b.item(&mut self.attacker_tactic);
        b.item(&mut self.defender_tactic);
        b.num(&mut self.last_pick_hour);
        b.num(&mut self.next_reselect_hour);
        b.num(&mut self.rounds);
    }
}
