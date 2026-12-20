//! Explicit ordinary-admiral attack/defence rows. No Army or building-module inheritance.
use crate::pdx;
use std::{collections::BTreeMap, path::Path};

#[derive(Clone, Debug, Default)]
pub struct NavySkillTables {
    // Each row is a total modifier at that level, not an increment to accumulate.
    rows: BTreeMap<(String, u8), BTreeMap<String, f32>>,
}
impl NavySkillTables {
    pub fn load(game_dir: &Path) -> Self {
        let mut tables = Self::default();
        for path in super::files(&game_dir.join("common/unit_leader")) {
            if let Ok(source) = pdx::read_text(&path) {
                tables.extend_script(&source);
            }
        }
        tables
    }
    /// Also used by data-only fixtures. Later explicit duplicate rows replace earlier rows.
    pub fn extend_script(&mut self, source: &str) {
        let (root, _) = pdx::parse(source);
        for kind in ["attack", "defense"] {
            for value in root.get_all(&format!("leader_{kind}_skills")) {
                let Some(table) = value.as_block() else {
                    continue;
                };
                for item in &table.items {
                    let (Some(level), Some(row)) = (item.key.and_then(|k| k.parse::<u8>().ok()), item.value.as_block()) else {
                        continue;
                    };
                    if row.get_str("type") != Some("navy") {
                        continue;
                    }
                    let modifiers = row
                        .get_block("modifier")
                        .map(|b| {
                            b.items
                                .iter()
                                .filter_map(|i| {
                                    let number = i.value.as_str()?.parse::<f32>().ok()?;
                                    let key = i.key?;
                                    number.is_finite().then(|| (key.to_owned(), number))
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    self.rows.insert((kind.to_owned(), level), modifiers);
                }
            }
        }
    }
    /// Absent level/key is Unknown. In particular level zero and out-of-table levels
    /// are not fabricated by extrapolation or by borrowing a neighbouring row.
    pub fn modifier(&self, kind: &str, level: u8, key: &str) -> Option<f32> {
        self.rows.get(&(kind.to_owned(), level))?.get(key).copied()
    }
}

#[cfg(test)]
#[path = "characters_navy_skills_unit_tests.rs"]
mod tests;
