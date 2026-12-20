//! Choosing the content pack the program mounts.
//!
//! A pack is selected either by path (`--game DIR`, `AOWW_DATA_DIR`) or by name (`--pack NAME`,
//! `AOWW_PACK`, the `pack` key of the settings file). A name is looked up in the pack directories
//! (see [`pack_roots`]); it never falls through to another pack, so a typo is an error and not a quiet
//! switch to a different data set. Every input the choice depends on is passed in, so the rules are
//! tested without touching the process environment.
//!
//! Precedence, highest first: a command-line flag (`--game` or `--pack`, not both), `AOWW_DATA_DIR`,
//! `AOWW_PACK`, the settings file, then the default chain of [`aoww_mount::directories::default_pack_dir`] (a
//! `content/own` pack beside the executable, else the original install used in development builds).
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use aoww_data::pack::{Manifest, Source, load_manifest};

pub const DATA_DIR_ENV: &str = "AOWW_DATA_DIR";
pub const PACK_ENV: &str = "AOWW_PACK";
/// Replaces the per-user pack directory (and every other lookup root) when set.
pub const PACKS_DIR_ENV: &str = "AOWW_PACKS_DIR";
const MAX_NAME_LEN: usize = 64;
/// Device names Windows reserves in any directory, with or without an extension.
const RESERVED: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2", "lpt3", "lpt4",
    "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// What the caller asked for explicitly.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    /// `--game DIR`.
    pub game: Option<PathBuf>,
    /// `--pack NAME`.
    pub pack: Option<String>,
    /// The settings file's `pack` key (read for `play` only).
    pub settings_pack: Option<String>,
}

/// The process facts the choice depends on.
#[derive(Clone, Debug, Default)]
pub struct Environment {
    pub data_dir: Option<OsString>,
    pub pack: Option<OsString>,
    pub packs_dir: Option<OsString>,
    pub local_app_data: Option<OsString>,
    pub exe: Option<PathBuf>,
}

impl Environment {
    pub fn current() -> Environment {
        Environment {
            data_dir: std::env::var_os(DATA_DIR_ENV),
            pack: std::env::var_os(PACK_ENV),
            packs_dir: std::env::var_os(PACKS_DIR_ENV),
            local_app_data: std::env::var_os("LOCALAPPDATA"),
            exe: std::env::current_exe().ok(),
        }
    }
}

/// Which rule picked the directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    GameFlag,
    DataDirEnv,
    PackFlag(String),
    PackEnv(String),
    Settings(String),
    /// A `content/own` pack beside the executable or in a parent directory.
    DefaultPack,
    /// The original install found next to the executable (development builds only).
    OriginalFallback,
}

impl Origin {
    pub fn describe(&self) -> String {
        match self {
            Origin::GameFlag => "--game".into(),
            Origin::DataDirEnv => DATA_DIR_ENV.into(),
            Origin::PackFlag(name) => format!("--pack {name}"),
            Origin::PackEnv(name) => format!("{PACK_ENV}={name}"),
            Origin::Settings(name) => format!("settings pack = {name}"),
            Origin::DefaultPack => "default content/own".into(),
            Origin::OriginalFallback => "development fallback game-data".into(),
        }
    }
}

/// The chosen directory, why, and any other directory that also holds a pack of the same name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub dir: PathBuf,
    pub origin: Origin,
    pub also_found: Vec<PathBuf>,
}

