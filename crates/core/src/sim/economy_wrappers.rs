// Thin wrapper modules delegating to `aoww_sim_economy` with `&CORE_ECONOMY_HOST`.
// Preserves all existing `crate::sim::*` module paths and function signatures.

mod licenses_mio;
pub use licenses_mio::*;
mod market_lend_lease;
pub use market_lend_lease::*;
mod equipment;
pub use equipment::*;
mod runtime_buildings;
pub use runtime_buildings::*;
