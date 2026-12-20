//! Session controls, alerts, settings, saves and queued player actions.
use super::*;
use crate::sim::CountryId;

/// The local queue consumes its reply and presents the result itself. Keep the
/// authoritative Runner request/ticket, without a second generic publication.
pub(super) fn dispatch_next_player_ui_action(
    sim: &crate::runner::SimRunner,
    player: u16,
    actions: &mut player_actions::PlayerActions,
    revision: u64,
) -> Option<u64> {
    let request = actions.next(revision)?;
    let (ticket, reply) = sim.player_ui_action(player, request);
    actions.pending = Some(reply);
    Some(ticket)
}

impl App {
    /// Starts playing `self.front.country` from the country selection.
    pub(super) fn start_game(&mut self) {
        let Some(player) = crate::query::presentation::country_catalog_id(&self.data, &self.front.country) else { return };
        self.player = player;
        self.reset_player_ui();
        self.sim.player.store(player as u32, Ordering::Relaxed);
        self.sim.command(crate::sim::Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: CountryId(player) }));
        set_live_player_flag(&mut self.ui, &self.game_dir, &self.world, player);
        // As in the game, the player picks their own national focuses.
        self.sim.command(crate::sim::Command::Country(crate::sim::CountryCommand::ManualFocus { owner: CountryId(player) }));
        self.focus_scroll = None;
        self.invasion = Default::default();
        self.raids = Default::default();
        self.held_history.clear();
        self.selection.clear();
        self.panel = None;
        self.screen = frontend::Screen::Game;
        if let Some((x, y)) = crate::query::presentation::capital_position(&self.world, player) {
            self.camera.target = Vec2::new(x, y);
            self.camera.clamp();
        }
    }

    /// The player's alerts with the dismissed ones filtered out — or, while
    /// the dismissed list is shown, appended dimmed at the end.
    pub(super) fn player_alerts(&self) -> Vec<Alert> {
        let lost_30d = match (self.held_history.front(), self.held_history.back()) {
            (Some(&old), Some(&now)) => old - now,
            _ => 0,
        };
        let mut out = Vec::new();
        let mut dimmed = Vec::new();
        for a in alerts(self.player, &self.world, &self.snap, lost_30d, &self.ui.loc) {
            if self.config.dismissed_alerts.iter().any(|k| alert_key_matches(k, &a.key)) {
                let mut a = a;
                a.dismissed = true;
                dimmed.push(a);
            } else {
                out.push(a);
            }
        }
        if self.show_dismissed {
            // Keep dismissed kinds visible even after their triggering
            // condition ends. Otherwise the saved suppression cannot be
            // restored until the same problem happens again.
            let mut seen: HashSet<String> = dimmed.iter().map(|a| a.key.clone()).collect();
            for key in &self.config.dismissed_alerts {
                // Diplomatic requests expire; `prune_dismissed_alerts` drops their keys.
                if key.starts_with("diplomacy_request_") || dimmed.iter().any(|a| alert_key_matches(key, &a.key)) {
                    continue;
                }
                if !seen.insert(key.clone()) {
                    continue;
                }
                let (frame, panel, tooltip) = match key.as_str() {
                    "war_bad" => (13, war_ui::PANEL, self.ui.loc.text("ENGINE_ALERT_INACTIVE")),
                    "war" => (12, war_ui::PANEL, self.ui.loc.text("ENGINE_ALERT_INACTIVE")),
                    "equipment" => (42, production_ui::PANEL, self.ui.loc.text("ENGINE_ALERT_INACTIVE")),
                    "supply" => (56, logistics_ui::PANEL, self.ui.loc.text("ENGINE_ALERT_INACTIVE")),
                    _ => (14, help_ui::PANEL, self.ui.loc.text("ENGINE_ALERT_INACTIVE")),
                };
                dimmed.push(Alert { frame, red: false, key: key.clone(), tooltip, panel, dismissed: true });
            }
            out.extend(dimmed);
        }
        out
    }

    /// Applies the renderer-side settings (the object layers are filtered
    /// where their instances are gathered).
    pub(super) fn apply_map_features(&mut self) {
        let off = |f: &str| self.config.disabled_features.iter().any(|x| x == f);
        if let Some(r) = &mut self.renderer {
            r.rivers = !off("rivers");
            r.weather = !off("weather");
            r.gamma = self.config.gamma;
        }
        self.overlay_dirty = true;
    }

    /// The object layers and soldier visibility from the settings.
    pub(super) fn object_layers(&self) -> (objects::ObjectLayers, bool) {
        let off = |f: &str| self.config.disabled_features.iter().any(|x| x == f);
        (objects::ObjectLayers { trees: !off("trees"), buildings: !off("buildings"), cities: self.config.graphics.cities }, !off("units"))
    }

    /// Opens the settings window with the monitor's supported resolutions.
    pub(super) fn open_settings(&mut self) {
        let sizes: Vec<(u32, u32)> = self
            .window
            .as_ref()
            .and_then(|w| w.current_monitor())
            .map(|m| m.video_modes().map(|v| (v.size().width, v.size().height)).collect())
            .unwrap_or_default();
        let current = self.window.as_ref().map(|w| w.inner_size()).map(|s| (s.width, s.height)).unwrap_or(self.config.size);
        self.settings = Some(settings_ui::SettingsUi::open(&self.config, current, sizes));
        self.sync_video_controls();
        // The settings replace the menu they were opened from.
        self.ingame_menu = false;
        self.mapmode_menu = false;
    }

    pub(super) fn active_refresh(&self) -> Option<u32> {
        self.window.as_ref().and_then(|w| w.current_monitor()).and_then(|m| m.refresh_rate_millihertz()).filter(|&n| n > 0)
    }
    /// Every persistence route projects the last OS-accepted video tuple.
    pub(super) fn persist_settings(&self) -> Result<(), String> {
        #[cfg(test)]
        let path = self.test_settings_path.clone().unwrap_or_else(config::settings_path);
        #[cfg(not(test))]
        let path = config::settings_path();
        let mut accepted = self.config.clone();
        self.accepted_video.write_config(&mut accepted);
        accepted.save(&path)
    }
    pub(super) fn sync_video_controls(&mut self) {
        let desktop = self.active_refresh();
        let shown = self.refresh_pending.as_ref().map_or(self.accepted_video, |p| p.target);
        let mut rates = vec![0];
        if shown.mode == config::WindowMode::Fullscreen
            && let Some(m) = self.window.as_ref().and_then(|w| w.current_monitor())
        {
            rates.extend(m.video_modes().filter(|v| (v.size().width, v.size().height) == shown.size).map(|v| v.refresh_rate_millihertz()));
        }
        rates.sort_unstable();
        rates.dedup();
        if let Some(s) = self.settings.as_mut() {
            s.mode = shown.mode;
            s.graphics = self.config.graphics;
            s.sample_choices = self.renderer.as_ref().map(|r| r.supported_samples().to_vec()).unwrap_or_else(|| vec![1]);
            s.refresh_choices = rates;
            s.desktop_millihertz = desktop;
            s.refresh_millihertz = shown.rate;
            s.video_pending = self.refresh_pending.is_some();
            s.size_idx = match s.sizes.iter().position(|&v| v == shown.size) {
                Some(index) => index,
                None => {
                    s.sizes.push(shown.size);
                    s.sizes.len() - 1
                }
            };
        }
    }
    fn restore_video_size_selection(&mut self) {
        self.sync_video_controls();
    }
    fn video_observation(&self) -> Option<graphics::VideoObservation> {
        let window = self.window.as_ref()?;
        let owner = self.video_owner?;
        graphics::native_on_owner(owner, || {
            let size = window.inner_size();
            let mode = match window.fullscreen() {
                None => config::WindowMode::Windowed,
                Some(Fullscreen::Borderless(_)) => config::WindowMode::Borderless,
                Some(Fullscreen::Exclusive(_)) => config::WindowMode::Fullscreen,
            };
            graphics::VideoObservation {
                mode,
                size: (size.width, size.height),
                rate: window.current_monitor().and_then(|m| m.refresh_rate_millihertz()),
            }
        })
        .ok()
    }
    /// All Mode / Size / Rate requests, including Auto=0, use this one path.
    pub(super) fn request_video(&mut self, request: graphics::VideoTuple) -> Result<(), String> {
        if self.video_failed {
            return Err("顯示模式回復已失敗，正在退出".into());
        }
        if self.refresh_pending.is_some() {
            return Err("請先等待目前顯示模式的OS確認／回復".into());
        }
        let owner = self.video_owner.ok_or("無實體顯示器，不能更改OS顯示模式")?;
        if owner != std::thread::current().id() {
            return Err("非視窗owner thread，未執行原生模式呼叫".into());
        }
        let window = self.window.as_ref().ok_or("無實體顯示器，不能更改OS顯示模式")?;
        match apply_window_mode(window, owner, request) {
            Ok(selected) => {
                self.refresh_pending = Some(graphics::RefreshPending::new(selected, Instant::now()));
                self.frame_pacer.reset();
                self.sync_video_controls();
                self.overlay_dirty = true;
                Ok(())
            }
            Err(error) => {
                self.recover_video(error.clone());
                Err(error)
            }
        }
    }
    fn recover_video(&mut self, cause: String) {
        self.refresh_pending = None;
        let result = match (&self.window, self.video_owner) {
            (Some(window), Some(owner)) => apply_window_mode(window, owner, self.accepted_video),
            _ => Err("沒有視窗owner可回復".into()),
        };
        match result {
            Ok(selected) => {
                let mut pending = graphics::RefreshPending::new(selected, Instant::now());
                pending.recovering = true;
                pending.cause = Some(cause.clone());
                self.refresh_pending = Some(pending);
                self.notice = Some((format!("{cause}；已請求原模式，等待OS確認，未宣稱復原"), Instant::now()));
            }
            Err(rollback) => self.fatal_video(format!("{cause}；原模式回復也失敗: {rollback}")),
        }
        self.accepted_video.write_config(&mut self.config);
        self.frame_pacer.reset();
        self.sync_video_controls();
        self.overlay_dirty = true;
        if let Err(error) = self.persist_settings() {
            self.notice = Some((error, Instant::now()));
        }
    }
    fn fatal_video(&mut self, cause: String) {
        // Winit writes its cached fullscreen before ChangeDisplaySettingsExW.
        // A final independently caught None request clears that cache even if
        // native reset itself panics. Do not accept or claim this cleanup.
        let cleanup = match (&self.window, self.video_owner) {
            (Some(window), Some(owner)) => apply_window_mode(
                window,
                owner,
                graphics::VideoTuple { mode: config::WindowMode::Windowed, size: self.accepted_video.size, rate: 0 },
            )
            .map(|_| ()),
            _ => Err("沒有視窗owner".into()),
        };
        let message = format!("顯示模式回復失敗，停止呈現並退出；OS狀態未確認。{cause}；最後清理請求={cleanup:?}");
        self.refresh_pending = None;
        self.video_failed = true;
        self.quit = true;
        self.error = Some(message.clone());
        self.notice = Some((message, Instant::now()));
        self.accepted_video.write_config(&mut self.config);
    }
    /// Clear Winit's fullscreen cache under the same bounded native catch
    /// before Window Drop. This is a cleanup request, not OS acceptance.
    pub(super) fn shutdown_video(&mut self) {
        if let (Some(window), Some(owner)) = (&self.window, self.video_owner)
            && let Err(error) = graphics::native_on_owner(owner, || window.set_fullscreen(None))
        {
            let previous = self.error.take().unwrap_or_default();
            self.error = Some(format!("{previous}；退出清理顯示模式失敗，OS狀態未確認: {error}"));
        }
    }
    pub(super) fn poll_refresh_confirmation(&mut self) {
        let Some(pending) = self.refresh_pending.as_ref() else {
            return;
        };
        let actual = self.video_observation();
        match pending.observe(Instant::now(), actual) {
            graphics::RefreshObserved::Pending => return,
            graphics::RefreshObserved::Confirmed => {
                let accepted = pending.target;
                let cause = pending.cause.clone();
                self.refresh_pending = None;
                self.accepted_video = accepted;
                accepted.write_config(&mut self.config);
                let saved = self.persist_settings();
                self.notice = Some((
                    match saved {
                        Ok(()) => match cause {
                            Some(cause) => format!("{cause}；OS已確認回復並保存原模式"),
                            None => format!(
                                "OS已確認並保存 {:?} {}x{} / {:.3}Hz",
                                accepted.mode,
                                accepted.size.0,
                                accepted.size.1,
                                accepted.rate as f64 / 1000.0
                            ),
                        },
                        Err(error) => error,
                    },
                    Instant::now(),
                ));
            }
            graphics::RefreshObserved::Rejected => {
                let recovering = pending.recovering;
                let target = pending.target;
                let cause = pending.cause.clone().unwrap_or_default();
                if recovering {
                    self.fatal_video(format!("{cause}；回復請求 {target:?} 超時，actual={actual:?}"));
                    if let Err(error) = self.persist_settings() {
                        self.notice = Some((error, Instant::now()));
                    }
                } else {
                    self.recover_video(format!("OS未確認 {target:?}，actual={actual:?}"));
                }
            }
        }
        self.frame_pacer.reset();
        self.sync_video_controls();
        self.overlay_dirty = true;
    }
    pub(super) fn reject_graphics_resize(&mut self, error: String) {
        self.refresh_pending = None;
        self.recover_video(error);
    }

    /// Applies one change made in the settings window and persists it.
    pub(super) fn apply_settings(&mut self, action: settings_ui::Action) {
        match action {
            settings_ui::Action::Singleplayer(i, on) => {
                if let Some(value) = self.config.singleplayer.get_mut(i) {
                    *value = on;
                }
                if i == 3 {
                    let atlas = units::build_atlas_with_nato(
                        &mut self.ui,
                        &self.game_dir,
                        &crate::query::presentation::country_appearances(&self.world),
                        self.counter_color,
                        on,
                    );
                    if let Some(r) = &mut self.renderer {
                        r.set_counter_atlas(&atlas);
                    }
                }
                if i == 4 {
                    self.qol_policy_pending = Some(self.sim.set_popup_pause(on));
                }
                self.overlay_dirty = true;
            }
            settings_ui::Action::Mode(mode) => {
                let size = self.settings.as_ref().and_then(|s| s.sizes.get(s.size_idx)).copied().unwrap_or(self.accepted_video.size);
                let rate = if mode == config::WindowMode::Fullscreen { self.accepted_video.rate } else { 0 };
                if let Err(error) = self.request_video(graphics::VideoTuple { mode, size, rate }) {
                    self.notice = Some((error, Instant::now()));
                    self.restore_video_size_selection();
                }
                return;
            }
            settings_ui::Action::Size(size) => {
                if self.accepted_video.mode == config::WindowMode::Borderless {
                    self.notice = Some(("無邊框固定桌面解析度；請先改視窗或獨佔全螢幕".into(), Instant::now()));
                    self.restore_video_size_selection();
                    return;
                }
                if let Err(error) = self.request_video(graphics::VideoTuple { size, ..self.accepted_video }) {
                    self.notice = Some((error, Instant::now()));
                    self.restore_video_size_selection();
                }
                return;
            }
            settings_ui::Action::Graphics(quality) => {
                let applied = self
                    .renderer
                    .as_mut()
                    .ok_or("renderer unavailable; graphics were not applied".to_owned())
                    .and_then(|r| r.set_graphics(quality));
                if let Err(error) = applied {
                    self.notice = Some((error, Instant::now()));
                    self.sync_video_controls();
                    return;
                }
                self.config.graphics = quality;
                self.overlay_dirty = true;
            }
            settings_ui::Action::RefreshRate(rate) => {
                if let Err(error) = self.request_video(graphics::VideoTuple { rate, ..self.accepted_video }) {
                    self.notice = Some((error, Instant::now()));
                    self.sync_video_controls();
                }
                return;
            }
            settings_ui::Action::UiScale(scale) => {
                self.config.ui_scale = ui_scale::validated(scale);
                self.ui_press = None;
                self.overlay_dirty = true;
            }
            settings_ui::Action::Vsync(on) => {
                self.config.vsync = on;
                if let Some(r) = &mut self.renderer {
                    r.set_vsync(on);
                }
            }
            settings_ui::Action::Feature(feature, on) => {
                if on {
                    self.config.disabled_features.retain(|f| f != feature);
                } else if !self.config.disabled_features.iter().any(|f| f == feature) {
                    self.config.disabled_features.push(feature.to_owned());
                }
                self.apply_map_features();
            }
            settings_ui::Action::EventSounds(on) => {
                self.config.audio_events = on;
                self.audio.gains(self.config.audio_gains());
            }
            settings_ui::Action::Autosave(days) => self.config.autosave_days = days,
            settings_ui::Action::Language(language) => {
                self.config.language = language.to_owned();
                self.notice = Some((self.ui.loc.text("重启游戏后应用语言"), Instant::now()));
            }
            settings_ui::Action::CornerScroll(on) => self.config.corner_scrolling = on,
            settings_ui::Action::Slider(i, v) => {
                match i {
                    0 => self.config.gamma = 0.8 + v / 100.0 * 0.45,
                    1 => self.config.pan_speed = 0.5 + v / 100.0 * 1.5,
                    2 => self.config.zoom_step = 0.97 - v / 100.0 * 0.22,
                    3 => self.config.audio_master = audio_engine::volume(v / 100.0, self.config.audio_master),
                    4 => self.config.audio_effects = audio_engine::volume(v / 100.0, self.config.audio_effects),
                    5 => self.config.audio_music = audio_engine::volume(v / 100.0, self.config.audio_music),
                    _ => {}
                }
                if i < 3 {
                    self.apply_map_features();
                } else {
                    self.audio.gains(self.config.audio_gains());
                }
            }
            settings_ui::Action::Apply => {
                self.notice = Some((
                    if self.refresh_pending.is_some() {
                        "其他設定已保存；顯示模式仍待OS確認".into()
                    } else {
                        self.ui.loc.text("设置已保存")
                    },
                    Instant::now(),
                ))
            }
            settings_ui::Action::Close => self.settings = None,
            settings_ui::Action::Notice(message) => self.notice = Some((self.ui.loc.text(message), Instant::now())),
        }
        self.sync_video_controls();
        if !matches!(action, settings_ui::Action::Close | settings_ui::Action::Notice(_))
            && let Err(e) = self.persist_settings()
        {
            self.notice = Some((e, Instant::now()));
        }
    }

    /// Forgets dismissed diplomatic-request alerts whose request is gone, so
    /// the list does not grow for the whole game.
    pub(super) fn prune_dismissed_alerts(&mut self) {
        if !self.config.dismissed_alerts.iter().any(|k| k.starts_with("diplomacy_request_")) {
            return;
        }
        let live: Vec<String> = alerts(self.player, &self.world, &self.snap, 0, &self.ui.loc).into_iter().map(|a| a.key).collect();
        let before = self.config.dismissed_alerts.len();
        self.config.dismissed_alerts.retain(|k| !k.starts_with("diplomacy_request_") || live.iter().any(|l| alert_key_matches(k, l)));
        if self.config.dismissed_alerts.len() != before {
            let _ = self.persist_settings();
            self.overlay_dirty = true;
        }
    }

    /// The right-click menu's entries for a province: (button, label key).
    pub(super) fn context_entries(&self, province: u32) -> Vec<(&'static str, &'static str)> {
        crate::query::presentation::map_context_actions(&self.world, &self.snap, &self.prov_state, self.player, province)
            .into_iter()
            .map(|action| {
                use crate::view::presentation::MapContextAction::*;
                match action {
                    State => ("ctx_state", "ENGINE_CTX_STATE"),
                    Select => ("ctx_select", "ENGINE_CTX_SELECT"),
                    Build => ("ctx_build", "ENGINE_CTX_BUILD"),
                    DeletePlan => ("ctx_delplan", "ENGINE_CTX_DELPLAN"),
                    Country => ("ctx_country", "ENGINE_CTX_COUNTRY"),
                    Declare => ("ctx_declare", "ENGINE_CTX_DECLARE"),
                    Center => ("ctx_center", "ENGINE_CTX_CENTER"),
                }
            })
            .collect()
    }

    /// A right click on an alert icon dismisses it (persists in the settings
    /// file); was the click one?
    pub(super) fn click_alerts(&mut self, button: &str) -> bool {
        let Some(index) = button.strip_prefix("alert_").and_then(|s| s.parse::<usize>().ok()) else { return false };
        let list = self.player_alerts();
        let Some(alert) = list.get(index) else { return false };
        if alert.dismissed {
            return false;
        }
        let key = alert.key.to_owned();
        self.config.dismissed_alerts.push(key);
        if let Err(e) = self.persist_settings() {
            self.notice = Some((e, Instant::now()));
        }
        self.overlay_dirty = true;
        true
    }

    pub(super) fn open_save_dialog(&mut self, mode: save_ui::Mode) {
        let (y, m, d) = self.date;
        let tag = self.data.countries.get(self.player as usize).map_or("", |c| c.tag.as_str());
        #[cfg(test)]
        let dialog = match &self.test_save_root {
            Some(root) => save_ui::SaveDialog::new_in(mode, &format!("{tag}_{y}-{m:02}-{d:02}"), root.clone()),
            None => save_ui::SaveDialog::new(mode, &format!("{tag}_{y}-{m:02}-{d:02}")),
        };
        #[cfg(not(test))]
        let dialog = save_ui::SaveDialog::new(mode, &format!("{tag}_{y}-{m:02}-{d:02}"));
        self.save_dialog = Some(dialog);
        self.overlay_dirty = true;
    }

    /// Runs what the save / load dialog asked for.
    pub(super) fn apply_save_outcome(&mut self, outcome: save_ui::Outcome) {
        match outcome {
            save_ui::Outcome::None => {}
            save_ui::Outcome::Cancel => self.save_dialog = None,
            save_ui::Outcome::BadName => {
                self.notice = Some((self.ui.loc.text("ENGINE_SAVEDLG_BAD_NAME"), Instant::now()));
            }
            save_ui::Outcome::Save(path) => {
                #[cfg(test)]
                let directory = self.test_save_root.as_deref().unwrap_or_else(|| Path::new(save_ui::DIR));
                #[cfg(not(test))]
                let directory = save_ui::DIR;
                if let Err(e) = std::fs::create_dir_all(directory) {
                    let path = std::path::PathBuf::from(directory);
                    let failure = crate::runner::FileFailure {
                        path: path.display().to_string(),
                        error: crate::save::SaveError::Io { operation: crate::save::SaveOperation::Write, path, source: e },
                    };
                    self.file_alert = Some(file_alert::FileAlert::save_failed(&failure, &self.ui.loc));
                } else {
                    self.sim.command(crate::sim::Command::Country(crate::sim::CountryCommand::SaveGame {
                        path: path.to_string_lossy().into_owned(),
                    }));
                    self.save_dialog = None;
                }
            }
            save_ui::Outcome::Load(path) => {
                self.sim.replace_world(crate::runner::Control::Load(path));
                self.save_dialog = None;
            }
        }
        self.overlay_dirty = true;
    }

    /// Buttons of the front end and the in-game menu. Returns whether it was one.
    pub(super) fn click_menu(&mut self, button: &str) -> bool {
        use frontend::Screen::*;
        // The settings window is up: only its own controls get clicks.
        let ui_cursor = self.ui_cursor();
        if let Some(settings) = self.settings.as_mut() {
            // A click anywhere on a slider (its body, track or thumb) sets the
            // value from the cursor; the body's rect is the hit reference.
            let slider = settings_ui::SLIDERS.iter().position(|s| {
                !button.ends_with("_landslider_upButton")
                    && !button.ends_with("_landslider_downButton")
                    && (button == *s || button.starts_with(&format!("{s}_")))
            });
            if let Some(i) = slider
                && let Some(&slider_name) = settings_ui::SLIDERS.get(i)
                && let Some(hit) = self.ui.hits.iter().rev().find(|h| h.name == slider_name)
            {
                let action = settings.set_slider(i, ui_cursor.x, hit.rect);
                self.apply_settings(action);
                self.overlay_dirty = true;
                return true;
            }
            if let Some(settings_ui::Click::Action(action)) = settings.click(button) {
                self.apply_settings(action);
            }
            self.overlay_dirty = true;
            return true;
        }
        if let Some(credits) = self.credits.as_mut() {
            if button == "credits_close" {
                self.credits = None;
            } else {
                credits_ui::click(credits, button);
            }
            self.overlay_dirty = true;
            return true;
        }
        if let Some(nudge) = self.nudge.as_mut() {
            if button == "nudge_close" {
                self.nudge = None;
            } else {
                let max_p = crate::query::app::map_geometry(&self.world).num_provinces().saturating_sub(1);
                nudge_ui::click(nudge, button, aoww_types::cast::to_u32(max_p), &mut self.unit_pos);
            }
            self.overlay_dirty = true;
            return true;
        }
        if self.playthrough_stats {
            if button == "playthrough_stats_close" {
                self.playthrough_stats = false;
            }
            self.overlay_dirty = true;
            return true;
        }
        match (self.screen, button) {
            (MainMenu, "single_player_button") => self.screen = Scenario,
            (MainMenu, "credits_button") => self.credits = Some(credits_ui::CreditsUi::default()),
            (MainMenu, "nudge_button") => self.nudge = Some(nudge_ui::NudgeUi::default()),
            (MainMenu, "exit_button") => self.request_quit(),
            (MainMenu | Game, "settings_button" | "menu_gamesettings_button") => self.open_settings(),
            (Scenario, "back_button") => self.screen = MainMenu,
            (Scenario, "select_button") => self.screen = Countries,
            (Scenario, b) if b.starts_with("bookmark_") => {
                if let Ok(i) = b.trim_start_matches("bookmark_").parse::<usize>() {
                    self.front.bookmark = i.min(self.front.bookmarks.len().saturating_sub(1));
                }
            }
            (Countries, "back_button") => self.screen = Scenario,
            (Countries, "select_button") => self.start_game(),
            (Countries, b) if b.starts_with("pick_") => self.front.country = b.trim_start_matches("pick_").to_owned(),
            (Game, "menu_close_button") => self.ingame_menu = false,
            (Game, "menu_save_button") => {
                self.open_save_dialog(save_ui::Mode::Save);
                self.ingame_menu = false;
            }
            (Game, "menu_load_button") => {
                self.open_save_dialog(save_ui::Mode::Load);
                self.ingame_menu = false;
            }
            (Game, "menu_playthrough_stats_button") => {
                self.playthrough_stats = true;
            }
            (Game, "menu_resign_button") => {
                // Back to the main menu; a new game starts from 1936 again.
                self.sim.paused.store(true, Ordering::Relaxed);
                self.reset_player_ui();
                self.sim.replace_world(crate::runner::Control::Reset);
                self.ingame_menu = false;
                self.screen = MainMenu;
            }
            (Game, "menu_quit_button") => self.request_quit(),
            (_, b) if frontend::UNSUPPORTED.contains(&b) => {
                self.notice = Some(("该功能尚未实现".into(), Instant::now()));
            }
            _ => return self.screen != Game || self.ingame_menu,
        }
        self.overlay_dirty = true;
        true
    }

    /// The command bar under the map (see `command_bar`). Returns whether the
    /// click was on it.
    pub(super) fn reset_player_ui(&mut self) {
        self.event_news_context = None;
        self.command_notices.clear();
        self.notice = None;
        self.credits = None;
        self.nudge = None;
        self.playthrough_stats = false;
        self.construction = Default::default();
        self.player_ui_actions = Default::default();
        self.name_edit = None;
        self.name_edit_reply = None;
        self.licenses_ui = None;
        self.licenses_cache = None;
        self.market_ui = None;
        self.market_reply = None;
        self.game_rules_ui = None;
        self.air_batches = None;
        self.air_batches_reply = None;
        self.parent_fleet_editor = None;
        self.parent_fleet_editor_reply = None;
        self.fleet_editor = None;
        self.fleet_editor_reply = None;
        self.nav_scuttle_confirm = None;
        self.sea_refuel_ui = None;
        self.lend_lease_ui = None;
        self.lend_lease_reply = None;
        self.deploy.colonial = None;
        self.prod.conversion_open = false;
        self.prod.target_line = None;
    }
    pub(super) fn queue_player_ui_action(&mut self, action: crate::player::Action) {
        self.sim.paused.store(true, Ordering::Relaxed);
        self.player_ui_actions.enqueue(action);
        self.pump_player_ui_actions();
        self.overlay_dirty = true;
    }
    pub(super) fn pump_player_ui_actions(&mut self) {
        let revision = crate::query::client::player_command_revision(&self.world);
        if let Some(result) = self.player_ui_actions.poll(revision) {
            if let Some(state) = self.sea_refuel_ui.as_mut() {
                state.error = result.as_ref().err().cloned();
                state.confirm = false;
                state.reviewed = None;
            }
            let message = match result {
                Ok(_) => self.ui.loc.text("ENGINE_PLAYER_UI_DONE"),
                Err(error) => error,
            };
            self.notice = Some((message, Instant::now()));
            self.overlay_dirty = true;
        }
        let _ = dispatch_next_player_ui_action(&self.sim, self.player, &mut self.player_ui_actions, revision);
    }
    pub(super) fn click_command_bar(&mut self, button: &str) -> bool {
        use command_bar::Cmd;
        if button == "cmdbar_window" {
            return true;
        }
        let Some(cmd) = command_bar::click(button) else { return false };
        let owner = self.player;
        let divisions = self.selection.clone();
        // Advances hang off a front line and the execute buttons act on every
        // plan, so they need no selection.
        let needs_selection = !matches!(cmd, Cmd::DrawOffence | Cmd::DrawSpearhead | Cmd::CycleParent | Cmd::Execute | Cmd::StopPlans);
        if divisions.is_empty() && needs_selection {
            return true;
        }
        let hint = |ui: &Ui, id: &str| ui.loc.text(&format!("ENGINE_CMD_{id}_HINT"));
        match cmd {
            Cmd::DrawOffence | Cmd::DrawDefence | Cmd::DrawSpearhead | Cmd::DrawFallback | Cmd::DrawAreaDefense => {
                self.unit_map_order = None;
                let kind = match cmd {
                    Cmd::DrawOffence => crate::sim::LineKind::Offensive,
                    Cmd::DrawSpearhead => crate::sim::LineKind::Spearhead,
                    Cmd::DrawFallback => crate::sim::LineKind::Fallback,
                    Cmd::DrawAreaDefense => crate::sim::LineKind::AreaDefense,
                    _ => crate::sim::LineKind::Front,
                };
                self.plan_draw = Some(PlanDraw::new(kind));
                let key = if kind.is_advance() { "ENGINE_PLAN_DRAWING_ADVANCE" } else { "ENGINE_PLAN_DRAWING" };
                self.notice = Some((self.ui.loc.text(key), Instant::now()));
            }
            Cmd::CycleParent => {
                let lines = crate::query::app::battle_plan_lines(&self.world, owner);
                let message = match self.plan_draw.as_mut() {
                    Some(draw) => {
                        if draw.cycle_parent(&lines) {
                            draw.parent.map_or_else(
                                || self.ui.loc.text("ENGINE_PLAN_PARENT_AUTO"),
                                |id| format!("{} {id}", self.ui.loc.text("ENGINE_CMD_PARENT")),
                            )
                        } else {
                            self.ui.loc.text("ENGINE_PLAN_PARENT_REQUIRED")
                        }
                    }
                    _ => self.ui.loc.text("ENGINE_PLAN_PARENT_REQUIRED"),
                };
                self.notice = Some((message, Instant::now()));
            }
            Cmd::Execute | Cmd::StopPlans => {
                self.unit_map_order = None;
                self.queue_player_ui_action(crate::player::Action::BattlePlansExecute { execute: cmd == Cmd::Execute });
            }
            Cmd::DeletePlan => {
                self.unit_map_order = None;
                let plans = crate::query::app::selected_plan_ids(&self.world, owner, &divisions);
                for plan_id in plans {
                    self.queue_player_ui_action(crate::player::Action::BattlePlanDelete { plan_id });
                }
            }
            Cmd::Move => {
                self.unit_map_order = Some(UnitMapOrder::SelectionMove);
                self.notice = Some((hint(&self.ui, "MOVE"), Instant::now()));
            }
            Cmd::Hold => {
                self.unit_map_order = None;
                self.sim.command(crate::sim::Command::Army(crate::sim::ArmyCommand::Move {
                    owner: CountryId(owner),
                    divisions,
                    target: crate::sim::NO_HOP,
                }));
                self.notice = Some((hint(&self.ui, "HOLD"), Instant::now()));
            }
            Cmd::ForceAttack | Cmd::LastStand => {
                self.unit_map_order = None;
                if !crate::query::app::directive_power_available(&self.world, owner) {
                    self.notice = Some((self.ui.loc.text("ENGINE_CMD_NO_POWER"), Instant::now()));
                } else {
                    let directive = if cmd == Cmd::ForceAttack {
                        crate::sim::TacticalDirective::ForceAttack
                    } else {
                        crate::sim::TacticalDirective::LastStand
                    };
                    self.sim.command(crate::sim::Command::Army(crate::sim::ArmyCommand::Directive {
                        owner: CountryId(owner),
                        divisions,
                        directive,
                    }));
                }
            }
            Cmd::Assign => {
                self.unit_map_order = None;
                let n = crate::query::app::army_count(&self.world, owner) + 1;
                let name = self.ui.loc.template("ENGINE_CMD_ARMY_NAME", &[("N", &n.to_string())]);
                self.sim.command(crate::sim::Command::Army(crate::sim::ArmyCommand::CreateArmyWithDivisions {
                    owner: CountryId(owner),
                    name,
                    divisions,
                }));
                self.notice = Some((self.ui.loc.text("ENGINE_CMD_ASSIGNED"), Instant::now()));
            }
            Cmd::Unassign => {
                self.unit_map_order = None;
                self.sim.command(crate::sim::Command::Army(crate::sim::ArmyCommand::Release { owner: CountryId(owner), divisions }));
                self.notice = Some((self.ui.loc.text("ENGINE_CMD_RELEASED"), Instant::now()));
            }
            Cmd::Exercise => {
                self.unit_map_order = None;
                match crate::query::app::selected_army_exercise(&self.world, owner, &divisions) {
                    Some((army_id, exercising)) => {
                        self.sim.command(crate::sim::Command::Army(crate::sim::ArmyCommand::SetArmyExercise {
                            owner: CountryId(owner),
                            army_id,
                            exercising: !exercising,
                        }));
                    }
                    None => self.notice = Some((self.ui.loc.text("ENGINE_CMD_NEED_ONE_ARMY"), Instant::now())),
                }
            }
            Cmd::Clear => {
                self.unit_map_order = None;
                self.selection.clear();
            }
        }
        self.overlay_dirty = true;
        true
    }
}