impl Selection {
    /// One line for the start of a run: the absolute directory and how it was chosen, plus the manifest.
    pub fn line(&self) -> String {
        let shown = self.dir.canonicalize().unwrap_or_else(|_| self.dir.clone());
        let shown = shown.display().to_string();
        let shown = shown.strip_prefix(r"\\?\").unwrap_or(&shown);
        let manifest = match load_manifest(&self.dir) {
            Ok(m) if m.declared => {
                format!("; manifest name={} source={}", m.name, if m.source == Source::Own { "own" } else { "original" })
            }
            Ok(_) => "; no manifest".into(),
            Err(error) => format!("; manifest unreadable: {error}"),
        };
        let shadowed = if self.also_found.is_empty() {
            String::new()
        } else {
            let others: Vec<String> = self.also_found.iter().map(|p| p.display().to_string()).collect();
            format!("; also found (not used): {}", others.join(", "))
        };
        format!("data pack: {shown} ({}{manifest}{shadowed})", self.origin.describe())
    }
}

/// A pack name is one path component: letters, digits, `_`, `-` and `.`, up to 64 characters, not
/// starting or ending with a dot and not a Windows device name.
pub fn validate_name(name: &str) -> Result<(), String> {
    let bad = |why: &str| Err(format!("invalid pack name {name:?}: {why} (use --game DIR for a directory path)"));
    if name.is_empty() {
        return bad("empty");
    }
    if name.len() > MAX_NAME_LEN {
        return bad("longer than 64 characters");
    }
    if let Some(c) = name.chars().find(|c| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))) {
        return bad(&format!("character {c:?} is not allowed"));
    }
    if name.starts_with('.') || name.ends_with('.') {
        return bad("must not start or end with a dot");
    }
    let stem = name.split('.').next().unwrap_or(name).to_ascii_lowercase();
    if RESERVED.contains(&stem.as_str()) {
        return bad("a reserved Windows device name");
    }
    Ok(())
}

/// The per-user pack directory: `AOWW_PACKS_DIR`, else `%LOCALAPPDATA%\AgeOfWorldWars\packs`.
pub fn packs_dir(env: &Environment) -> Option<PathBuf> {
    match env.packs_dir.as_deref().filter(|p| !p.is_empty()) {
        Some(dir) => Some(dir.into()),
        None => env.local_app_data.as_deref().filter(|p| !p.is_empty()).map(|base| Path::new(base).join("AgeOfWorldWars").join("packs")),
    }
}

/// Candidate directories for `name`, best first. With `AOWW_PACKS_DIR` set that directory is the only
/// root; otherwise `content/<name>` beside the executable and in each parent (nearest first), then the
/// per-user pack directory.
pub fn pack_roots(name: &str, env: &Environment) -> Vec<PathBuf> {
    if env.packs_dir.as_deref().is_some_and(|p| !p.is_empty()) {
        return packs_dir(env).map(|dir| dir.join(name)).into_iter().collect();
    }
    let mut roots: Vec<PathBuf> =
        env.exe.iter().flat_map(|exe| exe.ancestors().skip(1)).map(|parent| parent.join("content").join(name)).collect();
    if let Some(dir) = packs_dir(env) {
        roots.push(dir.join(name));
    }
    roots
}

fn find_named(name: &str, env: &Environment) -> Result<(PathBuf, Vec<PathBuf>), String> {
    validate_name(name)?;
    let roots = pack_roots(name, env);
    let mut found: Vec<PathBuf> = roots.iter().filter(|dir| dir.join("pack.txt").is_file()).cloned().collect();
    if found.is_empty() {
        let searched: Vec<String> = roots.iter().map(|p| format!("  {}", p.display())).collect();
        let searched = if searched.is_empty() { "  (no lookup root: LOCALAPPDATA is unset)".to_owned() } else { searched.join("\n") };
        return Err(format!("pack {name:?} not found; looked for a directory with a pack.txt in:\n{searched}"));
    }
    let chosen = found.remove(0);
    let manifest = load_manifest(&chosen).map_err(|error| format!("pack {name:?} at {}: {error}", chosen.display()))?;
    if manifest.source != Source::Own {
        return Err(format!(
            "pack {name:?} at {} declares source = original; only own packs are selected by name (use --game DIR)",
            chosen.display()
        ));
    }
    Ok((chosen, found))
}

fn non_empty<'a>(value: &'a Option<OsString>, what: &str) -> Result<Option<&'a OsStr>, String> {
    match value {
        None => Ok(None),
        Some(v) if v.is_empty() => Err(format!("{what} is set but empty")),
        Some(v) => Ok(Some(v)),
    }
}

