//! Overlay refresh and speed indicator presentation.
use super::*;

/// Finish the logical hit mask before painting passive map tooltips. With two
/// layers, blend straight into the original lower layer. With one, only a
/// tooltip needs a separate mask, so reuse the preceding frame's allocation.
fn overlay_input_mask(
    viewport: ui_scale::Viewport,
    lower: Option<Image>,
    upper: &Image,
    tooltip: bool,
    previous: Option<Image>,
) -> Option<Image> {
    if let Some(mut lower) = lower {
        viewport.blend(&mut lower, upper);
        Some(lower)
    } else if tooltip {
        if let Some(mut mask) = previous.filter(|img| img.width == upper.width && img.height == upper.height) {
            mask.rgba.copy_from_slice(&upper.rgba);
            Some(mask)
        } else {
            Some(upper.clone())
        }
    } else {
        None
    }
}

impl App {
    /// Re-composites the UI when it changed (hover, click) or when a new day's
    /// values are in, the latter at most a few times a second.
    pub(super) fn refresh_overlay(&mut self, force: bool) {
        if self.sea_refuel_ui.as_ref().is_some_and(|s| {
            self.panel.as_deref() != Some(navy_air_ui::NAVY_PANEL)
                || self.selected_fleet != Some(s.fleet)
                || crate::query::presentation::fleet_orders(&self.world, self.player, s.fleet).is_none()
        }) {
            self.sea_refuel_ui = None;
        }
        let viewport = self.ui_viewport();
        let ui_cursor = viewport.logical_point(self.cursor);
        self.refresh_invasion();
        self.refresh_paradrop();
        self.refresh_raids();
        self.refresh_army_abilities();
        self.refresh_occupation_pending();
        if !matches!(self.panel.as_deref(), Some(occupation_ui::PANEL | state_ui::PANEL)) {
            self.occupation_picker = None;
            self.occupation_picker_page = 0;
        }
        if self.screen != frontend::Screen::Game {
            self.refresh_frontend_overlay(force, viewport, ui_cursor);
            return;
        }
        let text = date_text(&self.ui, self.date);
        let new_day = text != self.overlay_text && self.overlay_at.elapsed() >= Duration::from_millis(250);
        let Some(size) = self.renderer.as_ref().map(|r| r.size()) else { return };
        // The minimap's view box follows the camera, redrawn at most ~20 times a second.
        let view = view_fraction(&self.camera, size);
        let clock_minute =
            singleplayer_settings::session_clock(self.config.singleplayer[0], self.window.is_some(), None).map(|seconds| seconds / 60);
        let clock_changed = clock_minute != self.qol_clock_minute;
        self.qol_clock_minute = clock_minute;
        let moved = view != self.overlay_view && self.overlay_at.elapsed() >= Duration::from_millis(50);
        let map_changed = self.qol_map_dirty && self.overlay_at.elapsed() >= Duration::from_millis(50);
        if !force && !self.overlay_dirty && !new_day && !moved && !clock_changed && !map_changed {
            return;
        }
        self.qol_map_dirty = false;
        let summary = self.selected_units_summary();
        let search_results = self.find_open.then(|| self.find_results());
        let search_title = format!("搜尋國家或州：{}", self.find_query);
        let alert_list = self.player_alerts();
        let ctx_entries = self.context_menu.map(|(_, p)| self.context_entries(p)).unwrap_or_default();
        let plan_lines = self.plan_lines();
        let forecast_lines = self.forecast_lines();
        let size = viewport.logical;
        self.overlay_text = text;
        self.overlay_view = view;
        self.overlay_at = Instant::now();
        self.overlay_dirty = false;

        let mut canvas = self.compose_game_overlay(size, view, &alert_list);
        if self.mode == MapMode::Supply {
            supply::draw_rail_legend(&mut self.ui, &mut canvas);
        }
        if let Some(rect) = self.ui.hits.iter().find(|h| h.name == "mapmode_button_12").map(|h| h.rect) {
            self.ui.draw_sprite(&mut canvas, "GFX_raid_target_icon_generic", 1, rect);
            let text = if self.ui.loc.language.contains("chinese") { "突襲" } else { "Raids" };
            self.ui.control_states.insert("mapmode_button_12".into(), (rect, true, text.into()));
            if self.ui.hovered.as_deref() == Some("mapmode_button_12") {
                draw_tooltip(&mut self.ui, &mut canvas, rect.x - 90.0, rect.y, text);
            }
        }
        self.draw_occupation_picker(&mut canvas);
        self.draw_air_panel_popups(&mut canvas);
        self.draw_navy_panel_popups(&mut canvas);
        self.draw_mapmode_find_context(&mut canvas, viewport, size, search_results, &search_title, &ctx_entries);
        self.draw_game_modals(&mut canvas, viewport, ui_cursor);

        // Sample last frame's mask before reusing it. Input cannot be dispatched
        // during composition, so no second full-size scratch image stays resident.
        let map_hover = self.hovered != 0 && !self.over_ui();
        let mut scratch = self.ui_canvas.take().filter(|img| img.width == size.0 && img.height == size.1);
        // Passive annotations must not enter the logical input mask, even at 1:1.
        let mut lower_ui = (!viewport.identity()).then(|| {
            let physical = viewport.present(&canvas);
            std::mem::replace(&mut canvas, physical)
        });
        // Audio is a modal input surface. Keep every passive map annotation
        // and map command control below that same boundary, including shared
        // allied plans. World rendering remains behind the opaque modal.
        let map_annotations_allowed = !self.audio.open;
        if map_annotations_allowed {
            self.draw_map_annotations(&mut canvas, &mut lower_ui, &forecast_lines, &plan_lines);
        }
        // Map tooltips are passive, like strategic-region annotations. Snapshot
        // the interactive UI before painting a tooltip: a clamped/locked tip
        // can cover the cursor without turning that map pixel into UI input.
        // Keep the ordinary panel/modal alpha and controls in this snapshot.
        let tooltip = map_annotations_allowed
            && !self.ingame_menu
            && self.panel.is_none()
            && self.settings.is_none()
            && self.notice.is_none()
            && map_hover;
        // At 1:1 with no passive pixels both destinations are identical.
        // Composite once and use the very same pixels for hits and display.
        let shared = map_annotations_allowed && lower_ui.is_none() && !tooltip;
        if tooltip && lower_ui.is_none() {
            lower_ui = Some(canvas.clone());
        }
        let world_composite = (shared || lower_ui.is_some()).then(|| {
            let next = match scratch.take() {
                Some(mut reused) => {
                    reused.rgba.fill(0);
                    reused
                }
                None => Image::new(size.0, size.1),
            };
            std::mem::replace(&mut canvas, next)
        });
        self.draw_post_map_ui(&mut canvas, summary, map_annotations_allowed, ui_cursor, clock_minute);

        if shared && let Some(mut lower) = world_composite {
            viewport.blend(&mut lower, &canvas);
            if let Some(r) = &mut self.renderer {
                r.set_overlay(&lower);
            }
            self.ui_canvas = Some(lower);
            return;
        }
        let input_ui = overlay_input_mask(viewport, lower_ui, &canvas, tooltip, scratch);
        if tooltip {
            let text = self.describe(self.hovered);
            let (x, y) = singleplayer_settings::tooltip_anchor(self.config.singleplayer[2], viewport.logical, ui_cursor.to_array());
            draw_tooltip(&mut self.ui, &mut canvas, x, y, &text);
        }
        if let Some(mut physical) = world_composite {
            viewport.blend(&mut physical, &canvas);
            if let Some(r) = &mut self.renderer {
                r.set_overlay(&physical);
            }
        } else if let Some(r) = &mut self.renderer {
            r.set_overlay(&canvas);
        }
        self.ui_canvas = Some(input_ui.unwrap_or(canvas));
    }

