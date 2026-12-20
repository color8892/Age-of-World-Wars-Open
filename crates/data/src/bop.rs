//! Balance of power definitions (`common/bop`): sides, value ranges with their modifiers and
//! activation effects, and the static modifiers (`common/modifiers`) scripts attach to a balance.
use crate::modifiers::FixedModifiers;
use crate::pdx::{self, Script};
use std::collections::HashMap;
use std::path::Path;

/// One range of a balance: while the value lies between `min` and `max` (either order), its
/// modifiers apply and entering / leaving it runs `on_activate` / `on_deactivate`.
#[derive(Clone, Debug, Default)]
pub struct BopRange {
    pub id: String,
    pub min: f64,
    pub max: f64,
    /// The side (index into `BopDef::sides`) the range belongs to; None for the central range.
    pub side: Option<u16>,
    pub modifiers: Vec<(String, f64)>,
    /// Original native tokens for the same range source, before float parsing.
    pub native_modifiers: FixedModifiers,
    pub on_activate: Option<Script>,
    pub on_deactivate: Option<Script>,
}

impl BopRange {
    pub fn contains(&self, value: f64) -> bool {
        let (lo, hi) = if self.min <= self.max { (self.min, self.max) } else { (self.max, self.min) };
        value >= lo && value <= hi
    }
}

/// One `modifier = { ... }` block written directly on a balance or a side: the numeric values
/// the country modifiers use, and the exact tokens of the same block.
#[derive(Clone, Debug, Default)]
pub struct BopModifierBlock {
    pub values: Vec<(String, f64)>,
    pub native: FixedModifiers,
}

#[derive(Clone, Debug, Default)]
pub struct BopSide {
    pub id: String,
    pub icon: Option<String>,
    /// Direct side blocks; they apply while the active range belongs to this side.
    pub direct_modifiers: Vec<BopModifierBlock>,
}

/// A balance of power (`ITA_power_balance = { initial_value left_side right_side ... }`).
#[derive(Clone, Debug, Default)]
pub struct BopDef {
    pub id: String,
    /// Direct balance blocks; they apply while the balance is active.
    pub direct_modifiers: Vec<BopModifierBlock>,
    pub initial_value: f64,
    pub left_side: String,
    pub right_side: String,
    pub decision_category: Option<String>,
    pub sides: Vec<BopSide>,
    pub ranges: Vec<BopRange>,
}

impl BopDef {
    pub fn side(&self, id: &str) -> Option<u16> {
        self.sides.iter().position(|s| s.id == id).map(|i| aoww_types::cast::to_u16(i))
    }
    pub fn range(&self, id: &str) -> Option<u16> {
        self.ranges.iter().position(|r| r.id == id).map(|i| aoww_types::cast::to_u16(i))
    }
    /// Engine rule: the direct blocks in force while `range` is the active range, as
    /// `(source id, block)`: the balance's own blocks, then those of the side the range belongs
    /// to. The central range belongs to no side, so only the balance's own blocks apply there.
    pub fn active_direct(&self, range: Option<u16>) -> impl Iterator<Item = (&str, &BopModifierBlock)> {
        let side = range.and_then(|r| self.ranges.get(r as usize)).and_then(|r| r.side).and_then(|s| self.sides.get(s as usize));
        let own = self.direct_modifiers.iter().map(|b| (self.id.as_str(), b));
        own.chain(side.into_iter().flat_map(|s| s.direct_modifiers.iter().map(|b| (s.id.as_str(), b))))
    }
    /// The range holding `value`: the narrowest one, then the first in file order.
    pub fn range_at(&self, value: f64) -> Option<u16> {
        self.ranges
            .iter()
            .enumerate()
            .filter(|(_, r)| r.contains(value))
            .min_by(|(i, a), (j, b)| (a.max - a.min).abs().total_cmp(&(b.max - b.min).abs()).then(i.cmp(j)))
            .map(|(i, _)| aoww_types::cast::to_u16(i))
    }
}

#[derive(Clone, Debug, Default)]
pub struct BopData {
    pub defs: Vec<BopDef>,
    pub by_id: HashMap<String, u16>,
    /// Static modifiers by id (`common/modifiers`), numeric keys only.
    pub static_modifiers: HashMap<String, Vec<(String, f64)>>,
    pub static_native_modifiers: HashMap<String, FixedModifiers>,
}

impl BopData {
    pub fn def(&self, id: &str) -> Option<(u16, &BopDef)> {
        let i = *self.by_id.get(id)?;
        self.defs.get(usize::from(i)).map(|def| (i, def))
    }
}

fn texts(dir: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "txt")).collect();
    files.sort();
    files.iter().filter_map(|p| pdx::read_text(p).ok()).collect()
}

