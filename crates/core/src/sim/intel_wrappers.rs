//! Thin re-exports and `CORE_INTEL_HOST` wrappers for `aoww-sim-intel`, preserving `aoww_core::sim::*`
//! signatures for `crates/core`, `crates/query`, `src/`, and the `crates/core/src/sim/intel/*_tests.rs` suite.

mod intel_core;
pub use intel_core::*;
mod operatives;
pub use operatives::*;
mod raids_ops;
pub use raids_ops::*;
