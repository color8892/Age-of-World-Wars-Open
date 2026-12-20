//! The read-only base data becomes an isolated, content-addressed resource tree for existing readers.
use super::incremental::{Index, RawRecord, Stamp, resource_key};
use super::{DataFingerprint, MountedData, Pack, PackFingerprint, fingerprint::Sha256};
use rayon::prelude::*;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Clone)]
struct Resource {
    name: String,
    path: PathBuf,
    size: u64,
    digest: String,
}

type ResourceHasher = fn(&mut [Resource]) -> Result<String, String>;

/// A shared read-only source index, not an unchecked cache of source contents.
/// Reuse verifies the complete base bytes, topology and DLC name list before writing a tree.
pub struct PreparedSources {
    source_root: PathBuf,
    base: Vec<Resource>,
    packs: Vec<Pack>,
    descriptors: Vec<String>,
}

impl PreparedSources {
    pub fn prepare(game: &Path) -> Result<Self, String> {
        Self::prepare_with_hasher(game, hash_resources)
    }
    fn prepare_with_hasher(game: &Path, hasher: ResourceHasher) -> Result<Self, String> {
        let source_root = game.canonicalize().map_err(|e| error(game, e))?;
        let packs = super::inventory(&source_root)?;
        let descriptors = packs.iter().map(|p| descriptor_digest(&p.descriptor)).collect::<Result<Vec<_>, _>>()?;
        let mut base = {
            let mut profile = DataProfile::new("base_collect");
            let files = collect_loose(&source_root, true)?;
            profile.resources(&files);
            files
        };
        {
            let mut profile = DataProfile::new("base_hash");
            profile.resources(&base);
            hasher(&mut base)?;
        }
        Ok(Self { source_root, base, packs, descriptors })
    }
    fn verify(&self, hasher: ResourceHasher) -> Result<(), String> {
        let packs = super::inventory(&self.source_root)?;
        if packs != self.packs {
            return Err("prepared DLC name list changed; prepare sources again".into());
        }
        for (pack, digest) in packs.iter().zip(&self.descriptors) {
            if descriptor_digest(&pack.descriptor)? != *digest {
                return Err("prepared DLC name list changed; prepare sources again".into());
            }
        }
        let mut current = collect_loose(&self.source_root, true)?;
        if current.len() != self.base.len() || current.iter().zip(&self.base).any(|(a, b)| a.name != b.name || a.size != b.size) {
            return Err("prepared base topology changed; prepare sources again".into());
        }
        // Size/mtime alone cannot detect same-length edits, including restored timestamps.
        hasher(&mut current)?;
        if current.iter().zip(&self.base).any(|(a, b)| a.digest != b.digest) {
            return Err("prepared base content changed; prepare sources again".into());
        }
        Ok(())
    }
    pub fn mount(&self, cache: &Path) -> Result<MountedData, String> {
        self.mount_with_hasher(cache, hash_resources, true)
    }
}

fn read_cancellable(path: &Path) -> Result<Vec<u8>, String> {
    let mut file = std::fs::File::open(path).map_err(|e| error(path, e))?;
    let mut result = Vec::new();
    let mut buffer = [0u8; 65536];
    loop {
        super::check_cancel()?;
        let n = file.read(&mut buffer).map_err(|e| error(path, e))?;
        if n == 0 {
            break;
        }
        result.extend_from_slice(&buffer[..n]);
    }
    Ok(result)
}
fn descriptor_bytes(path: &Path) -> Result<Vec<u8>, String> {
    INDEX.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(context) = slot.as_mut() else {
            return read_cancellable(path);
        };
        let before = Stamp::read(path)?;
        let key = resource_key(path)?;
        if !context.verify
            && let Some(row) = context.index.descriptors.get(&key)
            && row.stamp == before
        {
            return Ok(row.bytes.clone());
        }
        context.reads.descriptors += 1;
        let bytes = read_cancellable(path)?;
        if Stamp::read(path)? != before || bytes.len() as u64 != before.size {
            return Err(error(path, "descriptor changed while reading"));
        }
        context.index.descriptors.insert(key, RawRecord { stamp: before, bytes: bytes.clone() });
        Ok(bytes)
    })
}
fn descriptor_digest(path: &Path) -> Result<String, String> {
    let mut hash = Sha256::new();
    hash.update(&descriptor_bytes(path)?);
    Ok(hash.hex())
}