    /// Lights the topbar's five speed steps up to the current game speed.
    /// `speed_step` has three frames: dark, green (lit) and red.
    pub(super) fn sync_speed_lights(&mut self) {
        let speed = self.sim.speed.load(Ordering::Relaxed).clamp(1, 5);
        for n in 1..=5u32 {
            let frame = if n <= speed { 2 } else { 1 };
            if self.ui.frame_overrides.insert(format!("button_speedstep{n}"), frame) != Some(frame) {
                self.overlay_dirty = true;
            }
        }
        // Our own top bar shows a play icon while paused and a pause icon while running.
        if self.windows.contains_key("bottombar") {
            let paused = self.sim.paused.load(Ordering::Relaxed);
            let state = if paused { 1 } else { 2 };
            if self.ui.frame_overrides.insert("pause_icon_state".into(), state) != Some(state) {
                self.ui.set_sprite_image_override("pause_icon", if paused { "GFX_m3_icon_play_arrow" } else { "GFX_m3_icon_pause" }, 1);
                self.overlay_dirty = true;
            }
        }
    }

    /// The window's real size can differ from the renderer's after a
    /// resolution or mode change when the window system answers late or drops
    /// the `Resized` event. Mouse positions are window pixels, so a stale
    /// renderer size shifts every hit test; follow the window instead.
    pub(super) fn sync_surface_size(&mut self) {
        let (Some(w), Some(r)) = (&self.window, &mut self.renderer) else { return };
        let real = w.inner_size();
        if real.width == 0 || real.height == 0 || (real.width, real.height) == r.size() {
            return;
        }
        println!("視窗尺寸 {}x{} 與渲染尺寸 {:?} 不一致，已同步", real.width, real.height, r.size());
        if let Err(error) = r.resize(real.width, real.height) {
            self.reject_graphics_resize(error);
            return;
        }
        self.refresh_overlay(true);
    }
}

#[cfg(test)]
#[path = "app_overlay_audio_modal_overlay_tests.rs"]
mod audio_modal_overlay_tests;
