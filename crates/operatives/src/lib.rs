//! Operative recruitment: the native candidate pool and its runtime state.
//! Core owns the World adapters, operative events and save wiring and
//! reexports these modules at their original `aoww_core` paths.

mod command_error;
pub mod operative_recruitment_pool;
pub mod operative_recruitment_runtime;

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