thread_local! { static PROFILE_STAGE: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) }; }
struct DataProfile {
    stage: &'static str,
    previous_stage: Option<&'static str>,
    announced: bool,
    started: Option<Instant>,
    count: Option<usize>,
    bytes: Option<u64>,
}
impl DataProfile {
    fn new(stage: &'static str) -> Self {
        let previous_stage = PROFILE_STAGE.with(|current| current.get());
        let announced = previous_stage != Some("materialize");
        if announced {
            PROFILE_STAGE.with(|current| current.set(Some(stage)));
            super::report_progress(stage, 0, 0);
        }
        Self {
            stage,
            previous_stage,
            announced,
            started: (std::env::var("AOWW_MOUNT_PROFILE").as_deref() == Ok("1")).then(Instant::now),
            count: None,
            bytes: None,
        }
    }
    fn resources<'r>(&mut self, files: impl IntoIterator<Item = &'r Resource>) {
        let mut count = 0usize;
        let mut bytes = 0u64;
        for file in files {
            count += 1;
            bytes = bytes.saturating_add(file.size);
        }
        self.count = Some(count);
        self.bytes = Some(bytes);
    }
}
impl Drop for DataProfile {
    fn drop(&mut self) {
        let count = self.count.unwrap_or(0) as u64;
        if self.announced {
            super::report_progress(self.stage, count, count);
        }
        PROFILE_STAGE.with(|current| current.set(self.previous_stage));
        if let Some(started) = self.started {
            eprintln!(
                "AOWW_MOUNT_PROFILE {}",
                serde_json::json!({
                    "stage":self.stage,"count":self.count,"bytes":self.bytes,
                    "elapsed_ms":started.elapsed().as_secs_f64()*1000.0,
                })
            );
        }
    }
}

fn error(path: &Path, message: impl std::fmt::Display) -> String {
    format!("data resource {}: {message}", path.display())
}

fn safe_name(name: &str) -> Result<String, String> {
    let name = name.replace('\\', "/");
    if name.is_empty() || name.starts_with('/') || name.contains(':') || name.contains('\0') {
        return Err(format!("unsafe data resource path {name:?}"));
    }
    if name.split('/').any(|part| {
        part.is_empty()
            || part == "."
            || part == ".."
            || part.ends_with('.')
            || part.ends_with(' ')
            || part.bytes().any(|c| c < 32 || matches!(c, b'<' | b'>' | b'"' | b'|' | b'?' | b'*'))
            || matches!(
                part.split('.').next().unwrap_or("").to_ascii_uppercase().as_str(),
                "CON"
                    | "PRN"
                    | "AUX"
                    | "NUL"
                    | "COM1"
                    | "COM2"
                    | "COM3"
                    | "COM4"
                    | "COM5"
                    | "COM6"
                    | "COM7"
                    | "COM8"
                    | "COM9"
                    | "LPT1"
                    | "LPT2"
                    | "LPT3"
                    | "LPT4"
                    | "LPT5"
                    | "LPT6"
                    | "LPT7"
                    | "LPT8"
                    | "LPT9"
            )
    }) {
        return Err(format!("unsafe data resource path {name:?}"));
    }
    if name.eq_ignore_ascii_case(".aoww-mount.json") {
        return Err("data cannot replace the resource cache manifest".into());
    }
    Ok(name)
}

