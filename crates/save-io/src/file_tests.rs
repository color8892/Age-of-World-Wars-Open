use super::{AtomicU64, File, Ordering, PathBuf, PendingSave, TEMP_ATTEMPTS, Write, fs, io, write, write_with};
use std::cell::Cell;

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

pub(crate) struct TestDir(pub(crate) PathBuf);
impl TestDir {
    pub(crate) fn new() -> Self {
        for _ in 0..TEMP_ATTEMPTS {
            let n = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("aoww-save-io-test-{}-{n}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create test directory: {error}"),
            }
        }
        panic!("cannot reserve test directory");
    }
    fn target(&self) -> PathBuf {
        self.0.join("game.aoww")
    }
    fn entry_count(&self) -> usize {
        fs::read_dir(&self.0).unwrap().count()
    }
}
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn injected(message: &str) -> io::Error {
    io::Error::other(message.to_owned())
}

#[test]
fn failed_primary_commit_keeps_both_generations() {
    let dir = TestDir::new();
    let older = dir.0.join("previous.aoww");
    write(&older, b"older").unwrap();
    write(&dir.target(), b"old").unwrap();
    let result = super::rotate(
        &older,
        b"old",
        || write_with(&dir.target(), |file| file.write_all(b"new"), File::sync_all, |_, _| Err(injected("primary rename"))),
        |from, to| fs::rename(from, to),
    );
    assert_eq!(result.unwrap_err().0, crate::SaveOperation::Write);
    assert_eq!(fs::read(dir.target()).unwrap(), b"old");
    assert_eq!(fs::read(older).unwrap(), b"older");
    assert_eq!(dir.entry_count(), 2);
}

#[test]
fn creates_new_save_without_staging_residue() {
    let dir = TestDir::new();
    write(&dir.target(), b"complete new save").unwrap();
    assert_eq!(fs::read(dir.target()).unwrap(), b"complete new save");
    assert_eq!(dir.entry_count(), 1);
}

#[test]
fn replaces_existing_save_with_exact_bytes() {
    let dir = TestDir::new();
    fs::write(dir.target(), b"previous longer save contents").unwrap();
    write(&dir.target(), b"new").unwrap();
    assert_eq!(fs::read(dir.target()).unwrap(), b"new");
    assert_eq!(dir.entry_count(), 1);
}

#[test]
fn old_save_remains_visible_until_commit() {
    let dir = TestDir::new();
    fs::write(dir.target(), b"old").unwrap();
    let synced = Cell::new(false);
    write_with(
        &dir.target(),
        |file| file.write_all(b"new"),
        |file| {
            assert_eq!(fs::read(dir.target()).unwrap(), b"old");
            file.sync_all()?;
            synced.set(true);
            Ok(())
        },
        |from, to| {
            assert!(synced.get());
            assert_eq!(from.parent(), to.parent());
            assert_ne!(from, to);
            assert_eq!(fs::read(from).unwrap(), b"new");
            assert_eq!(fs::read(to).unwrap(), b"old");
            fs::rename(from, to)
        },
    )
    .unwrap();
    assert_eq!(fs::read(dir.target()).unwrap(), b"new");
}

#[test]
fn partial_write_failure_keeps_previous_save() {
    let dir = TestDir::new();
    fs::write(dir.target(), b"old").unwrap();
    let result = write_with(
        &dir.target(),
        |file| {
            file.write_all(b"partial")?;
            Err(injected("injected write failure"))
        },
        |_| panic!("must not sync after failed write"),
        |_, _| panic!("must not replace after failed write"),
    );
    assert!(result.unwrap_err().to_string().contains("write failure"));
    assert_eq!(fs::read(dir.target()).unwrap(), b"old");
    assert_eq!(dir.entry_count(), 1);
}

#[test]
fn sync_failure_keeps_previous_save() {
    let dir = TestDir::new();
    fs::write(dir.target(), b"old").unwrap();
    let result = write_with(
        &dir.target(),
        |file| file.write_all(b"new"),
        |_| Err(injected("injected sync failure")),
        |_, _| panic!("must not replace after failed sync"),
    );
    assert!(result.unwrap_err().to_string().contains("sync failure"));
    assert_eq!(fs::read(dir.target()).unwrap(), b"old");
    assert_eq!(dir.entry_count(), 1);
}

