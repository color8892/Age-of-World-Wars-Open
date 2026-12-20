//! Content pack manifest and structural validation.
//!
//! A pack is a directory in the loader's existing layout (`map/`, `history/`,
//! `common/`, `localisation/`) plus an optional `pack.txt` manifest. A
//! directory without a manifest is treated as an original-format data install.
use crate::pdx;
use std::path::{Path, PathBuf};

/// Where a pack's content comes from. Only `Own` packs may ship.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Own,
    Original,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub name: String,
    pub pack_format: u32,
    pub start_date: String,
    pub languages: Vec<String>,
    pub source: Source,
    /// False when the directory has no `pack.txt` and the values are implied.
    pub declared: bool,
}

pub const PACK_FORMAT: u32 = 1;

/// Paths the map loader cannot start without, relative to the pack root.
const REQUIRED_FILES: [&str; 3] = ["map/definition.csv", "map/provinces.bmp", "map/adjacencies.csv"];
/// Directories the start-date loaders read.
const REQUIRED_DIRS: [&str; 4] = ["history/states", "history/countries", "common/country_tags", "localisation"];

#[derive(Debug, PartialEq, Eq)]
pub struct Report {
    pub manifest: Manifest,
    pub files_parsed: usize,
    pub parse_warnings: usize,
    pub errors: Vec<String>,
}

impl Report {
    pub fn ok(&self) -> bool {
        self.errors.is_empty()
    }
}

fn valid_date(date: &str) -> bool {
    let parts: Vec<_> = date.split('.').map(str::parse::<u32>).collect();
    matches!(parts.as_slice(), [Ok(year), Ok(month @ 1..=12), Ok(day @ 1..=31)] if *year > 0 && *day > 0 && *month > 0)
}

pub fn parse_manifest(text: &str) -> Result<Manifest, String> {
    let (block, _) = pdx::parse(text);
    let text_of = |key: &str| block.get_str(key).map(str::to_owned).ok_or_else(|| format!("pack.txt: missing `{key}`"));
    let pack_format = block.get_i64("pack_format").ok_or("pack.txt: missing `pack_format`")?;
    if pack_format != i64::from(PACK_FORMAT) {
        return Err(format!("pack.txt: unsupported pack_format {pack_format} (this build reads {PACK_FORMAT})"));
    }
    let start_date = text_of("start_date")?;
    if !valid_date(&start_date) {
        return Err(format!("pack.txt: start_date `{start_date}` is not YYYY.M.D"));
    }
    let languages: Vec<String> = block
        .get_block("languages")
        .map(|list| list.values().filter_map(|value| value.as_str()).map(str::to_owned).collect())
        .unwrap_or_default();
    if languages.is_empty() {
        return Err("pack.txt: `languages` must list at least one language".into());
    }
    let source = match text_of("source")?.as_str() {
        "own" => Source::Own,
        "original" => Source::Original,
        other => return Err(format!("pack.txt: source `{other}` must be `own` or `original`")),
    };
    Ok(Manifest { name: text_of("name")?, pack_format: PACK_FORMAT, start_date, languages, source, declared: true })
}

pub fn load_manifest(root: &Path) -> Result<Manifest, String> {
    let path = root.join("pack.txt");
    // Only a missing declaration selects legacy data. A broken link,
    // directory or unreadable manifest must never opt into legacy repairs.
    if matches!(path.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
        return Ok(Manifest {
            name: root.file_name().map_or_else(|| "pack".into(), |name| name.to_string_lossy().into_owned()),
            pack_format: PACK_FORMAT,
            start_date: "1936.1.1".into(),
            languages: Vec::new(),
            source: Source::Original,
            declared: false,
        });
    }
    let text = pdx::read_text(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    parse_manifest(&text)
}

fn text_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            text_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "txt") {
            out.push(path);
        }
    }
}

/// Check the manifest, the required layout and that every script file parses.
/// Parser warnings are counted, not errors: the original install has many.
pub fn validate(root: &Path) -> Report {
    let mut errors = Vec::new();
    let manifest = match load_manifest(root) {
        Ok(manifest) => manifest,
        Err(error) => {
            errors.push(error);
            Manifest {
                name: String::new(),
                pack_format: 0,
                start_date: String::new(),
                languages: Vec::new(),
                source: Source::Own,
                declared: true,
            }
        }
    };
    for file in REQUIRED_FILES {
        if !root.join(file).is_file() {
            errors.push(format!("missing required file `{file}`"));
        }
    }
    for dir in REQUIRED_DIRS {
        let path = root.join(dir);
        if !path.is_dir() {
            errors.push(format!("missing required directory `{dir}`"));
        } else if std::fs::read_dir(&path).map_or(true, |mut entries| entries.next().is_none()) {
            errors.push(format!("required directory `{dir}` is empty"));
        }
    }
    for language in &manifest.languages {
        if !root.join("localisation").join(language).is_dir() {
            errors.push(format!("declared language `{language}` has no localisation/{language}/ directory"));
        }
    }
    let mut files = Vec::new();
    for dir in ["common", "history", "events"] {
        text_files(&root.join(dir), &mut files);
    }
    let (mut files_parsed, mut parse_warnings) = (0, 0);
    for path in files {
        match pdx::read_text(&path) {
            Ok(text) => {
                files_parsed += 1;
                parse_warnings += pdx::parse(&text).1.len();
            }
            Err(error) => errors.push(format!("{}: {error}", path.strip_prefix(root).unwrap_or(&path).display())),
        }
    }
    Report { manifest, files_parsed, parse_warnings, errors }
}

#[cfg(test)]
#[path = "pack_tests.rs"]
mod tests;
