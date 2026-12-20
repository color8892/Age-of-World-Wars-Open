//! Numeric modifier rows keyed by the engine's own key list. Engine rule:
//! docs/country.md#modifier-aggregation-rule.
use crate::pdx::{Op, Script};
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Script numbers are fixed-point with five decimal places (docs/scripting.md#script-numbers).
pub const SCALE: i64 = 100_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Descriptor {
    pub id: u32,
}
struct FixedRegistry {
    names: BTreeMap<&'static str, Descriptor>,
    #[cfg(test)]
    ids: u32,
}
/// The key list in name order: a key's ID is its position, so rows stored by ID are stored by name.
fn fixed() -> &'static FixedRegistry {
    static REGISTRY: OnceLock<FixedRegistry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        // ID 0 is the explicit no-modifier name, not a numeric row.
        let mut names = BTreeMap::from([("none", Descriptor { id: 0 })]);
        let mut ids = 1;
        for line in include_str!("modifier_keys.txt").lines().filter(|line| !line.starts_with('#') && !line.is_empty()) {
            let (name, descriptor) = match line.split_once('\t') {
                Some((name, target)) => {
                    // An alias to an unknown target is skipped; the count assertions below then fail loudly.
                    let Some(&descriptor) = names.get(target) else { continue };
                    (name, descriptor)
                }
                None => {
                    ids += 1;
                    (line, Descriptor { id: ids - 1 })
                }
            };
            assert!(names.insert(name, descriptor).is_none());
        }
        assert_eq!(names.len(), 667);
        assert_eq!(ids, 666);
        FixedRegistry {
            names,
            #[cfg(test)]
            ids,
        }
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lookup {
    Registered(Descriptor),
    /// Not a key of the numeric layer: the source keeps it out of its rows.
    Unregistered,
}

/// The numeric layer's keys: the engine's key list, complete by definition. A key outside it
/// (for example an ideology's generated `fascism_drift`) is not read through this layer.
#[derive(Clone, Copy, Debug, Default)]
pub struct Registry(());
impl Registry {
    pub fn lookup(&self, name: &str) -> Lookup {
        match fixed().names.get(name) {
            Some(descriptor) if descriptor.id != 0 => Lookup::Registered(*descriptor),
            _ => Lookup::Unregistered,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: u32,
    pub raw: i64,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rows {
    rows: Vec<Row>,
}
impl Rows {
    pub fn iter(&self) -> impl Iterator<Item = &Row> {
        self.rows.iter()
    }
    pub fn raw(&self, id: u32) -> Option<i64> {
        self.rows.binary_search_by_key(&id, |row| row.id).ok().and_then(|at| self.rows.get(at)).map(|row| row.raw)
    }
    pub fn set_source_raw(&mut self, id: u32, raw: i64) -> Result<(), String> {
        if id == 0 {
            return Err("descriptor zero is not numeric".into());
        }
        match self.rows.binary_search_by_key(&id, |row| row.id) {
            Ok(at) => {
                if let Some(row) = self.rows.get_mut(at) {
                    row.raw = raw;
                }
            }
            Err(at) => self.rows.insert(at, Row { id, raw }),
        }
        Ok(())
    }
    /// Adds `weight × value` per key (both script numbers), each product truncated toward zero
    /// before it is added, so the total does not depend on the order of the sources. Overflow
    /// returns an error with the already-applied prefix retained; callers must not expose that
    /// partial table as a successful aggregate.
    pub fn merge_scaled(&mut self, source: &Source, weight: i64) -> Result<(), String> {
        for row in &source.rows.rows {
            let at = match self.rows.binary_search_by_key(&row.id, |entry| entry.id) {
                Ok(at) => at,
                Err(at) => {
                    self.rows.insert(at, Row { id: row.id, raw: 0 });
                    at
                }
            };
            let amount = row.raw.checked_mul(weight).ok_or_else(|| format!("numeric product overflow: {}", row.id))? / SCALE;
            if let Some(entry) = self.rows.get_mut(at) {
                entry.raw = entry.raw.checked_add(amount).ok_or_else(|| format!("numeric sum overflow: {}", row.id))?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    NumericOnly,
    StaticRelation,
    Targeted,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Source {
    pub rows: Rows,
    pub ignored_names: Vec<String>,
}
impl Source {
    pub fn parse(
        script: &Script,
        constants: &std::collections::HashMap<String, String>,
        registry: &Registry,
        context: Context,
    ) -> Result<Self, String> {
        let mut out = Self::default();
        for item in &script.items {
            let key = item.key.as_deref().ok_or("unkeyed numeric modifier")?;
            if item.op != Op::Eq {
                return Err(format!("unsupported numeric modifier operator: {key}"));
            }
            if key == "custom_modifier_tooltip" {
                item.value.as_str().ok_or("invalid custom modifier tooltip")?;
                continue;
            }
            if context == Context::Targeted && matches!(key, "tag" | "key") {
                item.value.as_str().ok_or("invalid targeted modifier selector")?;
                continue;
            }
            if context == Context::StaticRelation && key == "valid_relation_trigger" {
                item.value.as_block().ok_or("invalid relation predicate")?;
                continue;
            }
            let descriptor = match registry.lookup(key) {
                Lookup::Registered(descriptor) => descriptor,
                Lookup::Unregistered => {
                    out.ignored_names.push(key.to_owned());
                    continue;
                }
            };
            let token = item.value.original_scalar().ok_or_else(|| format!("numeric modifier lacks original scalar: {key}"))?;
            let token = if token.starts_with('@') {
                constants.get(token).map(String::as_str).ok_or_else(|| format!("unresolved modifier constant: {key}/{token}"))?
            } else {
                token
            };
            let raw = super::ordinary_constant_raw(token).ok_or_else(|| format!("unsupported numeric modifier scalar: {key}/{token}"))?;
            out.rows.set_source_raw(descriptor.id, raw)?;
        }
        Ok(out)
    }
}

#[cfg(test)]
#[path = "modifiers_numeric_tests.rs"]
mod tests;
