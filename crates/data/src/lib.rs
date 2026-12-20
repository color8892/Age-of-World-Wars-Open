//! Data loading and pure selectors, independent of World and application code.
#![allow(clippy::needless_range_loop, clippy::inconsistent_digit_grouping, clippy::too_many_arguments, clippy::type_complexity)]

pub mod aces;
pub mod aircraft_catalog;
pub mod aircraft_data;
pub mod aircraft_design_draft;
pub mod aircraft_design_validation;
pub mod army_ability_data;
pub mod bop;
pub mod buildings;
pub mod characters;
pub mod country_declaration;
pub mod decisions;
pub mod defines;
pub mod doctrines;
pub mod equipment;
pub mod events;
pub mod faction_rules;
pub mod fingerprint;
pub mod focus;
pub mod game_rules;
pub mod history_oob;
pub mod ideas_data;
pub mod leader_expiry_data;
pub mod license_data;
pub mod map;
pub mod mio;
pub mod modifiers;
pub mod numeric_constants;
pub mod occupation_identity;
pub mod occupation_laws;
pub mod on_actions;
pub mod operative_mission_rules;
pub mod opinions;
pub mod pack;
pub mod peace_data;
pub mod raids;
pub mod resources;
pub mod sea_passage;
pub mod special_projects;
pub mod strategic_regions;
pub mod tag_aliases;
pub mod targeted_decision_data;
pub mod tech;
pub mod technology_sharing;
pub mod technology_sharing_groups;
pub mod terrain;
pub mod unit_medals;
pub mod units_data;
pub mod world_data;

mod pdx {
    pub use aoww_script::*;

    /// Native fixtures are opt-in; missing required data is a failure.
    #[cfg(test)]
    pub(crate) fn test_game_dir() -> Option<std::path::PathBuf> {
        let dir = std::env::var_os("AOWW_DATA_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../game-data"));
        if dir.join("map/definition.csv").is_file() {
            return Some(dir);
        }
        assert!(
            !cfg!(feature = "real-data-tests") && std::env::var_os("AOWW_REQUIRE_DATA").is_none(),
            "required native game data missing at {}",
            dir.display()
        );
        eprintln!("skipped: no native game data at {} (set AOWW_DATA_DIR)", dir.display());
        None
    }
}

#[cfg(test)]
mod hostile_input_tests;
