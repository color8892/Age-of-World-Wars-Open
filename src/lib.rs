//! Application and GUI library consuming the independently compiled simulation core.
#![allow(clippy::needless_range_loop, clippy::inconsistent_digit_grouping, clippy::too_many_arguments, clippy::type_complexity)]

/// The launcher and the application test executable each install this
/// allocator. Linking the library alone leaves that choice to its caller.
#[cfg(feature = "app")]
pub use mimalloc::MiMalloc as AppAllocator;

#[cfg(all(test, feature = "app"))]
#[global_allocator]
static TEST_ALLOC: AppAllocator = AppAllocator;

// Keep the JSON-lines channel clean while preserving ordinary CLI output.
#[cfg(feature = "app")]
macro_rules! println {
    ($($arg:tt)*) => {
        if crate::automation::enabled() { std::eprintln!($($arg)*); }
        else { std::println!($($arg)*); }
    };
}

// Compatibility paths for front ends; core sources compile only in aoww-core.
#[cfg(test)]
pub(crate) use aoww_core::testkit;
#[allow(unused_imports)]
pub(crate) use aoww_core::{
    aces, aircraft_catalog, aircraft_data, aircraft_design_draft, aircraft_design_validation, aircraft_service_runtime, buildings,
    characters, country_ai, data_mount, decisions, default_game_dir, default_pack_dir, defines, diplomacy, doctrines, equipment, events,
    game_data, game_rules, history_oob, ideas_data, intel_visibility, intelligence, land_tactics_catalog, land_tactics_runtime, map, mio,
    modifiers, naval_repair_scheduler, naval_ship_catalog, naval_ship_combat, naval_ship_runtime, occupation_laws, on_actions,
    operative_mission_rules, operative_recruitment_pool, operative_recruitment_runtime, opinions, pack, pdx, raids, save, script,
    sea_passage, sea_route, sim, special_projects, strategic_regions, tag_aliases, targeted_decision_candidates, targeted_decision_data,
    targeted_decision_runtime, tech, technology_sharing, terrain, units_data,
};
#[cfg(feature = "app")]
pub(crate) use aoww_query::{map_colors, view};
pub mod client_rules;
pub use client_rules as query;

#[cfg(feature = "app")]
pub(crate) use aoww_assets::assets;
#[cfg(feature = "app")]
pub(crate) mod automation;
#[cfg(feature = "app")]
pub(crate) mod cli;
#[cfg(feature = "app")]
pub(crate) mod cpu;
#[cfg(feature = "app")]
mod entry;
#[cfg(feature = "app")]
pub(crate) use aoww_query::eval;
#[cfg(feature = "gui")]
pub(crate) mod gpu;
#[cfg(feature = "app")]
pub(crate) mod player;
#[cfg(feature = "app")]
pub(crate) mod render;
#[cfg(feature = "app")]
pub(crate) mod replay;
#[cfg(feature = "app")]
pub(crate) mod runner;
#[cfg(feature = "app")]
pub use entry::run;

// Focus localisation is an app concern; definitions and evaluation stay core.
pub(crate) mod focus {
    #[allow(unused_imports)]
    pub use aoww_core::focus::*;

    /// A country tag's name for scripted localisation; other scopes are unknown.
    #[cfg(feature = "app")]
    pub fn tag_name(loc: &crate::assets::loc::Loc, scope: &str) -> Option<String> {
        let is_tag = scope.len() == 3 && scope.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
        let name = loc.resolve(scope);
        (is_tag && name != scope).then_some(name)
    }

    /// Localise a focus name, preserving the existing unresolved-key fallback.
    #[cfg(feature = "app")]
    pub fn display_name(loc: &crate::assets::loc::Loc, id: &str) -> String {
        let n = loc.resolve(id);
        let out = crate::assets::scripted_loc::fill(&n, &|scope| tag_name(loc, scope));
        if out.is_empty() || n == id { id.split_once('_').map_or(id, |x| x.1).replace('_', " ") } else { out }
    }
}