fn from_name(name: &str, origin: impl FnOnce(String) -> Origin, env: &Environment) -> Result<Selection, String> {
    let (dir, also_found) = find_named(name, env)?;
    Ok(Selection { dir, origin: origin(name.to_owned()), also_found })
}

/// Apply the precedence rules. `original_fallback` supplies the development install when no pack is found
/// beside the executable.
pub fn select_with(request: &Request, env: &Environment, original_fallback: &dyn Fn() -> PathBuf) -> Result<Selection, String> {
    if request.game.is_some() && request.pack.is_some() {
        return Err("--game and --pack both choose the data; give one".into());
    }
    if let Some(dir) = &request.game {
        return Ok(Selection { dir: dir.clone(), origin: Origin::GameFlag, also_found: Vec::new() });
    }
    if let Some(name) = &request.pack {
        return from_name(name, Origin::PackFlag, env);
    }
    if let Some(dir) = non_empty(&env.data_dir, DATA_DIR_ENV)? {
        return Ok(Selection { dir: dir.into(), origin: Origin::DataDirEnv, also_found: Vec::new() });
    }
    if let Some(name) = non_empty(&env.pack, PACK_ENV)? {
        let name = name.to_str().ok_or_else(|| format!("{PACK_ENV} is not valid text"))?;
        return from_name(name, Origin::PackEnv, env);
    }
    if let Some(name) = &request.settings_pack {
        return from_name(name, Origin::Settings, env);
    }
    match aoww_mount::directories::resolve_pack_dir(None, env.exe.as_deref()) {
        Some(dir) => Ok(Selection { dir, origin: Origin::DefaultPack, also_found: Vec::new() }),
        None if !aoww_mount::ORIGINAL_DATA_ENABLED => Err("No own content pack found. Use --pack or --game.".into()),
        None => Ok(Selection { dir: original_fallback(), origin: Origin::OriginalFallback, also_found: Vec::new() }),
    }
}

/// [`select_with`] on the real environment and the real development fallback.
pub fn select(request: &Request) -> Result<Selection, String> {
    select_with(request, &Environment::current(), &aoww_mount::directories::default_game_dir)
}

/// A pack found by [`list_packs`].
#[derive(Clone, Debug)]
pub struct Listing {
    pub name: String,
    pub dir: PathBuf,
    pub manifest: Result<Manifest, String>,
    /// An earlier directory holds a pack of the same name, so a lookup does not reach this one.
    pub shadowed: bool,
}

fn pack_dirs_in(root: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut dirs = Vec::new();
    for entry in std::fs::read_dir(root)?.flatten() {
        // Match find_named, including symlinks and junctions. A broken
        // sibling must not hide the remaining manifests in this root.
        let path = entry.path();
        if path.join("pack.txt").is_file() {
            dirs.push(path);
        }
    }
    dirs.sort();
    Ok(dirs)
}

/// Every pack the name lookup can see, in lookup order.
pub fn list_packs(env: &Environment) -> Vec<Listing> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if env.packs_dir.as_deref().is_some_and(|p| !p.is_empty()) {
        roots.extend(packs_dir(env));
    } else {
        roots.extend(env.exe.iter().flat_map(|exe| exe.ancestors().skip(1)).map(|parent| parent.join("content")));
        roots.extend(packs_dir(env));
    }
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for root in roots {
        let dirs = match pack_dirs_in(&root) {
            Ok(dirs) => dirs,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => {
                out.push(Listing { name: root.display().to_string(), dir: root, manifest: Err(e.to_string()), shadowed: false });
                continue;
            }
        };
        for dir in dirs {
            let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let shadowed = seen.iter().any(|prior| prior.eq_ignore_ascii_case(&name));
            if !shadowed {
                seen.push(name.clone());
            }
            out.push(Listing { name, manifest: load_manifest(&dir), dir, shadowed });
        }
    }
    out
}

#[cfg(test)]
#[path = "pack_select_tests.rs"]
mod tests;