/// Every regular file under `root`, sorted by name. `base` skips version-control and build
/// folders of a source checkout.
fn collect_loose(root: &Path, base: bool) -> Result<Vec<Resource>, String> {
    super::check_cancel()?;
    if std::fs::symlink_metadata(root).map_err(|e| error(root, e))?.file_type().is_symlink() {
        return Err(error(root, "symbolic resource roots are not mountable"));
    }
    fn walk(root: &Path, dir: &Path, base: bool, files: &mut Vec<Resource>) -> Result<(), String> {
        let mut entries = Vec::new();
        for entry in std::fs::read_dir(dir).map_err(|e| error(dir, e))? {
            super::check_cancel()?;
            entries.push(entry.map_err(|e| error(dir, e))?);
        }
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            super::check_cancel()?;
            let path = entry.path();
            let rel = path.strip_prefix(root).map_err(|e| error(&path, e))?;
            let first = rel.components().next().and_then(|c| c.as_os_str().to_str()).unwrap_or("");
            if base && matches!(first.to_ascii_lowercase().as_str(), ".git" | "target") {
                continue;
            }
            let metadata = std::fs::symlink_metadata(&path).map_err(|e| error(&path, e))?;
            if metadata.file_type().is_symlink() {
                return Err(error(&path, "symbolic links are not mountable resources"));
            }
            if metadata.is_dir() {
                walk(root, &path, base, files)?;
            } else if metadata.is_file() {
                if rel == Path::new(".aoww-mount.json") {
                    continue;
                }
                let name = safe_name(&rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"))?;
                files.push(Resource { name, path, size: metadata.len(), digest: String::new() });
            } else {
                return Err(error(&path, "not a regular resource file"));
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    walk(root, root, base, &mut files)?;
    files.sort_by(|a, b| a.name.cmp(&b.name));
    let mut seen = HashSet::new();
    if files.iter().any(|f| !seen.insert(f.name.to_ascii_lowercase())) {
        return Err(error(root, "case-colliding resource paths"));
    }
    Ok(files)
}

/// Streams the file's bytes to `accept` and returns how many there were.
fn visit(path: &Path, mut accept: impl FnMut(&[u8]) -> Result<(), String>) -> Result<u64, String> {
    let mut reader = std::fs::File::open(path).map_err(|e| error(path, e))?;
    let mut buffer = [0u8; 65536];
    let mut count = 0u64;
    loop {
        super::check_cancel()?;
        let n = reader.read(&mut buffer).map_err(|e| format!("data resource read: {e}"))?;
        if n == 0 {
            break;
        }
        count = count.checked_add(n as u64).ok_or("data resource length overflow")?;
        accept(&buffer[..n])?;
    }
    Ok(count)
}

#[derive(Clone, Copy, Debug, Default)]
struct ContentReads {
    hashes: u64,
    descriptors: u64,
}
struct IncrementalContext {
    index: Index,
    verify: bool,
    touched: HashSet<String>,
    reads: ContentReads,
}
thread_local! {
    static INDEX: RefCell<Option<IncrementalContext>> = const { RefCell::new(None) };
    #[cfg(test)] static LAST_CONTENT_READS: std::cell::Cell<ContentReads> = const { std::cell::Cell::new(ContentReads {hashes:0,descriptors:0}) };
}
fn indexed_hash_resources(files: &mut [Resource]) -> Result<String, String> {
    INDEX.with(|slot| {
        let mut slot = slot.borrow_mut();
        let context = slot.as_mut().ok_or("missing metadata index context")?;
        let phase = PROFILE_STAGE.with(|current| current.get()).unwrap_or("resource_hash");
        let report_hash = phase != "materialize";
        let lookup_started = Instant::now();
        let count = files.len() as u64;
        let total = count.saturating_mul(2);
        let mut checks = Vec::with_capacity(files.len());
        let mut misses = Vec::new();
        // File stats dominate a warm mount (~95k files); read them on a bounded pool in
        // input order, then check them in the same order below.
        super::check_cancel()?;
        let stamps = stat_files(files);
        for (number, (file, before)) in files.iter().zip(stamps).enumerate() {
            super::check_cancel()?;
            if report_hash && number % 256 == 0 {
                super::report_progress(phase, number as u64, total);
            }
            let before = before?;
            if before.size != file.size {
                return Err(format!("resource changed before hashing: {}", file.name));
            }
            let key = resource_key(&file.path)?;
            let digest = context.index.digest(&key, &before, context.verify).map(str::to_owned);
            if digest.is_none() {
                misses.push(file.clone());
            }
            checks.push((key, before, digest));
        }
        // Keep the existing bounded four-worker hasher for every miss/full
        // verification. It computes in parallel and returns results in input order.
        if std::env::var("AOWW_MOUNT_PROFILE").as_deref() == Ok("1") {
            eprintln!(
                "AOWW_MOUNT_PROFILE {}",
                serde_json::json!({"stage":"metadata_lookup","phase":phase,"elapsed_ms":lookup_started.elapsed().as_secs_f64()*1000.0,
                "count":count,"file_stats":count,"hits":files.len()-misses.len(),"misses":misses.len()})
            );
        }
        context.reads.hashes += misses.len() as u64;
        super::check_cancel()?;
        if !misses.is_empty() {
            hash_resources(&mut misses)?;
        }
        super::check_cancel()?;
        let mut computed = misses.into_iter();
        let mut layer = Sha256::new();
        layer.field(b"aoww-resource-layer-v1");
        for (number, (file, (key, before, cached))) in files.iter_mut().zip(checks).enumerate() {
            super::check_cancel()?;
            if report_hash && number % 256 == 0 {
                super::report_progress(phase, count + number as u64, total);
            }
            let digest = match cached {
                Some(digest) => digest,
                None => {
                    let hashed = computed.next().ok_or("missing parallel hash result")?;
                    if Stamp::read(&file.path)? != before {
                        return Err(format!("resource changed while hashing: {}", file.name));
                    }
                    hashed.digest
                }
            };
            context.touched.insert(key.clone());
            context.index.insert(key, before, digest.clone());
            file.digest = digest;
            hash_record(&mut layer, file);
        }
        if computed.next().is_some() {
            return Err("unexpected parallel hash result".into());
        }
        if report_hash {
            super::report_progress(phase, total, total);
        }
        Ok(layer.hex())
    })
}
/// Newly materialized bytes have already been checked while copying. Record
/// their post-publication stats without rereading the content.
fn remember_materialized(root: &Path, expected: &BTreeMap<String, Resource>) -> Result<(), String> {
    INDEX.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(context) = slot.as_mut() else { return Ok(()) };
        let actual = collect_loose(root, false)?;
        if actual.len() != expected.len() {
            return Err("published cache topology changed".into());
        }
        for file in actual {
            super::check_cancel()?;
            let old = expected.get(&file.name.to_ascii_lowercase()).ok_or("published cache contains unexpected resource")?;
            if file.name != old.name || file.size != old.size {
                return Err("published cache metadata changed".into());
            }
            let stamp = Stamp::read(&file.path)?;
            let key = resource_key(&file.path)?;
            context.touched.insert(key.clone());
            context.index.insert(key, stamp, old.digest.clone());
        }
        Ok(())
    })
}

/// `Stamp::read` for every file, in input order.
fn stat_files(files: &[Resource]) -> Vec<Result<Stamp, String>> {
    let stat = |file: &Resource| Stamp::read(&file.path);
    match rayon::ThreadPoolBuilder::new().num_threads(8).build() {
        Ok(pool) => pool.install(|| files.par_iter().with_min_len(256).map(stat).collect()),
        Err(_) => files.iter().map(stat).collect(),
    }
}

fn hash_resources(files: &mut [Resource]) -> Result<String, String> {
    if files.len() < 2 {
        return hash_resources_serial(files);
    }
    hash_resources_with_pool(files, rayon::ThreadPoolBuilder::new().num_threads(4).build())
}

fn hash_resources_with_pool(
    files: &mut [Resource],
    pool: Result<rayon::ThreadPool, rayon::ThreadPoolBuildError>,
) -> Result<String, String> {
    match pool {
        Ok(pool) => hash_resources_in_pool(files, &pool),
        Err(_) => hash_resources_serial(files),
    }
}

fn hash_resource(file: &Resource) -> Result<String, String> {
    let mut hash = Sha256::new();
    let size = visit(&file.path, |bytes| {
        hash.update(bytes);
        Ok(())
    })?;
    if size != file.size {
        return Err(format!("resource changed during mount: {}", file.name));
    }
    Ok(hash.hex())
}

fn hash_resources_serial(files: &mut [Resource]) -> Result<String, String> {
    let mut layer = Sha256::new();
    layer.field(b"aoww-resource-layer-v1");
    for file in files {
        file.digest = hash_resource(file)?;
        hash_record(&mut layer, file);
    }
    Ok(layer.hex())
}

fn hash_resources_in_pool(files: &mut [Resource], pool: &rayon::ThreadPool) -> Result<String, String> {
    let mut layer = Sha256::new();
    layer.field(b"aoww-resource-layer-v1");
    // Indexed collection preserves file order. Readers live only in each worker.
    // Collect individual Results, so an error racing ahead cannot replace the serial first error.
    let results: Vec<Result<String, String>> = pool.install(|| files.par_iter().map(hash_resource).collect());
    for (file, result) in files.iter_mut().zip(results) {
        file.digest = result?;
        hash_record(&mut layer, file);
    }
    Ok(layer.hex())
}
fn hash_record(hash: &mut Sha256, file: &Resource) {
    hash.field(file.name.as_bytes());
    hash.field(&file.size.to_le_bytes());
    hash.field(file.digest.as_bytes());
}
fn simulation_file(name: &str) -> bool {
    matches!(
        name.split('/').next().unwrap_or("").to_ascii_lowercase().as_str(),
        "common"
            | "history"
            | "events"
            | "map"
            | "country_metadata"
            | "script"
            | "tutorial"
            | "hoi4_rev.txt"
            | "clausewitz_rev.txt"
            | "hoi4_branch.txt"
            | "clausewitz_branch.txt"
            | "checksum_manifest.txt"
    )
}
fn effective_hashes(files: &BTreeMap<String, Resource>) -> (String, String) {
    let mut sim = Sha256::new();
    sim.field(b"aoww-simulation-data-v1");
    let mut cosmetic = Sha256::new();
    cosmetic.field(b"aoww-cosmetic-data-v1");
    for file in files.values() {
        hash_record(if simulation_file(&file.name) { &mut sim } else { &mut cosmetic }, file);
    }
    (sim.hex(), cosmetic.hex())
}

#[cfg(test)]
fn mount_with(game: &Path, cache: &Path) -> Result<MountedData, String> {
    mount_with_hasher(game, cache, hash_resources)
}

pub(super) fn mount_with_mode(game: &Path, cache: &Path, verify: bool) -> Result<MountedData, String> {
    super::check_cancel()?;
    let source = game.canonicalize().map_err(|e| error(game, e))?;
    // Preflight before creating anything: resolve existing parents and prohibit
    // locations under the source tree.
    let mut ancestor = cache.to_owned();
    let mut missing = Vec::new();
    while !ancestor.exists() {
        missing.push(ancestor.file_name().ok_or("invalid data cache path")?.to_owned());
        ancestor = ancestor.parent().ok_or("invalid data cache parent")?.to_owned();
    }
    let mut resolved = ancestor.canonicalize().map_err(|e| error(&ancestor, e))?;
    for part in missing.into_iter().rev() {
        if part == ".." {
            if !resolved.pop() {
                return Err("invalid data cache path".into());
            }
        } else if part != "." {
            resolved.push(part);
        }
    }
    if resolved.starts_with(&source) {
        return Err("data cache must be outside the source tree".into());
    }
    std::fs::create_dir_all(&resolved).map_err(|e| error(&resolved, e))?;
    let resolved = resolved.canonicalize().map_err(|e| error(&resolved, e))?;
    if resolved.starts_with(&source) {
        return Err("data cache must be outside the source tree".into());
    }
    let index_path = resolved.join(format!("{}.source-index.json", index_name(&source)));
    let _lock = cache_publication_lock(&index_path)?;
    let index = Index::load(&index_path)?;
    INDEX.with(|slot| {
        *slot.borrow_mut() = Some(IncrementalContext { index, verify, touched: HashSet::new(), reads: ContentReads::default() })
    });
    let result = mount_with_hasher(&source, &resolved, indexed_hash_resources);
    let context = INDEX.with(|slot| slot.borrow_mut().take());
    if std::env::var("AOWW_MOUNT_PROFILE").as_deref() == Ok("1")
        && let Some(context) = &context
    {
        eprintln!(
            "AOWW_MOUNT_PROFILE {}",
            serde_json::json!({"stage":"metadata_index_content_reads", "resource_hash_reads":context.reads.hashes,
            "descriptor_reads":context.reads.descriptors, "index_file_read":"separate"})
        );
    }
    #[cfg(test)]
    if let Some(context) = &context {
        LAST_CONTENT_READS.with(|reads| reads.set(context.reads));
    }
    match (result, context) {
        (Ok(mounted), Some(mut context)) => {
            let touched = &context.touched;
            context.index.files.retain(|key, _| touched.contains(key));
            super::check_cancel()?;
            context.index.save(&index_path)?;
            super::check_cancel()?;
            Ok(mounted)
        }
        (Err(e), _) => Err(e),
        _ => Err("metadata index context disappeared".into()),
    }
}

/// The metadata index file of one canonical source tree inside the cache directory.
fn index_name(source: &Path) -> String {
    let mut name = Sha256::new();
    name.field(source.to_string_lossy().as_bytes());
    name.hex()
}

fn mount_with_hasher(game: &Path, cache: &Path, hasher: ResourceHasher) -> Result<MountedData, String> {
    let prepared = PreparedSources::prepare_with_hasher(game, hasher)?;
    prepared.mount_with_hasher(cache, hasher, false)
}

impl PreparedSources {
    fn mount_with_hasher(&self, cache: &Path, hasher: ResourceHasher, verify: bool) -> Result<MountedData, String> {
        let source_root = self.source_root.clone();
        // Resolve the nearest existing ancestor before creating anything. Even a rejected cache
        // setting must not create a directory in the original data tree.
        let mut ancestor = cache.to_owned();
        let mut missing = Vec::new();
        while !ancestor.exists() {
            missing.push(ancestor.file_name().ok_or("invalid data cache path")?.to_owned());
            ancestor = ancestor.parent().ok_or("invalid data cache parent")?.to_owned();
        }
        let mut resolved = ancestor.canonicalize().map_err(|e| error(&ancestor, e))?;
        for part in missing.into_iter().rev() {
            resolved.push(part);
        }
        if resolved.starts_with(&source_root) {
            return Err("data cache must be outside the read-only game data tree".into());
        }
        if verify {
            self.verify(hasher)?;
        }
        std::fs::create_dir_all(cache).map_err(|e| error(cache, e))?;
        let cache = cache.canonicalize().map_err(|e| error(cache, e))?;
        if cache.starts_with(&source_root) {
            return Err("data cache must be outside the read-only game data tree".into());
        }
        let effective: BTreeMap<String, Resource> = self.base.iter().cloned().map(|f| (f.name.to_ascii_lowercase(), f)).collect();
        // A merged DLC adds no files of its own: its content digest is that of an empty layer.
        let empty_layer = hasher(&mut [])?;
        let mut fingerprint = DataFingerprint { schema: 1, ..Default::default() };
        for (pack, descriptor) in self.packs.iter().zip(&self.descriptors) {
            super::check_cancel()?;
            fingerprint.packs.push(PackFingerprint {
                name: pack.name.clone(),
                enabled: true,
                descriptor_digest: descriptor.clone(),
                content_digest: empty_layer.clone(),
                affects_checksum: false,
                affects_compatibility: false,
            });
        }
        let enabled: HashSet<String> = self.packs.iter().map(|p| p.name.clone()).collect();
        fingerprint.enabled_dlcs = self.packs.iter().map(|p| p.name.clone()).collect();
        fingerprint.configuration_digest = super::fingerprint::configuration_digest(&fingerprint.enabled_dlcs);
        (fingerprint.simulation_digest, fingerprint.cosmetic_digest) = effective_hashes(&effective);
        fingerprint.validate()?;
        let mut identity = Sha256::new();
        identity.field(fingerprint.simulation_digest.as_bytes());
        identity.field(fingerprint.cosmetic_digest.as_bytes());
        identity.field(fingerprint.configuration_digest.as_bytes());
        let root = cache.join(identity.hex());
        // Public PreparedSources callers can race independently of data_mount::mount's
        // process registry. Serialize verification and replacement of this exact
        // canonical cache child, while unrelated configurations remain independent.
        let _publication = cache_publication_lock(&root)?;
        if !cache_matches(&root, &effective, hasher)? || !manifest_matches(&root, &fingerprint) {
            materialize(&root, &effective, &fingerprint, hasher)?;
        }
        Ok(MountedData { root, source_root, fingerprint, enabled })
    }
}

fn cache_publication_lock(root: &Path) -> Result<std::fs::File, String> {
    // The OS releases this exclusive lock when the owning file handle/process
    // closes. Keep the lock inode permanently: deleting it could split waiters
    // across old and new files. The sibling lies outside the mounted resource tree.
    let path = root.with_extension("publish-lock");
    if std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(error(&path, "symbolic cache publication locks are not allowed"));
    }
    let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&path).map_err(|e| error(&path, e))?;
    loop {
        super::check_cancel()?;
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(std::fs::TryLockError::WouldBlock) => std::thread::sleep(std::time::Duration::from_millis(50)),
            Err(std::fs::TryLockError::Error(e)) => return Err(error(&path, e)),
        }
    }
}

