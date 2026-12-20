//! Pure border-war balance constants and outcome types, independent of `World`.

/// One planning point is 24 million carry units: quantize the daily rate once,
/// then retain its exact division across 24 hourly settlements.
pub const PLANNING_CARRY_POINT: i64 = 24_000_000;

/// The balance's full scale.
pub const SCALE: f64 = 1_000_000.0;
/// The balance moves by this share of the (attacker − defender) / total power each day (engine
/// estimate: about a month for a two-to-one advantage to reach victory).
pub const DAILY_SHIFT: f64 = 0.1;
/// `start_border_war`'s combat width when the script gives none (the documentation's example).
pub const DEFAULT_COMBAT_WIDTH: u32 = 80;

/// How a border war ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BorderWarEnd {
    AttackerWins,
    DefenderWins,
    Cancel { events: bool },
}

/// Computes the daily border-war balance shift from attacker and defender combat power.
pub fn border_war_balance_shift(attacker_power: f64, defender_power: f64) -> i32 {
    let total = attacker_power + defender_power;
    if total <= 0.0 {
        return 0;
    }
    aoww_types::cast::f64_to_i32(((attacker_power - defender_power) / total * SCALE * DAILY_SHIFT).round())
}

/// Coarse division category for border-war unit factor modifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BorderUnitCategory {
    Armor,
    Motorized,
    Infantry,
}

/// Computes the attack or defence modifier multiplier for a division in a border war.
pub fn border_war_unit_factor(
    category: BorderUnitCategory,
    sub_units: &[(&str, u32)],
    artillery_battalions: u8,
    total_battalions: u32,
    mods: &std::collections::BTreeMap<String, f64>,
    attack: bool,
) -> f64 {
    let suffix = if attack { "attack_factor" } else { "defence_factor" };
    let mut value = match category {
        BorderUnitCategory::Armor => mods.get(&format!("army_armor_{suffix}")).copied().unwrap_or(0.0),
        BorderUnitCategory::Motorized => mods.get(&format!("motorized_{suffix}")).copied().unwrap_or(0.0),
        BorderUnitCategory::Infantry => mods.get(&format!("army_infantry_{suffix}")).copied().unwrap_or(0.0),
    };
    if !sub_units.is_empty() {
        let count = total_battalions.max(1) as f64;
        for &(name, n) in sub_units {
            if n == 0 {
                continue;
            }
            let share = n as f64 / count;
            value += mods.get(&format!("modifier_army_sub_unit_{name}_{suffix}")).copied().unwrap_or(0.0) * share;
            if name == "cavalry" || name == "mechanized" {
                value += mods.get(&format!("{name}_{suffix}")).copied().unwrap_or(0.0) * share;
            }
        }
        value += mods.get(&format!("army_artillery_{suffix}")).copied().unwrap_or(0.0) * artillery_battalions as f64 / count;
    }
    (1.0 + value).max(0.0)
}

#[cfg(test)]
#[path = "border_war_unit_tests.rs"]
mod tests;
