//! Ordinary Navy/all trait modifier rows, isolated from Army and headquarters blocks.
use crate::pdx;
use aoww_types::cast;
use std::{collections::BTreeMap, path::Path};
#[derive(Clone, Debug, Default)]
pub struct NavyTraitDefinition {
    pub modifiers: BTreeMap<String, f32>,
    /// Unparsed normal modifier values remain visible, never silently become zero.
    pub unresolved: Vec<String>,
}
#[derive(Clone, Debug, Default)]
pub struct NavyTraitCatalog {
    pub traits: BTreeMap<String, NavyTraitDefinition>,
}
impl NavyTraitCatalog {
    pub fn load(game_dir: &Path) -> Self {
        let mut out = Self::default();
        for path in super::files(&game_dir.join("common/unit_leader")) {
            if let Ok(text) = pdx::read_text(&path) {
                out.extend_script(&text);
            }
        }
        out
    }
    pub fn extend_script(&mut self, source: &str) {
        let (root, _) = pdx::parse(source);
        for value in root.get_all("leader_traits") {
            let Some(all) = value.as_block() else {
                continue;
            };
            for item in &all.items {
                let (Some(id), Some(body)) = (item.key, item.value.as_block()) else {
                    continue;
                };
                if !matches!(body.get_str("type"), Some("navy" | "all")) {
                    self.traits.remove(id);
                    continue;
                }
                let mut row = NavyTraitDefinition::default();
                if let Some(mods) = body.get_block("modifier") {
                    for item in &mods.items {
                        let Some(key) = item.key else {
                            continue;
                        };
                        match item.value.as_f64().map(cast::f64_to_f32).filter(|v| v.is_finite()) {
                            Some(value) if !row.unresolved.iter().any(|k| k == key) => {
                                let total = row.modifiers.get(key).copied().unwrap_or(0.0) + value;
                                if total.is_finite() {
                                    row.modifiers.insert(key.to_owned(), total);
                                } else {
                                    row.modifiers.remove(key);
                                    row.unresolved.push(key.to_owned());
                                }
                            }
                            Some(_) => {}
                            None => {
                                row.modifiers.remove(key);
                                row.unresolved.push(key.to_owned());
                            }
                        }
                    }
                }
                row.unresolved.sort();
                row.unresolved.dedup();
                self.traits.insert(id.to_owned(), row);
            }
        }
    }
}
#[cfg(test)]
#[path = "characters_navy_traits_unit_tests.rs"]
mod tests;
