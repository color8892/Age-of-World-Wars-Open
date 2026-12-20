//! The country stock ledger: the one way a simulation crate that does not own
//! [`PoolState`] changes it.
//!
//! Every method writes at once and in the caller's order, so routing a write
//! through the ledger never changes a result. Where a caller's arithmetic is its
//! own (a checked add, a saturating floor), it takes the slot with
//! [`PoolState::count_mut`], [`PoolState::manpower_mut`] or [`PoolState::fuel_mut`]
//! and keeps that arithmetic; the plain moves have their own methods.
use super::{ConscriptionLaw, PoolState};

/// The aircraft, ship and convoy counters, one `i32` per country each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asset {
    Fighters,
    Cas,
    Bombers,
    Transports,
    Scouts,
    Ships,
    Submarines,
    Convoys,
}

impl PoolState {
    /// One counter for every country.
    pub fn column_mut(&mut self, asset: Asset) -> &mut Vec<i32> {
        match asset {
            Asset::Fighters => &mut self.fighters,
            Asset::Cas => &mut self.cas,
            Asset::Bombers => &mut self.bombers,
            Asset::Transports => &mut self.transports,
            Asset::Scouts => &mut self.scouts,
            Asset::Ships => &mut self.ships,
            Asset::Submarines => &mut self.submarines,
            Asset::Convoys => &mut self.convoys,
        }
    }

    /// The five aircraft counters, in the order fighters, CAS, bombers, scouts, transports.
    pub fn air_columns_mut(&mut self) -> [&mut Vec<i32>; 5] {
        [&mut self.fighters, &mut self.cas, &mut self.bombers, &mut self.scouts, &mut self.transports]
    }

    /// One country's counter, for a caller with its own arithmetic.
    pub fn count_mut(&mut self, asset: Asset, c: usize) -> Option<&mut i32> {
        self.column_mut(asset).get_mut(c)
    }

    /// `slot += n`; a missing country is ignored.
    pub fn credit(&mut self, asset: Asset, c: usize, n: i32) {
        if let Some(slot) = self.count_mut(asset, c) {
            *slot += n;
        }
    }

    /// `slot -= n`; a missing country is ignored.
    pub fn debit(&mut self, asset: Asset, c: usize, n: i32) {
        if let Some(slot) = self.count_mut(asset, c) {
            *slot -= n;
        }
    }

    /// `slot = (slot - n).max(0)`: losses that cannot take the stock below zero.
    pub fn debit_floored(&mut self, asset: Asset, c: usize, n: i32) {
        if let Some(slot) = self.count_mut(asset, c) {
            *slot = (*slot - n).max(0);
        }
    }

    pub fn manpower_mut(&mut self, c: usize) -> Option<&mut i64> {
        self.manpower.get_mut(c)
    }

    pub fn manpower_column_mut(&mut self) -> &mut Vec<i64> {
        &mut self.manpower
    }

    /// `manpower += n`; a missing country is ignored.
    pub fn credit_manpower(&mut self, c: usize, n: i64) {
        if let Some(slot) = self.manpower.get_mut(c) {
            *slot += n;
        }
    }

    /// `manpower -= n`; a missing country is ignored.
    pub fn debit_manpower(&mut self, c: usize, n: i64) {
        if let Some(slot) = self.manpower.get_mut(c) {
            *slot -= n;
        }
    }

    /// Put back a manpower column saved before a step that was refused.
    pub fn restore_manpower(&mut self, saved: Vec<i64>) {
        self.manpower = saved;
    }

    pub fn fuel_mut(&mut self, c: usize) -> Option<&mut i64> {
        self.fuel.get_mut(c)
    }

    /// `fuel += n`; a missing country is ignored.
    pub fn credit_fuel(&mut self, c: usize, n: i64) {
        if let Some(slot) = self.fuel.get_mut(c) {
            *slot += n;
        }
    }

    /// `fuel -= n`; a missing country is ignored.
    pub fn debit_fuel(&mut self, c: usize, n: i64) {
        if let Some(slot) = self.fuel.get_mut(c) {
            *slot -= n;
        }
    }

    pub fn max_fuel_column_mut(&mut self) -> &mut Vec<i64> {
        &mut self.max_fuel
    }

    pub fn conscription_law_column_mut(&mut self) -> &mut Vec<ConscriptionLaw> {
        &mut self.conscription_law
    }
}

#[cfg(test)]
#[path = "ledger_tests.rs"]
mod tests;
