//! Starting estimates keyed by country tag, read from data instead of written into the engine.
//!
//! The engine used to branch on the tags of the original game's major powers when it sized starting aircraft, fuel
//! and fleets. The figures now live in `start_tables_1936.txt` (embedded as the default) or in the
//! `common/start_tables/*.txt` of a content pack, which replaces the default as a whole. A tag without an entry, or an
//! entry without a field, falls back to the size-based rules of `initialization.rs`.

use std::collections::HashMap;
use std::path::Path;

use aoww_country::pools::ConscriptionLaw;
use aoww_script as pdx;

#[cfg(any(test, feature = "original-data", feature = "test-support"))]
const DEFAULT_TABLE: &str = include_str!("start_tables_1936.txt");

/// What the table says about one country; every field is optional.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TagStart {
    pub aircraft: Option<(i32, i32)>,
    pub fuel: Option<(i64, i64)>,
    pub fleet: Option<(i32, i32, i32)>,
    pub conscription: Option<ConscriptionLaw>,
    pub research_slots: Option<u8>,
    pub light_recon: bool,
    pub grandfather_radio: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StartTables {
    by_tag: HashMap<String, TagStart>,
    order: Vec<String>,
}

impl StartTables {
    /// The pack's `common/start_tables/*.txt` in file-name order, or the embedded default when it has none.
    pub fn load(game_dir: &Path) -> Result<Self, String> {
        Self::load_with_fallback(game_dir, true)
    }

    pub fn load_with_fallback(game_dir: &Path, legacy: bool) -> Result<Self, String> {
        let fallback = || if legacy { Self::parse_builtin() } else { Ok(Self::default()) };
        let dir = game_dir.join("common/start_tables");
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return fallback(),
            Err(error) => return Err(format!("{}: {error}", dir.display())),
        };
        let mut files = Vec::new();
        for entry in entries {
            let path = entry.map_err(|error| format!("{}: {error}", dir.display()))?.path();
            if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("txt")) {
                files.push(path);
            }
        }
        files.sort();
        if files.is_empty() {
            return fallback();
        }
        let mut tables = Self::default();
        for file in files {
            let text = pdx::read_text(&file).map_err(|error| format!("{}: {error}", file.display()))?;
            tables.read(&text).map_err(|error| format!("{}: {error}", file.display()))?;
        }
        Ok(tables)
    }

    fn read(&mut self, text: &str) -> Result<(), String> {
        let (root, warnings) = pdx::parse(text);
        if let Some(warning) = warnings.first() {
            return Err(format!("line {}: {}", warning.line, warning.msg));
        }
        let mut seen = std::collections::HashSet::new();
        for item in &root.items {
            let (Some(tag), Some(block)) = (item.key, item.value.as_block()) else {
                return Err("start table entries must be country blocks".into());
            };
            if tag.len() != 3 || !tag.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) || !seen.insert(tag) {
                return Err(format!("invalid or duplicate country tag {tag}"));
            }
            let start = TagStart::read(block).map_err(|error| format!("{tag}: {error}"))?;
            if self.by_tag.insert(tag.to_owned(), start).is_none() {
                self.order.push(tag.to_owned());
            }
        }
        Ok(())
    }

    /// The embedded default table.
    #[cfg(not(any(test, feature = "original-data", feature = "test-support")))]
    fn parse_builtin() -> Result<Self, String> {
        Ok(Self::default())
    }

    #[cfg(any(test, feature = "original-data", feature = "test-support"))]
    fn parse_builtin() -> Result<Self, String> {
        let mut tables = Self::default();
        tables.read(DEFAULT_TABLE)?;
        Ok(tables)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn builtin() -> Self {
        Self::parse_builtin().expect("embedded start table is valid")
    }

    pub fn get(&self, tag: &str) -> Option<&TagStart> {
        self.by_tag.get(tag)
    }

    /// Later files replace the row for an existing tag and retain its first position.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &TagStart)> {
        self.order.iter().filter_map(|tag| self.get(tag).map(|start| (tag.as_str(), start)))
    }
}

impl TagStart {
    fn read(block: &pdx::Block<'_>) -> Result<Self, String> {
        let known = [
            "fighters",
            "cas",
            "fuel_capacity",
            "fuel",
            "ships",
            "submarines",
            "convoys",
            "conscription",
            "research_slots",
            "light_recon",
            "grandfather_radio",
        ];
        let mut seen = std::collections::HashSet::new();
        for item in &block.items {
            let Some(key) = item.key else { return Err("expected a named field".into()) };
            if !known.contains(&key) || !seen.insert(key) {
                return Err(format!("unknown or duplicate field {key}"));
            }
        }
        let scalar = |key: &str| block.get(key).map(|value| value.as_str().ok_or_else(|| format!("{key} must be a scalar"))).transpose();
        let flag = |key: &str| match scalar(key)? {
            None | Some("no") => Ok(false),
            Some("yes") => Ok(true),
            Some(_) => Err(format!("{key} must be yes or no")),
        };
        let fuel = numbers::<i64, 2>(block, ["fuel_capacity", "fuel"])?;
        if fuel.is_some_and(|[capacity, amount]| amount > capacity) {
            return Err("fuel exceeds fuel_capacity".into());
        }
        let conscription = scalar("conscription")?
            .map(|id| ConscriptionLaw::from_id(id).ok_or_else(|| format!("unknown conscription law {id}")))
            .transpose()?;
        Ok(Self {
            aircraft: numbers::<i32, 2>(block, ["fighters", "cas"])?.map(|[fighters, cas]| (fighters, cas)),
            fuel: fuel.map(|[capacity, amount]| (capacity, amount)),
            fleet: numbers::<i32, 3>(block, ["ships", "submarines", "convoys"])?
                .map(|[ships, submarines, convoys]| (ships, submarines, convoys)),
            conscription,
            research_slots: numbers::<u8, 1>(block, ["research_slots"])?.map(|[slots]| slots),
            light_recon: flag("light_recon")?,
            grandfather_radio: flag("grandfather_radio")?,
        })
    }
}

fn numbers<T: Default + TryFrom<u64>, const N: usize>(block: &pdx::Block<'_>, keys: [&str; N]) -> Result<Option<[T; N]>, String> {
    if keys.iter().all(|key| block.get(key).is_none()) {
        return Ok(None);
    }
    let mut result = std::array::from_fn(|_| T::default());
    for (slot, key) in result.iter_mut().zip(keys) {
        *slot = block
            .get_str(key)
            .and_then(|value| value.parse::<u64>().ok())
            .and_then(|value| T::try_from(value).ok())
            .ok_or_else(|| format!("{key} must be present and contain a non-negative integer in range"))?;
    }
    Ok(Some(result))
}

#[cfg(test)]
#[path = "start_tables_unit_tests.rs"]
mod tests;
