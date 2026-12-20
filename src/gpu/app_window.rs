//! Native window lifecycle and event routing.
use super::*;

impl App {
    pub(super) fn initialize_window(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
        if self.renderer.is_some() {
            return Ok(());
        }
        let window = if let Some(window) = self.window.clone() {
            window
        } else {
            let attrs = Window::default_attributes()
                .with_title("Age of World Wars")
                .with_visible(false)
                .with_inner_size(winit::dpi::PhysicalSize::new(self.config.size.0, self.config.size.1));
            Arc::new(event_loop.create_window(attrs).map_err(|e| e.to_string())?)
        };
        #[cfg(feature = "accessibility")]
        if self.accessibility.is_none() {
            self.accessibility = Some(accessibility::Bridge::new(event_loop, &window));
        }
        let owner = std::thread::current().id();
        self.video_owner = Some(owner);
        let mut notice = Vec::new();
        // The newly-created/loading window is first accepted as actual Windowed.
        // Repair disk before trying the loaded desired tuple: other edits and
        // crashes during pending startup cannot persist an unaccepted request.
        let size = window.inner_size();
        let safe = graphics::VideoTuple { mode: config::WindowMode::Windowed, size: (size.width, size.height), rate: 0 };
        apply_window_mode(&window, owner, safe)?;
        let observed = graphics::native_on_owner(owner, || {
            let size = window.inner_size();
            graphics::VideoObservation {
                mode: if window.fullscreen().is_none() { config::WindowMode::Windowed } else { config::WindowMode::Fullscreen },
                size: (size.width, size.height),
                rate: window.current_monitor().and_then(|m| m.refresh_rate_millihertz()),
            }
        })?;
        if !safe.matches(observed) {
            return Err("初始化視窗未確認為安全Windowed，不能假裝接受或保存".into());
        }
        self.window = Some(window.clone());
        self.accepted_video = safe;
        safe.write_config(&mut self.config);
        self.persist_settings()?;
        if let Some(desired) = self.startup_video.take()
            && let Err(error) = self.request_video(desired)
        {
            notice.push(error);
        }
        if self.video_failed {
            return Err(self.error.clone().unwrap_or_else(|| "startup display recovery failed".into()));
        }
        window.set_visible(true);
        let textures = self.textures.take().ok_or("map textures unavailable during window initialization")?;
        let t = Instant::now();
        let size = window.inner_size();
        let n = crate::query::app::map_geometry(&self.world).num_provinces();
        {
            let r = pollster::block_on(Renderer::new(Some(window.clone()), (size.width, size.height), &textures, n))?;
            println!("GPU: {} (textures uploaded in {:.0} ms)", r.adapter_name, t.elapsed().as_secs_f64() * 1000.0);
            let atlas = units::build_atlas_with_nato(
                &mut self.ui,
                &self.game_dir,
                &crate::query::presentation::country_appearances(&self.world),
                self.counter_color,
                self.config.singleplayer[3],
            );
            let mut r = r;
            let mut quality = self.config.graphics;
            if !r.supported_samples().contains(&quality.samples) {
                notice.push(format!("GPU支持 {:?}x MSAA，{}x未套用；本次使用1x", r.supported_samples(), quality.samples));
                quality.samples = 1;
            }
            r.set_graphics(quality)?;
            self.config.graphics = r.graphics();
            let grid = graphics::geometry((textures.width, textures.height), quality.step())?;
            println!(
                "Graphics: {}x MSAA, world targets {} bytes (excludes output/textures), map strip {} vertices, <= {} vertex invocations/3 wraps",
                quality.samples,
                r.graphics_attachment_bytes(),
                grid.strip_vertices,
                grid.three_wrap_invocations
            );
            if self.automation.is_some() {
                r.enable_capture();
            }
            r.set_counter_atlas(&atlas);
            r.set_supply_atlas(&supply::build_atlas(&mut self.ui));
            r.set_battle_atlas(&battles::build_atlas(&mut self.ui));
            if let Some(set) = &self.objects {
                r.set_objects(set)?;
            }
            if let Some(labels) = &self.labels {
                r.set_label_atlas(labels.atlas());
            }
            self.renderer = Some(r);
            self.apply_map_features();
        }
        self.window = Some(window);
        self.start_audio();
        self.persist_settings()?;
        if !notice.is_empty() {
            self.notice = Some((notice.join("；"), Instant::now()));
        }
        self.mode_changed = true;
        self.sync_simulation();
        self.refresh_overlay(true);
        Ok(())
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Err(error) = self.initialize_window(event_loop) {
            self.error = Some(error);
            self.shutdown_video();
            event_loop.exit();
        }
    }

