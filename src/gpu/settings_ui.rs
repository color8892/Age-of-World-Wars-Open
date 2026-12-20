//! The in-game settings window (`menu_settings_ingame` from `settings.gui`),
//! opened from the pause menu and the main menu. Video options apply to the
//! live window right away and persist to the settings file.

use super::config::{Config, WindowMode};
use crate::assets::gui::{Element, Len, TextAlign};
use crate::assets::image::Image;
use crate::assets::ui::{Rect, Ui};
use std::collections::HashMap;

pub const PANEL: &str = "menu_settings_ingame";
/// Tab subwindows in the order of `settings_tab_1..4`.
const TABS: [&str; 4] = ["menu_settings_GAME", "menu_settings_VIDEO", "menu_settings_AUDIO", "menu_settings_CONTROLS"];

/// The video-page checkboxes wired to render features: (control, feature).
pub const FEATURE_BOXES: [(&str, &str); 5] = [
    ("trees_checkbox", "trees"),
    ("buildings_checkbox", "buildings"),
    ("units_checkbox", "units"),
    ("rivers_checkbox", "rivers"),
    ("weather_checkbox", "weather"),
];

/// Platform and network-only settings removed from this local-only build.
pub const ONLINE_CONTROLS: &[&str] = &[
    "allow_coop",
    "allow_hotjoin",
    "autosave_tocloud",
    "career_cloud_active",
    "enable_telemetry",
    "external_browser_active",
    "home_wiki_active",
];

/// Labels paired with the removed settings, including cloud autosave.
pub const ONLINE_LABELS: &[&str] = &[
    "autosave_tocloud_title",
    "allow_hotjoin_title",
    "career_cloud_title",
    "allow_coop_title",
    "enable_telemetry_title",
    "external_browser_title",
    "home_wiki_title",
];

pub const CHAT_ONLY: &[&str] = &[
    "accessibility_visual_alerts",
    "accessibility_visual_alerts_label",
    "accessibility_large_fonts",
    "accessibility_large_fonts_label",
    "accessibility_tts",
    "accessibility_tts_label",
    "accessibility_stt",
    "accessibility_stt_label",
    "accessibility_stt_shortcut",
    "accessibility_stt_shortcut_label",
    "accessibility_stt_shortcut_editbox_label",
    "stt_shortcut_editbox",
    "stt_shortcut_editbox_bg",
];
pub const SINGLEPLAYER_CONTROLS: [&str; 5] =
    ["accessibility_ingameclock", "always_show_regions", "lock_map_tooltip", "nato_counters_active", "pause_on_popup_active"];

/// Remove online settings and their labels from the loaded runtime layout.
pub fn remove_online_elements(windows: &mut HashMap<String, Element>) -> usize {
    let names: Vec<_> = ONLINE_CONTROLS.iter().chain(ONLINE_LABELS).chain(CHAT_ONLY).copied().collect();
    crate::assets::gui::remove_named_elements(windows, &names)
}

/// Supported single-player settings that remain visible and explain what is
/// missing. Platform/network-only settings are removed from the runtime GUI.
pub const UNSUPPORTED: &[&str] =
    &["RadioButton", "landslider_SliderButton", "landslider_TrackButton", "landslider_downButton", "landslider_upButton"];

fn unsupported_reason(name: &str) -> &'static str {
    if name.contains("volume") || name.starts_with("landslider_") {
        "此音訊設定尚未接入"
    } else if name.starts_with("accessibility_") {
        "此无障碍设置尚未实现"
    } else {
        "此设置项尚未实现"
    }
}

