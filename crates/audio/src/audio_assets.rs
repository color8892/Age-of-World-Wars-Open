//! Read-only audio catalog and selected-source resolver. Media is never extracted.
use aoww_script::{self as pdx, Block};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

const MAX_BYTES: u64 = 64 * 1024 * 1024;
#[derive(Clone, Debug)]
pub struct Asset {
    pub path: String,
    pub gain: f32,
}
#[derive(Clone, Debug)]
pub struct Effect {
    pub sounds: Vec<String>,
    pub gain: f32,
}
#[derive(Clone, Debug, Default)]
pub struct Rule {
    pub factor: f32,
    pub war: Option<bool>,
    pub government: Option<String>,
}
#[derive(Clone, Debug)]
pub struct Song {
    pub id: String,
    pub station: String,
    pub rules: Vec<Rule>,
    pub automatic: bool,
}
#[derive(Clone, Debug, Default)]
pub struct Catalog {
    pub music: BTreeMap<String, Asset>,
    pub sounds: BTreeMap<String, Asset>,
    pub effects: BTreeMap<String, Effect>,
    pub songs: Vec<Song>,
    pub diagnostics: Vec<String>,
}

fn scalar(block: &Block<'_>, key: &str) -> String {
    block.get_str(key).unwrap_or_default().to_owned()
}
fn gain(block: &Block<'_>) -> f32 {
    aoww_types::cast::f64_to_f32(block.get_f64("volume").filter(|v| v.is_finite() && (0.0..=4.0).contains(v)).unwrap_or(1.0))
}
pub fn safe_relative(name: &str) -> Result<String, String> {
    let name = name.replace('\\', "/");
    if name.is_empty()
        || name.contains(':')
        || Path::new(&name).components().any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err(format!("unsafe audio resource path: {name}"));
    }
    Ok(name.trim_start_matches("./").to_owned())
}
impl Catalog {
    pub fn parse(&mut self, relative: &str, text: &str) {
        let (root, warnings) = pdx::parse(text);
        if !warnings.is_empty() {
            self.diagnostics.push(format!("malformed audio definition {relative}: {warnings:?}"));
            return;
        }
        let parent = Path::new(relative).parent().unwrap_or(Path::new(""));
        let station = root.get_str("music_station").unwrap_or("base_music");
        for item in &root.items {
            let Some(block) = item.value.as_block() else { continue };
            match item.key {
                Some("music") if block.get_str("name").is_some() => {
                    let file = scalar(block, "file");
                    match safe_relative(&parent.join(file).to_string_lossy()) {
                        Ok(path) => {
                            self.music.insert(scalar(block, "name"), Asset { path, gain: gain(block) });
                        }
                        Err(e) => self.diagnostics.push(e),
                    }
                }
                Some("sound") if block.get_str("file").is_some() => {
                    // sound assets conventionally use paths relative to sound/,
                    // even when the definition is in sound/gui/.
                    match safe_relative(&format!("sound/{}", scalar(block, "file"))) {
                        Ok(path) => {
                            self.sounds.insert(scalar(block, "name"), Asset { path, gain: gain(block) });
                        }
                        Err(e) => self.diagnostics.push(e),
                    }
                }
                Some("soundeffect") => {
                    let sounds = block
                        .get_block("sounds")
                        .map(|s| s.get_all("sound").filter_map(|v| v.as_str().map(str::to_owned)).collect())
                        .unwrap_or_default();
                    self.effects.insert(scalar(block, "name"), Effect { sounds, gain: gain(block) });
                }
                Some("music") if block.get_str("song").is_some() => {
                    let mut rules = Vec::new();
                    let mut supported = true;
                    if let Some(chance) = block.get_block("chance") {
                        if chance.items.iter().any(|item| item.key != Some("modifier")) {
                            supported = false;
                        }
                        for value in chance.get_all("modifier") {
                            let Some(m) = value.as_block() else {
                                supported = false;
                                continue;
                            };
                            if m.items.iter().any(|i| !matches!(i.key, Some("factor" | "has_war" | "has_government"))) {
                                supported = false;
                            }
                            let factor = m.get_f64("factor").unwrap_or(1.0);
                            if !factor.is_finite() || factor < 0.0 {
                                supported = false;
                            }
                            if m.get_str("has_war").is_some_and(|v| v != "yes" && v != "no") {
                                supported = false;
                            }
                            rules.push(Rule {
                                factor: aoww_types::cast::f64_to_f32(factor.clamp(0.0, 1000.0)),
                                war: m.get_str("has_war").map(|s| s == "yes"),
                                government: m.get_str("has_government").map(str::to_owned),
                            });
                        }
                    }
                    self.songs.push(Song { id: scalar(block, "song"), station: station.to_owned(), rules, automatic: supported });
                    if !supported {
                        self.diagnostics
                            .push(format!("unsupported automatic playlist condition (manual playback only): {}", scalar(block, "song")));
                    }
                }
                _ => {}
            }
        }
    }
    pub fn load(root: &Path, explicit: Option<&Path>) -> Result<Self, String> {
        let resolver = Resolver::selected(root, explicit)?;
        Self::from_resolver(&resolver)
    }
    #[cfg(test)]
    pub(super) fn test_from_resolver(resolver: &Resolver) -> Result<Self, String> {
        Self::from_resolver(resolver)
    }
    fn from_resolver(resolver: &Resolver) -> Result<Self, String> {
        let mut catalog = Self::default();
        for (relative, bytes) in resolver.definitions()? {
            let text = String::from_utf8_lossy(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes));
            catalog.parse(&relative, &text);
        }
        // Defined music without playlist records remains manually playable.
        let listed: BTreeSet<_> = catalog.songs.iter().map(|s| s.id.clone()).collect();
        for id in catalog.music.keys().filter(|id| !listed.contains(*id)) {
            catalog.songs.push(Song { id: id.clone(), station: "unassigned".into(), rules: Vec::new(), automatic: false });
        }
        Ok(catalog)
    }
}
fn collect(root: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    if !root.exists() {
        return Ok(());
    }
    for entry in std::fs::read_dir(root).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            collect(&entry.path(), files)?;
        } else if kind.is_file() {
            files.push(entry.path());
        }
    }
    Ok(())
}