#[test]
fn rename_failure_keeps_previous_save_without_delete_fallback() {
    let dir = TestDir::new();
    fs::write(dir.target(), b"old").unwrap();
    let result = write_with(&dir.target(), |file| file.write_all(b"new"), File::sync_all, |_, _| Err(injected("injected rename failure")));
    assert!(result.unwrap_err().to_string().contains("rename failure"));
    assert_eq!(fs::read(dir.target()).unwrap(), b"old");
    assert_eq!(dir.entry_count(), 1);
}

#[test]
fn failed_first_save_does_not_publish_partial_file() {
    let dir = TestDir::new();
    let result = write_with(
        &dir.target(),
        |file| {
            file.write_all(b"partial")?;
            Err(injected("write failure"))
        },
        File::sync_all,
        |from, to| fs::rename(from, to),
    );
    assert!(result.is_err());
    assert!(!dir.target().exists());
    assert_eq!(dir.entry_count(), 0);
}

#[test]
fn temp_creation_never_truncates_or_removes_existing_file() {
    let dir = TestDir::new();
    let occupied = dir.0.join("occupied.tmp");
    fs::write(&occupied, b"belongs to another writer").unwrap();
    assert!(matches!(PendingSave::create_at(occupied.clone()), Err(ref e) if e.kind() == io::ErrorKind::AlreadyExists));
    assert_eq!(fs::read(occupied).unwrap(), b"belongs to another writer");
    assert_eq!(dir.entry_count(), 1);
}

#[test]
fn unwinding_during_staging_keeps_old_file_and_cleans_temp() {
    let dir = TestDir::new();
    fs::write(dir.target(), b"old").unwrap();
    let result = std::panic::catch_unwind(|| {
        let _ = write_with(
            &dir.target(),
            |file| {
                file.write_all(b"partial")?;
                panic!("injected staging panic");
            },
            File::sync_all,
            |from, to| fs::rename(from, to),
        );
    });
    assert!(result.is_err());
    assert_eq!(fs::read(dir.target()).unwrap(), b"old");
    assert_eq!(dir.entry_count(), 1);
}

#[test]
fn missing_parent_is_reported_without_creating_directories() {
    let dir = TestDir::new();
    let target = dir.0.join("missing").join("save.aoww");
    assert!(write(&target, b"new").is_err());
    assert_eq!(dir.entry_count(), 0);
}

#[test]
fn directory_destination_is_rejected_without_mutation() {
    let dir = TestDir::new();
    fs::create_dir(dir.target()).unwrap();
    fs::write(dir.target().join("keep"), b"existing").unwrap();
    assert!(write(&dir.target(), b"new").is_err());
    assert_eq!(fs::read(dir.target().join("keep")).unwrap(), b"existing");
    assert_eq!(dir.entry_count(), 1);
}

#[test]
fn read_only_destination_is_not_bypassed_by_directory_permissions() {
    let dir = TestDir::new();
    fs::write(dir.target(), b"old").unwrap();
    let original = fs::metadata(dir.target()).unwrap().permissions();
    let mut protected = original.clone();
    protected.set_readonly(true);
    fs::set_permissions(dir.target(), protected).unwrap();
    let result = write(&dir.target(), b"new");
    fs::set_permissions(dir.target(), original).unwrap();
    assert!(matches!(result, Err(ref e) if e.kind() == io::ErrorKind::PermissionDenied));
    assert_eq!(fs::read(dir.target()).unwrap(), b"old");
    assert_eq!(dir.entry_count(), 1);
}

#[test]
fn replaces_longer_save_with_empty_payload_without_trailing_bytes() {
    let dir = TestDir::new();
    write(&dir.target(), b"previous contents").unwrap();
    write(&dir.target(), b"").unwrap();
    assert!(fs::read(dir.target()).unwrap().is_empty());
    write(&dir.target(), b"restored").unwrap();
    assert_eq!(fs::read(dir.target()).unwrap(), b"restored");
    assert_eq!(dir.entry_count(), 1);
}

#[test]
fn unicode_and_space_paths_round_trip() {
    let dir = TestDir::new();
    let target = dir.0.join("测试 存档.aoww");
    write(&target, b"unicode path").unwrap();
    assert_eq!(fs::read(target).unwrap(), b"unicode path");
    assert_eq!(dir.entry_count(), 1);
}
