//! Thin re-export wrappers preserving `crate::sim::*` paths for modules moved to `aoww-sim-naval-air`.

mod air_core;
pub use air_core::*;
mod air_ops;
pub use air_ops::*;
mod air_designs;
pub use air_designs::*;
mod missiles_nuclear;
pub use missiles_nuclear::*;
mod naval_ops;
pub use naval_ops::*;
mod naval_carrier_air;
pub use naval_carrier_air::*;
mod naval_fleets;
pub use naval_fleets::*;
mod naval_ships_inv;
pub use naval_ships_inv::*;
mod naval_logistics;
pub use naval_logistics::*;