/// Where audio files are read from: the content pack root when the pack is
/// our own, plus an optional explicit audio root. An original-format game
/// directory never contributes audio, and nothing outside these roots is read.
#[derive(Clone, Debug)]
pub struct Resolver {
    roots: Vec<PathBuf>,
    pub description: String,
}
impl Resolver {
    pub fn selected(game: &Path, explicit: Option<&Path>) -> Result<Self, String> {
        if let Some(root) = explicit
            && !root.is_dir()
        {
            return Err(format!("audio_root is not a directory: {}", root.display()));
        }
        let mut roots = Vec::new();
        if aoww_data::pack::load_manifest(game)?.source == aoww_data::pack::Source::Own {
            roots.push(game.to_owned());
        }
        roots.extend(explicit.map(Path::to_owned));
        let description = if roots.is_empty() {
            "No audio sources: the game directory is not an own content pack and no audio_root is set".to_owned()
        } else {
            format!("Read-only audio roots (low to high priority): {roots:?}")
        };
        Ok(Self { roots, description })
    }
    fn definition_bytes(path: &Path, root: &Path) -> Result<Vec<u8>, String> {
        let canonical = path.canonicalize().map_err(|e| e.to_string())?;
        if !canonical.starts_with(root.canonicalize().map_err(|e| e.to_string())?) {
            return Err("audio definition escapes selected root".into());
        }
        let mut bytes = Vec::new();
        std::fs::File::open(canonical)
            .map_err(|e| e.to_string())?
            .take(4 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        Ok(bytes)
    }
    // Enumerate the same low-to-high roots used by media lookup. Sorting each
    // root gives deterministic overrides for duplicate definitions.
    fn definitions(&self) -> Result<Vec<(String, Vec<u8>)>, String> {
        let mut out = Vec::new();
        for root in &self.roots {
            let mut files = Vec::new();
            for folder in ["music", "sound"] {
                collect(&root.join(folder), &mut files)?;
            }
            files.sort();
            for path in files {
                if !path.extension().is_some_and(|x| x == "asset" || x == "txt") {
                    continue;
                }
                let relative = path.strip_prefix(root).map_err(|e| e.to_string())?.to_string_lossy().replace('\\', "/");
                let bytes = Self::definition_bytes(&path, root)?;
                if bytes.len() > 4 * 1024 * 1024 {
                    return Err(format!("oversized audio definition {relative}"));
                }
                out.push((relative, bytes));
            }
        }
        // An overriding file replaces the entire lower-priority file, including
        // removed records. Parse final files once in deterministic, case-folded order.
        let mut effective: BTreeMap<String, (String, Vec<u8>)> = BTreeMap::new();
        for (relative, bytes) in out {
            match effective.get_mut(&relative.to_ascii_lowercase()) {
                Some((_, value)) => *value = bytes,
                None => {
                    effective.insert(relative.to_ascii_lowercase(), (relative, bytes));
                }
            }
        }
        Ok(effective.into_values().collect())
    }
    pub fn read(&self, name: &str) -> Result<Vec<u8>, String> {
        let name = safe_relative(name)?;
        for root in self.roots.iter().rev() {
            let path = root.join(&name);
            if !path.is_file() {
                continue;
            }
            let canonical = path.canonicalize().map_err(|e| e.to_string())?;
            if !canonical.starts_with(root.canonicalize().map_err(|e| e.to_string())?) {
                return Err("audio symlink escapes its selected root".into());
            }
            let mut file = std::fs::File::open(&canonical).map_err(|e| e.to_string())?;
            if file.metadata().map_err(|e| e.to_string())?.len() > MAX_BYTES {
                return Err(format!("audio file too large: {name}"));
            }
            let mut bytes = Vec::new();
            file.by_ref().take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
            if bytes.len() as u64 > MAX_BYTES {
                return Err(format!("audio file grew beyond limit: {name}"));
            }
            return Ok(bytes);
        }
        Err(format!("Missing audio media: {name}. {}", self.description))
    }
    #[cfg(test)]
    pub fn test_root(root: PathBuf) -> Self {
        Self { description: format!("Synthetic test root {}", root.display()), roots: vec![root] }
    }
}

#[cfg(test)]
#[path = "audio_assets_unit_tests.rs"]
mod tests;