fn cache_matches(root: &Path, expected: &BTreeMap<String, Resource>, hasher: ResourceHasher) -> Result<bool, String> {
    if std::fs::symlink_metadata(root).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(error(root, "symbolic cache roots are not allowed"));
    }
    if !root.join(".aoww-mount.json").is_file() {
        return Ok(false);
    }
    let mut actual = {
        let mut profile = DataProfile::new("cache_collect");
        let files = collect_loose(root, false)?;
        profile.resources(&files);
        files
    };
    if actual.len() != expected.len() {
        return Ok(false);
    }
    {
        let mut profile = DataProfile::new("cache_hash");
        profile.resources(&actual);
        hasher(&mut actual)?;
    }
    let map: BTreeMap<_, _> = actual.into_iter().map(|f| (f.name.to_ascii_lowercase(), f)).collect();
    Ok(expected.iter().all(|(k, e)| map.get(k).is_some_and(|a| a.name == e.name && a.size == e.size && a.digest == e.digest)))
}

fn manifest_matches(root: &Path, fingerprint: &DataFingerprint) -> bool {
    std::fs::read(root.join(".aoww-mount.json"))
        .ok()
        .and_then(|bytes| super::fingerprint::fingerprint_from_json_slice(&bytes).ok())
        .is_some_and(|actual| actual == *fingerprint)
}

