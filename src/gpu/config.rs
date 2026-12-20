//! Persistent game settings (`aoww-settings.txt` next to the executable):
//! window mode, size, vsync and language. The settings window edits them and
//! the next launch picks them up.

use std::path::{Path, PathBuf};
pub const SINGLEPLAYER_KEYS: [&str; 5] =
    ["ingameclock", "always_show_regions", "lock_map_tooltip", "nato_counters_active", "pause_on_popup_active"];

/// How the window sits on the desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WindowMode {
    #[default]
    Windowed,
    Borderless,
    Fullscreen,
}

impl WindowMode {
    /// The next mode in the settings window's cycle.
    pub fn next(self) -> WindowMode {
        match self {
            WindowMode::Windowed => WindowMode::Borderless,
            WindowMode::Borderless => WindowMode::Fullscreen,
            WindowMode::Fullscreen => WindowMode::Windowed,
        }
    }

    /// The previous mode in the settings window's cycle.
    pub fn prev(self) -> WindowMode {
        match self {
            WindowMode::Windowed => WindowMode::Fullscreen,
            WindowMode::Borderless => WindowMode::Windowed,
            WindowMode::Fullscreen => WindowMode::Borderless,
        }
    }

    fn parse(s: &str) -> Option<WindowMode> {
        match s {
            "windowed" => Some(WindowMode::Windowed),
            "borderless" => Some(WindowMode::Borderless),
            "fullscreen" => Some(WindowMode::Fullscreen),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            WindowMode::Windowed => "windowed",
            WindowMode::Borderless => "borderless",
            WindowMode::Fullscreen => "fullscreen",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// Clock UTC, all region labels, fixed map-tooltip position, NATO generic
    /// unit symbol, pause on notification. Not World/save state.
    pub singleplayer: [bool; 5],
    pub mode: WindowMode,
    /// Window size in logical pixels for the windowed mode.
    pub size: (u32, u32),
    pub vsync: bool,
    /// Localisation folder, e.g. `simp_chinese`.
    pub language: String,
    /// Alert kinds the player dismissed (`war`, `equipment`, `supply`, ...).
    pub dismissed_alerts: Vec<String>,
    /// Map features switched off in the settings window's video page
    /// (`trees`, `buildings`, `units`, `rivers`, `weather`).
    pub disabled_features: Vec<String>,
    /// Display gamma (1.0 = as authored).
    pub gamma: f32,
    /// Autosave every N campaign days (0 = off).
    pub autosave_days: u32,
    /// Pans the map when the cursor touches a screen edge.
    pub corner_scrolling: bool,
    /// Keyboard/corner panning speed multiplier.
    pub pan_speed: f32,
    /// The wheel's zoom-out factor per step.
    pub zoom_step: f32,
    /// Requested UI scale; active viewport may fit it down in small windows.
    pub ui_scale: f32,
    pub audio_master: f32,
    pub audio_music: f32,
    pub audio_effects: f32,
    pub audio_events: bool,
    /// Optional local media root; no original media is copied or redistributed.
    pub audio_root: Option<PathBuf>,
    /// Name of the content pack `play` mounts when no `--game`, `--pack` or environment variable chooses one.
    pub pack: Option<String>,
    pub graphics: super::graphics::Graphics,
    /// Accepted exclusive rate in milliHz. A loaded/requested 0 selects the
    /// highest advertised exact-size mode, then accepted Config stores real Hz.
    /// Windowed/borderless store 0 and follow desktop.
    pub refresh_millihertz: u32,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            singleplayer: [false; 5],
            mode: WindowMode::Windowed,
            size: (1600, 900),
            vsync: true,
            language: "simp_chinese".into(),
            dismissed_alerts: Vec::new(),
            disabled_features: Vec::new(),
            gamma: 1.0,
            autosave_days: 30,
            corner_scrolling: true,
            pan_speed: 1.0,
            zoom_step: 0.87,
            ui_scale: 1.0,
            audio_master: 0.8,
            audio_music: 0.5,
            audio_effects: 0.7,
            audio_events: true,
            audio_root: None,
            pack: None,
            graphics: Default::default(),
            refresh_millihertz: 0,
        }
    }
}

/// `aoww-settings.txt` next to the executable (`target/release` for a Cargo
/// Release run), or the working directory if that cannot be found.
pub fn settings_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("aoww-settings.txt")))
        .unwrap_or_else(|| PathBuf::from("aoww-settings.txt"))
}

