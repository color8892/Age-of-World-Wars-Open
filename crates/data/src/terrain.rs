//! Loads `common/terrain/*.txt` and provides per-terrain combat/movement modifiers.
use aoww_types::cast;

use crate::pdx;
use std::collections::HashMap;
use std::path::Path;

/// Combat and movement modifiers for one terrain category.
#[derive(Debug, Clone)]
pub struct TerrainDef {
    /// Defence multiplier vs attacker, ×1000 scale (1000 = no change).
    pub defense_bonus: i32,
    pub buildings_max_level: std::collections::BTreeMap<String, i32>,
    /// Movement speed fraction, ×1000 (1000 = full speed).
    pub movement_factor: i32,
    /// Maximum combat width for this terrain (0 = use global default).
    pub combat_width: i32,
    /// Extra combat width per additional attack direction.
    pub combat_support_width: i32,
    /// Attrition per day (×1000, e.g. 300 = 0.3).
    pub attrition: i32,
    /// Native terrain exposure consumed by the army-leader sickness rule.
    pub sickness_chance: f64,
    /// Whether this is a water terrain type.
    pub is_water: bool,
    /// Supply flow penalty factor (×1000).
    pub supply_flow_penalty: i32,
    /// `enemy_army_bonus_air_superiority_factor`, a fraction on hostile land air support.
    pub enemy_army_bonus_air_superiority_factor: f32,
}

impl Default for TerrainDef {
    fn default() -> Self {
        TerrainDef {
            defense_bonus: 1000,
            buildings_max_level: Default::default(),
            movement_factor: 1000,
            combat_width: 0,
            combat_support_width: 0,
            attrition: 0,
            sickness_chance: 0.0,
            is_water: false,
            supply_flow_penalty: 0,
            enemy_army_bonus_air_superiority_factor: 0.0,
        }
    }
}

/// All terrain categories, keyed by their script name (e.g. `"forest"`).
#[derive(Debug, Default, Clone)]
pub struct TerrainData {
    pub categories: HashMap<String, TerrainDef>,
}

impl TerrainData {
    /// Returns the terrain modifiers for `name`, or default if not found.
    pub fn get(&self, name: &str) -> TerrainDef {
        self.categories.get(name).cloned().unwrap_or_default()
    }

    /// Attack factor against a defender in `terrain` (×1000 scale).
    /// A pure attacker penalty: forest gives ≈ 850 (−15% attack).
    #[cfg(test)]
    pub fn attack_factor(&self, terrain: &str) -> i32 {
        let t = self.get(terrain);
        // units.attack in the file is a modifier on attacker; we store inverted
        // into defense_bonus so that 1000 - defense_bonus gives the attack penalty.
        // If defense_bonus > 1000, the terrain favours the defender.
        1000 + 1000 - t.defense_bonus
    }

    /// Defender bonus factor (×1000 scale). 1250 = +25% defence for forest.
    pub fn defense_factor(&self, terrain: &str) -> i32 {
        self.get(terrain).defense_bonus
    }

    /// Speed fraction (×1000). 800 = 80% of base speed.
    pub fn movement_factor(&self, terrain: &str) -> i32 {
        self.get(terrain).movement_factor
    }
}

