//! Unit terrain sources share the existing template line-average/support rule.
use aoww_data::units_data::{MODIFIER_TERRAINS, SPECIAL_MODIFIER_TERRAINS, SubUnit, SubUnitModifier};
use std::collections::HashMap;

/// Land terrain types with per-unit attack modifiers (`common/units`).
pub const LAND_TERRAINS: [&str; 8] = ["plains", "forest", "hills", "mountain", "marsh", "jungle", "desert", "urban"];

/// Engine rule (`docs/land.md#river-crossing`): a template's `river` and `fort`
/// unit modifiers, as fractions.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpecialTerrain {
    pub river_attack: f32,
    pub river_defense: f32,
    pub river_movement: f32,
    pub fort_attack: f32,
    pub fort_defense: f32,
    /// Unit amphibious movement scales landing work, never sea travel.
    pub amphibious_movement: f32,
}

pub fn aggregate(battalions: &[(&SubUnit, u32)], modifiers: &HashMap<String, SubUnitModifier>) -> ([i8; 8], [i8; 8], [f32; 8]) {
    debug_assert_eq!(MODIFIER_TERRAINS, LAND_TERRAINS);
    let mut attack = [0; 8];
    let mut defense = [0; 8];
    let mut movement = [0.0; 8];
    let line_total: u32 = battalions.iter().filter(|(unit, _)| !unit.is_support).map(|(_, n)| *n).sum();
    let sources: Vec<_> = battalions.iter().map(|&(unit, n)| (unit, n, unit.match_modifiers(modifiers))).collect();
    for (i, terrain) in MODIFIER_TERRAINS.iter().enumerate() {
        let mut line = [0.0; 3];
        let mut support = [0.0; 3];
        for &(unit, n, bonus) in &sources {
            let target = if unit.is_support { &mut support } else { &mut line };
            let w = n as f32;
            target[0] +=
                (unit.terrain_attack.get(*terrain).copied().unwrap_or(0.0) + bonus.terrain_attack.get(i).copied().unwrap_or(0.0)) * w;
            target[1] +=
                (unit.terrain_defence.get(*terrain).copied().unwrap_or(0.0) + bonus.terrain_defense.get(i).copied().unwrap_or(0.0)) * w;
            target[2] +=
                (unit.terrain_movement.get(*terrain).copied().unwrap_or(0.0) + bonus.terrain_movement.get(i).copied().unwrap_or(0.0)) * w;
        }
        let value = |index: usize| {
            let l = line.get(index).copied().unwrap_or(0.0);
            let s = support.get(index).copied().unwrap_or(0.0);
            if line_total > 0 { l / line_total as f32 + s } else { s }
        };
        // Preserve the established percentage truncation/clamp and movement cap.
        if let Some(slot) = attack.get_mut(i) {
            *slot = aoww_types::cast::f32_to_i8((100.0 * value(0)).clamp(-90.0, 100.0));
        }
        if let Some(slot) = defense.get_mut(i) {
            *slot = aoww_types::cast::f32_to_i8((100.0 * value(1)).clamp(-90.0, 100.0));
        }
        if let Some(slot) = movement.get_mut(i) {
            *slot = value(2).clamp(-0.9, 1.0);
        }
    }
    (attack, defense, movement)
}

#[cfg(test)]
#[path = "template_terrain_tests.rs"]
mod tests;

/// Special situations retain fractions and the established unit line/support rule.
/// The matched map is already deduplicated by unit name/group/category; country
/// and command modifiers are deliberately absent from this aggregation.
pub fn aggregate_special(battalions: &[(&SubUnit, u32)], modifiers: &HashMap<String, SubUnitModifier>) -> (SpecialTerrain, f32, f32) {
    let line_total: u32 = battalions.iter().filter(|(u, _)| !u.is_support).map(|(_, n)| *n).sum();
    let mut line = [[0.0f32; 3]; 3];
    let mut support = [[0.0f32; 3]; 3];
    for &(unit, n) in battalions {
        let bonus = unit.match_modifiers(modifiers);
        let values = if unit.is_support { &mut support } else { &mut line };
        let weight = n as f32;
        for (i, terrain) in SPECIAL_MODIFIER_TERRAINS.iter().enumerate() {
            if let Some(row) = values.get_mut(i) {
                row[0] += (unit.terrain_attack.get(*terrain).copied().unwrap_or(0.0)
                    + bonus.special_terrain_attack.get(i).copied().unwrap_or(0.0))
                    * weight;
                row[1] += (unit.terrain_defence.get(*terrain).copied().unwrap_or(0.0)
                    + bonus.special_terrain_defense.get(i).copied().unwrap_or(0.0))
                    * weight;
                row[2] += (unit.terrain_movement.get(*terrain).copied().unwrap_or(0.0)
                    + bonus.special_terrain_movement.get(i).copied().unwrap_or(0.0))
                    * weight;
            }
        }
    }
    let values: [[f32; 3]; 3] = std::array::from_fn(|i| {
        let l = line.get(i).copied().unwrap_or([0.0; 3]);
        let s = support.get(i).copied().unwrap_or([0.0; 3]);
        std::array::from_fn(|j| l.get(j).copied().unwrap_or(0.0) / line_total.max(1) as f32 + s.get(j).copied().unwrap_or(0.0))
    });
    (
        SpecialTerrain {
            river_attack: values[0][0],
            river_defense: values[0][1],
            river_movement: values[0][2],
            fort_attack: values[1][0],
            fort_defense: values[1][1],
            amphibious_movement: values[2][2],
        },
        values[2][0],
        values[2][1],
    )
}
