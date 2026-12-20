//! Air combat attributes of the aircraft the game files define.
//!
//! Parsing and projection live in [`aoww_data::aircraft_data`]; this module
//! adapts `AirWingType` and `aoww_air_combat::AirStats` for `aoww-core`.

pub use aoww_air_combat::AirStats;
pub use aoww_world::aircraft_data::{AircraftData, TechUnlockSource};
