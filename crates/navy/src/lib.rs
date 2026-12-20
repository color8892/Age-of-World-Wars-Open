//! Isolated naval catalog, runtime and pure repair allocation.
#![allow(clippy::too_many_arguments)]
pub use aoww_script as pdx;
pub mod naval_admiral;
pub mod naval_condition;
pub mod naval_engagement_policy;
pub mod naval_force;
pub mod naval_hold;
pub mod naval_invasion;
pub mod naval_mines;
pub mod naval_navigation;
pub mod naval_organization;
pub mod naval_repair_scheduler;
pub mod naval_search;
pub mod naval_search_stats_cache;
pub mod naval_ship_catalog;
pub mod naval_ship_combat;
pub mod naval_ship_runtime;
pub mod naval_ships;
pub mod naval_support;
mod save;

pub use naval_force::NavalForce;
