//! Core runtime integration tests.
#[cfg(windows)]
#[global_allocator]
static TEST_ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[path = "core_runtime/data_mount/mod.rs"]
mod data_mount;
#[path = "core_runtime/focus/mod.rs"]
mod focus;
#[path = "core_runtime/script/mod.rs"]
mod script;
#[path = "core_runtime/sim/mod.rs"]
mod sim;
#[path = "core_runtime/special_projects/mod.rs"]
mod special_projects;
#[path = "core_runtime/tech/mod.rs"]
mod tech;
#[path = "core_runtime/testkit/mod.rs"]
mod testkit;
