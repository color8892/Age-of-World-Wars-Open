//! Shared errors at the public save and load boundaries.

use std::fmt;
use std::io;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveOperation {
    Read,
    Write,
    StageBackup,
    PublishBackup,
}

#[derive(Debug)]
pub enum SaveError {
    /// The file could not be read or atomically written.
    Io { operation: SaveOperation, path: PathBuf, source: io::Error },
    /// The file's header, schema, or state failed validation.
    Invalid(String),
    /// Written by another engine version; development builds never read or migrate old saves.
    Version { found: u32, expected: u32 },
    /// The save is intact but was made with different game data (map, countries, techs, events or tables).
    GameDataMismatch(String),
    /// The current world could not be encoded as a valid save.
    Encode(String),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { operation, path, source } => {
                let action = match operation {
                    SaveOperation::StageBackup => return write!(f, "主存檔未更新，暫存備份 {} 失敗：{source}", path.display()),
                    SaveOperation::PublishBackup => return write!(f, "主存檔已更新，備份 {} 未更新：{source}", path.display()),
                    SaveOperation::Read => "讀取",
                    SaveOperation::Write => "寫入",
                };
                write!(f, "{action} {} 失敗：{source}", path.display())
            }
            Self::Invalid(message) | Self::GameDataMismatch(message) | Self::Encode(message) => f.write_str(message),
            Self::Version { found, expected } => {
                write!(f, "{}", aoww_save::BinError::VersionMismatch { found: *found, expected: *expected })
            }
        }
    }
}

impl std::error::Error for SaveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Invalid(_) | Self::Version { .. } | Self::GameDataMismatch(_) | Self::Encode(_) => None,
        }
    }
}

impl From<SaveError> for String {
    fn from(error: SaveError) -> Self {
        error.to_string()
    }
}

impl From<aoww_save::BinError> for SaveError {
    fn from(error: aoww_save::BinError) -> Self {
        match error {
            aoww_save::BinError::VersionMismatch { found, expected } => Self::Version { found, expected },
            aoww_save::BinError::CountMismatch | aoww_save::BinError::GameDataMismatch => Self::GameDataMismatch(error.to_string()),
            other => Self::Invalid(other.to_string()),
        }
    }
}

#[cfg(test)]
#[path = "error_unit_tests.rs"]
mod unit_tests;
