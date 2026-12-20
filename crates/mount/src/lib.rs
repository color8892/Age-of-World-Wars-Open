//! Content mounting and fingerprinting independent of the simulation.
#![forbid(unsafe_code)]
pub mod data_mount;
pub mod directories;

pub const ORIGINAL_DATA_ENABLED: bool = cfg!(any(feature = "original-data", feature = "real-data-tests"));
