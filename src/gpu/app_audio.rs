//! Native-play audio lifecycle, real presentation events and player commands.
use super::*;
use audio_engine::{Command, Context, Gains};

fn page_step(current: usize, count: usize, size: usize, forward: bool) -> usize {
    let last = count.div_ceil(size).max(1) - 1;
    let current = current.min(last);
    if forward { current.saturating_add(1).min(last) } else { current.saturating_sub(1) }
}

impl Config {
    pub(super) fn audio_gains(&self) -> Gains {
        Gains { master: self.audio_master, music: self.audio_music, effects: self.audio_effects, events: self.audio_events }.normalized()
    }
}
impl App {
    pub(super) fn start_audio(&mut self) {
        if self.window.is_some() && self.automation.is_none() && !cfg!(test) {
            self.poll_audio();
            self.audio.start(self.game_dir.clone(), self.config.audio_root.clone(), self.config.audio_gains());
        }
    }
    pub(super) fn poll_audio(&mut self) {
        let previous_status = self.audio.snapshot.status.clone();
        if self.audio.poll() && (self.audio.open || self.audio.snapshot.status != previous_status) {
            self.overlay_dirty = true;
        }
        let appearance = crate::query::presentation::country_appearance(&self.world, self.player);
        let context = Context {
            menu: self.screen != frontend::Screen::Game,
            war: !crate::query::presentation::faction_leave_allowed(&self.world, self.player),
            government: appearance.map(|a| a.party).unwrap_or_default(),
        };
        if context != self.audio.context {
            self.audio.context = context.clone();
            self.audio.send(Command::Context(context));
        }
    }
    pub(super) fn ui_sound(&mut self, button: &str, hover: bool) {
        // Reached only on a changed topmost hover, or on matching physical
        // press/release hits. Disabled/covered controls have no successful hit.
        if self.ui.control_states.get(button).is_some_and(|(_, enabled, _)| !*enabled) {
            return;
        }
        if button.ends_with("background")
            || DISPLAY_ONLY.contains(&button)
            || settings_ui::UNSUPPORTED.contains(&button)
            || UNSUPPORTED_SHOWN.iter().any(|(name, _)| *name == button)
        {
            return;
        }
        let authored =
            self.ui.sound_bindings.get(button).and_then(|binding| if hover { binding.1.as_deref() } else { binding.0.as_deref() });
        // Engine rule: accepted custom controls without authored click metadata
        // use the actual catalog's click_default asset. Explicit empty/no stays
        // silent; hover has no fallback and only fires on a control transition.
        let id = match authored {
            Some("" | "no") => None,
            Some(id) => Some(id.to_owned()),
            None if !hover => Some("click_default".into()),
            None => None,
        };
        if let Some(id) = id {
            self.audio.send(Command::Effect(id));
        }
    }
    pub(super) fn click_audio(&mut self, button: &str) -> bool {
        let command = match button {
            "musicplayer_button" | "playlist_button" | "audio_open" => {
                self.audio.open = !self.audio.open;
                self.overlay_dirty = true;
                self.press = None;
                self.drag_anchor = None;
                self.box_start = None;
                self.minimap_drag = false;
                self.ui_press = None;
                self.keys.clear();
                return true;
            }
            "audio_close" => {
                self.audio.open = false;
                self.overlay_dirty = true;
                return true;
            }
            "music_next_button" | "audio_next" => Command::Next,
            "audio_previous" => Command::Previous,
            "music_pause_button" | "audio_pause" => Command::Pause,
            "audio_page_next" | "audio_page_previous" => {
                self.audio.page = page_step(self.audio.page, self.audio.snapshot.tracks.len(), 9, button == "audio_page_next");
                self.overlay_dirty = true;
                return true;
            }
            "audio_station_next" | "audio_station_previous" => {
                let stations: std::collections::BTreeSet<_> = self.audio.snapshot.tracks.iter().map(|(_, s)| s).collect();
                self.audio.station_page = page_step(self.audio.station_page, stations.len(), 5, button == "audio_station_next");
                self.overlay_dirty = true;
                return true;
            }
            "audio_all_stations" => Command::Station(String::new()),
            name if name.starts_with("audio_track_") => {
                let Some(index) = name.strip_prefix("audio_track_").and_then(|n| n.parse::<usize>().ok()) else {
                    return false;
                };
                let Some((id, _)) = self.audio.snapshot.tracks.get(index) else {
                    return false;
                };
                Command::Select(id.clone())
            }
            name if name.starts_with("audio_station_") => {
                let Some(index) = name.strip_prefix("audio_station_").and_then(|n| n.parse::<usize>().ok()) else {
                    return false;
                };
                let stations: std::collections::BTreeSet<_> = self.audio.snapshot.tracks.iter().map(|(_, s)| s.clone()).collect();
                let Some(station) = stations.into_iter().nth(index) else {
                    return false;
                };
                Command::Station(station)
            }
            _ => return false,
        };
        self.audio.send(command);
        self.overlay_dirty = true;
        true
    }
    pub(super) fn audio_news(&mut self, event: &crate::country_ai::Event) {
        use crate::country_ai::Event;
        let id = match event {
            Event::Focus { country, .. } if *country == self.player => Some("complete_focus"),
            Event::Tech { country, .. } if *country == self.player => Some("research_complete"),
            Event::War { attacker, .. } if *attacker == self.player => Some("player_declare_war"),
            Event::War { defender, .. } if *defender == self.player => Some("enemy_declare_war"),
            _ => None,
        };
        if let Some(id) = id {
            self.audio.event(format!("{event:?}"), id);
        }
    }
}
