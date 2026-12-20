//! Unit medals from `common/unit_medals` (engine rule, docs/country.md#unit-medals): what each medal costs,
//! which countries may give it, and the army modifiers it gives a division. Ship modifiers and one-time effects
//! of the files are not used.
use crate::pdx::{self, Block};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

/// One medal.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UnitMedal {
    pub id: String,
    /// Command power to award it.
    pub cost: i32,
    /// Experience (hundredths) it gives the commander of the division.
    pub officer_xp: i32,
    /// Original tags allowed to award it; empty for every country.
    pub tags: Vec<String>,
    /// `army_attack_factor`, `army_defence_factor`, `breakthrough_factor` and `army_strength_factor` of its
    /// `unit_modifiers`.
    pub attack: f32,
    pub defence: f32,
    pub breakthrough: f32,
    pub strength: f32,
}

#[derive(Clone, Debug, Default)]
pub struct UnitMedalData {
    pub medals: Vec<UnitMedal>,
}

/// What a division gets from its medals: attack, defence, breakthrough, strength (each a share to add).
pub fn division_bonus(awarded: &[(u32, u8)], defs: &[UnitMedal], division: u32, effectiveness: f32) -> [f32; 4] {
    let first = awarded.partition_point(|&(d, _)| d < division);
    let mut total = [0.0f32; 4];
    for &(d, medal) in awarded.get(first..).unwrap_or(&[]) {
        if d != division {
            break;
        }
        if let Some(m) = defs.get(medal as usize) {
            total[0] += m.attack;
            total[1] += m.defence;
            total[2] += m.breakthrough;
            total[3] += m.strength;
        }
    }
    let scale = (1.0 + effectiveness).max(0.0);
    total.map(|x| x * scale)
}

/// The original tags a block names directly and the medal triggers it refers to.
fn scan(block: &Block, tags: &mut BTreeSet<String>, refs: &mut BTreeSet<String>, depth: u32) {
    if depth > 8 {
        return;
    }
    for item in &block.items {
        let key = item.key.unwrap_or("");
        if key == "original_tag" {
            if let Some(tag) = item.value.as_str() {
                tags.insert(tag.to_owned());
            }
        } else if key.starts_with("should_have_") && key.ends_with("_medals_trigger") {
            refs.insert(key.to_owned());
        } else if let Some(inner) = item.value.as_block() {
            scan(inner, tags, refs, depth + 1);
        }
    }
}

type Scanned = (BTreeSet<String>, BTreeSet<String>);

fn resolve(name: &str, triggers: &BTreeMap<String, Scanned>, out: &mut BTreeSet<String>, seen: &mut BTreeSet<String>) {
    if !seen.insert(name.to_owned()) {
        return;
    }
    if let Some((tags, refs)) = triggers.get(name) {
        out.extend(tags.iter().cloned());
        for r in refs {
            resolve(r, triggers, out, seen);
        }
    }
}

fn read_dir(dir: &Path) -> Result<Vec<std::path::PathBuf>, String> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut files = std::fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .map(|e| e.map(|e| e.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    files.retain(|p| p.extension().is_some_and(|e| e == "txt"));
    files.sort();
    Ok(files)
}

pub fn load(game_dir: &Path) -> Result<UnitMedalData, String> {
    let mut triggers: BTreeMap<String, Scanned> = BTreeMap::new();
    for path in read_dir(&game_dir.join("common/scripted_triggers"))? {
        let text = pdx::read_text(&path).map_err(|e| e.to_string())?;
        let (root, _) = pdx::parse(&text);
        for item in &root.items {
            let key = item.key.unwrap_or("");
            if key.starts_with("should_have_")
                && key.ends_with("_medals_trigger")
                && let Some(body) = item.value.as_block()
            {
                let (mut tags, mut refs) = (BTreeSet::new(), BTreeSet::new());
                scan(body, &mut tags, &mut refs, 0);
                triggers.insert(key.to_owned(), (tags, refs));
            }
        }
    }
    let mut data = UnitMedalData::default();
    for path in read_dir(&game_dir.join("common/unit_medals"))? {
        let text = pdx::read_text(&path).map_err(|e| e.to_string())?;
        let (root, _) = pdx::parse(&text);
        for list in root.get_all("unit_medals").filter_map(|v| v.as_block()) {
            for item in &list.items {
                let (Some(id), Some(body)) = (item.key, item.value.as_block()) else { continue };
                let mut tags = BTreeSet::new();
                if let Some(available) = body.get("available").and_then(|v| v.as_block()) {
                    let mut refs = BTreeSet::new();
                    scan(available, &mut tags, &mut refs, 0);
                    let mut seen = BTreeSet::new();
                    for r in &refs {
                        resolve(r, &triggers, &mut tags, &mut seen);
                    }
                }
                let unit = body.get("unit_modifiers").and_then(|v| v.as_block());
                let stat = |key: &str| aoww_types::cast::f64_to_f32(unit.and_then(|u| u.get(key)).and_then(|v| v.as_f64()).unwrap_or(0.0));
                data.medals.push(UnitMedal {
                    id: id.to_owned(),
                    cost: aoww_types::cast::f64_to_i32(body.get("cost").and_then(|v| v.as_f64()).unwrap_or(30.0).round()),
                    officer_xp: aoww_types::cast::f64_to_i32(body.get("officer_xp").and_then(|v| v.as_f64()).unwrap_or(0.0).round()),
                    tags: tags.into_iter().collect(),
                    attack: stat("army_attack_factor"),
                    defence: stat("army_defence_factor"),
                    breakthrough: stat("breakthrough_factor"),
                    strength: stat("army_strength_factor"),
                });
            }
        }
    }
    data.medals.truncate(255);
    Ok(data)
}

#[cfg(test)]
#[path = "unit_medals_unit_tests.rs"]
mod tests;
