//! Data mounting: the base data tree becomes an isolated, content-addressed copy for the loaders.
//! DLC content is part of the base data (merged by `scripts/merge_dlc_into_base.py`); the names in
//! `builtin_dlc.txt` keep `has_dlc` script gates true. There are no separate DLC packs, archives,
//! external DLC directories or per-DLC selection.
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[path = "data_mount_fingerprint.rs"]
pub mod fingerprint;
// Mounting an original install (cache copy, native fingerprint) is compiled only with the
// `original-data` feature (or `real-data-tests`); other builds read own content packs only.
#[cfg(any(feature = "original-data", feature = "real-data-tests"))]
#[path = "data_mount_cache.rs"]
mod cache;
#[cfg(any(feature = "original-data", feature = "real-data-tests"))]
#[path = "data_mount_incremental.rs"]
mod incremental;
#[path = "data_mount_own.rs"]
mod own;

pub fn is_own_pack(game: &Path) -> Result<bool, String> {
    own::declared_own(game)
}
#[cfg(any(feature = "original-data", feature = "real-data-tests"))]
pub use cache::PreparedSources;
pub use fingerprint::{Compatibility, DataFingerprint, PackFingerprint};

/// A data tree ready for the loaders: the root they read, where it came from, and what identifies it.
#[derive(Clone, Debug)]
pub struct MountedData {
    pub root: PathBuf,
    pub source_root: PathBuf,
    pub fingerprint: DataFingerprint,
    pub enabled: HashSet<String>,
}

impl MountedData {
    /// The same tree with one built-in DLC name no longer qualifying `has_dlc`. Content merged into
    /// the base stays; only the script gates and the fingerprint's qualification change. For tests
    /// of the non-DLC branches of real data.
    #[cfg(any(test, feature = "real-data-tests", feature = "test-support"))]
    pub fn without_qualification(&self, name: &str) -> Result<Self, String> {
        let mut data = self.clone();
        if !data.enabled.remove(name) {
            return Err(format!("{name:?} is not an enabled built-in DLC"));
        }
        let pack = data.fingerprint.packs.iter_mut().find(|p| p.name == name).ok_or("fingerprint has no such DLC")?;
        pack.enabled = false;
        pack.content_digest.clear();
        data.fingerprint.enabled_dlcs.retain(|n| n != name);
        data.fingerprint.configuration_digest = fingerprint::configuration_digest(&data.fingerprint.enabled_dlcs);
        data.fingerprint.validate()?;
        Ok(data)
    }
}

static MOUNTS: OnceLock<std::sync::Mutex<std::collections::HashMap<PathBuf, std::sync::Arc<MountedData>>>> = OnceLock::new();
static BUILD: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Clone, Debug)]
pub struct MountProgress {
    pub stage: &'static str,
    pub completed: u64,
    pub total: u64,
}
#[derive(Clone, Default)]
pub struct MountOptions {
    pub verify_data: bool,
    pub progress: Option<std::sync::Arc<dyn Fn(MountProgress) + Send + Sync>>,
    pub cancelled: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}
static OPTIONS: OnceLock<MountOptions> = OnceLock::new();
static MOUNT_VERIFY: OnceLock<bool> = OnceLock::new();
fn requested_verify() -> bool {
    OPTIONS.get().is_some_and(|o| o.verify_data) || std::env::var("AOWW_VERIFY_DATA").as_deref() == Ok("1")
}
fn check_verify_policy() -> Result<(), String> {
    if MOUNT_VERIFY.get().is_some_and(|verified| !*verified && requested_verify()) {
        return Err("full verification must be configured before the first mount in this process".into());
    }
    Ok(())
}
/// Must be configured before the first mount. Full verification cannot be
/// silently requested after a process already reused a fast-mode mount.
pub fn configure_mount(options: MountOptions) -> Result<(), String> {
    let _guard = BUILD.lock().map_err(|_| "data mount lock poisoned")?;
    if MOUNTS.get().is_some_and(|m| m.lock().is_ok_and(|m| !m.is_empty())) {
        return Err("configure mount before first data load".into());
    }
    OPTIONS.set(options).map_err(|_| "data mount options already configured".into())
}
pub(super) fn check_cancel() -> Result<(), String> {
    if OPTIONS.get().and_then(|o| o.cancelled.as_ref()).is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire)) {
        Err("data mount cancelled".into())
    } else {
        Ok(())
    }
}
#[cfg(any(feature = "original-data", feature = "real-data-tests"))]
pub(super) fn report_progress(stage: &'static str, completed: u64, total: u64) {
    if let Some(callback) = OPTIONS.get().and_then(|options| options.progress.as_ref()) {
        callback(MountProgress { stage, completed, total });
    }
}
/// Where mounted data trees are cached: `AOWW_CACHE_DIR`, else `%LOCALAPPDATA%\AgeOfWorldWars\cache\dlc`.
pub fn cache_directory() -> Result<PathBuf, String> {
    cache_directory_from(std::env::var_os("AOWW_CACHE_DIR"), std::env::var_os("LOCALAPPDATA"))
}

fn cache_directory_from(override_dir: Option<std::ffi::OsString>, local_app_data: Option<std::ffi::OsString>) -> Result<PathBuf, String> {
    if let Some(path) = override_dir {
        if path.is_empty() {
            return Err("AOWW_CACHE_DIR is empty".into());
        }
        return Ok(path.into());
    }
    let base = local_app_data.filter(|p| !p.is_empty()).ok_or("LOCALAPPDATA is unavailable; set AOWW_CACHE_DIR")?;
    Ok(PathBuf::from(base).join("AgeOfWorldWars").join("cache").join("dlc"))
}

