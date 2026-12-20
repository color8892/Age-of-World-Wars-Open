//! Industry runtime integration tests.
#[cfg(windows)]
#[global_allocator]
static TEST_ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

pub use aoww_core::*;
#[path = "industry_runtime/sim/mod.rs"]
pub mod sim;
