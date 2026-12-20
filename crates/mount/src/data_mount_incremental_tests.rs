//! Synthetic incremental-index tests; no proprietary game files.
use super::{
    ContentReads, HashSet, IncrementalContext, Index, LAST_CONTENT_READS, MountedData, PathBuf, Resource, collect_loose,
    indexed_hash_resources, mount_with_mode,
};
use super::{
    DataFingerprint, DataProfile, INDEX, Instant, PROFILE_STAGE, Path, RenameFailure, Sha256, cache_publication_lock, publish_tree_with,
    rename_retry_with,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Fixture {
    base: PathBuf,
    game: PathBuf,
    cache: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let base = std::env::temp_dir().join(format!("aoww-incremental-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let game = base.join("game");
        let cache = base.join("cache");
        std::fs::create_dir_all(&game).unwrap();
        Self { base, game, cache }
    }
    fn write(&self, name: &str, data: impl AsRef<[u8]>) {
        let path = self.game.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, data).unwrap();
    }
    fn mount(&self, verify: bool) -> MountedData {
        mount_with_mode(&self.game, &self.cache, verify).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}
fn reads() -> ContentReads {
    LAST_CONTENT_READS.with(|r| r.get())
}
#[test]
fn warm_mount_reuses_all_source_and_cache_content_and_full_verify_matches() {
    let f = Fixture::new();
    f.write("common/a.txt", b"base");
    f.write("builtin_dlc.txt", b"A\n");
    f.write("gfx/icon.dds", b"icon");
    let cold = f.mount(false);
    let warm = f.mount(false);
    let r = reads();
    assert_eq!((r.hashes, r.descriptors), (0, 0), "resource and name-list reads must both be zero");
    assert_eq!(cold.fingerprint, warm.fingerprint);
    let full = f.mount(true);
    let r = reads();
    assert!(r.hashes > 0 && r.descriptors > 0);
    assert_eq!(full.fingerprint, warm.fingerprint);
}
#[test]
fn changes_add_delete_and_replacement_match_full_verification() {
    let f = Fixture::new();
    f.write("common/a.txt", b"first");
    f.write("common/delete.txt", b"delete");
    f.write("gfx/a.dds", b"old");
    let old = f.mount(false);
    f.write("common/a.txt", b"updated longer");
    f.write("common/new.txt", b"new");
    std::fs::remove_file(f.game.join("common/delete.txt")).unwrap();
    std::fs::remove_file(f.game.join("gfx/a.dds")).unwrap();
    f.write("gfx/b.dds", b"newer bytes");
    let fast = f.mount(false);
    assert_ne!(fast.fingerprint.simulation_digest, old.fingerprint.simulation_digest);
    assert_eq!(fast.fingerprint, f.mount(true).fingerprint);
    assert!(fast.root.join("gfx/b.dds").is_file());
    assert!(!fast.root.join("gfx/a.dds").exists());
}
#[test]
fn corrupt_index_rebuilds_and_cache_mutation_is_detected() {
    let f = Fixture::new();
    f.write("common/a.txt", b"data");
    let old = f.mount(false);
    let index = std::fs::read_dir(&f.cache)
        .unwrap()
        .flatten()
        .map(|x| x.path())
        .find(|p| p.to_string_lossy().ends_with(".source-index.json"))
        .unwrap();
    std::fs::write(&index, b"corrupt").unwrap();
    let rebuilt = f.mount(false);
    assert!(reads().hashes > 0);
    assert_eq!(old.fingerprint, rebuilt.fingerprint);
    std::fs::write(old.root.join("common/a.txt"), b"different length").unwrap();
    let repaired = f.mount(false);
    assert_eq!(std::fs::read(repaired.root.join("common/a.txt")).unwrap(), b"data");
    assert_eq!(repaired.fingerprint, f.mount(true).fingerprint);
}
#[test]
fn metadata_index_rejects_cache_inside_source_before_creating_it() {
    let f = Fixture::new();
    f.write("common/a.txt", b"data");
    let forbidden = f.game.join("forbidden/cache");
    assert!(mount_with_mode(&f.game, &forbidden, false).is_err());
    assert!(!forbidden.exists());
}
#[test]
fn fast_metadata_tradeoff_is_caught_by_full_verify() {
    let f = Fixture::new();
    f.write("common/a.txt", b"first");
    let original = f.mount(false);
    let path = f.game.join("common/a.txt");
    let time = std::fs::metadata(&path).unwrap().modified().unwrap();
    std::fs::write(&path, b"other").unwrap();
    std::fs::OpenOptions::new().write(true).open(&path).unwrap().set_times(std::fs::FileTimes::new().set_modified(time)).unwrap();
    let fast = f.mount(false);
    assert_eq!(fast.fingerprint, original.fingerprint);
    let verified = f.mount(true);
    assert_ne!(verified.fingerprint.simulation_digest, original.fingerprint.simulation_digest);
}
#[test]
fn concurrent_fast_mounts_share_lock_and_publish_same_tree() {
    let f = Fixture::new();
    f.write("common/a.txt", b"data");
    let source = f.game.clone();
    let cache = f.cache.clone();
    let barrier = Arc::new(std::sync::Barrier::new(4));
    let threads = (0..4)
        .map(|_| {
            let source = source.clone();
            let cache = cache.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                mount_with_mode(&source, &cache, false).unwrap()
            })
        })
        .collect::<Vec<_>>();
    let mounts = threads.into_iter().map(|t| t.join().unwrap()).collect::<Vec<_>>();
    for mounted in &mounts {
        assert_eq!(mounted.root, mounts[0].root);
        assert_eq!(mounted.fingerprint, mounts[0].fingerprint);
        assert_eq!(std::fs::read(mounted.root.join("common/a.txt")).unwrap(), b"data");
    }
}
#[test]
#[ignore = "child process invoked by cross-cwd publication test"]
fn cross_cwd_worker() {
    let Some(source) = std::env::var_os("AOWW_INCREMENTAL_WORKER_SOURCE") else { return };
    let cache = PathBuf::from(std::env::var_os("AOWW_INCREMENTAL_WORKER_CACHE").unwrap());
    let output = PathBuf::from(std::env::var_os("AOWW_INCREMENTAL_WORKER_OUTPUT").unwrap());
    let ready = PathBuf::from(std::env::var_os("AOWW_INCREMENTAL_WORKER_READY").unwrap());
    let gate = PathBuf::from(std::env::var_os("AOWW_INCREMENTAL_WORKER_GATE").unwrap());
    std::fs::write(ready, b"ready").unwrap();
    let started = Instant::now();
    while !gate.is_file() {
        assert!(started.elapsed() < std::time::Duration::from_secs(30));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let mounted = mount_with_mode(Path::new(&source), &cache, false).unwrap();
    std::fs::write(
        output,
        serde_json::to_vec(&(mounted.root, crate::data_mount::fingerprint::DataFingerprintSerde::from(&mounted.fingerprint))).unwrap(),
    )
    .unwrap();
}
#[test]
fn separate_processes_and_cwds_share_publication_lock() {
    let f = Fixture::new();
    f.write("common/a.txt", b"data");
    let executable = std::env::current_exe().unwrap();
    let mut workers = Vec::new();
    let gate = f.base.join("go");
    for number in 0..2 {
        let cwd = f.base.join(format!("cwd{number}"));
        std::fs::create_dir_all(&cwd).unwrap();
        let output = f.base.join(format!("result{number}.json"));
        let ready = f.base.join(format!("ready{number}"));
        let child = std::process::Command::new(&executable)
            .current_dir(cwd)
            .args(["data_mount::cache::incremental_tests::cross_cwd_worker", "--exact", "--ignored"])
            .env("AOWW_INCREMENTAL_WORKER_SOURCE", &f.game)
            .env("AOWW_INCREMENTAL_WORKER_CACHE", &f.cache)
            .env("AOWW_INCREMENTAL_WORKER_OUTPUT", &output)
            .env("AOWW_INCREMENTAL_WORKER_READY", &ready)
            .env("AOWW_INCREMENTAL_WORKER_GATE", &gate)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        // Drain both children immediately, including while the parent waits for
        // ready files. A child holding the publication lock must never block
        // on a full output pipe while the parent waits for the other child.
        let collector = std::thread::spawn(move || child.wait_with_output());
        workers.push((collector, output, ready));
    }
    let started = Instant::now();
    while workers.iter().any(|(_, _, ready)| !ready.is_file()) {
        assert!(started.elapsed() < std::time::Duration::from_secs(30));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    std::fs::write(gate, b"go").unwrap();
    let results: Vec<(PathBuf, DataFingerprint)> = workers
        .into_iter()
        .map(|(collector, output, _)| {
            let captured = collector.join().expect("cross-cwd output collector panicked").expect("cross-cwd worker output capture failed");
            assert!(
                captured.status.success(),
                "cross-cwd worker failed: {}\nstdout:\n{}\nstderr:\n{}",
                captured.status,
                String::from_utf8_lossy(&captured.stdout),
                String::from_utf8_lossy(&captured.stderr)
            );
            let (root, fp): (PathBuf, crate::data_mount::fingerprint::DataFingerprintSerde) =
                serde_json::from_slice(&std::fs::read(output).unwrap()).unwrap();
            (root, DataFingerprint::from(fp))
        })
        .collect();
    assert_eq!(results[0], results[1]);
    assert_eq!(std::fs::read(results[0].0.join("common/a.txt")).unwrap(), b"data");
}

#[test]
fn one_changed_file_hashes_only_the_miss_and_matches_full() {
    let f = Fixture::new();
    f.write("common/a.txt", b"a");
    f.write("common/b.txt", b"unchanged");
    let old = f.mount(false);
    f.write("common/a.txt", b"new distinct bytes");
    let fast = f.mount(false);
    assert_ne!(fast.fingerprint.simulation_digest, old.fingerprint.simulation_digest);
    assert_eq!(reads().hashes, 1, "only changed source file should be hashed during the cold new tree copy");
    assert_eq!(fast.fingerprint, f.mount(true).fingerprint);
}
#[test]
#[ignore = "cancellation child invoked by parent test"]
fn cancellation_worker() {
    let Some(case) = std::env::var_os("AOWW_CANCEL_CASE") else { return };
    let case = case.to_string_lossy();
    let f = Fixture::new();
    let flag = Arc::new(std::sync::atomic::AtomicBool::new(case == "before"));
    let arm = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let observed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let callback = {
        let flag = flag.clone();
        let arm = arm.clone();
        let observed = observed.clone();
        Arc::new(move |p: super::super::MountProgress| {
            if p.stage == "copy_bytes" && arm.load(Ordering::Acquire) {
                observed.store(true, Ordering::Release);
                flag.store(true, Ordering::Release);
            }
        })
    };
    super::super::configure_mount(super::super::MountOptions {
        verify_data: false,
        progress: Some(callback),
        cancelled: Some(flag.clone()),
    })
    .unwrap();
    f.write("common/a.txt", vec![3; 1024 * 1024]);
    if case == "before" {
        assert!(mount_with_mode(&f.game, &f.cache, false).unwrap_err().contains("cancelled"));
        assert!(!f.cache.exists());
        return;
    }
    if case == "copy" {
        let original = f.mount(false);
        let index = std::fs::read_dir(&f.cache)
            .unwrap()
            .flatten()
            .map(|x| x.path())
            .find(|p| p.to_string_lossy().ends_with(".source-index.json"))
            .unwrap();
        let index_before = std::fs::read(&index).unwrap();
        f.write("common/a.txt", vec![7; 2 * 1024 * 1024]);
        arm.store(true, Ordering::Release);
        assert!(mount_with_mode(&f.game, &f.cache, false).unwrap_err().contains("cancelled"));
        assert!(observed.load(Ordering::Acquire));
        assert_eq!(std::fs::read(&index).unwrap(), index_before);
        assert_eq!(std::fs::read(original.root.join("common/a.txt")).unwrap(), vec![3; 1024 * 1024]);
        assert!(!std::fs::read_dir(&f.cache).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains("staging-")));
        arm.store(false, Ordering::Release);
        flag.store(false, Ordering::Release);
        assert_eq!(std::fs::read(f.mount(false).root.join("common/a.txt")).unwrap(), vec![7; 2 * 1024 * 1024]);
    } else if case == "lock" {
        std::fs::create_dir_all(&f.cache).unwrap();
        let mut name = Sha256::new();
        name.field(f.game.canonicalize().unwrap().to_string_lossy().as_bytes());
        let path = f.cache.join(format!("{}.source-index.json", name.hex()));
        let held = cache_publication_lock(&path).unwrap();
        let source = f.game.clone();
        let cache = f.cache.clone();
        let worker = std::thread::spawn(move || mount_with_mode(&source, &cache, false));
        std::thread::sleep(std::time::Duration::from_millis(150));
        flag.store(true, Ordering::Release);
        assert!(worker.join().unwrap().unwrap_err().contains("cancelled"));
        drop(held);
        flag.store(false, Ordering::Release);
        assert!(f.mount(false).root.is_dir());
    } else {
        panic!("unknown cancellation case");
    }
}
#[test]
fn cancellation_before_and_during_copy_and_lock_wait_releases_resources() {
    let executable = std::env::current_exe().unwrap();
    for case in ["before", "copy", "lock"] {
        let output = std::process::Command::new(&executable)
            .args(["data_mount::cache::incremental_tests::cancellation_worker", "--exact", "--ignored", "--nocapture"])
            .env("AOWW_CANCEL_CASE", case)
            .output()
            .unwrap();
        assert!(output.status.success(), "{case}: {}", String::from_utf8_lossy(&output.stderr));
    }
}
#[test]
fn nested_materialization_profile_keeps_parent_phase() {
    let outer = DataProfile::new("materialize");
    assert_eq!(PROFILE_STAGE.with(|s| s.get()), Some("materialize"));
    {
        let inner = DataProfile::new("cache_hash");
        assert!(!inner.announced);
        assert_eq!(PROFILE_STAGE.with(|s| s.get()), Some("materialize"));
    }
    assert_eq!(PROFILE_STAGE.with(|s| s.get()), Some("materialize"));
    drop(outer);
    assert_eq!(PROFILE_STAGE.with(|s| s.get()), None);
}
#[test]
fn publish_retry_is_bounded_and_only_retries_windows_transient_codes() {
    let from = Path::new("from");
    let to = Path::new("to");
    for code in [5, 32, 33] {
        let mut attempts = 0;
        let mut delays = Vec::new();
        rename_retry_with(
            from,
            to,
            true,
            |_, _| {
                attempts += 1;
                if attempts < 3 { Err(std::io::Error::from_raw_os_error(code)) } else { Ok(()) }
            },
            |d| delays.push(d),
        )
        .unwrap();
        assert_eq!(attempts, 3);
        assert_eq!(delays.len(), 2);
        let mut attempts = 0;
        let mut delays = Vec::new();
        let failure = rename_retry_with(
            from,
            to,
            true,
            |_, _| {
                attempts += 1;
                Err(std::io::Error::from_raw_os_error(code))
            },
            |d| delays.push(d),
        )
        .unwrap_err();
        assert_eq!(failure.attempts, 8);
        assert_eq!(attempts, 8);
        assert_eq!(delays.iter().map(|d| d.as_millis()).sum::<u128>(), 1730);
    }
    let mut calls = 0;
    let err = rename_retry_with(
        from,
        to,
        true,
        |_, _| {
            calls += 1;
            Err(std::io::Error::from_raw_os_error(2))
        },
        |_| panic!("permanent failure must not retry"),
    )
    .unwrap_err();
    assert_eq!(calls, 1);
    assert_eq!(err.error.raw_os_error(), Some(2));
    let mut calls = 0;
    let _ = rename_retry_with(
        from,
        to,
        false,
        |_, _| {
            calls += 1;
            Err(std::io::Error::from_raw_os_error(5))
        },
        |_| panic!("non-Windows must not retry"),
    );
    assert_eq!(calls, 1);
}
#[test]
fn failed_publish_restores_previous_cache_and_preserves_staging() {
    let f = Fixture::new();
    let root = f.cache.join("existing");
    let staging = f.cache.join("staging");
    let backup = f.cache.join("backup");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&staging).unwrap();
    std::fs::write(root.join("old"), b"old").unwrap();
    std::fs::write(staging.join("new"), b"new").unwrap();
    let result = publish_tree_with(&root, &staging, &backup, |from, to| {
        if from == staging.as_path() {
            Err(RenameFailure { error: std::io::Error::from_raw_os_error(5), attempts: 8 })
        } else {
            std::fs::rename(from, to).map_err(|error| RenameFailure { error, attempts: 1 })
        }
    });
    assert!(result.unwrap_err().contains("os error Some(5)"));
    assert_eq!(std::fs::read(root.join("old")).unwrap(), b"old");
    assert!(staging.join("new").exists());
    assert!(!backup.exists());
}
#[test]
fn failed_rollback_leaves_recoverable_backup() {
    let f = Fixture::new();
    let root = f.cache.join("existing");
    let staging = f.cache.join("staging");
    let backup = f.cache.join("backup");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&staging).unwrap();
    std::fs::write(root.join("old"), b"old").unwrap();
    let result = publish_tree_with(&root, &staging, &backup, |from, to| {
        if from == staging.as_path() || from == backup.as_path() {
            Err(RenameFailure { error: std::io::Error::from_raw_os_error(5), attempts: 8 })
        } else {
            std::fs::rename(from, to).map_err(|error| RenameFailure { error, attempts: 1 })
        }
    });
    assert!(result.unwrap_err().contains("old cache retained"));
    assert_eq!(std::fs::read(backup.join("old")).unwrap(), b"old");
}
#[test]
fn cancellation_during_commit_cannot_interrupt_between_backup_and_publish() {
    let f = Fixture::new();
    let root = f.cache.join("existing");
    let staging = f.cache.join("staging");
    let backup = f.cache.join("backup");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&staging).unwrap();
    std::fs::write(root.join("old"), b"old").unwrap();
    std::fs::write(staging.join("new"), b"new").unwrap();
    let mut cancellation_requested = false;
    publish_tree_with(&root, &staging, &backup, |from, to| {
        let result = std::fs::rename(from, to).map_err(|error| RenameFailure { error, attempts: 1 });
        if from == root.as_path() && result.is_ok() {
            cancellation_requested = true;
        }
        result
    })
    .unwrap();
    assert!(cancellation_requested);
    assert_eq!(std::fs::read(root.join("new")).unwrap(), b"new");
    assert!(!backup.exists());
}
#[test]
fn collected_file_is_rechecked_before_cached_reuse_or_hashing() {
    let f = Fixture::new();
    f.write("common/a.txt", b"before");
    INDEX.with(|slot| {
        *slot.borrow_mut() = Some(IncrementalContext {
            index: Index { schema: 1, ..Default::default() },
            verify: false,
            touched: HashSet::new(),
            reads: ContentReads::default(),
        })
    });
    let mut files = collect_loose(&f.game, true).unwrap();
    f.write("common/a.txt", b"changed length after directory enumeration");
    let err = indexed_hash_resources(&mut files).unwrap_err();
    assert!(err.contains("changed before hashing"));
    INDEX.with(|slot| {
        slot.borrow_mut().take();
    });
}
#[test]
fn indexed_and_unindexed_collection_preserve_names_sizes_and_order() {
    let f = Fixture::new();
    f.write("common/z.txt", b"z");
    f.write("history/a.txt", b"alpha");
    let serial = collect_loose(&f.game, true).unwrap();
    INDEX.with(|slot| {
        *slot.borrow_mut() = Some(IncrementalContext {
            index: Index { schema: 1, ..Default::default() },
            verify: false,
            touched: HashSet::new(),
            reads: ContentReads::default(),
        })
    });
    let indexed = collect_loose(&f.game, true).unwrap();
    INDEX.with(|slot| {
        slot.borrow_mut().take();
    });
    let fields = |files: Vec<Resource>| files.into_iter().map(|f| (f.name, f.size)).collect::<Vec<_>>();
    assert_eq!(fields(serial), fields(indexed));
}
