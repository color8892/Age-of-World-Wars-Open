//! Original equipment license eligibility and licensed linear upgrade costs.
use crate::pdx::{self, Block};
use aoww_types::cast;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Clone, Debug, Default)]
struct Definition {
    parent: Option<String>,
    archetype: Option<String>,
    is_archetype: bool,
    can_license: Option<bool>,
    year: Option<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct LicenseCatalog {
    definitions: BTreeMap<String, Definition>,
    /// Hundredths of XP per added level, replacing the ordinary linear cost.
    pub licensed_upgrade_costs: BTreeMap<String, i32>,
}

fn flag(b: &Block<'_>, key: &str) -> Result<Option<bool>, String> {
    match b.get(key) {
        None => Ok(None),
        Some(v) => match v.as_str() {
            Some("yes") => Ok(Some(true)),
            Some("no") => Ok(Some(false)),
            _ => Err(format!("invalid equipment license flag `{key}`")),
        },
    }
}
fn files(dir: &Path) -> Result<Vec<std::path::PathBuf>, String> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut paths = std::fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .map(|e| e.map(|e| e.path()).map_err(|e| e.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    paths.retain(|p| p.is_file() && p.extension().is_some_and(|e| e == "txt"));
    paths.sort();
    Ok(paths)
}

impl LicenseCatalog {
    /// Stable native model IDs for an explicit player license selector.
    pub fn equipment_models(&self) -> Vec<String> {
        self.definitions.keys().filter(|id| self.can_license(id)).cloned().collect()
    }
    /// Absence is allowed for synthetic worlds; present malformed data fails.
    pub fn load(game_dir: &Path) -> Result<Self, String> {
        let dir = game_dir.join("common/units/equipment");
        let mut catalog = Self::default();
        let mut duplicates = BTreeMap::new();
        for path in files(&dir)? {
            let text = pdx::read_text(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let (root, warnings) = pdx::parse(&text);
            if !warnings.is_empty() {
                return Err(format!("{}: malformed equipment license data", path.display()));
            }
            if let Some(equipments) = root.get_block("equipments") {
                for item in &equipments.items {
                    let (Some(name), Some(b)) = (item.key, item.value.as_block()) else {
                        return Err("invalid license equipment definition".into());
                    };
                    let year = match b.get("year") {
                        None => None,
                        Some(v) => Some(v.as_str().and_then(|n| n.parse::<u32>().ok()).ok_or("invalid equipment license year")?),
                    };
                    let def = Definition {
                        parent: b.get_str("parent").map(str::to_owned),
                        archetype: b.get_str("archetype").map(str::to_owned),
                        is_archetype: flag(b, "is_archetype")?.unwrap_or(false),
                        can_license: flag(b, "can_license")?,
                        year,
                    };
                    if catalog.definitions.insert(name.into(), def).is_some() {
                        return Err(format!("duplicate license equipment `{name}`"));
                    }
                }
            }
            if let Some(aliases) = root.get_block("duplicate_archetypes") {
                for item in &aliases.items {
                    let (Some(name), Some(b)) = (item.key, item.value.as_block()) else {
                        return Err("invalid license duplicate archetype".into());
                    };
                    duplicates.insert(name.to_owned(), b.get_str("archetype").ok_or("missing duplicate license archetype")?.to_owned());
                }
            }
        }
        for (name, source) in duplicates {
            let original =
                catalog.definitions.get(&source).cloned().ok_or_else(|| format!("unknown duplicated license archetype `{source}`"))?;
            let variants: Vec<_> = catalog
                .definitions
                .iter()
                .filter(|(id, d)| {
                    d.archetype.as_deref() == Some(source.as_str())
                        && id.strip_prefix(&source).is_some_and(|s| s.starts_with('_') && s[1..].bytes().all(|b| b.is_ascii_digit()))
                })
                .map(|(id, d)| (id.clone(), d.clone()))
                .collect();
            let mut alias = original;
            alias.parent = Some(source.clone());
            alias.archetype = None;
            catalog.definitions.entry(name.clone()).or_insert(alias);
            for (id, mut def) in variants {
                let target = format!("{name}{}", &id[source.len()..]);
                def.parent = Some(id);
                def.archetype = Some(name.clone());
                catalog.definitions.entry(target).or_insert(def);
            }
        }
        for path in files(&dir.join("upgrades"))? {
            let text = pdx::read_text(&path).map_err(|e| e.to_string())?;
            let (root, warnings) = pdx::parse(&text);
            if !warnings.is_empty() {
                return Err(format!("{}: malformed license upgrade data", path.display()));
            }
            if let Some(upgrades) = root.get_block("upgrades") {
                for item in &upgrades.items {
                    let (Some(name), Some(b)) = (item.key, item.value.as_block()) else {
                        return Err("invalid license upgrade definition".into());
                    };
                    if let Some(v) = b.get_block("linear_cost").and_then(|b| b.get("cost_by_level_for_licensed_equipment")) {
                        let cost = v
                            .as_f64()
                            .filter(|v| v.is_finite() && *v >= 0.0 && *v * 100.0 <= i32::MAX as f64)
                            .ok_or("invalid licensed equipment linear XP cost")?;
                        if catalog.licensed_upgrade_costs.insert(name.into(), cast::f64_to_i32((cost * 100.0).round())).is_some() {
                            return Err("duplicate licensed equipment linear XP cost".into());
                        }
                    }
                }
            }
        }
        for name in catalog.definitions.keys() {
            catalog.chain(name)?;
        }
        Ok(catalog)
    }

    fn chain(&self, equipment: &str) -> Result<Vec<&Definition>, String> {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        let mut next = Some(equipment);
        while let Some(name) = next {
            if !seen.insert(name) {
                return Err(format!("cyclic license equipment inheritance `{equipment}`"));
            }
            let d = self.definitions.get(name).ok_or_else(|| format!("unknown license equipment parent `{name}`"))?;
            out.push(d);
            next = d.parent.as_deref().or(d.archetype.as_deref());
        }
        Ok(out)
    }
    pub fn can_license(&self, equipment: &str) -> bool {
        self.definitions.get(equipment).is_some_and(|d| !d.is_archetype)
            && self.chain(equipment).is_ok_and(|c| c.into_iter().find_map(|d| d.can_license).unwrap_or(true))
    }
    pub fn year(&self, equipment: &str) -> Option<u32> {
        self.chain(equipment).ok()?.into_iter().find_map(|d| d.year)
    }
    pub fn archetype<'a>(&'a self, equipment: &'a str) -> Option<&'a str> {
        let d = self.definitions.get(equipment)?;
        d.archetype.as_deref().or_else(|| d.is_archetype.then_some(equipment))
    }
    pub fn is_empty(&self) -> bool {
        self.definitions.is_empty()
    }
}

#[cfg(test)]
#[path = "license_data_unit_tests.rs"]
mod tests;
