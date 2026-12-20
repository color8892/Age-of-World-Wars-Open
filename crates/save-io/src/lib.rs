//! Sealed save files, independent of the world and simulation.
use std::path::Path;
mod error;
mod file;
pub use error::{SaveError, SaveOperation};

/// Marks the integrity trailer: `payload || MAGIC || sha256_hex(payload)`.
pub const TRAILER_MAGIC: &[u8; 8] = b"AOWWSUM1";
pub const TRAILER_LEN: usize = TRAILER_MAGIC.len() + 64;

pub fn with_trailer(mut bytes: Vec<u8>) -> Vec<u8> {
    let digest = aoww_data::fingerprint::sha256_hex(&bytes);
    bytes.extend_from_slice(TRAILER_MAGIC);
    bytes.extend_from_slice(digest.as_bytes());
    bytes
}

/// Strips and verifies the trailer. A flipped or cut byte anywhere in the payload is
/// reported before the codec sees it, so damage cannot load as a plausible world.
pub fn strip_trailer(mut bytes: Vec<u8>) -> Result<Vec<u8>, SaveError> {
    let damaged = |why: &str| SaveError::Invalid(format!("存檔完整性校驗失敗：{why}"));
    let Some(split) = bytes.len().checked_sub(TRAILER_LEN) else {
        return Err(damaged("文件太短"));
    };
    let (payload, trailer) = bytes.split_at(split);
    let (magic, digest) = trailer.split_at(TRAILER_MAGIC.len());
    if magic != TRAILER_MAGIC {
        return Err(damaged("缺少校驗尾部"));
    }
    if digest != aoww_data::fingerprint::sha256_hex(payload).as_bytes() {
        return Err(damaged("內容與校驗值不符"));
    }
    bytes.truncate(split);
    Ok(bytes)
}

/// Stage and sync a complete save before replacing the destination, with the
/// integrity trailer appended. A failed staging write does not truncate the previous save.
pub fn write(path: &Path, bytes: Vec<u8>) -> Result<(), SaveError> {
    file::write(path, &with_trailer(bytes)).map_err(|source| SaveError::Io {
        operation: SaveOperation::Write,
        path: path.to_owned(),
        source,
    })
}

/// Only the GUI autosave slot rotates. Never promote a truncated or corrupt
/// primary over the recovery copy, or follow a link out of the save directory.
pub fn write_autosave(path: &Path, previous: &Path, payload: Vec<u8>) -> Result<(), SaveError> {
    write_autosave_with(path, previous, payload, |from, to| std::fs::rename(from, to))
}

fn write_autosave_with(
    path: &Path,
    previous: &Path,
    payload: Vec<u8>,
    publish_backup: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
) -> Result<(), SaveError> {
    let unreadable = |source| SaveError::Io { operation: SaveOperation::Read, path: path.to_owned(), source };
    match std::fs::symlink_metadata(path) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return write(path, payload),
        Err(err) => return Err(unreadable(err)),
        Ok(meta) if !meta.is_file() => return Err(SaveError::Invalid(format!("Invalid autosave path {}", path.display()))),
        Ok(_) => {}
    }
    let bytes = std::fs::read(path).map_err(unreadable)?;
    let Ok(old) = strip_trailer(bytes) else { return write(path, payload) };
    file::rotate(previous, &with_trailer(old), || file::write(path, &with_trailer(payload)), publish_backup).map_err(
        |(operation, source)| SaveError::Io {
            operation,
            path: if operation == SaveOperation::Write { path } else { previous }.to_owned(),
            source,
        },
    )
}

/// Reads the file's payload for `Bin::reader`, after verifying its integrity trailer.
pub fn read(path: &Path) -> Result<Vec<u8>, SaveError> {
    let bytes = std::fs::read(path).map_err(|source| SaveError::Io { operation: SaveOperation::Read, path: path.to_owned(), source })?;
    strip_trailer(bytes)
}

#[cfg(test)]
mod trailer_tests;
