//! Synthetic mount/compatibility fixtures; never read or write proprietary game-data.
use super::{
    DataFingerprint, HashSet, Instant, MountedData, Path, PathBuf, PreparedSources, cache_matches, collect_loose, hash_resources,
    manifest_matches,
};
use super::{
    Resource, ResourceHasher, hash_resources_in_pool, hash_resources_serial, hash_resources_with_pool, mount_with, mount_with_hasher,
};
use std::sync::Arc;

/// Two real OS processes start from the same cold/warm cache. A helper test
/// permits invoking the frozen test executable without a separate build.
pub(super) fn mount_in_processes(source: &Path, cache: &Path, work: &Path) -> Vec<MountedData> {
    std::fs::create_dir_all(work).unwrap();
    let gate = work.join("go");
    let executable = std::env::current_exe().unwrap();
    let mut children = Vec::new();
    for number in 0..2 {
        let ready = work.join(format!("ready-{number}"));
        let result = work.join(format!("result-{number}.json"));
        let child = std::process::Command::new(&executable)
            .args(["data_mount::cache::tests::mount_same_cache_process_worker", "--exact", "--ignored", "--nocapture"])
            .env("AOWW_CACHE_WORKER_SOURCE", source)
            .env("AOWW_CACHE_WORKER_CACHE", cache)
            .env("AOWW_CACHE_WORKER_READY", &ready)
            .env("AOWW_CACHE_WORKER_GATE", &gate)
            .env("AOWW_CACHE_WORKER_RESULT", &result)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        children.push((child, ready, result));
    }
    let started = Instant::now();
    while children.iter().any(|(_, ready, _)| !ready.is_file()) {
        for (child, ready, _) in &mut children {
            assert!(ready.is_file() || child.try_wait().unwrap().is_none(), "cache worker exited before rendezvous");
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(30), "cache worker rendezvous timed out");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let pids =
        children.iter().map(|(_, ready, _)| u32::from_le_bytes(std::fs::read(ready).unwrap().try_into().unwrap())).collect::<Vec<_>>();
    assert_ne!(pids[0], pids[1]);
    assert!(pids.iter().all(|&pid| pid != std::process::id()));
    std::fs::write(&gate, b"go").unwrap();
    children
        .into_iter()
        .map(|(child, _, result)| {
            let output = child.wait_with_output().unwrap();
            assert!(
                output.status.success(),
                "worker failed: {}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let (root, fingerprint, enabled): (PathBuf, crate::data_mount::fingerprint::DataFingerprintSerde, HashSet<String>) =
                serde_json::from_slice(&std::fs::read(result).unwrap()).unwrap();
            MountedData { root, source_root: source.canonicalize().unwrap(), fingerprint: fingerprint.into(), enabled }
        })
        .collect()
}

#[test]
#[ignore = "subprocess helper; its parent supplies the checked fixture paths"]
fn mount_same_cache_process_worker() {
    let Some(source) = std::env::var_os("AOWW_CACHE_WORKER_SOURCE") else { return };
    let cache = PathBuf::from(std::env::var_os("AOWW_CACHE_WORKER_CACHE").unwrap());
    let ready = PathBuf::from(std::env::var_os("AOWW_CACHE_WORKER_READY").unwrap());
    let gate = PathBuf::from(std::env::var_os("AOWW_CACHE_WORKER_GATE").unwrap());
    let result = PathBuf::from(std::env::var_os("AOWW_CACHE_WORKER_RESULT").unwrap());
    std::fs::write(ready, std::process::id().to_le_bytes()).unwrap();
    let started = Instant::now();
    while !gate.is_file() {
        assert!(started.elapsed() < std::time::Duration::from_secs(30));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let mounted = PreparedSources::prepare(Path::new(&source)).unwrap().mount(&cache).unwrap();
    assert!(manifest_matches(&mounted.root, &mounted.fingerprint));
    std::fs::write(
        result,
        serde_json::to_vec(&(
            mounted.root,
            crate::data_mount::fingerprint::DataFingerprintSerde::from(&mounted.fingerprint),
            mounted.enabled,
        ))
        .unwrap(),
    )
    .unwrap();
}

#[test]
fn mount_same_cache_parallel_threads_and_processes_publish_complete_trees() {
    let fixture = Fixture::new("parallel-publication");
    fixture.write("common/rule.txt", b"actual rule");
    fixture.write("builtin_dlc.txt", "A\n");
    fixture.write("gfx/picture.bin", vec![7; 64 * 1024]);
    let prepared = Arc::new(PreparedSources::prepare(&fixture.root).unwrap());
    let cache = fixture.cache();
    let barrier = Arc::new(std::sync::Barrier::new(8));
    let threads = (0..8)
        .map(|_| {
            let prepared = prepared.clone();
            let cache = cache.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                prepared.mount(&cache).unwrap()
            })
        })
        .collect::<Vec<_>>();
    let mounted = threads.into_iter().map(|t| t.join().unwrap()).collect::<Vec<_>>();
    for m in &mounted {
        assert_eq!(m.root, mounted[0].root);
        assert_eq!(m.fingerprint, mounted[0].fingerprint);
        assert_eq!(std::fs::read(m.root.join("gfx/picture.bin")).unwrap(), vec![7; 64 * 1024]);
    }
    for phase in ["cold", "warm"] {
        let results = mount_in_processes(&fixture.root, &cache.join("process"), &cache.join("workers").join(phase));
        assert_eq!(results[0].root, results[1].root);
        assert_eq!(results[0].fingerprint, results[1].fingerprint);
        for m in results {
            assert!(manifest_matches(&m.root, &m.fingerprint));
            assert_eq!(std::fs::read(m.root.join("common/rule.txt")).unwrap(), b"actual rule");
            assert_eq!(std::fs::read(m.root.join("gfx/picture.bin")).unwrap(), vec![7; 64 * 1024]);
        }
    }
}

struct Fixture {
    root: PathBuf,
}
impl Fixture {
    fn new(name: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = std::env::current_dir().unwrap().join("target/validation/v157-tests/tmp").join(format!(
            "dlc-{}-{name}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        Self { root }
    }
    fn write(&self, name: &str, bytes: impl AsRef<[u8]>) {
        let p = self.root.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, bytes).unwrap();
    }
    fn mount(&self) -> Result<MountedData, String> {
        mount_with(&self.root, &self.cache())
    }
    fn cache(&self) -> PathBuf {
        self.root.parent().unwrap().join(format!("{}-cache", self.root.file_name().unwrap().to_string_lossy()))
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        // Both are fixed fixture children below target/validation, never original game data.
        let parent = std::env::current_dir().unwrap().join("target/validation/v157-tests/tmp");
        for p in [&self.root, &self.cache()] {
            if p.starts_with(&parent) {
                let _ = std::fs::remove_dir_all(p);
            }
        }
    }
}

#[test]
fn mount_mount_copies_the_base_and_registers_builtin_names_without_content() {
    let game = Fixture::new("builtin");
    game.write("common/rule.txt", "base");
    game.write("builtin_dlc.txt", "# merged\nZ name\nA name\n");
    let m = game.mount().unwrap();
    assert_eq!(std::fs::read_to_string(m.root.join("common/rule.txt")).unwrap(), "base");
    assert_eq!(m.enabled, HashSet::from(["A name".to_owned(), "Z name".to_owned()]));
    assert_eq!(m.fingerprint.enabled_dlcs, ["A name", "Z name"]);
    assert_eq!(m.fingerprint.packs.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["A name", "Z name"]);
    assert!(m.fingerprint.packs.iter().all(|p| p.enabled && !p.affects_checksum && !p.affects_compatibility));
    assert!(!m.root.starts_with(&m.source_root));
    assert_eq!(std::fs::read_to_string(game.root.join("common/rule.txt")).unwrap(), "base");
}

#[test]
fn mount_mount_refuses_leftover_dlc_folders() {
    let game = Fixture::new("leftover");
    game.write("common/rule.txt", "base");
    game.write("dlc/pack/pack.dlc", "name = \"Pack\"\npath = \"dlc/pack\"\n");
    assert!(game.mount().unwrap_err().contains("merge_dlc_into_base"));
    assert!(!game.cache().exists(), "a refused source writes no cache");
}

#[test]
fn mount_mount_fingerprint_survives_install_relocation_and_directory_creation_order() {
    let a = Fixture::new("relocate-a");
    let b = Fixture::new("relocate-b");
    a.write("common/b.txt", "B");
    a.write("common/a.txt", "A");
    a.write("builtin_dlc.txt", "Loose\n");
    a.write("gfx/a.dds", "image");
    b.write("gfx/a.dds", "image");
    b.write("builtin_dlc.txt", "Loose\n");
    b.write("common/a.txt", "A");
    b.write("common/b.txt", "B");
    let x = a.mount().unwrap();
    let y = b.mount().unwrap();
    assert_ne!(x.source_root, y.source_root);
    assert_eq!(x.fingerprint, y.fingerprint);
    assert_eq!(x.fingerprint.compare(&y.fingerprint).unwrap(), super::super::Compatibility::Exact);
}

#[test]
fn mount_mount_same_length_simulation_edit_is_incompatible_but_cosmetic_edit_is_explained() {
    let game = Fixture::new("changes");
    game.write("common/rule.txt", "rule=A");
    game.write("gfx/a.dds", "first");
    let old = game.mount().unwrap();
    game.write("gfx/a.dds", "other");
    let cosmetic = game.mount().unwrap();
    assert!(matches!(
        cosmetic.fingerprint.compare(&old.fingerprint).unwrap(),
        super::super::Compatibility::CosmeticOnly { changes } if changes.iter().any(|s| s.contains("素材"))
    ));
    game.write("common/rule.txt", "rule=B");
    let changed = game.mount().unwrap();
    assert!(changed.fingerprint.compare(&cosmetic.fingerprint).unwrap_err().contains("模拟资料"));
}

#[test]
fn mount_mount_qualification_change_rejects_cross_configuration_save() {
    let game = Fixture::new("qualification");
    game.write("builtin_dlc.txt", "Portraits\nRules\n");
    game.write("gfx/a.dds", "image");
    let old = game.mount().unwrap();
    // The same tree with one name dropped from the qualification list, in place and as a view.
    let view = old.without_qualification("Portraits").unwrap();
    assert!(!view.enabled.contains("Portraits") && view.enabled.contains("Rules"));
    assert_eq!(view.root, old.root, "a qualification view reads the same files");
    assert!(view.fingerprint.compare(&old.fingerprint).unwrap_err().contains("DLC 啟用資格"));
    assert!(old.without_qualification("Absent").is_err());
    game.write("builtin_dlc.txt", "Rules\n");
    let edited = game.mount().unwrap();
    assert!(edited.fingerprint.compare(&old.fingerprint).unwrap_err().contains("DLC 啟用資格"));
}

#[test]
fn mount_mount_modified_cache_is_rebuilt_from_source_and_extra_content_is_removed() {
    let game = Fixture::new("repair-cache");
    game.write("gfx/a.dds", "source");
    let m = game.mount().unwrap();
    std::fs::write(m.root.join("gfx/a.dds"), b"damage").unwrap();
    std::fs::write(m.root.join("gfx/private.dds"), b"leak").unwrap();
    let repaired = game.mount().unwrap();
    assert_eq!(std::fs::read(repaired.root.join("gfx/a.dds")).unwrap(), b"source");
    assert!(!repaired.root.join("gfx/private.dds").exists());
    assert_eq!(std::fs::read(game.root.join("gfx/a.dds")).unwrap(), b"source");
}

#[test]
fn mount_mount_rejected_cache_setting_does_not_write_into_original_data() {
    let game = Fixture::new("cache-root");
    game.write("common/a.txt", "rule");
    let forbidden = game.root.join("new-cache/mount");
    assert!(mount_with(&game.root, &forbidden).is_err());
    assert!(!game.root.join("new-cache").exists());
}

#[test]
fn mount_fingerprint_invalid_manifest_cannot_claim_another_qualification_set() {
    let game = Fixture::new("manifest");
    game.write("builtin_dlc.txt", "Loose\n");
    let m = game.mount().unwrap();
    let mut changed = m.fingerprint.clone();
    changed.enabled_dlcs.clear();
    assert!(changed.validate().is_err());
    let mut changed = m.fingerprint.clone();
    changed.configuration_digest = "a".repeat(64);
    assert!(changed.validate().is_err());
    assert!(DataFingerprint::default().validate().is_ok());
    assert!(m.fingerprint.compare(&DataFingerprint::default()).is_err());
}

fn one_worker(files: &mut [Resource]) -> Result<String, String> {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    hash_resources_in_pool(files, &pool)
}

fn digest_rows(files: &[Resource]) -> Vec<(String, u64, String)> {
    files.iter().map(|r| (r.name.clone(), r.size, r.digest.clone())).collect()
}

#[test]
fn mount_parallel_hashes_match_serial_and_one_worker_for_every_file_and_layer() {
    let game = Fixture::new("parallel-digests");
    for (i, len) in [0, 55, 56, 63, 64, 65, 4096, 65536, 1048576].into_iter().enumerate() {
        let bytes: Vec<u8> = (0..len).map(|n| (n % 256) as u8).collect();
        game.write(&format!("gfx/{i:02}.bin"), bytes);
    }
    let files = collect_loose(&game.root, true).unwrap();
    let mut serial = files.clone();
    let layer = hash_resources_serial(&mut serial).unwrap();
    let expected = digest_rows(&serial);
    for count in [1, 4] {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(count).build().unwrap();
        let mut parallel = files.clone();
        assert_eq!(hash_resources_in_pool(&mut parallel, &pool).unwrap(), layer);
        assert_eq!(digest_rows(&parallel), expected, "{count} workers preserve file order and every digest");
    }
}

#[test]
fn mount_whole_mount_serial_one_and_four_workers_preserve_fingerprint_and_cache_root() {
    let game = Fixture::new("parallel-mount");
    game.write("common/shared.txt", "base");
    game.write("gfx/base.bin", [1u8; 65]);
    game.write("interface/text.txt", "interface bytes");
    game.write("builtin_dlc.txt", "Builtin\n");
    let cache = game.cache();
    let serial = mount_with_hasher(&game.root, &cache, hash_resources_serial).unwrap();
    for hasher in [one_worker as ResourceHasher, hash_resources as ResourceHasher] {
        let mounted = mount_with_hasher(&game.root, &cache, hasher).unwrap();
        assert_eq!(mounted.fingerprint, serial.fingerprint);
        assert_eq!(mounted.root, serial.root);
        assert_eq!(std::fs::read(mounted.root.join("common/shared.txt")).unwrap(), b"base");
        assert_eq!(std::fs::read(mounted.root.join("gfx/base.bin")).unwrap(), [1u8; 65]);
        assert_eq!(std::fs::read(mounted.root.join("interface/text.txt")).unwrap(), b"interface bytes");
    }
}

#[test]
fn mount_parallel_cache_repair_and_same_length_source_edits_preserve_complete_validation() {
    let game = Fixture::new("parallel-tamper");
    game.write("common/rule.txt", "rule=A");
    game.write("gfx/asset.bin", "original");
    let cache = game.cache();
    let original = mount_with_hasher(&game.root, &cache, hash_resources_serial).unwrap();
    for hasher in [one_worker as ResourceHasher, hash_resources as ResourceHasher] {
        std::fs::write(original.root.join("gfx/asset.bin"), b"modified").unwrap();
        let repaired = mount_with_hasher(&game.root, &cache, hasher).unwrap();
        assert_eq!(repaired.root, original.root);
        assert_eq!(repaired.fingerprint, original.fingerprint);
        assert_eq!(std::fs::read(repaired.root.join("gfx/asset.bin")).unwrap(), b"original");
    }
    game.write("common/rule.txt", "rule=B");
    let serial = mount_with_hasher(&game.root, &cache, hash_resources_serial).unwrap();
    assert!(serial.fingerprint.compare(&original.fingerprint).unwrap_err().contains("模拟资料"));
    for hasher in [one_worker as ResourceHasher, hash_resources as ResourceHasher] {
        let changed = mount_with_hasher(&game.root, &cache, hasher).unwrap();
        assert_eq!(changed.root, serial.root);
        assert_eq!(changed.fingerprint, serial.fingerprint);
        assert!(changed.fingerprint.compare(&original.fingerprint).is_err());
    }
}

#[test]
fn mount_parallel_validation_returns_the_serial_first_error_and_preserves_the_same_digest_prefix() {
    let game = Fixture::new("parallel-errors");
    game.write("0-valid.bin", "valid");
    game.write("1-first.bin", vec![42u8; 1048576]);
    game.write("2-second.bin", "second");
    let files = collect_loose(&game.root, true).unwrap();
    for reverse in [false, true] {
        let mut broken = files.clone();
        let missing = if reverse { 1 } else { 2 };
        let wrong_size = if reverse { 2 } else { 1 };
        broken[missing].path = game.root.join("missing.bin");
        broken[wrong_size].size += 1;
        let mut serial = broken.clone();
        let expected = hash_resources_serial(&mut serial).unwrap_err();
        if !reverse {
            assert_eq!(expected, "resource changed during mount: 1-first.bin");
        }
        for count in [1, 4] {
            let pool = rayon::ThreadPoolBuilder::new().num_threads(count).build().unwrap();
            let mut parallel = broken.clone();
            assert_eq!(
                hash_resources_in_pool(&mut parallel, &pool).unwrap_err(),
                expected,
                "{count} workers return the first indexed error"
            );
            assert_eq!(digest_rows(&parallel), digest_rows(&serial));
        }
    }
}

#[test]
fn mount_failed_local_pool_creation_uses_the_complete_serial_validator() {
    let game = Fixture::new("parallel-pool-failure");
    game.write("common/a.txt", "A");
    game.write("gfx/b.bin", [2u8; 65]);
    let files = collect_loose(&game.root, true).unwrap();
    let mut serial = files.clone();
    let expected = hash_resources_serial(&mut serial).unwrap();
    let failed = rayon::ThreadPoolBuilder::new()
        .num_threads(4)
        .spawn_handler(|_| Err(std::io::Error::other("synthetic worker creation failure")))
        .build();
    assert!(failed.is_err());
    let mut fallback = files.clone();
    assert_eq!(hash_resources_with_pool(&mut fallback, failed).unwrap(), expected);
    assert_eq!(digest_rows(&fallback), digest_rows(&serial));
}

#[test]
fn mount_prepared_mount_matches_unprepared_complete_tree_and_fingerprint() {
    let game = Fixture::new("prepared-equivalence");
    game.write("common/shared.txt", "base");
    game.write("gfx/new.bin", "asset");
    game.write("builtin_dlc.txt", "Builtin\n");
    let prepared = PreparedSources::prepare(&game.root).unwrap();
    let ordinary = game.mount().unwrap();
    let shared = prepared.mount(&game.cache().join("shared")).unwrap();
    assert_ne!(shared.root, ordinary.root);
    assert_eq!(shared.root.file_name(), ordinary.root.file_name());
    assert_eq!(shared.fingerprint, ordinary.fingerprint);
    assert_eq!(shared.enabled, ordinary.enabled);
    assert_eq!(shared.source_root, ordinary.source_root);
    assert!(
        cache_matches(
            &shared.root,
            &{
                let mut files = collect_loose(&ordinary.root, false).unwrap();
                hash_resources(&mut files).unwrap();
                files.into_iter().map(|f| (f.name.to_ascii_lowercase(), f)).collect()
            },
            hash_resources
        )
        .unwrap()
    );
}

#[test]
fn mount_prepared_sources_reject_same_length_base_edits_topology_and_name_list_changes() {
    let game = Fixture::new("prepared-freshness");
    game.write("common/rule.txt", "rule=A");
    game.write("builtin_dlc.txt", "A\n");
    let prepared = PreparedSources::prepare(&game.root).unwrap();
    game.write("common/rule.txt", "rule=B");
    assert!(prepared.mount(&game.cache()).unwrap_err().contains("prepared base content changed"));
    assert!(!game.cache().exists());
    game.write("common/rule.txt", "rule=A");
    game.write("gfx/added.bin", "new");
    assert!(prepared.mount(&game.cache()).unwrap_err().contains("prepared base topology changed"));
    let prepared = PreparedSources::prepare(&game.root).unwrap();
    game.write("builtin_dlc.txt", "A\n# changed list bytes\n");
    assert!(prepared.mount(&game.cache()).unwrap_err().contains("prepared DLC name list changed"));
    let prepared = PreparedSources::prepare(&game.root).unwrap();
    game.write("builtin_dlc.txt", "B\n");
    assert!(prepared.mount(&game.cache()).unwrap_err().contains("prepared DLC name list changed"));
    let fresh = PreparedSources::prepare(&game.root).unwrap();
    let first = fresh.mount(&game.cache()).unwrap();
    assert!(first.enabled.contains("B"));
}

#[test]
fn mount_mount_repairs_manifest_bytes_and_refreshes_name_list_changes() {
    let game = Fixture::new("manifest-cache");
    game.write("common/base.txt", "base");
    game.write("builtin_dlc.txt", "A\n");
    let original = game.mount().unwrap();
    std::fs::write(original.root.join(".aoww-mount.json"), b"broken manifest").unwrap();
    let repaired = game.mount().unwrap();
    assert_eq!(repaired.root, original.root);
    assert!(manifest_matches(&repaired.root, &repaired.fingerprint));
    game.write("builtin_dlc.txt", "A\n# comment-only change\n");
    let changed = game.mount().unwrap();
    assert_eq!(changed.enabled, original.enabled);
    assert_ne!(changed.fingerprint, original.fingerprint);
    assert_eq!(changed.fingerprint.configuration_digest, original.fingerprint.configuration_digest);
    assert!(manifest_matches(&changed.root, &changed.fingerprint));
}
