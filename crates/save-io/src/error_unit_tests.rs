use crate::{SaveError, SaveOperation};
use std::error::Error;
use std::io;
use std::path::PathBuf;

#[test]
fn display_formats_each_save_error_variant() {
    let read_err = SaveError::Io {
        operation: SaveOperation::Read,
        path: PathBuf::from("saves/test.aoww"),
        source: io::Error::new(io::ErrorKind::NotFound, "missing file"),
    };
    let read_msg = read_err.to_string();
    assert!(read_msg.contains("讀取"), "{read_msg}");
    assert!(read_msg.contains("test.aoww"), "{read_msg}");
    assert!(read_msg.contains("missing file"), "{read_msg}");

    let write_err = SaveError::Io {
        operation: SaveOperation::Write,
        path: PathBuf::from("saves/out.aoww"),
        source: io::Error::new(io::ErrorKind::PermissionDenied, "locked"),
    };
    let write_msg = write_err.to_string();
    assert!(write_msg.contains("寫入"), "{write_msg}");
    assert!(write_msg.contains("out.aoww"), "{write_msg}");
    assert!(write_msg.contains("locked"), "{write_msg}");

    assert_eq!(SaveError::Invalid("bad header".into()).to_string(), "bad header");
    assert_eq!(SaveError::GameDataMismatch("wrong map".into()).to_string(), "wrong map");
    assert_eq!(SaveError::Encode("encode failed".into()).to_string(), "encode failed");

    let ver = SaveError::Version { found: 7, expected: 12 };
    let expected_ver = aoww_save::BinError::VersionMismatch { found: 7, expected: 12 }.to_string();
    assert_eq!(ver.to_string(), expected_ver);
}

#[test]
fn error_source_exposes_only_io_inner_error() {
    let io_err = SaveError::Io {
        operation: SaveOperation::Read,
        path: PathBuf::from("a.aoww"),
        source: io::Error::new(io::ErrorKind::InvalidData, "corrupt"),
    };
    assert!(io_err.source().is_some());
    assert!(SaveError::Invalid("x".into()).source().is_none());
    assert!(SaveError::Version { found: 1, expected: 2 }.source().is_none());
    assert!(SaveError::GameDataMismatch("x".into()).source().is_none());
    assert!(SaveError::Encode("x".into()).source().is_none());
}

#[test]
fn from_save_error_for_string_uses_display() {
    let err = SaveError::Invalid("corrupted section".into());
    let s: String = err.into();
    assert_eq!(s, "corrupted section");
}

#[test]
fn from_bin_error_maps_variants_to_save_error_categories() {
    let version = SaveError::from(aoww_save::BinError::VersionMismatch { found: 3, expected: 9 });
    assert!(matches!(version, SaveError::Version { found: 3, expected: 9 }));

    let count_mismatch = SaveError::from(aoww_save::BinError::CountMismatch);
    assert!(matches!(count_mismatch, SaveError::GameDataMismatch(_)));

    let data_mismatch = SaveError::from(aoww_save::BinError::GameDataMismatch);
    assert!(matches!(data_mismatch, SaveError::GameDataMismatch(_)));

    for bin_err in [
        aoww_save::BinError::TooSmall,
        aoww_save::BinError::NotASave,
        aoww_save::BinError::Truncated,
        aoww_save::BinError::TrailingBytes(4),
        aoww_save::BinError::InvalidUtf8,
        aoww_save::BinError::Invalid("bad field".into()),
    ] {
        let converted = SaveError::from(bin_err);
        assert!(matches!(converted, SaveError::Invalid(_)), "unexpected variant: {converted:?}");
    }
}
