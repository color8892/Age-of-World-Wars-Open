//! Compact binary save files. One `Bin` walks a value's fields in both
//! directions — writing them, or reading them back — so every field list is
//! written once and can never drift apart between saving and loading.

#[cfg(feature = "test-support")]
use aoww_save_io::strip_trailer;
#[cfg(any(test, feature = "test-support"))]
use aoww_save_io::with_trailer;
pub(crate) use aoww_save_io::write_autosave;
pub use aoww_save_io::{SaveError, SaveOperation, read, write};
#[cfg(any(test, feature = "test-support"))]
use aoww_save_io::{TRAILER_LEN, TRAILER_MAGIC};

#[path = "save_serde.rs"]
mod serde_sections;
pub(crate) use serde_sections::serde_saveable;

pub use aoww_save::{Bin, Header, Saveable};

/// The current supported file version, also available to App-side validation.
pub fn version() -> u32 {
    aoww_save::VERSION
}

pub use aoww_country::missions::ActiveMission;

/// Test helpers for suites that build or tamper with a payload by hand: they go through the same
/// seal/verify functions as the real reader and writer, so the trailer check itself stays strict.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn seal(payload: Vec<u8>) -> Vec<u8> {
    with_trailer(payload)
}

#[cfg(any(test, feature = "test-support"))]
/// Re-seals a file whose payload was edited in place: drops the now-stale trailer and seals again.
pub fn reseal(mut file: Vec<u8>) -> Vec<u8> {
    let split = file.len().checked_sub(TRAILER_LEN).expect("test save carries a trailer");
    assert_eq!(&file[split..split + TRAILER_MAGIC.len()], TRAILER_MAGIC, "test save carries a trailer");
    file.truncate(split);
    seal(file)
}

#[cfg(feature = "test-support")]
pub(crate) fn unseal(file: Vec<u8>) -> Vec<u8> {
    strip_trailer(file).expect("test save carries a valid trailer")
}
