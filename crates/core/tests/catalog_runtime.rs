//! Catalog runtime integration tests.
#[cfg(windows)]
#[global_allocator]
static TEST_ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

pub use aoww_core::*;
#[path = "catalog_runtime/country_ai/mod.rs"]
pub mod country_ai;
#[path = "catalog_runtime/defines/mod.rs"]
pub mod defines;
#[path = "catalog_runtime/equipment/mod.rs"]
pub mod equipment;
#[path = "catalog_runtime/focus/mod.rs"]
pub mod focus;
#[path = "catalog_runtime/game_data/mod.rs"]
pub mod game_data;
#[path = "catalog_runtime/id_hash/mod.rs"]
pub mod id_hash;
#[path = "catalog_runtime/map/mod.rs"]
pub mod map;
#[path = "catalog_runtime/modifiers/mod.rs"]
pub mod modifiers;
#[path = "catalog_runtime/save/mod.rs"]
pub mod save;
#[path = "catalog_runtime/util/mod.rs"]
pub mod util;

#[path = "catalog_runtime/air_wing_sizes.rs"]
mod air_wing_sizes;
#[path = "catalog_runtime/cache_mode_tests.rs"]
mod cache_mode_tests;
#[path = "catalog_runtime/on_actions.rs"]
pub mod on_actions;
#[path = "catalog_runtime/testkit/mod.rs"]
pub mod testkit;
