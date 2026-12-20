/// `AOWW_DATA_DIR` if set, else the project game-data directory.
pub fn default_game_dir() -> std::path::PathBuf {
    if let Some(path) = std::env::var_os("AOWW_DATA_DIR") {
        return std::path::PathBuf::from(path);
    }
    if let Ok(exe) = std::env::current_exe() {
        for parent in exe.ancestors().skip(1) {
            let candidate = parent.join("game-data");
            if candidate.join("map/definition.csv").is_file() {
                return candidate;
            }
        }
    }
    // Cargo runs this crate's unit tests from crates/mount rather than the
    // application directory. Resolve the same repository install in both cases.
    #[cfg(any(test, debug_assertions))]
    let candidate = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../game-data");
    #[cfg(any(test, debug_assertions))]
    if candidate.join("map/definition.csv").is_file() {
        return candidate;
    }
    std::path::PathBuf::from("game-data")
}

/// Content-pack root for the game itself, first usable of: `AOWW_DATA_DIR`; a
/// `content/own/` (with `pack.txt`) in the executable's directory or any parent;
/// else [`default_game_dir`] (the original install, development only).
/// Tests that need the original install keep calling `default_game_dir`.
pub fn default_pack_dir() -> std::path::PathBuf {
    let exe = std::env::current_exe().ok();
    resolve_pack_dir(std::env::var_os("AOWW_DATA_DIR"), exe.as_deref()).unwrap_or_else(default_game_dir)
}

pub fn resolve_pack_dir(env: Option<std::ffi::OsString>, exe: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    if let Some(path) = env {
        return Some(path.into());
    }
    exe?.ancestors().skip(1).map(|parent| parent.join("content/own")).find(|candidate| candidate.join("pack.txt").is_file())
}

#[cfg(test)]
#[path = "directories_tests.rs"]
mod tests;