#[derive(Debug)]
struct RenameFailure {
    error: std::io::Error,
    attempts: usize,
}
/// Delays total 1.73 seconds. Only Windows access/sharing/lock violations
/// receive bounded retries; permanent errors fail immediately.
fn rename_retry_with(
    from: &Path,
    to: &Path,
    retry_windows: bool,
    mut rename: impl FnMut(&Path, &Path) -> std::io::Result<()>,
    mut wait: impl FnMut(std::time::Duration),
) -> Result<(), RenameFailure> {
    const DELAYS_MS: [u64; 7] = [40, 80, 160, 250, 400, 400, 400];
    for (attempt, delay) in DELAYS_MS.into_iter().enumerate() {
        match rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) => {
                let retry = retry_windows && matches!(e.raw_os_error(), Some(5 | 32 | 33));
                if !retry {
                    return Err(RenameFailure { error: e, attempts: attempt + 1 });
                }
                eprintln!(
                    "data cache publish rename retry {}: {:?} -> {:?}, os error {:?}; waiting {} ms",
                    attempt + 1,
                    from,
                    to,
                    e.raw_os_error(),
                    delay
                );
                wait(std::time::Duration::from_millis(delay));
            }
        }
    }
    rename(from, to).map_err(|error| RenameFailure { error, attempts: DELAYS_MS.len() + 1 })
}
fn publish_rename(from: &Path, to: &Path) -> Result<(), RenameFailure> {
    rename_retry_with(from, to, cfg!(windows), |source, destination| std::fs::rename(source, destination), std::thread::sleep)
}
fn rename_failure(operation: &str, from: &Path, to: &Path, failure: &RenameFailure) -> String {
    format!(
        "data cache {operation} {} -> {} failed after {} attempt(s), os error {:?}: {}",
        from.display(),
        to.display(),
        failure.attempts,
        failure.error.raw_os_error(),
        failure.error
    )
}