/// A change made in the settings window; the app applies it to the window,
/// the renderer and the settings file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    Singleplayer(usize, bool),
    Mode(WindowMode),
    Size((u32, u32)),
    Vsync(bool),
    UiScale(f32),
    Graphics(super::graphics::Graphics),
    RefreshRate(u32),
    /// A render feature switched on or off (`FEATURE_BOXES`).
    Feature(&'static str, bool),
    /// The autosave interval in days (0 = off), from `AUTOSAVE_STEPS`.
    Autosave(u32),
    /// Persist the selected UI language; the loaded asset tree changes next launch.
    Language(&'static str),
    /// The cursor panning the map at a screen edge.
    CornerScroll(bool),
    EventSounds(bool),
    /// A slider (`SLIDERS` index) moved to a 0..100 value.
    Slider(usize, f32),
    /// The window's apply button.
    Apply,
    Close,
    Notice(&'static str),
}

/// The autosave intervals the game page cycles through (days, localisation key).
pub const AUTOSAVE_STEPS: [(u32, &str); 4] =
    [(0, "ENGINE_AUTOSAVE_OFF"), (30, "ENGINE_AUTOSAVE_MONTHLY"), (7, "ENGINE_AUTOSAVE_WEEKLY"), (1, "ENGINE_AUTOSAVE_DAILY")];

/// The settings sliders wired to engine values, in `SLIDER_ORDER`:
/// gamma (0.8..1.25), scroll speed (pan ×0.5..×2) and zoom speed
/// (wheel step 0.97..0.77), then master/effects/music gain. All use 0..100.
pub const SLIDERS: [&str; 6] =
    ["gamma_slider", "scrollspeed_slider", "zoomspeed_slider", "mastervolume_slider", "effectvolume_slider", "musicvolume_slider"];

/// What clicking one of the window's controls does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Click {
    /// A control of the window itself (a tab switch), already applied here.
    Handled,
    /// A change the app must apply.
    Action(Action),
}

pub struct SettingsUi {
    pub singleplayer: [bool; 5],
    pub graphics: super::graphics::Graphics,
    pub sample_choices: Vec<u32>,
    pub refresh_choices: Vec<u32>,
    pub refresh_millihertz: u32,
    pub desktop_millihertz: Option<u32>,
    pub video_pending: bool,
    pub tab: usize,
    pub mode: WindowMode,
    /// Screen sizes to cycle through, the monitor's own modes when known.
    pub sizes: Vec<(u32, u32)>,
    pub size_idx: usize,
    pub vsync: bool,
    pub ui_scale: f32,
    /// Render features switched off (`FEATURE_BOXES`' feature names).
    pub disabled: Vec<String>,
    /// Index into `AUTOSAVE_STEPS`.
    pub autosave: usize,
    /// Index into the supported settings languages.
    pub language: usize,
    /// Panning at a screen edge.
    pub corner: bool,
    /// Slider positions on the game's 0..100 scale, in `SLIDERS` order.
    pub sliders: [f32; 6],
    pub event_sounds: bool,
}

impl SettingsUi {
    /// Opens on the first tab. `sizes` holds the monitor's supported modes if
    /// any; the current size is always part of the list.
    pub fn open(config: &Config, current: (u32, u32), mut sizes: Vec<(u32, u32)>) -> SettingsUi {
        if !sizes.contains(&current) {
            sizes.push(current);
        }
        if sizes.is_empty() {
            sizes.push(current);
        }
        sizes.sort_unstable_by_key(|&(w, h)| (std::cmp::Reverse(w), std::cmp::Reverse(h)));
        sizes.dedup();
        let size_idx = sizes.iter().position(|&s| s == current).unwrap_or(0);
        let autosave = AUTOSAVE_STEPS.iter().position(|&(d, _)| d == config.autosave_days).unwrap_or(1);
        let language = if config.language == "english" { 1 } else { 0 };
        let sliders = [
            (config.gamma - 0.8) / 0.45 * 100.0,
            (config.pan_speed - 0.5) / 1.5 * 100.0,
            (0.97 - config.zoom_step) / 0.22 * 100.0,
            config.audio_master * 100.0,
            config.audio_effects * 100.0,
            config.audio_music * 100.0,
        ];
        SettingsUi {
            singleplayer: config.singleplayer,
            graphics: config.graphics,
            sample_choices: vec![1],
            refresh_choices: vec![0],
            refresh_millihertz: config.refresh_millihertz,
            desktop_millihertz: None,
            video_pending: false,
            tab: 0,
            mode: config.mode,
            sizes,
            size_idx,
            vsync: config.vsync,
            ui_scale: super::ui_scale::validated(config.ui_scale),
            disabled: config.disabled_features.clone(),
            autosave,
            language,
            corner: config.corner_scrolling,
            sliders,
            event_sounds: config.audio_events,
        }
    }

    /// A slider's value from a click at map pixel `x`: the usable span is the
    /// slider's own width inside its 16-pixel borders.
    pub fn set_slider(&mut self, i: usize, x: f32, area: Rect) -> Action {
        const BORDER: f32 = 16.0;
        let usable = (area.w - 2.0 * BORDER).max(1.0);
        let v = ((x - area.x - BORDER) / usable * 100.0).clamp(0.0, 100.0);
        if let Some(slot) = self.sliders.get_mut(i) {
            *slot = v;
        }
        Action::Slider(i, v)
    }

    fn size(&self) -> (u32, u32) {
        self.sizes.get(self.size_idx).copied().unwrap_or((1600, 900))
    }

    /// A click on a control of this window: `None` if the click was elsewhere.
    pub fn click(&mut self, name: &str) -> Option<Click> {
        if let Some(i) = SINGLEPLAYER_CONTROLS.iter().position(|control| *control == name)
            && let Some(slot) = self.singleplayer.get_mut(i)
        {
            *slot = !*slot;
            return Some(Click::Action(Action::Singleplayer(i, *slot)));
        }
        match name {
            "settings_tab_1" => {
                self.tab = 0;
                Some(Click::Handled)
            }
            "settings_tab_2" => {
                self.tab = 1;
                Some(Click::Handled)
            }
            "settings_tab_3" => {
                self.tab = 2;
                Some(Click::Handled)
            }
            "settings_tab_4" => {
                self.tab = 3;
                Some(Click::Handled)
            }
            "decrease_mode_button" => {
                self.mode = self.mode.prev();
                Some(Click::Action(Action::Mode(self.mode)))
            }
            "increase_mode_button" => {
                self.mode = self.mode.next();
                Some(Click::Action(Action::Mode(self.mode)))
            }
            "decrease_resolution_button" if !self.sizes.is_empty() => {
                // The list is sorted biggest first: decreasing steps towards
                // the bigger index, increasing towards the front.
                self.size_idx = (self.size_idx + 1) % self.sizes.len();
                Some(Click::Action(Action::Size(self.size())))
            }
            "increase_resolution_button" if !self.sizes.is_empty() => {
                self.size_idx = (self.size_idx + self.sizes.len() - 1) % self.sizes.len();
                Some(Click::Action(Action::Size(self.size())))
            }
            "decrease_ui_scaling_button" | "increase_ui_scaling_button" => {
                let step = if name.starts_with("increase") { 1 } else { -1 };
                let index = (aoww_types::cast::f32_to_i32((self.ui_scale * 100.0).round()) + step * 5).clamp(80, 150);
                self.ui_scale = index as f32 / 100.0;
                Some(Click::Action(Action::UiScale(self.ui_scale)))
            }
            "increase_multisample_button" | "decrease_multisample_button" => {
                let values = &self.sample_choices;
                let at = values.iter().position(|&v| v == self.graphics.samples).unwrap_or(0);
                let delta = if name.starts_with("increase") { 1 } else { values.len().saturating_sub(1) };
                self.graphics.samples = values.get((at + delta) % values.len().max(1)).copied().unwrap_or(1);
                Some(Click::Action(Action::Graphics(self.graphics)))
            }
            "increase_tex_quality_button" | "decrease_tex_quality_button" => {
                self.graphics.texture =
                    if name.starts_with("increase") { self.graphics.texture.saturating_sub(1) } else { (self.graphics.texture + 1).min(2) };
                Some(Click::Action(Action::Graphics(self.graphics)))
            }
            "increase_refreshrate_button" | "decrease_refreshrate_button" => {
                if self.video_pending {
                    return Some(Click::Handled);
                }
                let values = &self.refresh_choices;
                let at = values.iter().position(|&v| v == self.refresh_millihertz).unwrap_or(0);
                let delta = if name.starts_with("increase") { 1 } else { values.len().saturating_sub(1) };
                self.refresh_millihertz = values.get((at + delta) % values.len().max(1)).copied().unwrap_or(0);
                Some(Click::Action(Action::RefreshRate(self.refresh_millihertz)))
            }
            "full_map_res_checkbox" | "hq_shaders_checkbox" | "cities_checkbox" | "shadows_checkbox" | "water_refl_checkbox" => {
                let value = match name {
                    "full_map_res_checkbox" => &mut self.graphics.full_map_res,
                    "hq_shaders_checkbox" => &mut self.graphics.hq_shaders,
                    "cities_checkbox" => &mut self.graphics.cities,
                    "shadows_checkbox" => &mut self.graphics.shadows,
                    _ => &mut self.graphics.water_reflections,
                };
                *value = !*value;
                Some(Click::Action(Action::Graphics(self.graphics)))
            }
            "vsync_checkbox" => {
                self.vsync = !self.vsync;
                Some(Click::Action(Action::Vsync(self.vsync)))
            }
            "trees_checkbox" | "buildings_checkbox" | "units_checkbox" | "rivers_checkbox" | "weather_checkbox" => {
                let (_name, feature) = *FEATURE_BOXES.iter().find(|(n, _)| *n == name)?;
                let now_on = self.disabled.iter().any(|f| f == feature);
                if now_on {
                    self.disabled.retain(|f| f != feature);
                } else {
                    self.disabled.push(feature.to_owned());
                }
                Some(Click::Action(Action::Feature(feature, now_on)))
            }
            "decrease_autosave_button" => {
                self.autosave = (self.autosave + AUTOSAVE_STEPS.len() - 1) % AUTOSAVE_STEPS.len();
                AUTOSAVE_STEPS.get(self.autosave).map(|&(v, _)| Click::Action(Action::Autosave(v)))
            }
            "increase_autosave_button" => {
                self.autosave = (self.autosave + 1) % AUTOSAVE_STEPS.len();
                AUTOSAVE_STEPS.get(self.autosave).map(|&(v, _)| Click::Action(Action::Autosave(v)))
            }
            "decrease_language_button" | "increase_language_button" => {
                self.language = 1 - self.language;
                LANGUAGES.get(self.language).map(|&(v, _)| Click::Action(Action::Language(v)))
            }
            "event_sounds_checkbox" => {
                self.event_sounds = !self.event_sounds;
                Some(Click::Action(Action::EventSounds(self.event_sounds)))
            }
            "corner_scrolling_checkbox" => {
                self.corner = !self.corner;
                Some(Click::Action(Action::CornerScroll(self.corner)))
            }
            // The sliders' stepper buttons, and their thumbs (a thumb click
            // without a track under the cursor changes nothing).
            name if name.ends_with("_landslider_upButton") || name.ends_with("_landslider_downButton") => {
                let i = SLIDERS.iter().position(|s| name.starts_with(s))?;
                let step = if name.ends_with("_upButton") { -1.0 } else { 1.0 };
                let slot = self.sliders.get_mut(i)?;
                *slot = (*slot + step).clamp(0.0, 100.0);
                Some(Click::Action(Action::Slider(i, *slot)))
            }
            name if SLIDERS.iter().any(|s| name.starts_with(s)) => Some(Click::Handled),
            "ui_scale_reset" => {
                self.ui_scale = 1.0;
                Some(Click::Action(Action::UiScale(1.0)))
            }
            "ApplyButton" => Some(Click::Action(Action::Apply)),
            "BackButton" => Some(Click::Action(Action::Close)),
            name if UNSUPPORTED.contains(&name) => Some(Click::Action(Action::Notice(unsupported_reason(name)))),
            _ => None,
        }
    }

    /// Sets up the per-draw overrides: the active tab's subwindow only, the
    /// mode and resolution readouts, the checkbox frame. The overrides stay
    /// in the `Ui` afterwards; they are inert while the window is not drawn
    /// and refreshed on the next open.
    pub fn prepare(&self, ui: &mut Ui) {
        for (i, tab) in TABS.iter().enumerate() {
            if i == self.tab {
                ui.hidden.remove(*tab);
            } else {
                ui.hidden.insert((*tab).to_owned());
            }
        }
        // Our own tab buttons show the open tab in their pressed frame.
        if ui.has_sprite("GFX_m3_button_tonal") {
            for i in 0..TABS.len() {
                ui.frame_overrides.insert(format!("settings_tab_{}", i + 1), if i == self.tab { 3 } else { 1 });
            }
        }
        let mode_key = match self.mode {
            WindowMode::Windowed => "SM_WINDOWED",
            WindowMode::Borderless => "SM_BORDERLESS",
            WindowMode::Fullscreen => "SM_FULLSCREEN",
        };
        let mode = ui.loc.text(mode_key);
        ui.text_overrides.insert(
            "mode_value".into(),
            if self.video_pending { ui.loc.template("ENGINE_WINDOW_PENDING", &[("MODE", &mode)]) } else { mode },
        );
        ui.text_overrides.insert("ui_scaling_value".into(), format!("{:.0}%", self.ui_scale * 100.0));
        let (w, h) = self.size();
        ui.text_overrides.insert("resolution_value".into(), format!("{w}x{h}"));
        if let Some(&(_, label)) = AUTOSAVE_STEPS.get(self.autosave) {
            ui.text_overrides.insert("autosave_value".into(), ui.loc.text(label));
        }
        if let Some(&(_, label)) = LANGUAGES.get(self.language) {
            ui.text_overrides.insert("language_value".into(), label.into());
        }
        for (control, on) in SINGLEPLAYER_CONTROLS.iter().zip(self.singleplayer) {
            ui.frame_overrides.insert((*control).into(), if on { 2 } else { 1 });
        }
        ui.text_overrides.insert("multisample_value".into(), format!("{}x", self.graphics.samples));
        let tex_label = match self.graphics.texture {
            0 => "ENGINE_TEXTURE_HIGH",
            1 => "ENGINE_TEXTURE_MEDIUM",
            _ => "ENGINE_TEXTURE_LOW",
        };
        ui.text_overrides.insert("tex_quality_value".into(), ui.loc.text(tex_label));
        let rate = |key, mhz: u32| ui.loc.template(key, &[("RATE", &format!("{:.1}", mhz as f64 / 1000.0))]);
        ui.text_overrides.insert(
            "refreshrate_value".into(),
            if self.video_pending {
                if self.refresh_millihertz > 0 {
                    rate("ENGINE_RATE_PENDING", self.refresh_millihertz)
                } else {
                    ui.loc.text("ENGINE_RATE_PENDING_DESKTOP")
                }
            } else if self.refresh_millihertz == 0 {
                self.desktop_millihertz.map_or_else(
                    || ui.loc.text("ENGINE_RATE_UNAVAILABLE"),
                    |r| rate(if self.mode == WindowMode::Fullscreen { "ENGINE_RATE_AUTO" } else { "ENGINE_RATE_DESKTOP" }, r),
                )
            } else {
                format!("{:.1}Hz", self.refresh_millihertz as f64 / 1000.0)
            },
        );
        for (control, on) in [
            ("full_map_res_checkbox", self.graphics.full_map_res),
            ("hq_shaders_checkbox", self.graphics.hq_shaders),
            ("cities_checkbox", self.graphics.cities),
            ("shadows_checkbox", self.graphics.shadows),
            ("water_refl_checkbox", self.graphics.water_reflections),
        ] {
            ui.frame_overrides.insert(control.into(), if on { 2 } else { 1 });
        }
        // The game's checkbox sprite is a two-frame strip: unchecked, checked.
        ui.frame_overrides.insert("vsync_checkbox".into(), if self.vsync { 2 } else { 1 });
        ui.frame_overrides.insert("corner_scrolling_checkbox".into(), if self.corner { 2 } else { 1 });
        for (control, feature) in FEATURE_BOXES {
            let on = !self.disabled.iter().any(|f| f == feature);
            ui.frame_overrides.insert(control.into(), if on { 2 } else { 1 });
        }
        // The sliders themselves take clicks (click-to-set) and serve as the
        // layout reference for their thumbs.
        ui.hidden.insert("voicevolume_slider".into());
        ui.text_overrides.insert("voicevolume_label".into(), ui.loc.text("ENGINE_VOICE_UNAVAILABLE"));
        ui.frame_overrides.insert("event_sounds_checkbox".into(), if self.event_sounds { 2 } else { 1 });
        for slider in SLIDERS {
            ui.clickable.insert((*slider).into());
        }
    }
}

/// Draws the settings window; the sliders' thumbs are placed by value (the
/// first draw pass measures the tracks, the offsets move the thumbs, the
/// second pass draws for real).
pub fn draw(ui: &mut Ui, canvas: &mut Image, windows: &HashMap<String, Element>, s: &SettingsUi) {
    let full = Rect { x: 0.0, y: 0.0, w: canvas.width as f32, h: canvas.height as f32 };
    let Some(template) = windows.get(PANEL) else { return };
    // The sliders' buttons all share the vanilla names (`landslider_*`); a
    // per-slider prefix keeps their clicks and hits apart.
    let mut renamed = template.clone();
    rename_sliders(&mut renamed);
    add_language_controls(&mut renamed);

    // Pass one, into a throwaway canvas: the sliders' own rects as laid out
    // (they are registered clickable in `prepare` for exactly this).
    let mut scratch = Image::new(canvas.width, canvas.height);
    let hits_before = ui.hits.len();
    ui.draw_element(&mut scratch, &renamed, full);
    let mut thumbs: Vec<(String, [f32; 2])> = Vec::new();
    for (slider, &val) in SLIDERS.iter().zip(&s.sliders) {
        let Some(slider_rect) = ui.hits.iter().rev().find(|h| h.name == *slider).map(|h| h.rect) else { continue };
        let thumb_w = ui.sprite_size("yearslider_slider2").map(|(w, _)| w).unwrap_or(24.0);
        let dx = (slider_rect.w - thumb_w).max(0.0) * val / 100.0;
        thumbs.push((format!("{slider}_landslider_SliderButton"), [dx, 0.0]));
    }
    ui.hits.truncate(hits_before);
    for (name, off) in thumbs {
        ui.pos_offsets.insert(name, off);
    }
    ui.draw_element(canvas, &renamed, full);
    // Legacy packs have only the two arrows. Make the value between
    // them a reset target only when the pack has no dedicated button.
    if s.tab == 1
        && !ui.hits.iter().any(|hit| hit.name == "ui_scale_reset")
        && let Some(left) = ui.hits.iter().find(|hit| hit.name == "decrease_ui_scaling_button").map(|hit| hit.rect)
        && let Some(right) = ui.hits.iter().find(|hit| hit.name == "increase_ui_scaling_button").map(|hit| hit.rect)
        && right.x > left.x + left.w
        && (left.y - right.y).abs() < left.h
    {
        let rect = Rect { x: left.x + left.w, y: left.y, w: right.x - left.x - left.w, h: left.h };
        ui.hits.push(crate::assets::ui::Hit { name: "ui_scale_reset".into(), rect });
    }
    if s.tab == 1
        && let Some(name) = ui.hovered.as_deref()
    {
        let help = match name {
            "shadows_checkbox" => Some(vec!["地形沿主光源逐步求遮擋。", "物件可受地形影；沒有物件投影。"]),
            "water_refl_checkbox" => Some(vec!["海面反射天空與太陽高光。", "不含物件／地形鏡像或SSR。"]),
            "full_map_res_checkbox" => Some(vec!["開：原生1px地形幾何；關：4px。", "程序式頂點、不配置巨型網格；較慢。"]),
            "cities_checkbox" => Some(vec!["城市模型與夜燈的總開關。", "建築開關只控制模型；部隊不受影響。"]),
            "increase_tex_quality_button" | "decrease_tex_quality_button" => {
                Some(vec!["世界RGBA材質使用最低LOD0/1/2。", "不宣稱省配置VRAM；UI圖字保持原圖。"])
            }
            "increase_refreshrate_button" | "decrease_refreshrate_button" => Some(vec![
                "只有獨佔全螢幕可選顯示器原生Hz。",
                "視窗／無邊框跟隨桌面率。",
                "0=自動選最高原生率；確認後存實選Hz。",
                "所有模式先確認；不限制模擬速度。",
            ]),
            "increase_multisample_button" | "decrease_multisample_button" => {
                Some(vec!["只列GPU色／深度皆支持的sample。", "世界MSAA resolve後UI仍獨立1x。"])
            }
            "hq_shaders_checkbox" => Some(vec!["高：多tile混合與細節法線。", "低：單tile與大尺度normal；UI不變。"]),
            _ => None,
        };
        if let Some(help) = help
            && let Some(anchor) = ui.hits.iter().find(|h| h.name == name).map(|h| h.rect)
        {
            let rows = help.into_iter().map(|t| (String::new(), t.to_string())).collect::<Vec<_>>();
            super::draw_toolbar_list_width(ui, canvas, anchor, "畫質引擎規則", &rows, 520.0);
        }
    }
}

const LANGUAGES: [(&str, &str); 2] = [("simp_chinese", "简体中文"), ("english", "English")];

/// The vanilla settings layout has no language selector. Add a small selector
/// in the unused game-settings row without changing the copied game files.
fn add_language_controls(root: &mut Element) {
    fn find_game_tab(e: &mut Element) -> bool {
        if e.name == "menu_settings_GAME" {
            // A layout that brings its own language row keeps it.
            if e.children.iter().any(|c| c.name == "language_label") {
                return true;
            }
            let text = |name: &str, x: f32, y: f32, width: f32, key: &str, align| Element {
                kind: "instanttextbox".into(),
                name: name.into(),
                pos: (Len::Px(x), Len::Px(y)),
                font: Some("hoi_18mbs".into()),
                text: Some(key.into()),
                align,
                max_width: Some(width),
                max_height: Some(20.0),
                ..Element::default()
            };
            let button = |name: &str, x: f32, text: &str| Element {
                kind: "buttontype".into(),
                name: name.into(),
                pos: (Len::Px(x), Len::Px(235.0)),
                font: Some("hoi_18mbs".into()),
                text: Some(text.into()),
                align: TextAlign::Centre,
                max_width: Some(24.0),
                max_height: Some(20.0),
                ..Element::default()
            };
            e.children.extend([
                text("language_label", 270.0, 235.0, 75.0, "ENGINE_LANGUAGE_LABEL", TextAlign::Left),
                button("decrease_language_button", 350.0, "<"),
                text("language_value", 380.0, 235.0, 60.0, "", TextAlign::Centre),
                button("increase_language_button", 448.0, ">"),
            ]);
            return true;
        }
        e.children.iter_mut().any(find_game_tab)
    }
    find_game_tab(root);
}

/// Renames every wired slider's buttons after their slider, so one name per
/// control (`gamma_slider_landslider_TrackButton`).
fn rename_sliders(e: &mut Element) {
    let is_slider = SLIDERS.contains(&e.name.as_str());
    for c in &mut e.children {
        if is_slider {
            c.name = format!("{}_{}", e.name, c.name);
        }
        rename_sliders(c);
    }
}

#[cfg(test)]
#[path = "settings_ui_unit_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "settings_ui_ui_scale_settings_tests.rs"]
mod ui_scale_settings_tests;

#[cfg(test)]
#[path = "settings_ui_graphics_controls_tests.rs"]
mod graphics_controls_tests;