    fn window_event(&mut self, _event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        #[cfg(feature = "accessibility")]
        if let (Some(bridge), Some(window)) = (&mut self.accessibility, &self.window) {
            bridge.adapter.process_event(window, &event);
        }
        match event {
            // `about_to_wait` exits once the saves asked for are on disk.
            WindowEvent::CloseRequested => self.request_quit(),
            WindowEvent::Focused(false) | WindowEvent::CursorLeft { .. } => {
                // The compositor may not deliver a mouse-release event after
                // a drag leaves the window. Drop the transient outline.
                self.box_start = None;
                self.press = None;
                self.drag_anchor = None;
                self.ui_press = None;
                self.overlay_dirty = true;
            }
            WindowEvent::Resized(size) => {
                self.ui_press = None;
                self.minimap_drag = false;
                self.ui.hovered = None;
                if let Some(r) = &mut self.renderer
                    && let Err(error) = r.resize(size.width, size.height)
                {
                    self.reject_graphics_resize(error);
                }
                self.refresh_overlay(true);
            }
            WindowEvent::RedrawRequested => {
                if self.video_failed {
                    return;
                }
                let rate = self.active_refresh();
                if self.frame_pacer.begin_frame(Instant::now(), rate) {
                    self.frame();
                    let rate = self.active_refresh();
                    self.frame_pacer.completed(Instant::now(), rate);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(code) = event.physical_key else { return };
                self.input_key(code, event.state, event.text.as_deref(), event.repeat);
            }
            WindowEvent::Ime(winit::event::Ime::Commit(text)) if self.parent_fleet_editor.is_some() => {
                if let Some(editor) = self.parent_fleet_editor.as_mut() {
                    editor.type_text(&text);
                }
                self.overlay_dirty = true;
            }
            WindowEvent::Ime(winit::event::Ime::Commit(text)) if self.save_dialog.is_some() => {
                if let Some(dialog) = self.save_dialog.as_mut() {
                    dialog.type_text(&text);
                }
                self.overlay_dirty = true;
            }
            WindowEvent::Ime(winit::event::Ime::Commit(text)) if self.find_open => {
                for ch in text.chars().filter(|c| !c.is_control()) {
                    if self.find_query.chars().count() < 40 {
                        self.find_query.push(ch);
                    }
                }
                self.overlay_dirty = true;
            }
            WindowEvent::Ime(winit::event::Ime::Commit(text))
                if self.panel.as_deref() == Some(production_ui::PANEL)
                    && self.prod.naval.is_some()
                    && (self.snap.player_event.is_none() && self.snap.operative_event.is_none()) =>
            {
                if let Some(state) = self.prod.naval.as_mut() {
                    state.type_text(&text);
                }
                self.overlay_dirty = true;
            }
            WindowEvent::Ime(winit::event::Ime::Commit(text))
                if self.panel.as_deref() == Some(production_ui::PANEL)
                    && self.prod.air.is_some()
                    && (self.snap.player_event.is_none() && self.snap.operative_event.is_none()) =>
            {
                if let Some(state) = self.prod.air.as_mut() {
                    state.type_text(&text);
                }
                self.overlay_dirty = true;
            }
            WindowEvent::Ime(winit::event::Ime::Commit(text))
                if self.panel.as_deref() == Some(production_ui::PANEL)
                    && self.prod.tank.is_some()
                    && (self.snap.player_event.is_none() && self.snap.operative_event.is_none()) =>
            {
                if let Some(state) = self.prod.tank.as_mut() {
                    state.type_text(&text);
                }
                self.overlay_dirty = true;
            }
            WindowEvent::Ime(winit::event::Ime::Commit(text)) if self.panel.as_deref() == Some(division_designer_ui::PANEL) => {
                if let Some(state) = self.designer.as_mut().filter(|s| s.editing_name) {
                    for ch in text.chars().filter(|c| !c.is_control()) {
                        if state.draft.name.chars().count() < 40 {
                            state.draft.name.push(ch);
                        }
                    }
                    self.overlay_dirty = true;
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.input_scroll(delta);
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.input_cursor(position);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                self.input_mouse(state, button);
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.quit {
            self.shutdown_video();
            event_loop.exit();
            return;
        }
        self.poll_test_input();
        if self.quit {
            self.shutdown_video();
            event_loop.exit();
            return;
        }
        self.poll_refresh_confirmation();
        if self.quit {
            self.shutdown_video();
            event_loop.exit();
            return;
        }
        self.poll_quit();
        if self.quit {
            self.shutdown_video();
            event_loop.exit();
            return;
        }
        if let Some(w) = self.window.clone() {
            let rate = self.active_refresh();
            let (request, mut wake) = self.frame_pacer.schedule(Instant::now(), rate);
            if self.quitting.is_some() {
                // A hidden window draws nothing, so the wait needs its own clock.
                let soon = Instant::now() + std::time::Duration::from_millis(50);
                wake = Some(wake.map_or(soon, |at| at.min(soon)));
            }
            if request {
                w.request_redraw();
            }
            event_loop.set_control_flow(wake.map_or(winit::event_loop::ControlFlow::Wait, winit::event_loop::ControlFlow::WaitUntil));
        } else {
            event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);
        }
    }
}