pub fn load(game_dir: &Path) -> BopData {
    from_texts(&texts(&game_dir.join("common/bop")), &texts(&game_dir.join("common/modifiers")))
}

/// Numeric entries of a modifier block, with the file's `@constants` resolved. A repeated key
/// keeps its last value at its first position, as the native sidecar replaces it rather than
/// summing (`FixedModifiers::native_from_block`).
fn numbers(b: &pdx::Block, constants: &HashMap<&str, &str>) -> Vec<(String, f64)> {
    let mut out: Vec<(String, f64)> = Vec::new();
    for item in &b.items {
        let Some(key) = item.key else { continue };
        let value = item.value.as_f64().or_else(|| constants.get(item.value.as_str()?)?.parse().ok());
        let Some(value) = value.filter(|v: &f64| v.is_finite()) else { continue };
        match out.iter_mut().find(|(k, _)| k == key) {
            Some(slot) => slot.1 = value,
            None => out.push((key.to_owned(), value)),
        }
    }
    out
}

fn direct_modifiers(b: &pdx::Block, constants: &HashMap<&str, &str>) -> Vec<BopModifierBlock> {
    b.items
        .iter()
        .filter(|item| item.key == Some("modifier"))
        .filter_map(|item| item.value.as_block())
        .map(|block| BopModifierBlock { values: numbers(block, constants), native: FixedModifiers::native_from_block(block, constants) })
        .collect()
}

fn range(b: &pdx::Block, side: Option<u16>, constants: &HashMap<&str, &str>) -> Option<BopRange> {
    let consts = HashMap::new();
    Some(BopRange {
        id: b.get_str("id")?.to_owned(),
        min: b.get_f64("min")?,
        max: b.get_f64("max")?,
        side,
        modifiers: b.get_block("modifier").map(|m| numbers(m, constants)).unwrap_or_default(),
        native_modifiers: b.get_block("modifier").map(|m| FixedModifiers::native_from_block(m, constants)).unwrap_or_default(),
        on_activate: b.get_block("on_activate").filter(|x| !x.items.is_empty()).map(|x| Script::from_block(x, &consts)),
        on_deactivate: b.get_block("on_deactivate").filter(|x| !x.items.is_empty()).map(|x| Script::from_block(x, &consts)),
    })
}

/// Later definitions of an id replace earlier ones.
pub fn from_texts(bops: &[String], modifiers: &[String]) -> BopData {
    let mut data = BopData::default();
    for src in bops {
        let (root, _) = pdx::parse(src);
        let constants = FixedModifiers::constants_from_block(&root);
        for item in &root.items {
            let (Some(id), Some(b)) = (item.key, item.value.as_block()) else { continue };
            let mut def = BopDef {
                id: id.to_owned(),
                direct_modifiers: direct_modifiers(b, &constants),
                initial_value: b.get_f64("initial_value").unwrap_or(0.0).clamp(-1.0, 1.0),
                left_side: b.get_str("left_side").unwrap_or("").to_owned(),
                right_side: b.get_str("right_side").unwrap_or("").to_owned(),
                decision_category: b.get_str("decision_category").map(str::to_owned),
                ..Default::default()
            };
            for i in &b.items {
                let Some(x) = i.value.as_block() else { continue };
                match i.key {
                    Some("range") => def.ranges.extend(range(x, None, &constants)),
                    Some("side") => {
                        let Some(side_id) = x.get_str("id") else { continue };
                        let side = aoww_types::cast::to_u16(def.sides.len());
                        def.sides.push(BopSide {
                            id: side_id.to_owned(),
                            icon: x.get_str("icon").map(str::to_owned),
                            direct_modifiers: direct_modifiers(x, &constants),
                        });
                        for r in x.items.iter().filter(|r| r.key == Some("range")) {
                            if let Some(rb) = r.value.as_block() {
                                def.ranges.extend(range(rb, Some(side), &constants));
                            }
                        }
                    }
                    _ => {}
                }
            }
            match data.by_id.get(id) {
                Some(&k) => {
                    if let Some(slot) = data.defs.get_mut(usize::from(k)) {
                        *slot = def;
                    }
                }
                None => {
                    data.by_id.insert(id.to_owned(), aoww_types::cast::to_u16(data.defs.len()));
                    data.defs.push(def);
                }
            }
        }
    }
    for src in modifiers {
        let (root, _) = pdx::parse(src);
        let constants = FixedModifiers::constants_from_block(&root);
        for item in &root.items {
            let (Some(id), Some(b)) = (item.key, item.value.as_block()) else { continue };
            data.static_modifiers.insert(id.to_owned(), numbers(b, &constants));
            data.static_native_modifiers.insert(id.to_owned(), FixedModifiers::native_from_block(b, &constants));
        }
    }
    data
}

#[cfg(test)]
#[path = "bop_unit_tests.rs"]
mod tests;
