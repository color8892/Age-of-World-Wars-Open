//! Same-directory staged save writes. No World, save schema or external dependency.
//!
//! The destination is never opened with truncation and is never deleted as a
//! fallback. Only a fully written, synced and closed temporary file is renamed
//! over it. Rename errors are reported, including Windows sharing violations.
//! This is not a backup system or a guarantee against power loss: parent-directory
//! durability and unusual/network filesystem semantics are outside this contract.
//! The caller must own the save directory and serialize writes to the same path.

use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
const TEMP_ATTEMPTS: usize = 128;

/// Owns only the file created by this instance; never removes a pre-existing file.
struct PendingSave {
    path: Option<PathBuf>,
    file: Option<File>,
}

impl PendingSave {
    fn create_at(path: PathBuf) -> io::Result<Self> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        let file = options.open(&path)?;
        Ok(Self { path: Some(path), file: Some(file) })
    }

    fn create(parent: &Path, target_name: &OsStr) -> io::Result<Self> {
        for _ in 0..TEMP_ATTEMPTS {
            let serial = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let name = format!(".aoww-save-{}-{serial}.tmp", std::process::id());
            // Even a user-selected filename resembling our temporary name must
            // not become visible before the staging write is complete.
            if OsStr::new(&name) == target_name {
                continue;
            }
            match Self::create_at(parent.join(name)) {
                Ok(pending) => return Ok(pending),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::new(io::ErrorKind::AlreadyExists, "cannot reserve a unique save staging file"))
    }

    fn commit(mut self, target: &Path, replace: impl FnOnce(&Path, &Path) -> io::Result<()>) -> io::Result<()> {
        // Close our handle before rename so we do not create a sharing conflict
        // ourselves on Windows. Errors before this point still own the staging file.
        drop(self.file.take());
        let Some(temporary) = self.path.as_deref() else {
            return Err(io::Error::other("pending save missing staging path"));
        };
        replace(temporary, target)?;
        self.path = None;
        Ok(())
    }
}

impl Drop for PendingSave {
    fn drop(&mut self) {
        drop(self.file.take());
        if let Some(path) = self.path.take() {
            // Best-effort cleanup; never mask the original I/O failure.
            let _ = fs::remove_file(path);
        }
    }
}

pub(super) fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_with(path, |file| file.write_all(bytes), File::sync_all, |from, to| fs::rename(from, to))
}

/// Stage and sync the recovery copy before attempting the primary commit.
/// Failure of the primary leaves both old slots intact. A later backup rename
/// failure is reported, with the new primary and older recovery copy retained.
pub(super) fn rotate(
    previous: &Path,
    bytes: &[u8],
    publish_primary: impl FnOnce() -> io::Result<()>,
    publish_backup: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> Result<(), (super::SaveOperation, io::Error)> {
    use super::SaveOperation;
    let mut stage = SaveOperation::StageBackup;
    write_with(
        previous,
        |file| file.write_all(bytes),
        File::sync_all,
        |from, to| {
            stage = SaveOperation::Write;
            publish_primary()?;
            stage = SaveOperation::PublishBackup;
            publish_backup(from, to)
        },
    )
    .map_err(|error| (stage, error))
}

// Explicit operation boundaries allow deterministic fault injection in unit
// tests, without process-global hooks or platform-dependent disk-full fixtures.
fn write_with(
    path: &Path,
    fill: impl FnOnce(&mut File) -> io::Result<()>,
    sync: impl FnOnce(&File) -> io::Result<()>,
    replace: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    if path.file_name().is_none() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "save path must name a file"));
    }
    // Resolve relative paths once. A later working-directory change must not
    // redirect the commit or the cleanup to a different location.
    let target = if path.is_absolute() { path.to_path_buf() } else { std::env::current_dir()?.join(path) };
    let parent = target.parent().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "save path has no parent"))?;
    let Some(name) = target.file_name() else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "save path must name a file"));
    };
    let permissions = match fs::symlink_metadata(&target) {
        Ok(metadata) => {
            // Rename replaces a directory entry, unlike fs::write which follows
            // a symlink. Refuse links/devices instead of silently changing that entry.
            if !metadata.file_type().is_file() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "save destination must be a regular file, not a link or directory",
                ));
            }
            let permissions = metadata.permissions();
            if permissions.readonly() {
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, "save destination is read-only"));
            }
            Some(permissions)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let mut pending = PendingSave::create(parent, name)?;
    let Some(file) = pending.file.as_mut() else {
        return Err(io::Error::other("new staging file is not open"));
    };
    fill(file)?;
    if let Some(permissions) = permissions {
        file.set_permissions(permissions)?;
    }
    sync(file)?;
    pending.commit(&target, replace)
}

#[cfg(test)]
#[path = "file_tests.rs"]
pub(crate) mod tests;
