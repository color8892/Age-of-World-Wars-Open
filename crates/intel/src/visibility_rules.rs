//! Source-backed country intelligence thresholds and public, read-only visibility values.
//! Fuzzy count interpolation is an estimate; absent provenance never supplies intelligence.
use aoww_script as pdx;
use std::collections::{BTreeMap, HashMap};
use std::ops::{Deref, DerefMut};
use std::path::Path;

pub use crate::visibility::{
    CountryIntel, IntelCapabilities, IntelCategory, IntelCount, IntelCountKind, IntelCountRule, IntelPoolRule, IntelSourceRules,
    IntelVisibilityTables, intelligence_modifier,
};

#[derive(Clone, Debug, Default)]
pub struct IntelVisibilityRules {
    pub tables: IntelVisibilityTables,
    /// Every dynamic modifier: state-scope energy, landing and paradrop lookups
    /// read non-intelligence keys from the same table, so none may be missing.
    pub dynamic_modifiers: BTreeMap<String, pdx::Script>,
}

impl Deref for IntelVisibilityRules {
    type Target = IntelVisibilityTables;
    fn deref(&self) -> &Self::Target {
        &self.tables
    }
}

impl DerefMut for IntelVisibilityRules {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.tables
    }
}

impl IntelVisibilityRules {
    pub fn from_sections(sections: &HashMap<String, HashMap<String, String>>) -> Result<Self, String> {
        Ok(Self { tables: IntelVisibilityTables::from_sections(sections)?, dynamic_modifiers: BTreeMap::new() })
    }
}

fn block_number(block: &pdx::Block<'_>, key: &str) -> Result<Option<f64>, String> {
    let Some(value) = block.get(key) else {
        return Ok(None);
    };
    let n = value.as_f64().ok_or_else(|| format!("numeric intelligence modifier {key}"))?;
    if !n.is_finite() {
        return Err(format!("nonfinite intelligence modifier {key}"));
    }
    Ok(Some(n))
}

fn files_in(dir: &Path) -> Result<Vec<std::path::PathBuf>, String> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let entries = std::fs::read_dir(dir).map_err(|e| format!("read intelligence sources {}: {e}", dir.display()))?;
    let mut files = Vec::new();
    for entry in entries {
        let path = entry.map_err(|e| format!("read intelligence source entry in {}: {e}", dir.display()))?.path();
        if path.extension().is_some_and(|e| e == "txt") {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

pub fn load(game_dir: &Path) -> Result<IntelVisibilityRules, String> {
    let mut rules = IntelVisibilityRules::from_sections(&aoww_data::defines::read_sections(&game_dir.join("common/defines")))?;
    let ideology_dir = game_dir.join("common/ideologies");
    if ideology_dir.exists() {
        // A missing/custom ideology has no implied openness. Files override in
        // lexical order, the same stable source ordering as the other loaders.
        rules.ideology_to_others = [[0.0; 4]; 4];
        for path in files_in(&ideology_dir)? {
            let text = pdx::read_text(&path).map_err(|e| format!("read intelligence ideology {}: {e}", path.display()))?;
            let (root, errors) = pdx::parse(&text);
            if !errors.is_empty() {
                return Err(format!("malformed intelligence ideology {}", path.display()));
            }
            let Some(ideologies) = root.get_block("ideologies") else {
                continue;
            };
            for (i, party) in aoww_data::world_data::PARTIES.iter().enumerate() {
                let Some(modifiers) = ideologies.get_block(party).and_then(|v| v.get_block("modifiers")) else {
                    continue;
                };
                for category in IntelCategory::ALL {
                    let key = format!("{}_intel_to_others", category.modifier_prefix());
                    if let Some(value) = block_number(modifiers, &key)?
                        && let Some(row) = rules.ideology_to_others.get_mut(i)
                        && let Some(slot) = row.get_mut(category.index())
                    {
                        *slot = value;
                    }
                }
            }
        }
    }
    let path = game_dir.join("common/modifiers/00_static_modifiers.txt");
    if path.exists() {
        let text = pdx::read_text(&path).map_err(|e| format!("read intelligence static modifiers {}: {e}", path.display()))?;
        let (root, errors) = pdx::parse(&text);
        if !errors.is_empty() {
            return Err("malformed intelligence static modifiers".into());
        }
        for (id, dest) in [
            ("passive_decryption_modifier", &mut rules.tables.passive_cipher),
            ("active_decryption_modifier", &mut rules.tables.active_cipher),
        ] {
            let Some(block) = root.get_block(id) else {
                *dest = [0.0; 4];
                continue;
            };
            for category in IntelCategory::ALL {
                let key = format!("{}_intel_decryption_bonus", category.modifier_prefix());
                if let Some(slot) = dest.get_mut(category.index()) {
                    *slot = block_number(block, &key)?.unwrap_or(0.0);
                }
            }
        }
    }
    for path in files_in(&game_dir.join("common/technologies"))? {
        let text = pdx::read_text(&path).map_err(|e| format!("read intelligence technology {}: {e}", path.display()))?;
        let (root, errors) = pdx::parse(&text);
        if !errors.is_empty() {
            return Err(format!("malformed intelligence technology {}", path.display()));
        }
        let Some(technologies) = root.get_block("technologies") else {
            continue;
        };
        for item in &technologies.items {
            let (Some(id), Some(block)) = (item.key, item.value.as_block()) else {
                continue;
            };
            let mut modifiers = BTreeMap::new();
            for item in &block.items {
                let Some(key) = item.key.filter(|key| intelligence_modifier(key)) else {
                    continue;
                };
                if let Some(value) = block_number(block, key)? {
                    modifiers.insert(key.into(), value);
                }
            }
            if !modifiers.is_empty() {
                rules.technology_modifiers.insert(id.into(), modifiers);
            }
        }
    }
    for path in files_in(&game_dir.join("common/dynamic_modifiers"))? {
        let text = pdx::read_text(&path).map_err(|e| format!("read intelligence dynamic modifier {}: {e}", path.display()))?;
        let (root, errors) = pdx::parse(&text);
        if !errors.is_empty() {
            return Err(format!("malformed intelligence dynamic modifiers {}", path.display()));
        }
        let constants = aoww_data::modifiers::FixedModifiers::constants_from_block(&root)
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect::<BTreeMap<_, _>>();
        for item in &root.items {
            let (Some(id), Some(block)) = (item.key, item.value.as_block()) else {
                continue;
            };
            rules.dynamic_modifiers.insert(id.into(), pdx::Script::from_block(block, &HashMap::new()));
            rules.dynamic_modifier_constants.insert(id.into(), constants.clone());
        }
    }
    Ok(rules)
}
