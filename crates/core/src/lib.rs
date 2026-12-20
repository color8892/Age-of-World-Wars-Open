//! Headless simulation and semantic queries, with stable data-module reexports.
// Index loops and hundredth-unit literals match the retained simulation source.
// Existing `thread_local!` blocks already use `const { ... }`; clippy 1.100 still flags them.
#![allow(
    clippy::needless_range_loop,
    clippy::inconsistent_digit_grouping,
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::missing_const_for_thread_local
)]

/// Simulation diagnostics ("X refused", "unresolved Y"): one seam instead of scattered `eprintln!`.
/// By default the text goes to stderr; a front end or a test can install a sink with
/// [`set_diagnostic_sink`]. Defined before the modules so every module can use it.
macro_rules! diag {
    ($($arg:tt)*) => { $crate::emit_diagnostic(format_args!($($arg)*)) };
}

mod ai_runtime;
pub use ai_runtime::{ai_ready, install_ai};
pub use aoww_data::aces;
pub use aoww_data::aircraft_catalog;
pub mod aircraft_data;
pub(crate) mod cache_mode;
pub use aoww_air_service as aircraft_service_runtime;
pub use aoww_data::aircraft_design_draft;
pub use aoww_data::aircraft_design_validation;
pub use aoww_data::bop;
pub use aoww_data::buildings;
pub mod characters;
pub mod country_ai;
pub mod data_mount;
pub mod decisions;
pub mod defines;
pub mod diplomacy;
pub use aoww_data::doctrines;
pub mod equipment;
pub mod events;
pub use aoww_data::faction_rules;
pub mod focus;
pub mod game_data;
pub mod game_rules;
pub use aoww_data::history_oob;
pub use aoww_sim_personnel::start_tables;
pub mod ideas_data;
pub mod intel_visibility;
pub mod intelligence;
pub use aoww_data::leader_expiry_data;
pub use aoww_tactics::land_tactics_catalog;
pub use aoww_tactics::land_tactics_runtime;
pub mod map;
pub use aoww_data::mio;
pub mod modifiers;
pub mod naval_ship_combat;
pub use aoww_data::occupation_identity;
pub use aoww_data::occupation_laws;
pub use aoww_data::pack;
pub use aoww_data::unit_medals;
pub mod occupation_runtime;
pub mod occupation_thresholds;
pub mod on_actions;
pub use aoww_data::operative_mission_rules;
pub use aoww_operatives::{operative_recruitment_pool, operative_recruitment_runtime};
pub(crate) mod atomic_slices;
pub(crate) mod id_hash;
pub use aoww_data::opinions;
pub use aoww_data::raids;
pub mod save;
pub mod script;
pub use aoww_data::sea_passage;
pub mod sea_route;
pub mod sim;
pub mod special_projects;
pub use aoww_data::strategic_regions;
pub use aoww_data::tag_aliases;
pub use aoww_sim_politics::{targeted_decision_candidates, targeted_decision_runtime};
pub mod targeted_decision_data;
pub mod tech;
pub use aoww_data::technology_sharing;
pub use aoww_data::terrain;
pub use aoww_data::units_data;

pub mod pdx {
    pub use aoww_script::*;
}
pub use aoww_navy::{naval_repair_scheduler, naval_ship_catalog, naval_ship_runtime};

// Process output routing is not simulation state. The app enables stderr while
// its JSON-lines automation channel owns stdout; ordinary CLI status stays stdout.
static STATUS_TO_STDERR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_status_to_stderr(enabled: bool) {
    STATUS_TO_STDERR.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

static DIAGNOSTIC_SINK: std::sync::RwLock<Option<fn(&str)>> = std::sync::RwLock::new(None);

/// Routes simulation diagnostics to `sink` instead of stderr (`None` restores stderr).
pub fn set_diagnostic_sink(sink: Option<fn(&str)>) {
    *DIAGNOSTIC_SINK.write().unwrap_or_else(std::sync::PoisonError::into_inner) = sink;
}

#[doc(hidden)]
pub fn emit_diagnostic(message: std::fmt::Arguments<'_>) {
    let sink = *DIAGNOSTIC_SINK.read().unwrap_or_else(std::sync::PoisonError::into_inner);
    match sink {
        Some(sink) => sink(&message.to_string()),
        None => std::eprintln!("{message}"),
    }
}

pub(crate) fn status_message(message: std::fmt::Arguments<'_>) {
    if STATUS_TO_STDERR.load(std::sync::atomic::Ordering::Relaxed) {
        std::eprintln!("{message}");
    } else {
        std::println!("{message}");
    }
}

#[cfg(any(test, feature = "test-support"))]
pub mod testkit;

pub use aoww_mount::directories::{default_game_dir, default_pack_dir};

mod util;

/// SHA-256 for evidence provenance over supplied bytes.
pub fn sha256_hex(data: &[u8]) -> String {
    util::sha256_hex(data)
}
