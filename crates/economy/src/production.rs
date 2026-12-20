//! Production records: per-template equipment policies and named chassis
//! conversions, with their save encoding. Core runs the production lines and
//! issues equipment.

use aoww_save::{Bin, Saveable};
use aoww_types::res;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct EquipmentPolicy {
    pub owner: u16,
    pub template: u32,
    pub kind: u8,
    /// The first model in the priority order (0: none, the policy only blocks models).
    pub design: u32,
    pub automatic: bool,
    pub strict: bool,
    /// Further models after `design`, in priority order (v108).
    pub more: Vec<u32>,
    /// Models never issued to this template (v108).
    pub blocked: Vec<u32>,
}

impl EquipmentPolicy {
    /// The models to issue first, best first.
    pub fn order(&self) -> Vec<u32> {
        std::iter::once(self.design).filter(|&d| d != 0).chain(self.more.iter().copied()).collect()
    }
}
impl Saveable for EquipmentPolicy {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

#[derive(Clone, Debug, Default)]
pub struct EquipmentConversion {
    pub owner: u16,
    pub line: u32,
    pub source: u32,
    pub target: u32,
    /// Hundredths of IC, including the target's immutable equipment snapshot.
    pub ic_cost: i64,
    /// Per converted piece, before the live manufacturer's resource multiplier.
    pub resources: [f64; res::N],
    pub converted: u64,
}

impl Saveable for EquipmentConversion {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.owner);
        b.num(&mut self.line);
        b.num(&mut self.source);
        b.num(&mut self.target);
        b.num(&mut self.ic_cost);
        for resource in &mut self.resources {
            b.num(resource);
        }
        b.num(&mut self.converted);
    }
}

impl EquipmentConversion {
    /// Works on the prepared daily source budget while production mutably borrows
    /// the line vector. Remaining-order and destination capacity limits apply first.
    pub fn cap_items(&self, made: i64, inputs: &mut BTreeMap<u32, i64>) -> i64 {
        let available = inputs.entry(self.source).or_default();
        let accepted = made.max(0).min((*available).max(0)).min(aoww_types::cast::to_i64((u64::MAX - self.converted).min(i64::MAX as u64)));
        *available -= accepted;
        accepted
    }
}

/// Distributes `mil` military factories across equipment production lines using largest-remainder rounding.
pub fn production_shares_for(full_range: bool, mil: u32, short: [bool; 3]) -> Vec<(aoww_logistics::equipment_types::EquipmentType, u32)> {
    use aoww_logistics::equipment_types::EquipmentType::{self, *};
    if mil == 0 {
        return vec![(InfantryWeapons, 0)];
    }
    let mut weights: Vec<(EquipmentType, u32)> = if full_range {
        vec![
            (InfantryWeapons, 30),
            (SupportEquipment, 10),
            (Artillery, 12),
            (Tanks, 15),
            (Fighter, 15),
            (Cas, 10),
            (Train, 5),
            (Motorized, 3),
        ]
    } else {
        let mut v = vec![(InfantryWeapons, if mil >= 5 { 40 } else { 60 })];
        if mil >= 2 {
            v.push((SupportEquipment, 15));
        }
        if mil >= 4 {
            v.push((Artillery, 20));
        }
        if mil >= 5 {
            v.push((Fighter, 20));
        }
        v.push((Train, 5));
        v
    };
    if short.iter().any(|&s| s) {
        for (kind, weight) in weights.iter_mut() {
            match kind {
                InfantryWeapons if short[0] => *weight *= 2,
                SupportEquipment if short[1] => *weight *= 2,
                Artillery if short[2] => *weight *= 2,
                Fighter | Cas | Train => *weight = (*weight / 2).max(1),
                _ => {}
            }
        }
    }
    let mut out: Vec<(EquipmentType, u32)> = weights.iter().map(|&(kind, _)| (kind, 0)).collect();
    let guaranteed = mil.min(aoww_types::cast::to_u32(out.len()));
    for (_, assigned) in out.iter_mut().take(guaranteed as usize) {
        *assigned = 1;
    }
    let remaining = mil - guaranteed;
    let total_weight: u64 = weights.iter().map(|&(_, weight)| weight as u64).sum();
    let mut fractions = Vec::with_capacity(weights.len());
    let mut distributed = 0u32;
    for (index, &(_, weight)) in weights.iter().enumerate() {
        let numerator = remaining as u64 * weight as u64;
        let whole = aoww_types::cast::to_u32(numerator / total_weight);
        if let Some(entry) = out.get_mut(index) {
            entry.1 += whole;
        }
        distributed += whole;
        fractions.push((index, numerator % total_weight));
    }
    fractions.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    for &(index, _) in fractions.iter().take((remaining - distributed) as usize) {
        if let Some(entry) = out.get_mut(index) {
            entry.1 += 1;
        }
    }
    out.into_iter().filter(|&(_, factories)| factories > 0).collect()
}

/// Scales daily fuel gain by state-level and national fuel gain modifiers.
pub fn scaled_fuel_gain(base: i64, fuel_gain_factor_from_states: f32, fuel_gain_from_states: f32, fuel_gain: f32) -> i64 {
    let made = base as f64 * (1.0 + f64::from(fuel_gain_factor_from_states)).max(0.0) + f64::from(fuel_gain_from_states);
    aoww_types::cast::f64_to_i64((made * (1.0 + f64::from(fuel_gain)).max(0.0)).round().max(0.0))
}

/// Computes maximum fuel stockpile capacity from base capacity, flat/building bonuses, and multiplier.
pub fn fuel_capacity(base: i64, max_fuel_add: f32, max_fuel_building: f32, max_fuel_factor: f32) -> i64 {
    aoww_types::cast::f64_to_i64(
        ((base as f64 + f64::from(max_fuel_add) + 1000.0 * f64::from(max_fuel_building)) * (1.0 + f64::from(max_fuel_factor)).max(0.0))
            .round()
            .max(0.0),
    )
}

#[cfg(test)]
#[path = "production_unit_tests.rs"]
mod tests;
