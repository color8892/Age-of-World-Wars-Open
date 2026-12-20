//! Combat stat block shared by equipment definitions, designs, and unit multipliers.

use crate::res;
use std::collections::BTreeMap;

/// Combat stats of one piece of equipment (or of a battalion, once summed).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub soft_attack: f32,
    pub hard_attack: f32,
    pub defense: f32,
    pub breakthrough: f32,
    /// Piercing.
    pub ap_attack: f32,
    pub armor: f32,
    pub hardness: f32,
    /// Naval stats, from the ship-hull definitions (`NNavy`-scale values).
    pub naval_speed: f32,
    pub max_strength: f32,
    pub torpedo_attack: f32,
    pub sub_attack: f32,
    pub anti_air_attack: f32,
    /// Land equipment's native `air_attack`, distinct from naval AA.
    pub air_attack: f32,
}

/// Native stat keys, in `Stats` field order.
pub const KEYS: [&str; 13] = [
    "soft_attack",
    "hard_attack",
    "defense",
    "breakthrough",
    "ap_attack",
    "armor_value",
    "hardness",
    "naval_speed",
    "max_strength",
    "torpedo_attack",
    "sub_attack",
    "anti_air_attack",
    "air_attack",
];

impl Stats {
    /// The field a native stat key names; `None` for keys outside `KEYS`.
    pub fn field(&mut self, key: &str) -> Option<&mut f32> {
        Some(match key {
            "soft_attack" => &mut self.soft_attack,
            "hard_attack" => &mut self.hard_attack,
            "defense" => &mut self.defense,
            "breakthrough" => &mut self.breakthrough,
            "ap_attack" => &mut self.ap_attack,
            "armor_value" => &mut self.armor,
            "hardness" => &mut self.hardness,
            "naval_speed" => &mut self.naval_speed,
            "max_strength" => &mut self.max_strength,
            "torpedo_attack" => &mut self.torpedo_attack,
            "sub_attack" => &mut self.sub_attack,
            "anti_air_attack" => &mut self.anti_air_attack,
            "air_attack" => &mut self.air_attack,
            _ => return None,
        })
    }
}

/// Resolved design plan produced by equipment module/upgrade designer rules.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DesignPlan {
    pub equipment: String,
    pub modules: BTreeMap<String, String>,
    pub upgrades: BTreeMap<String, u32>,
    pub stats: BTreeMap<String, f64>,
    pub resources: [i32; res::N],
    /// Hundredths of IC.
    pub ic_cost: i64,
    pub complete: bool,
}

impl DesignPlan {
    /// Resolved physical model stats, including its fitted modules and upgrades.
    pub fn combat_stats(&self) -> Stats {
        let mut stats = Stats::default();
        for key in KEYS {
            if let Some(value) = self.stats.get(key)
                && let Some(slot) = stats.field(key)
            {
                *slot = crate::cast::f64_to_f32(*value);
            }
        }
        stats
    }
}
