use super::*;
use crate::sim::CountryId;

pub(super) struct App {
    pub(super) qol_clock_minute: Option<u64>,
    pub(super) qol_map_dirty: bool,
    pub(super) qol_policy_pending: Option<u64>,
    pub(super) automation: Option<crate::automation::Transport>,
    pub(super) pending_test: Option<crate::automation::Pending>,
    pub(super) control_tree: crate::automation::Tree,
    pub(super) rendered_frame: u64,
    pub(super) test_file_result: Option<Result<String, String>>,
    pub(super) test_player_reply: Option<std::sync::mpsc::Receiver<Result<serde_json::Value, String>>>,
    #[cfg(feature = "accessibility")]
    pub(super) accessibility: Option<accessibility::Bridge>,
    pub(super) game_dir: PathBuf,
    pub(super) player: u16,
    /// The simulation as of the last published day (see `Published::world`).
    pub(super) world: Arc<World>,
    pub(super) data: GameData,
    pub(super) sim: SimRunner,
    pub(super) textures: Option<MapTextures>,
    pub(super) window: Option<Arc<Window>>,
    pub(super) renderer: Option<Renderer>,
    pub(super) frame_pacer: graphics::FramePacer,
    pub(super) refresh_pending: Option<graphics::RefreshPending>,
    pub(super) accepted_video: graphics::VideoTuple,
    pub(super) startup_video: Option<graphics::VideoTuple>,
    pub(super) video_owner: Option<std::thread::ThreadId>,
    pub(super) video_failed: bool,
    pub(super) camera: Camera,
    pub(super) border_geom: frontline::BorderGeometry,
    pub(super) ui: Ui,
    pub(super) windows: HashMap<String, Element>,
    /// Open panel window, if any.
    pub(super) panel: Option<String>,
    pub(super) peace_scroll: usize,
    pub(super) event_scroll: usize,
    /// The production panel's picker.
    pub(super) prod: production_ui::ProductionUi,
    pub(super) faction_editor: faction_ui::TheaterEditor,
    /// The research panel's technology tree.
    pub(super) research: research_ui::ResearchUi,
    pub(super) raids: raids_ui::RaidsUi,
    pub(super) army_abilities: army_abilities_ui::ArmyAbilitiesUi,
    /// The politics panel's law picker, and the parties' colours.
    pub(super) politics: politics_ui::PoliticsUi,
    pub(super) occupation_picker: Option<occupation_ui::Picker>,
    pub(super) occupation_picker_page: usize,
    pub(super) occupation_pending: Option<(occupation_ui::Pending, u64)>,
    pub(super) state_detail_page: usize,
    pub(super) occupation_tab: occupation_ui::Tab,
    /// The deployment panel's queue scroll.
    pub(super) deploy: deployment_ui::DeploymentUi,
    pub(super) designer: Option<division_designer_ui::DesignerUi>,
    pub(super) selected_air_wing: Option<u32>,
    pub(super) selected_fleet: Option<u32>,
    pub(super) naval_ship_scroll: usize,
    pub(super) naval_yard_open: bool,
    pub(super) naval_yard_page: usize,
    pub(super) naval_yard_port: Option<u32>,
    pub(super) naval_yard_ship: Option<u64>,
    pub(super) naval_yard_dockyards: u32,
    pub(super) invasion: naval_invasion_ui::InvasionUi,
    pub(super) paradrop: paradrop_ui::ParadropUi,
    pub(super) air_picker: bool,
    pub(super) air_carrier_picker: bool,
    pub(super) air_carrier_page: usize,
    pub(super) fleet_picker: bool,
    pub(super) unit_map_order: Option<UnitMapOrder>,
    /// The battle-plan line being drawn, if any.
    pub(super) plan_draw: Option<PlanDraw>,
    pub(super) player_ui_actions: player_actions::PlayerActions,
    pub(super) command_notices: command_feedback::Notices,
    pub(super) event_news_context: Option<(u64, crate::runner::EventChoiceContext)>,
    pub(super) event_choice_epoch: u64,
    /// The construction panel's picked building and queue scroll.
    pub(super) construction: construction_ui::ConstructionUi,
    /// The country the diplomacy panel shows (the player: the list).
    pub(super) diplo_target: u16,
    /// The doctrine view's folder tab.
    pub(super) doctrine_folder: usize,
    pub(super) doctrine_bank_page: usize,
    pub(super) doctrine_sub_page: usize,
    pub(super) game_rules_ui: Option<game_rules_ui::RulesUi>,
    pub(super) air_batches: Option<air_batches_ui::AirBatchesUi>,
    pub(super) air_batches_reply: Option<std::sync::mpsc::Receiver<Result<serde_json::Value, String>>>,
    pub(super) lend_lease_ui: Option<lend_lease_ui::LendLeaseUi>,
    pub(super) lend_lease_reply: Option<std::sync::mpsc::Receiver<Result<serde_json::Value, String>>>,
    pub(super) parent_fleet_editor: Option<parent_fleet_editor_ui::ParentFleetEditorUi>,
    pub(super) parent_fleet_editor_reply: Option<std::sync::mpsc::Receiver<Result<serde_json::Value, String>>>,
    pub(super) fleet_editor: Option<fleet_editor_ui::FleetEditorUi>,
    pub(super) fleet_editor_reply: Option<std::sync::mpsc::Receiver<Result<serde_json::Value, String>>>,
    pub(super) nav_scuttle_confirm: Option<u64>,
    pub(super) sea_refuel_ui: Option<sea_refuel_ui::SeaRefuelUi>,
    pub(super) name_edit: Option<name_edit_ui::NameEditUi>,
    pub(super) name_edit_reply: Option<std::sync::mpsc::Receiver<Result<serde_json::Value, String>>>,
    pub(super) market_ui: Option<market_ui::MarketUi>,
    pub(super) market_reply: Option<std::sync::mpsc::Receiver<Result<serde_json::Value, String>>>,
    pub(super) licenses_ui: Option<licenses_ui::LicensesUi>,
    pub(super) licenses_cache: Option<(u64, Option<String>, crate::view::production_licenses::ProductionLicensesPanel)>,
    /// Whether the doctrine view's grand-doctrine selection list is open.
    pub(super) doctrine_picker: bool,
    /// The province the map was clicked on for the state view (0 = none).
    pub(super) state_view_prov: u32,
    /// The map right-click menu: cursor position and province.
    pub(super) context_menu: Option<(Vec2, u32)>,
    pub(super) diplomacy: diplomacy_ui::DiplomacyUi,
    pub(super) decision: decision_ui::DecisionUi,
    /// The trade panel's selected resource tab and list scroll.
    pub(super) trade: trade_ui::TradeUi,
    /// The officer corps panel's open candidate picker.
    pub(super) officers: officer_ui::OfficerUi,
    pub(super) party_colors: [[u8; 3]; 4],
    /// Front end screen, the game's menus (see `frontend`), and whether the
    /// in-game menu (Esc) is open.
    pub(super) screen: frontend::Screen,
    pub(super) front: frontend::Frontend,
    pub(super) ingame_menu: bool,
    pub(super) mapmode_menu: bool,
    pub(super) find_open: bool,
    /// The save / load dialog, while it is open.
    pub(super) save_dialog: Option<save_ui::SaveDialog>,
    pub(super) find_query: String,
    /// The open settings window and the settings it edits.
    pub(super) settings: Option<settings_ui::SettingsUi>,
    pub(super) config: Config,
    pub(super) audio: audio_engine::Controller,
    #[cfg(test)]
    pub(super) test_settings_path: Option<PathBuf>,
    /// Explicit test-only named-save root; independent of settings location.
    #[cfg(test)]
    pub(super) test_save_root: Option<PathBuf>,
    /// Whether the dismissed alerts are shown dimmed after the active ones.
    pub(super) show_dismissed: bool,
    /// Whether the help window is open.
    pub(super) help: bool,
    pub(super) credits: Option<credits_ui::CreditsUi>,
    pub(super) nudge: Option<nudge_ui::NudgeUi>,
    pub(super) playthrough_stats: bool,
    /// The army whose commander picker is open in the army panel.
    pub(super) army_picking: Option<u32>,
    pub(super) army_scroll: usize,
    pub(super) general_scroll: usize,
    /// The army whose army-group picker is open in the army panel.
    pub(super) group_picking: Option<u32>,
    /// The army group whose field-marshal picker is open in the army panel.
    pub(super) marshal_picking: Option<u32>,
    pub(super) other_picker_scroll: usize,
    pub(super) group_list_scroll: usize,
    /// Set by the menus' quit buttons; the event loop exits next.
    pub(super) quit: bool,
    /// A short message by the cursor (a menu feature not implemented yet).
    pub(super) notice: Option<(String, Instant)>,
    /// A failed save or load, shown until the player closes it or it is put right.
    pub(super) file_alert: Option<file_alert::FileAlert>,
    /// A quit waiting for the saves asked for before it.
    pub(super) quitting: Option<file_alert::Quitting>,
    /// Last composited UI, for deciding whether the cursor is over the UI.
    pub(super) ui_canvas: Option<Image>,
    /// Button pressed with the mouse, clicked if released over it.
    pub(super) ui_press: Option<String>,
    pub(super) overlay_dirty: bool,
    pub(super) overlay_text: String,
    pub(super) overlay_view: Option<[f32; 4]>,
    pub(super) overlay_at: Instant,
    /// Left button held on the minimap: the camera follows the cursor there.
    pub(super) minimap_drag: bool,
    /// Provinces the player held on each of the last 31 days (oldest first).
    pub(super) held_history: std::collections::VecDeque<i64>,
    /// Focus window scroll (set when first shown), and state names for its tooltips.
    pub(super) focus_scroll: Option<Vec2>,
    pub(super) state_names: HashMap<u32, String>,
    /// Per-province visibility / front flags last uploaded (see `province_flags`).
    pub(super) flags: Vec<u32>,
    /// 3D map objects, and scratch buffers for the ones in view.
    pub(super) objects: Option<objects::ObjectSet>,
    /// Infantry model per country, and this day's soldiers on the map.
    pub(super) soldier_models: Vec<Option<(usize, f32)>>,
    pub(super) soldiers: Vec<(usize, objects::ObjectInstance)>,
    pub(super) object_scratch: (Vec<objects::ObjectInstance>, Vec<(usize, u32, u32)>),
    /// When the current simulated day was published, and the hour of day shown.
    pub(super) day_started: Instant,
    pub(super) hour: f32,
    pub(super) keys: HashSet<KeyCode>,
    pub(super) cursor: Vec2,
    pub(super) press: Option<Vec2>,
    pub(super) drag_anchor: Option<Vec2>,
    /// The player's selected divisions (ids), and a box selection being dragged.
    pub(super) selection: Vec<u32>,
    pub(super) box_start: Option<Vec2>,
    pub(super) selected: u32,
    pub(super) hovered: u32,
    pub(super) mode: MapMode,
    pub(super) mode_changed: bool,
    /// Map display switches: the map-mode window's fog-of-war, counter, counter
    /// colour and day/night buttons.
    pub(super) fog_of_war: bool,
    pub(super) counters: bool,
    pub(super) counter_color: units::CounterColor,
    pub(super) day_night: bool,
    /// The world-tension window's sort order.
    pub(super) tension: tension_ui::TensionUi,
    /// The intelligence panel's selected target and picker state.
    pub(super) intelligence_ui: intelligence_ui::IntelligenceUi,
    pub(super) operative_mission_ui: Option<operative_missions_ui::OperativeMissionUi>,
    pub(super) seen_version: u64,
    pub(super) snap: Arc<Snapshot>,
    pub(super) date: (u32, u32, u32),
    pub(super) day_ms: f64,
    pub(super) prov_state: Vec<u32>,
    pub(super) unit_pos: Vec<[f32; 3]>,
    pub(super) last_frame: Instant,
    pub(super) frame_ms: f32,
    pub(super) title_at: Instant,
    /// Country-AI events already shown, and the latest one with when it arrived.
    pub(super) news: Option<(String, Instant)>,
    /// Country names, and the controllers they were last laid out for.
    pub(super) labels: Option<Labels>,
    pub(super) labels_for: Vec<u16>,
    pub(super) labels_at: Instant,
    pub(super) presentation_tags: Vec<Option<String>>,
    pub(super) presentation_ideology: Vec<crate::country_ai::Ideology>,
    pub(super) error: Option<String>,
}

