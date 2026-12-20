//! The equipment half of the country stock ledger (the pool half is
//! [`aoww_country::pools::ledger`]): the one way a simulation crate that does not
//! own [`EquipmentState`]'s stocks changes them.
//!
//! Each method hands out one slot or moves one entry, at once and in the caller's
//! order, so routing a write through it never changes a result. A division's equipment
//! deficit and the known train lots go with the stock. Designs, policies and template
//! locks are not stock and are not part of the ledger.
use crate::types::AirWingType;
use crate::world_domain_state::EquipmentState;
use crate::world_runtime_state::LogisticsState;
pub use aoww_country::pools::Asset;
use aoww_logistics::lots::{AssignedEquipment, EquipmentDeficit, EquipmentLots, KINDS};

impl EquipmentState {
    /// One country's anonymous stock of each kind.
    pub fn stock_row_mut(&mut self, c: usize) -> Option<&mut [i64; KINDS]> {
        self.stockpiles.get_mut(c)
    }

    /// One country's anonymous stock of one kind.
    pub fn stock_mut(&mut self, c: usize, kind: usize) -> Option<&mut i64> {
        self.stockpiles.get_mut(c).and_then(|row| row.get_mut(kind))
    }

    /// One country's captured stock of each kind.
    pub fn captured_row_mut(&mut self, c: usize) -> Option<&mut [i64; KINDS]> {
        self.captured.get_mut(c)
    }

    /// One country's captured stock of one kind.
    pub fn captured_mut(&mut self, c: usize, kind: usize) -> Option<&mut i64> {
        self.captured.get_mut(c).and_then(|row| row.get_mut(kind))
    }

    /// One country's railway equipment.
    pub fn train_stock_mut(&mut self, c: usize) -> Option<&mut i64> {
        self.train_stockpiles.get_mut(c)
    }

    /// One country's named (model and batch) stock.
    pub fn named_stock_mut(&mut self, c: usize) -> Option<&mut EquipmentLots> {
        self.named_inventory.stock.get_mut(c)
    }

    /// One country's named captured stock.
    pub fn named_captured_mut(&mut self, c: usize) -> Option<&mut EquipmentLots> {
        self.named_inventory.captured.get_mut(c)
    }

    /// One country's named equipment held by garrisons.
    pub fn named_garrison_mut(&mut self, c: usize) -> Option<&mut EquipmentLots> {
        self.named_inventory.garrisons.get_mut(c)
    }

    /// One country's captured counts and named captured stock, borrowed together.
    pub fn captured_and_named_mut(&mut self, c: usize) -> (Option<&mut [i64; KINDS]>, Option<&mut EquipmentLots>) {
        (self.captured.get_mut(c), self.named_inventory.captured.get_mut(c))
    }

    /// One country's named garrison and named stock, borrowed together.
    pub fn named_garrison_and_stock_mut(&mut self, c: usize) -> (Option<&mut EquipmentLots>, Option<&mut EquipmentLots>) {
        (self.named_inventory.garrisons.get_mut(c), self.named_inventory.stock.get_mut(c))
    }

    /// The named equipment a division holds.
    pub fn division_equipment_mut(&mut self, division: u32) -> Option<&mut AssignedEquipment> {
        self.named_inventory.divisions.get_mut(&division)
    }

    /// Take a division's named equipment out of the inventory.
    pub fn take_division_equipment(&mut self, division: u32) -> Option<AssignedEquipment> {
        self.named_inventory.divisions.remove(&division)
    }

    /// Give a division named equipment, returning what it held before.
    pub fn assign_division_equipment(&mut self, division: u32, equipment: AssignedEquipment) -> Option<AssignedEquipment> {
        self.named_inventory.divisions.insert(division, equipment)
    }

    /// Drop the divisions whose named equipment has run out.
    pub fn drop_empty_division_equipment(&mut self) {
        self.named_inventory.divisions.retain(|_, a| !a.lots.is_empty());
    }
}

impl EquipmentState {
    /// Record what a division is missing, returning the deficit it had before.
    pub fn set_division_deficit(&mut self, division: u32, deficit: EquipmentDeficit) -> Option<EquipmentDeficit> {
        self.equipment_deficits.insert(division, deficit)
    }

    /// Clear a division's deficit, returning it.
    pub fn clear_division_deficit(&mut self, division: u32) -> Option<EquipmentDeficit> {
        self.equipment_deficits.remove(&division)
    }
}

impl LogisticsState {
    /// One country's known train lots.
    pub fn train_lots_mut(&mut self, c: usize) -> Option<&mut EquipmentLots> {
        self.train_inventory.get_mut(c)
    }

    /// Replace every country's known train lots, as a load does.
    pub fn replace_train_lots(&mut self, lots: Vec<EquipmentLots>) {
        self.train_inventory = lots;
    }
}

impl From<AirWingType> for Asset {
    fn from(kind: AirWingType) -> Asset {
        match kind {
            AirWingType::Fighter => Asset::Fighters,
            AirWingType::CAS => Asset::Cas,
            AirWingType::StrategicBomber => Asset::Bombers,
            AirWingType::Transport => Asset::Transports,
            AirWingType::Scout => Asset::Scouts,
        }
    }
}

#[cfg(test)]
#[path = "ledger_tests.rs"]
mod tests;