impl Config {
    /// Reads the settings file; any missing or malformed file gives the
    /// defaults for the missing pieces.
    pub fn load(path: &Path) -> Config {
        let mut c = Config::default();
        let Ok(text) = std::fs::read_to_string(path) else { return c };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            match k {
                "ingameclock" | "always_show_regions" | "lock_map_tooltip" | "nato_counters_active" | "pause_on_popup_active" => {
                    let Some(i) = SINGLEPLAYER_KEYS.iter().position(|key| *key == k) else { continue };
                    if matches!(v, "yes" | "no")
                        && let Some(slot) = c.singleplayer.get_mut(i)
                    {
                        *slot = v == "yes";
                    }
                }
                "mode" => c.mode = WindowMode::parse(v).unwrap_or(c.mode),
                "size" => {
                    if let Some((w, h)) = v.split_once('x')
                        && let (Ok(w), Ok(h)) = (w.trim().parse(), h.trim().parse())
                    {
                        c.size = (w, h);
                    }
                }
                "vsync" => c.vsync = v != "no",
                "language" => c.language = v.to_owned(),
                "dismissed_alerts" => {
                    c.dismissed_alerts = v.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect();
                }
                "disabled_features" => {
                    c.disabled_features = v.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect();
                }
                "gamma" => c.gamma = v.parse().ok().filter(|g| (0.5..=2.0).contains(g)).unwrap_or(c.gamma),
                "autosave" => c.autosave_days = v.parse().unwrap_or(c.autosave_days),
                "corner_scrolling" => c.corner_scrolling = v != "no",
                "pan_speed" => c.pan_speed = v.parse().ok().filter(|f| (0.25..=4.0).contains(f)).unwrap_or(c.pan_speed),
                "audio_master" => c.audio_master = super::audio_engine::volume(v.parse().unwrap_or(f32::NAN), c.audio_master),
                "audio_music" => c.audio_music = super::audio_engine::volume(v.parse().unwrap_or(f32::NAN), c.audio_music),
                "audio_effects" => c.audio_effects = super::audio_engine::volume(v.parse().unwrap_or(f32::NAN), c.audio_effects),
                "audio_events" => c.audio_events = v != "no",
                "audio_root" => c.audio_root = (!v.is_empty()).then(|| PathBuf::from(v)),
                "pack" => c.pack = (aoww_assets::pack_select::validate_name(v).is_ok()).then(|| v.to_owned()),
                "ui_scale" => c.ui_scale = super::ui_scale::validated(v.parse().unwrap_or(f32::NAN)),
                "multisample" => c.graphics.samples = v.parse().ok().filter(|n| [1, 2, 4, 8].contains(n)).unwrap_or(c.graphics.samples),
                "texture_quality" => c.graphics.texture = v.parse().ok().filter(|n| *n <= 2).unwrap_or(c.graphics.texture),
                "full_map_res" => c.graphics.full_map_res = v == "yes",
                "hq_shaders" => c.graphics.hq_shaders = v != "no",
                "cities" => c.graphics.cities = v != "no",
                "shadows" => c.graphics.shadows = v == "yes",
                "water_reflections" => c.graphics.water_reflections = v != "no",
                "refresh_millihertz" => c.refresh_millihertz = v.parse().unwrap_or(c.refresh_millihertz),
                "zoom_step" => c.zoom_step = v.parse().ok().filter(|f| (0.5..=0.98).contains(f)).unwrap_or(c.zoom_step),
                _ => {}
            }
        }
        c
    }

    /// Writes the settings file, overwriting the old one.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let root = self.audio_root.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        if root.contains(['\n', '\r']) {
            return Err("audio_root contains a line break".into());
        }
        let audio = self.audio_gains();
        let pack = self.pack.as_deref().unwrap_or_default();
        if !pack.is_empty() && aoww_assets::pack_select::validate_name(pack).is_err() {
            return Err(format!("pack name {pack:?} is not a valid pack name"));
        }
        let mut text = format!(
            "mode = {}\nsize = {}x{}\nvsync = {}\nlanguage = {}\ndismissed_alerts = {}\ndisabled_features = {}\ngamma = {:.2}\nautosave = {}\ncorner_scrolling = {}\npan_speed = {:.2}\nzoom_step = {:.2}\nui_scale = {:.2}\naudio_master = {}\naudio_music = {}\naudio_effects = {}\naudio_events = {}\naudio_root = {}\npack = {}\n",
            self.mode.name(),
            self.size.0,
            self.size.1,
            if self.vsync { "yes" } else { "no" },
            self.language,
            self.dismissed_alerts.join(","),
            self.disabled_features.join(","),
            self.gamma,
            self.autosave_days,
            if self.corner_scrolling { "yes" } else { "no" },
            self.pan_speed,
            self.zoom_step,
            super::ui_scale::validated(self.ui_scale),
            audio.master,
            audio.music,
            audio.effects,
            if audio.events { "yes" } else { "no" },
            root,
            pack,
        );
        for (key, on) in SINGLEPLAYER_KEYS.iter().zip(self.singleplayer) {
            text.push_str(&format!("{key} = {}\n", if on { "yes" } else { "no" }));
        }
        let text = format!(
            "{text}multisample = {}\ntexture_quality = {}\nfull_map_res = {}\nhq_shaders = {}\ncities = {}\nshadows = {}\nwater_reflections = {}\nrefresh_millihertz = {}\n",
            self.graphics.samples,
            self.graphics.texture,
            if self.graphics.full_map_res { "yes" } else { "no" },
            if self.graphics.hq_shaders { "yes" } else { "no" },
            if self.graphics.cities { "yes" } else { "no" },
            if self.graphics.shadows { "yes" } else { "no" },
            if self.graphics.water_reflections { "yes" } else { "no" },
            self.refresh_millihertz
        );
        std::fs::write(path, text).map_err(|e| format!("寫入 {} 失敗：{e}", path.display()))
    }
}

#[cfg(test)]
#[path = "config_unit_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "config_ui_scale_config_tests.rs"]
mod ui_scale_config_tests;

#[cfg(test)]
#[path = "config_audio_config_tests.rs"]
mod audio_config_tests;

#[cfg(test)]
#[path = "config_graphics_config_tests.rs"]
mod graphics_config_tests;
