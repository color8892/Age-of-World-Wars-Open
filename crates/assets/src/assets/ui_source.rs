//! Which interface layout the GUI reads: the original install's `interface/`
//! and fonts, or our own `ui/` directory.
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum UiSource {
    /// Layouts, sprite definitions and fonts from the game data directory.
    #[default]
    Original,
    /// The project's own `ui/` directory (`interface/` and `fonts/`).
    Own,
}

impl UiSource {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "original" => Ok(Self::Original),
            "own" => Ok(Self::Own),
            _ => Err(format!("unknown ui source {value} (use original or own)")),
        }
    }
}

/// The directory holding `interface/` and the font files for `source`.
pub fn layout_root<'a>(source: UiSource, game_dir: &'a Path, ui_dir: &'a Path) -> &'a Path {
    match source {
        UiSource::Original => game_dir,
        UiSource::Own => ui_dir,
    }
}

static SELECTED: OnceLock<(UiSource, PathBuf)> = OnceLock::new();

/// Chosen once at startup from the command line; later calls are ignored.
/// Nothing selects a source in tests, so they keep reading the original layout.
pub fn select(source: UiSource, ui_dir: PathBuf) {
    let _ = SELECTED.set((source, ui_dir));
}

pub fn active() -> (UiSource, PathBuf) {
    SELECTED.get().cloned().unwrap_or_default()
}

/// The selected layout root for `game_dir`, and whether it is our own `ui/`.
pub fn active_root(game_dir: &Path) -> (PathBuf, bool) {
    let (source, ui_dir) = active();
    (layout_root(source, game_dir, &ui_dir).to_owned(), source == UiSource::Own)
}

/// `ui/` beside the executable or in a parent directory (a repository checkout),
/// else `./ui`.
pub fn default_ui_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        for ancestor in parent.ancestors() {
            let ui = ancestor.join("ui");
            if ui.join("interface").is_dir() {
                return ui;
            }
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")).join("ui")
}

#[cfg(test)]
#[path = "ui_source_unit_tests.rs"]
mod tests;
