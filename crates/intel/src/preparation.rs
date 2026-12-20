//! Operation preparation bills: the frozen physical cost (phases, factor,
//! equipment cargo with its lots, civilian factory work) and the completion
//! counters, with their save encoding and load check. Core plans, collects
//! and refunds the bills.

use aoww_logistics::lots::EquipmentLots;
use aoww_save::{Bin, Saveable};
use aoww_types::slice::Pairs;

#[derive(Clone, Debug, Default)]
pub struct IntelPreparationState {
    pub bills: Vec<OperationPreparation>,
    pub completions: Vec<OperationCompletionCount>,
}
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct OperationCompletionCount {
    pub owner: u16,
    pub def: u16,
    pub target: u16,
    pub count: u32,
}
#[derive(Clone, Debug, Default)]
pub struct PreparationEquipment {
    pub id: String,
    pub required: u32,
    pub collected: u32,
    pub refundable: bool,
    pub lots: EquipmentLots,
}
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct PreparationFactory {
    pub amount: u32,
    pub total: u64,
    pub remaining: u64,
}
#[derive(Clone, Debug, Default)]
pub struct OperationPreparation {
    pub owner: u16,
    pub def: u16,
    pub target: u16,
    pub phases: Vec<String>,
    pub factor: f64,
    pub equipment: Vec<PreparationEquipment>,
    pub factories: Vec<PreparationFactory>,
    pub last_day: Option<u32>,
    pub started: bool,
    /// Coup politics lock at preparation acceptance, as native on_start does.
    pub coup_ideology: Option<String>,
    pub coup_state: Option<u16>,
}
impl Saveable for OperationCompletionCount {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}
impl Saveable for PreparationFactory {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}
impl Saveable for PreparationEquipment {
    fn state(&mut self, b: &mut Bin) {
        b.string(&mut self.id);
        b.num(&mut self.required);
        b.num(&mut self.collected);
        b.boolean(&mut self.refundable);
        b.item(&mut self.lots);
    }
}
impl Saveable for OperationPreparation {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.owner);
        b.num(&mut self.def);
        b.num(&mut self.target);
        b.vec(&mut self.phases);
        b.num(&mut self.factor);
        b.vec(&mut self.equipment);
        b.vec(&mut self.factories);
        b.item(&mut self.last_day);
        b.boolean(&mut self.started);
        b.item(&mut self.coup_ideology);
        b.item(&mut self.coup_state);
    }
}
impl Saveable for IntelPreparationState {
    fn state(&mut self, b: &mut Bin) {
        b.vec(&mut self.bills);
        b.vec(&mut self.completions);
    }
}

/// Sort key of a preparation bill.
pub fn key(b: &OperationPreparation) -> (u16, u16, u16) {
    (b.owner, b.def, b.target)
}
/// Sort key of a completion counter.
pub fn count_key(b: &OperationCompletionCount) -> (u16, u16, u16) {
    (b.owner, b.def, b.target)
}
/// Scales a cost by the bill factor, rounding up except for f32 representation noise.
pub fn scaled(value: u64, factor: f64) -> Result<u64, String> {
    let raw = value as f64 * factor;
    // Source trait values pass through f32: avoid charging an extra whole item
    // when its representation is only a few ulps above an exact integer.
    let nearest = raw.round();
    let n = if (raw - nearest).abs() <= raw.abs().max(1.0) * 1e-8 { nearest } else { raw.ceil() };
    if !n.is_finite() || n > u64::MAX as f64 { Err("operation cost overflow".into()) } else { Ok(aoww_types::cast::f64_to_u64(n.max(0.0))) }
}

/// World bounds the preparation load check needs.
#[derive(Clone, Copy, Debug)]
pub struct PreparationBounds {
    pub countries: usize,
    pub operations: usize,
    pub states: usize,
    pub day: u32,
}

impl IntelPreparationState {
    /// Identity, ordering and progress checks on loaded bills and completion
    /// counters. `bill_valid` is the world check run last on each bill: the
    /// running operation, phase ids, cost availability and lots, coup party
    /// and the bill shape against the operation definition.
    pub fn is_valid(&self, bounds: PreparationBounds, mut bill_valid: impl FnMut(&OperationPreparation) -> bool) -> bool {
        let pair_valid = |owner: u16, def: u16, target: u16| {
            owner != target
                && (owner as usize) < bounds.countries
                && (target as usize) < bounds.countries
                && (def as usize) < bounds.operations
        };
        let invalid = self.bills.pairs().any(|r| key(&r[0]) >= key(&r[1]))
            || self.completions.pairs().any(|r| count_key(&r[0]) >= count_key(&r[1]))
            || self.completions.iter().any(|r| !pair_valid(r.owner, r.def, r.target) || r.count == 0)
            || self.bills.iter().any(|row| {
                !pair_valid(row.owner, row.def, row.target)
                    || !row.factor.is_finite()
                    || row.factor < 0.0
                    || row.last_day.is_none_or(|d| d > bounds.day)
                    || row.equipment.pairs().any(|r| (&r[0].id, r[0].refundable) >= (&r[1].id, r[1].refundable))
                    || row.equipment.iter().any(|e| e.required == 0 || e.collected > e.required)
                    || row.factories.iter().any(|f| f.amount == 0 || f.total == 0 || f.remaining > f.total)
                    || row.started
                        != (row.equipment.iter().all(|e| e.required == e.collected) && row.factories.iter().all(|f| f.remaining == 0))
                    || row.coup_state.is_some_and(|s| s as usize >= bounds.states)
                    || row.coup_ideology.is_some() != row.coup_state.is_some()
                    || !bill_valid(row)
            });
        !invalid
    }
}

#[cfg(test)]
#[path = "preparation_unit_tests.rs"]
mod tests;