fn publish_tree_with(
    root: &Path,
    staging: &Path,
    backup: &Path,
    mut rename: impl FnMut(&Path, &Path) -> Result<(), RenameFailure>,
) -> Result<(), String> {
    let had_previous = root.exists();
    if had_previous {
        match std::fs::symlink_metadata(backup) {
            Ok(_) => return Err(error(backup, "cache backup path already exists")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(error(backup, e)),
        }
        rename(root, backup).map_err(|e| rename_failure("backup", root, backup, &e))?;
    }
    if let Err(failure) = rename(staging, root) {
        let message = rename_failure("publish", staging, root, &failure);
        if had_previous && let Err(rollback) = rename(backup, root) {
            return Err(format!(
                "{message}; rollback failed: {}; old cache retained at {}",
                rename_failure("rollback", backup, root, &rollback),
                backup.display()
            ));
        }
        return Err(message);
    }
    if had_previous && let Err(e) = std::fs::remove_dir_all(backup) {
        // Removal may already have removed some entries. Report the
        // remaining path without claiming the old tree is complete.
        eprintln!("data old cache cleanup incomplete at {}: {e}", backup.display());
    }
    Ok(())
}

fn materialize(
    root: &Path,
    files: &BTreeMap<String, Resource>,
    fingerprint: &DataFingerprint,
    hasher: ResourceHasher,
) -> Result<(), String> {
    let mut profile = DataProfile::new("materialize");
    profile.resources(files.values());
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let serial = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let staging = root.with_extension(format!("staging-{}-{serial}", std::process::id()));
    let backup = root.with_extension(format!("replaced-{}-{serial}", std::process::id()));
    std::fs::create_dir(&staging).map_err(|e| error(&staging, e))?;
    let result = (|| {
        let total = files.len() as u64;
        for (number, resource) in files.values().enumerate() {
            super::check_cancel()?;
            if number % 256 == 0 {
                super::report_progress("materialize", number as u64, total);
            }
            let path = staging.join(&resource.name);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| error(&path, e))?;
            }
            let mut output = std::fs::OpenOptions::new().write(true).create_new(true).open(&path).map_err(|e| error(&path, e))?;
            let mut hash = Sha256::new();
            let mut written = 0u64;
            let mut chunks = 0u64;
            let size = visit(&resource.path, |bytes| {
                hash.update(bytes);
                output.write_all(bytes).map_err(|e| error(&path, e))?;
                written += bytes.len() as u64;
                chunks += 1;
                if chunks == 1 || chunks.is_multiple_of(16) {
                    super::report_progress("copy_bytes", written, resource.size);
                }
                Ok(())
            })?;
            if size != resource.size || hash.hex() != resource.digest {
                return Err(format!("resource changed during cache copy: {}", resource.name));
            }
        }
        super::report_progress("materialize", total, total);
        std::fs::write(
            staging.join(".aoww-mount.json"),
            super::fingerprint::fingerprint_to_json_vec(fingerprint).map_err(|e| e.to_string())?,
        )
        .map_err(|e| error(&staging, e))?;
        if cache_matches(root, files, hasher)? && manifest_matches(root, fingerprint) {
            std::fs::remove_dir_all(&staging).map_err(|e| error(&staging, e))?;
            return Ok(());
        }
        // Last cancellation point. The following backup/publish/rollback is
        // one non-cancellable commit under the existing publication lock.
        super::check_cancel()?;
        publish_tree_with(root, &staging, &backup, publish_rename)?;
        remember_materialized(root, files)
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    result
}

#[cfg(test)]
#[path = "data_mount_cache_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "data_mount_incremental_tests.rs"]
mod incremental_tests;
