//! Edits that domain rules make to the fields Core owns that are plain vectors: who holds a province or
//! state, which countries are alive and where their capitals are.
//!
//! World split plan, the AI's war and capitulation slice. These fields have no type of their own to hold
//! owner methods, so each method set is a trait on the field's `Vec`, like [`crate::DivisionOwnerMethods`].
//! Each method writes at once, exactly as the code it replaced, so results do not change.
use aoww_types::{CountryId, ProvinceId};

/// Implemented for the type of `World::controller` and `World::state_owner`.
pub trait TerritoryOwnerMethods {
    /// Hand province or state `index` to `holder`; a missing index is ignored.
    fn set_holder(&mut self, index: usize, holder: CountryId);
    /// In index order, give each entry to the country `pick` names for it, if it names one.
    fn reassign_holders(&mut self, pick: impl FnMut(usize, CountryId) -> Option<CountryId>);
}

impl TerritoryOwnerMethods for Vec<CountryId> {
    fn set_holder(&mut self, index: usize, holder: CountryId) {
        if let Some(slot) = self.get_mut(index) {
            *slot = holder;
        }
    }

    fn reassign_holders(&mut self, mut pick: impl FnMut(usize, CountryId) -> Option<CountryId>) {
        for (i, owner) in self.iter_mut().enumerate() {
            if let Some(holder) = pick(i, *owner) {
                *owner = holder;
            }
        }
    }
}

/// Implemented for the type of `World::alive`.
pub trait AliveOwnerMethods {
    /// Country `c` no longer exists; a missing country is ignored.
    fn mark_dead(&mut self, c: usize);
}

impl AliveOwnerMethods for Vec<bool> {
    fn mark_dead(&mut self, c: usize) {
        if let Some(slot) = self.get_mut(c) {
            *slot = false;
        }
    }
}

/// Implemented for the type of `World::capital`.
pub trait CapitalOwnerMethods {
    /// Seat country `c`'s government at `province`; a missing country is ignored.
    fn seat_capital(&mut self, c: usize, province: ProvinceId);
}

impl CapitalOwnerMethods for Vec<ProvinceId> {
    fn seat_capital(&mut self, c: usize, province: ProvinceId) {
        if let Some(slot) = self.get_mut(c) {
            *slot = province;
        }
    }
}
