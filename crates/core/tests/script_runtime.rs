//! Script runtime integration tests.
#[cfg(windows)]
#[global_allocator]
static TEST_ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

pub use aoww_core::*;
#[path = "script_runtime/script/mod.rs"]
pub mod script;