impl App {
    pub(super) fn frame(&mut self) {
        if self.video_failed {
            return;
        }
        self.poll_audio();
        let now = Instant::now();
        self.sync_surface_size();
        #[cfg(test)]
        late_video_frame_tests::checkpoint(self, late_video_frame_tests::Checkpoint::AfterSurfaceSize);
        // Late resize/recovery can become fatal inside this call. Its cleanup
        // is only a request; stop this frame before any further presentation.
        if self.video_failed {
            return;
        }
        self.sync_speed_lights();
        if self.news.as_ref().is_some_and(|(_, at)| at.elapsed() > Duration::from_secs(12)) {
            self.news = None;
            self.overlay_dirty = true;
        }
        if self.notice.as_ref().is_some_and(|(_, at)| at.elapsed() > Duration::from_secs(2)) {
            self.notice = None;
            self.overlay_dirty = true;
        }
        let dt = (now - self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        self.frame_ms = self.frame_ms * 0.9 + dt * 1000.0 * 0.1;

        let pan = self.camera.dist * 1.2 * self.config.pan_speed * dt;
        let k = |c: &[KeyCode]| c.iter().any(|c| self.keys.contains(c));
        if k(&[KeyCode::KeyA, KeyCode::ArrowLeft]) {
            self.camera.target.x -= pan;
        }
        if k(&[KeyCode::KeyD, KeyCode::ArrowRight]) {
            self.camera.target.x += pan;
        }
        if k(&[KeyCode::KeyW, KeyCode::ArrowUp]) {
            self.camera.target.y -= pan;
        }
        if k(&[KeyCode::KeyS, KeyCode::ArrowDown]) {
            self.camera.target.y += pan;
        }
        // Corner scrolling: the cursor at a screen edge pans, as in the game.
        if self.config.corner_scrolling
            && self.screen == frontend::Screen::Game
            && !self.ingame_menu
            && self.settings.is_none()
            && !self.help
            && !self.over_ui()
        {
            let (w, h) = self.renderer.as_ref().map(|r| r.size()).unwrap_or((1, 1));
            const EDGE: f32 = 6.0;
            let (x, y) = (self.cursor.x, self.cursor.y);
            if x < EDGE {
                self.camera.target.x -= pan;
            }
            if x >= w as f32 - EDGE {
                self.camera.target.x += pan;
            }
            if y < EDGE {
                self.camera.target.y -= pan;
            }
            if y >= h as f32 - EDGE {
                self.camera.target.y += pan;
            }
        }
        self.camera.clamp();

        self.sync_simulation();
        if self.qol_policy_pending.is_some_and(|ticket| self.sim.popup_pause_receipt().0 >= ticket) {
            self.qol_policy_pending = None;
            self.overlay_dirty = true;
        }
        self.prune_dismissed_alerts();
        let hovered = if self.over_ui() { 0 } else { self.province_at(self.cursor) };
        if hovered != self.hovered {
            self.hovered = hovered;
            self.qol_map_dirty = true;
        }
        self.refresh_overlay(false);
        #[cfg(test)]
        late_video_frame_tests::checkpoint(self, late_video_frame_tests::Checkpoint::AfterOverlay);
        if self.video_failed {
            return;
        }

        // Time of day runs through each simulated day at the game speed and
        // stops when paused.
        if !self.sim.paused.load(Ordering::Relaxed) {
            let period = match self.sim.speed.load(Ordering::Relaxed) {
                1 => 1.0,
                2 => 0.4,
                3 => 0.15,
                4 => 0.05,
                _ => 0.0,
            };
            self.hour = if period > 0.0 { (self.day_started.elapsed().as_secs_f32() / period).min(0.999) * 24.0 } else { 12.0 };
        }
        #[cfg(test)]
        late_video_frame_tests::checkpoint(self, late_video_frame_tests::Checkpoint::BeforeRender);
        let chosen: HashSet<u32> = self.selected_units().map(|u| u.loc).collect();
        let (layers, units_on) = self.object_layers();
        if let Some(r) = &mut self.renderer {
            r.fog = true;
            // The day/night switch holds the sun at noon when it is off.
            r.clock = (day_of_year(self.date), if self.day_night { self.hour } else { 12.0 });
            if self.counters && self.camera.dist < COUNTER_MAX_DIST {
                let map_w = crate::query::app::map_geometry(&self.world).width as f32;
                let is_selected = |p: usize| u32::try_from(p).is_ok_and(|p| chosen.contains(&p));
                r.set_counters(&units::instances_with_nato(
                    &crate::query::presentation::visible_counters(&crate::query::RULES, &self.world, &self.snap, &self.flags, self.player),
                    &self.unit_pos,
                    map_w,
                    self.camera.target.x,
                    &is_selected,
                    crate::query::presentation::counter_country_count(&self.world),
                    self.config.singleplayer[3],
                ));
            } else {
                r.set_counters(&[]);
            }
            let (w, h) = r.size();
            self.camera.aspect = w as f32 / h.max(1) as f32;
            let soldiers: &[(usize, objects::ObjectInstance)] = if units_on { &self.soldiers } else { &[] };
            if let Some(set) = &self.objects {
                update_objects(r, set, soldiers, &self.camera, &mut self.object_scratch, &layers);
            }
            if !r.render(&self.camera, self.selected, self.hovered) {
                return;
            }
        }

        self.rendered_frame += 1;
        if self.rendered_frame == 1 && (std::env::var_os("AOWW_STARTUP_PROFILE").is_some() || std::env::var_os("AOWW_ASSET_LOG").is_some())
        {
            eprintln!("startup: first-frame complete");
        }
        self.update_control_tree();
        self.finish_test_input();

        if self.title_at.elapsed() > Duration::from_millis(200) {
            self.title_at = Instant::now();
            let state = if self.sim.paused.load(Ordering::Relaxed) {
                "Paused".to_string()
            } else {
                format!("Speed {}", self.sim.speed.load(Ordering::Relaxed))
            };
            let (y, m, d) = self.date;
            let focus = if self.hovered != 0 { self.hovered } else { self.selected };
            // System title-bar fonts on Debian can lack Chinese glyphs. The
            // in-game UI uses its own fonts; keep native decoration text ASCII.
            let title = format!(
                "Age of World Wars | {y}.{m:02}.{d:02} {state} | sim {:.1} ms/day | {:.0} FPS | {} | province {focus}",
                self.day_ms,
                1000.0 / self.frame_ms.max(0.001),
                self.mode.name()
            );
            if let Some(w) = &self.window {
                w.set_title(&title);
            }
        }
    }
}

/// Puts `window` into the settings' window mode; for exclusive fullscreen the
/// monitor's mode matching `size` is preferred.
pub(super) fn apply_window_mode(
    window: &Window,
    owner: std::thread::ThreadId,
    request: graphics::VideoTuple,
) -> Result<graphics::VideoTuple, String> {
    graphics::native_on_owner(owner, || {
        let graphics::VideoTuple { mode, size, rate } = request;
        if size.0 == 0 || size.1 == 0 {
            return Err("window dimensions must be positive".into());
        }
        if mode != config::WindowMode::Fullscreen && rate != 0 {
            return Err("視窗／無邊框由桌面控制更新率；請先選獨佔全螢幕".into());
        }
        match mode {
            config::WindowMode::Windowed => {
                window.set_fullscreen(None);
                let _ = window.request_inner_size(winit::dpi::PhysicalSize::new(size.0, size.1));
                Ok(request)
            }
            config::WindowMode::Borderless => {
                let monitor = window.current_monitor().ok_or("顯示器尚未可用")?;
                let dimensions = monitor.size();
                window.set_fullscreen(Some(Fullscreen::Borderless(Some(monitor))));
                Ok(graphics::VideoTuple { size: (dimensions.width, dimensions.height), ..request })
            }
            config::WindowMode::Fullscreen => {
                let monitor = window.current_monitor().ok_or("顯示器尚未可用，不能選擇獨佔模式")?;
                let modes = monitor.video_modes().collect::<Vec<_>>();
                let infos = modes
                    .iter()
                    .map(|v| graphics::VideoMode {
                        size: (v.size().width, v.size().height),
                        millihertz: v.refresh_rate_millihertz(),
                        depth: v.bit_depth(),
                    })
                    .collect::<Vec<_>>();
                let index = graphics::video_mode(&infos, size, rate)?;
                // Auto (0) is a request to choose this exact size's highest
                // advertised rate; accepted Config stores the selected real Hz.
                let (Some(info), Some(mode)) = (infos.get(index), modes.get(index)) else {
                    return Err("selected video mode index out of range".into());
                };
                let selected = info.millihertz;
                window.set_fullscreen(Some(Fullscreen::Exclusive(mode.clone())));
                Ok(graphics::VideoTuple { rate: selected, ..request })
            }
        }
    })?
}

/// Startup diagnostics are opt-in and do not affect loader behaviour.
pub(super) struct StartupStage {
    pub(super) name: &'static str,
    pub(super) started: Instant,
    pub(super) enabled: bool,
}

impl StartupStage {
    pub(super) fn new(name: &'static str) -> Self {
        let enabled = std::env::var_os("AOWW_STARTUP_PROFILE").is_some() || std::env::var_os("AOWW_ASSET_LOG").is_some();
        if enabled {
            eprintln!("startup {name}: begin");
        }
        Self { name, started: Instant::now(), enabled }
    }
}

impl Drop for StartupStage {
    fn drop(&mut self) {
        if self.enabled {
            eprintln!("startup {}: end {:.0} ms", self.name, self.started.elapsed().as_secs_f64() * 1000.0);
        }
    }
}

/// Send-only CPU assets cross the worker boundary; Ui's Rc caches and all
/// native window / GPU state are constructed on the event-loop thread.
pub(super) struct Loaded {
    pub(super) setup: Setup,
    pub(super) textures: MapTextures,
    pub(super) object_set: objects::ObjectSet,
    pub(super) soldier_models: Vec<Option<(usize, f32)>>,
    pub(super) gfx: assets::gfx::GfxDb,
    pub(super) loc: assets::loc::Loc,
    pub(super) windows: HashMap<String, Element>,
    pub(super) labels: Option<Labels>,
    pub(super) unit_pos: Vec<[f32; 3]>,
    pub(super) border_geom: frontline::BorderGeometry,
    pub(super) names: HashMap<u32, String>,
    pub(super) prov_state: Vec<u32>,
}

pub(super) fn load_play_assets(setup: Setup, progress: &crate::entry::StartupProgress) -> Result<Loaded, String> {
    progress.check_cancel()?;
    progress.stage("map-textures-and-ui");
    let map = crate::query::app::map_geometry(&setup.world);
    let mut textures_out = None;
    let mut gfx_out = None;
    let mut loc_out = None;
    let mut windows_out = None;
    let mut unit_pos_out = None;
    let mut border_geom_out = None;
    let mut prov_state_out = None;
    // `in_place_scope` keeps `load_map_textures` (and its asset loads) on this thread.
    rayon::in_place_scope(|s| {
        s.spawn(|_| {
            gfx_out = Some(assets::gfx::load_for_ui(&setup.game_dir));
        });
        s.spawn(|_| {
            loc_out = Some(assets::loc::Loc::load_for_ui(&setup.game_dir, &setup.language));
        });
        s.spawn(|_| {
            let (root, _) = assets::ui_source::active_root(&setup.game_dir);
            windows_out = Some(assets::gui::load_all(&root));
        });
        s.spawn(|_| {
            unit_pos_out = Some(units::unit_positions(&setup.game_dir, map));
            border_geom_out = Some(frontline::BorderGeometry::new(map));
            prov_state_out = Some(province_states(&setup.data, map.num_provinces()));
        });
        textures_out = Some(load_map_textures(&setup.game_dir, &setup.world));
    });
    let textures = textures_out.ok_or("missing map textures")??;
    let gfx = gfx_out.ok_or("missing gfx")?;
    let loc = loc_out.ok_or("missing loc")?;
    let windows = windows_out.ok_or("missing windows")?;
    let unit_pos = unit_pos_out.ok_or("missing unit positions")?;
    let border_geom = border_geom_out.ok_or("missing border geometry")?;
    let prov_state = prov_state_out.ok_or("missing province states")?;
    progress.check_cancel()?;
    progress.finish();
    progress.stage("map-objects-and-labels");
    let (ui, windows) = new_ui_from_sources(&setup.game_dir, gfx, loc, windows);
    // Keep `load_objects` and `new_labels` on this thread: both call `assets::image::load`,
    // which records into the caller-thread `usage_log` case scope.
    let (object_set, soldier_models) = load_objects(&setup.game_dir, &setup.world, &setup.data, &textures);
    let names = state_names(&ui, &setup.data);
    let labels = match new_labels(&setup.game_dir, &ui, &setup.world) {
        Ok(labels) => Some(labels),
        Err(error) => {
            println!("country names unavailable: {error}");
            None
        }
    };
    progress.check_cancel()?;
    progress.finish();
    Ok(Loaded {
        setup,
        textures,
        object_set,
        soldier_models,
        gfx: ui.gfx,
        loc: ui.loc,
        windows,
        labels,
        unit_pos,
        border_geom,
        names,
        prov_state,
    })
}

pub(super) fn prepare_app(loaded: Loaded) -> Result<App, String> {
    let Loaded { setup, textures, object_set, soldier_models, gfx, loc, windows, labels, unit_pos, border_geom, names, prov_state } =
        loaded;
    let mut setup = setup;
    // The CLI may override the saved language for this run. Keep the settings
    // selector in sync so its next change persists the language actually shown.
    setup.config.language = setup.language.clone();
    let t = Instant::now();
    let stage = StartupStage::new("ui");
    let (mut ui, windows) = new_ui_from_sources(&setup.game_dir, gfx, loc, windows);
    ui.configure_art(setup.art_mode, &setup.art_dir)?;
    drop(stage);
    set_live_player_flag(&mut ui, &setup.game_dir, &setup.world, setup.player);
    println!("native UI configuration completed in {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
    let map_size =
        Vec2::new(crate::query::app::map_geometry(&setup.world).width as f32, crate::query::app::map_geometry(&setup.world).height as f32);
    let mut front = frontend::Frontend::new(&setup.game_dir);
    front.set_art(ui.art_handle());
    let screen = if setup.menu { frontend::Screen::MainMenu } else { frontend::Screen::Game };
    if !setup.menu {
        setup.sim.command(crate::sim::Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: CountryId(setup.player) }));
        // As in the game, the player picks their own national focuses.
        setup.sim.command(crate::sim::Command::Country(crate::sim::CountryCommand::ManualFocus { owner: CountryId(setup.player) }));
        setup.sim.player.store(setup.player as u32, Ordering::Relaxed);
    } else if let Some(tag) = setup.data.countries.get(setup.player as usize).map(|c| c.tag.clone()) {
        front.country = tag;
    }
    let policy_ticket = setup.sim.set_popup_pause(setup.config.singleplayer[4]);
    let startup_video = graphics::VideoTuple::from_config(&setup.config);
    let accepted_video = graphics::VideoTuple::from_config(&Config::default());
    accepted_video.write_config(&mut setup.config);
    let initial_date = aoww_core::sim::world_day::date(&setup.world);
    let app = App {
        qol_clock_minute: None,
        qol_map_dirty: true,
        qol_policy_pending: Some(policy_ticket),
        automation: setup.automation.then(crate::automation::Transport::start),
        pending_test: None,
        control_tree: Default::default(),
        rendered_frame: 0,
        test_file_result: None,
        test_player_reply: None,
        #[cfg(feature = "accessibility")]
        accessibility: None,
        doctrine_folder: 0,
        doctrine_bank_page: 0,
        doctrine_sub_page: 0,
        game_rules_ui: None,
        air_batches: None,
        air_batches_reply: None,
        lend_lease_ui: None,
        lend_lease_reply: None,
        parent_fleet_editor: None,
        parent_fleet_editor_reply: None,
        fleet_editor: None,
        fleet_editor_reply: None,
        nav_scuttle_confirm: None,
        sea_refuel_ui: None,
        name_edit: None,
        name_edit_reply: None,
        market_ui: None,
        market_reply: None,
        licenses_ui: None,
        licenses_cache: None,
        doctrine_picker: false,
        state_view_prov: 0,
        context_menu: None,
        game_dir: setup.game_dir.clone(),
        player: setup.player,
        world: Arc::new(setup.world),
        data: setup.data,
        sim: setup.sim,
        textures: Some(textures),
        window: None,
        renderer: None,
        frame_pacer: Default::default(),
        refresh_pending: None,
        accepted_video,
        startup_video: Some(startup_video),
        video_owner: None,
        video_failed: false,
        camera: Camera::new(map_size),
        border_geom,
        ui,
        windows,
        panel: None,
        peace_scroll: 0,
        event_scroll: 0,
        screen,
        front,
        ingame_menu: false,
        mapmode_menu: false,
        find_open: false,
        save_dialog: None,
        find_query: String::new(),
        settings: None,
        config: setup.config,
        audio: audio_engine::Controller::default(),
        #[cfg(test)]
        test_settings_path: None,
        #[cfg(test)]
        test_save_root: None,
        show_dismissed: false,
        help: false,
        army_picking: None,
        army_scroll: 0,
        general_scroll: 0,
        group_picking: None,
        marshal_picking: None,
        other_picker_scroll: 0,
        group_list_scroll: 0,
        quit: false,
        notice: None,
        file_alert: None,
        quitting: None,
        credits: None,
        nudge: None,
        playthrough_stats: false,
        prod: Default::default(),
        faction_editor: Default::default(),
        research: Default::default(),
        raids: Default::default(),
        army_abilities: Default::default(),
        politics: Default::default(),
        occupation_picker: None,
        occupation_picker_page: 0,
        occupation_pending: None,
        state_detail_page: 0,
        occupation_tab: occupation_ui::Tab::Resistance,
        deploy: Default::default(),
        designer: None,
        selected_air_wing: None,
        selected_fleet: None,
        naval_ship_scroll: 0,
        naval_yard_open: false,
        naval_yard_page: 0,
        naval_yard_port: None,
        naval_yard_ship: None,
        naval_yard_dockyards: 1,
        invasion: Default::default(),
        paradrop: Default::default(),
        air_picker: false,
        air_carrier_picker: false,
        air_carrier_page: 0,
        fleet_picker: false,
        unit_map_order: None,
        plan_draw: None,
        player_ui_actions: Default::default(),
        command_notices: Default::default(),
        event_news_context: None,
        event_choice_epoch: 0,
        construction: Default::default(),
        diplo_target: u16::MAX,
        diplomacy: Default::default(),
        decision: Default::default(),
        trade: Default::default(),
        officers: Default::default(),
        party_colors: politics_ui::load_colors(&setup.game_dir),
        ui_canvas: None,
        ui_press: None,
        overlay_dirty: true,
        overlay_text: String::new(),
        overlay_view: None,
        minimap_drag: false,
        held_history: std::collections::VecDeque::new(),
        focus_scroll: None,
        state_names: names,
        flags: Vec::new(),
        objects: Some(object_set),
        soldier_models,
        soldiers: Vec::new(),
        object_scratch: (Vec::new(), Vec::new()),
        day_started: Instant::now(),
        hour: 12.0,
        overlay_at: Instant::now(),
        keys: HashSet::new(),
        cursor: Vec2::ZERO,
        press: None,
        drag_anchor: None,
        selection: Vec::new(),
        box_start: None,
        selected: 0,
        hovered: 0,
        mode: MapMode::Political,
        mode_changed: true,
        fog_of_war: true,
        counters: true,
        counter_color: units::CounterColor::default(),
        day_night: true,
        tension: Default::default(),
        intelligence_ui: Default::default(),
        operative_mission_ui: None,
        seen_version: u64::MAX,
        snap: Default::default(),
        date: initial_date,
        day_ms: 0.0,
        prov_state,
        unit_pos,
        last_frame: Instant::now(),
        frame_ms: 16.0,
        title_at: Instant::now(),
        news: None,
        labels,
        labels_for: Vec::new(),
        presentation_tags: Vec::new(),
        presentation_ideology: Vec::new(),
        labels_at: Instant::now().checked_sub(Duration::from_secs(1)).unwrap_or_else(Instant::now),
        error: None,
    };
    Ok(app)
}