#[cfg(test)]
#[path = "data_mount_cache_directory_tests.rs"]
mod cache_directory_tests;

fn mounted(path: &Path) -> Option<std::sync::Arc<MountedData>> {
    let path = path.canonicalize().ok()?;
    MOUNTS.get()?.lock().ok()?.get(&path).cloned()
}

/// Prepare once per process. All returned files are copies; the original install is never exposed
/// through the returned resource tree.
pub fn mount(game: &Path) -> Result<std::sync::Arc<MountedData>, String> {
    check_cancel()?;
    check_verify_policy()?;
    if let Some(data) = mounted(game) {
        return Ok(data);
    }
    let _guard = loop {
        check_cancel()?;
        match BUILD.try_lock() {
            Ok(guard) => break guard,
            Err(std::sync::TryLockError::WouldBlock) => std::thread::sleep(std::time::Duration::from_millis(50)),
            Err(std::sync::TryLockError::Poisoned(_)) => return Err("data mount lock poisoned".into()),
        }
    };
    check_cancel()?;
    check_verify_policy()?;
    if let Some(data) = mounted(game) {
        return Ok(data);
    }
    if let Some(data) = own::mount_own(game)? {
        let data = std::sync::Arc::new(data);
        let mut registry = MOUNTS.get_or_init(Default::default).lock().map_err(|_| "data mount registry lock poisoned")?;
        registry.insert(data.root.clone(), data.clone());
        return Ok(data);
    }
    mount_original(game)
}

#[cfg(not(any(feature = "original-data", feature = "real-data-tests")))]
fn mount_original(game: &Path) -> Result<std::sync::Arc<MountedData>, String> {
    Err(format!(
        "{} is not a content pack (needs pack.txt with source = own); this build does not read original game data \
         (build with the `original-data` feature for development)",
        game.display()
    ))
}

#[cfg(any(feature = "original-data", feature = "real-data-tests"))]
/// Called with the process-wide `BUILD` lock held by `mount`.
fn mount_original(game: &Path) -> Result<std::sync::Arc<MountedData>, String> {
    let cache = cache_directory()?;
    let mut options = OPTIONS.get().cloned().unwrap_or_default();
    options.verify_data = MOUNT_VERIFY.get().copied().unwrap_or_else(requested_verify);
    if let Some(progress) = &options.progress {
        progress(MountProgress { stage: "mount", completed: 0, total: 1 });
    }
    let data = std::sync::Arc::new(cache::mount_with_mode(game, &cache, options.verify_data)?);
    if let Some(progress) = &options.progress {
        progress(MountProgress { stage: "mount", completed: 1, total: 1 });
    }
    MOUNT_VERIFY.get_or_init(|| options.verify_data);
    let mut registry = MOUNTS.get_or_init(Default::default).lock().map_err(|_| "data mount registry lock poisoned")?;
    registry.insert(data.source_root.clone(), data.clone());
    registry.insert(data.root.clone(), data.clone());
    Ok(data)
}

pub fn source_root(game: &Path) -> PathBuf {
    mounted(game).map_or_else(|| game.to_owned(), |data| data.source_root.clone())
}

/// A DLC name merged into the base data: it has no content of its own, only a `has_dlc` qualification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pack {
    pub name: String,
    /// The list that names it (`builtin_dlc.txt`).
    pub descriptor: PathBuf,
}

/// DLCs whose files were merged into the base data (`builtin_dlc.txt`, one name per line, `#`
/// starts a comment). Their names keep `has_dlc` true. Sorted by name, duplicates removed.
#[cfg(any(feature = "original-data", feature = "real-data-tests"))]
pub fn inventory(game: &Path) -> Result<Vec<Pack>, String> {
    let source = source_root(game);
    if own::declared_own(&source)? {
        return Ok(Vec::new());
    }
    for legacy in ["dlc", "integrated_dlc"] {
        if source.join(legacy).is_dir() {
            return Err(format!(
                "{} has a {legacy}/ folder; DLC folders are no longer mounted, merge them into the base data with \
                 scripts/merge_dlc_into_base.py",
                source.display()
            ));
        }
    }
    let path = source.join("builtin_dlc.txt");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let names: std::collections::BTreeSet<&str> =
        text.lines().map(|line| line.split('#').next().unwrap_or("").trim()).filter(|name| !name.is_empty()).collect();
    Ok(names.into_iter().map(|name| Pack { name: name.to_owned(), descriptor: path.clone() }).collect())
}

#[cfg(not(any(feature = "original-data", feature = "real-data-tests")))]
pub fn inventory(game: &Path) -> Result<Vec<Pack>, String> {
    if own::declared_own(game)? {
        return Ok(Vec::new());
    }
    Err(UNAVAILABLE.into())
}

pub fn names(game: &Path) -> Result<HashSet<String>, String> {
    if let Some(data) = mounted(game) {
        return Ok(data.enabled.clone());
    }
    original_names(game)
}

#[cfg(any(feature = "original-data", feature = "real-data-tests"))]
fn original_names(game: &Path) -> Result<HashSet<String>, String> {
    Ok(inventory(game)?.into_iter().map(|p| p.name).collect())
}

#[cfg(not(any(feature = "original-data", feature = "real-data-tests")))]
fn original_names(game: &Path) -> Result<HashSet<String>, String> {
    if own::declared_own(game)? {
        return Ok(HashSet::new());
    }
    Err(UNAVAILABLE.into())
}

#[cfg(not(any(feature = "original-data", feature = "real-data-tests")))]
const UNAVAILABLE: &str = "this build does not read original game data (build with the `original-data` feature for development)";