pub fn load(dir: &Path) -> Result<TerrainData, String> {
    let mut data = TerrainData::default();
    let Ok(rd) = std::fs::read_dir(dir) else { return Ok(data) };

    for entry in rd.flatten() {
        let p = entry.path();
        if p.extension().and_then(|s| s.to_str()) != Some("txt") {
            continue;
        }
        let Ok(src) = pdx::read_text(&p) else { continue };
        let (block, _warns) = pdx::parse(&src);

        let Some(cats) = block.get_block("categories") else { continue };

        for item in &cats.items {
            let Some(name) = item.key else { continue };
            let Some(cat_block) = item.value.as_block() else { continue };

            let mut def = TerrainDef::default();

            if let Some(v) = cat_block.get("is_water") {
                def.is_water = v.as_str() == Some("yes");
            }
            if def.is_water {
                continue;
            } // skip water terrains

            if let Some(v) = cat_block.get("movement_cost")
                && let Some(cost) = v.as_f64()
            {
                // movement_cost = 1.5 means 1/1.5 ≈ 67% speed
                def.movement_factor = cast::f64_to_i32((1000.0 / cost).round());
            }
            if let Some(v) = cat_block.get("combat_width")
                && let Some(w) = v.as_i64()
            {
                def.combat_width = cast::wrap_i64_to_i32(w);
            }
            if let Some(w) = cat_block.get("combat_support_width").and_then(|v| v.as_i64()) {
                def.combat_support_width = cast::wrap_i64_to_i32(w);
            }
            if let Some(v) = cat_block.get("attrition")
                && let Some(a) = v.as_f64()
            {
                def.attrition = cast::f64_to_i32(a * 1000.0);
            }
            if let Some(v) = cat_block.get("supply_flow_penalty_factor")
                && let Some(f) = v.as_f64()
            {
                def.supply_flow_penalty = cast::f64_to_i32(f * 1000.0);
            }
            if let Some(f) = cat_block.get("enemy_army_bonus_air_superiority_factor").and_then(|v| v.as_f64()) {
                def.enemy_army_bonus_air_superiority_factor = cast::f64_to_f32(f);
            }

            if let Some(value) = cat_block.get("sickness_chance") {
                let value = value.as_f64().ok_or_else(|| format!("numeric terrain sickness_chance in {name}"))?;
                if !value.is_finite() || value < 0.0 {
                    return Err(format!("invalid terrain sickness_chance in {name}"));
                }
                def.sickness_chance = value;
            }

            if let Some(limits) = cat_block.get_block("buildings_max_level") {
                for item in &limits.items {
                    let key = item.key.ok_or_else(|| format!("named terrain building limit in {name}"))?;
                    let value = item
                        .value
                        .as_i64()
                        .filter(|v| (0..=i32::MAX as i64).contains(v))
                        .ok_or_else(|| format!("invalid terrain building limit {name}.{key}"))?;
                    if def.buildings_max_level.insert(key.into(), cast::wrap_i64_to_i32(value)).is_some() {
                        return Err(format!("duplicate terrain building limit {name}.{key}"));
                    }
                }
            }
            // units = { attack = -0.15 } → the attacker suffers a penalty
            if let Some(units_block) = cat_block.get_block("units")
                && let Some(v) = units_block.get("attack")
                && let Some(f) = v.as_f64()
            {
                // f is typically ≤ 0; +1.0 → ×1000 gives the defense_bonus
                // e.g. forest attack = -0.15 → defense_bonus = 1150 (+15% harder to attack)
                def.defense_bonus = cast::f64_to_i32(((1.0 - f) * 1000.0).round());
            }

            data.categories.insert(name.to_string(), def);
        }
    }

    // Hard fallback defaults for key terrains if files were absent.
    if data.categories.is_empty() {
        fallback_defaults(&mut data);
    }

    Ok(data)
}

fn fallback_defaults(data: &mut TerrainData) {
    let entries: &[(&str, i32, i32, i32)] = &[
        // (name, defense_bonus, movement_factor, combat_width)
        ("plains", 1000, 1000, 90),
        ("forest", 1150, 667, 60),
        ("hills", 1250, 667, 70),
        ("mountain", 1500, 500, 50),
        ("marsh", 1300, 600, 60),
        ("jungle", 1400, 600, 60),
        ("urban", 1600, 900, 50),
        ("desert", 1000, 900, 80),
    ];
    for &(name, defense_bonus, movement_factor, combat_width) in entries {
        data.categories.insert(
            name.to_string(),
            TerrainDef {
                defense_bonus,
                buildings_max_level: Default::default(),
                movement_factor,
                combat_width,
                combat_support_width: combat_width / 2,
                attrition: 0,
                sickness_chance: 0.0,
                is_water: false,
                supply_flow_penalty: 0,
                // Missing source data cannot establish an air support modifier.
                enemy_army_bonus_air_superiority_factor: 0.0,
            },
        );
    }
}
