//! Keyboard, scrolling, cursor and mouse input handling.
use super::*;
use crate::sim::CountryId;

impl App {
    pub(super) fn input_key(&mut self, code: KeyCode, state: ElementState, text: Option<&str>, repeat: bool) {
        if self.audio.open
            && self.settings.is_none()
            && !self.help
            && self.save_dialog.is_none()
            && self.snap.player_event.is_none()
            && self.snap.operative_event.is_none()
        {
            if state == ElementState::Pressed && code == KeyCode::Escape {
                self.audio.open = false;
                self.overlay_dirty = true;
            }
            if state == ElementState::Released {
                self.keys.remove(&code);
            }
            return;
        }
        if self.parent_fleet_editor.is_some() {
            self.input_key_parent_fleet_editor(code, state, text);
            return;
        }
        if self.air_batches.is_some() {
            self.input_key_air_batches(code, state, text);
            return;
        }
        if state == ElementState::Released {
            self.keys.remove(&code);
        }
        if self.name_edit.is_some() {
            self.input_key_name_edit(code, state, text);
            return;
        }
        if self.input_key_modal_escape(code, state) {
            return;
        }
        let alt = matches!(code, KeyCode::AltLeft | KeyCode::AltRight);
        if state == ElementState::Released {
            self.keys.remove(&code);
            self.overlay_dirty |= alt;
            return;
        }
        self.overlay_dirty |= alt;
        self.keys.insert(code);
        if self.paradrop.open && matches!(code, KeyCode::KeyZ | KeyCode::KeyX | KeyCode::KeyR) {
            return;
        }
        if self.save_dialog.is_some() {
            self.input_key_save_dialog(code, text);
            return;
        }
        let no_event = self.snap.player_event.is_none() && self.snap.operative_event.is_none();
        let in_game = self.screen == frontend::Screen::Game && !self.ingame_menu;
        if self.panel.as_deref() == Some(intelligence_ui::PANEL) && self.operative_mission_ui.is_some() && no_event && in_game {
            if code == KeyCode::Escape {
                self.operative_mission_ui = None;
                self.overlay_dirty = true;
            }
            return;
        }
        if self.panel.as_deref() == Some(production_ui::PANEL) && self.prod.mio.is_some() && no_event && in_game {
            if code == KeyCode::Escape {
                self.prod.mio = None;
                self.overlay_dirty = true;
            }
            return;
        }
        if self.panel.as_deref() == Some(production_ui::PANEL) && no_event && in_game && self.input_key_production_designer(code, text) {
            return;
        }
        if self.panel.as_deref() == Some(division_designer_ui::PANEL) && in_game {
            self.input_key_division_designer(code, text);
            return;
        }
        if self.find_open && in_game {
            self.input_key_find(code, text);
            return;
        }
        if repeat {
            return;
        }
        if code == KeyCode::Escape
            && (self.settings.is_some() || self.help || self.credits.is_some() || self.nudge.is_some() || self.playthrough_stats)
        {
            self.settings = None;
            self.help = false;
            self.credits = None;
            self.nudge = None;
            self.playthrough_stats = false;
            self.overlay_dirty = true;
            return;
        }
        if !in_game {
            if code == KeyCode::Escape {
                use frontend::Screen::*;
                match self.screen {
                    Game => self.ingame_menu = false,
                    Countries => self.screen = Scenario,
                    Scenario => self.screen = MainMenu,
                    MainMenu => {}
                }
                self.overlay_dirty = true;
            }
            return;
        }
        if !no_event {
            return;
        }
        self.input_key_gameplay(code);
    }

    fn control_held(&self) -> bool {
        self.keys.contains(&KeyCode::ControlLeft) || self.keys.contains(&KeyCode::ControlRight)
    }

    fn input_key_parent_fleet_editor(&mut self, code: KeyCode, state: ElementState, text: Option<&str>) {
        if state == ElementState::Released {
            self.keys.remove(&code);
            return;
        }
        self.keys.insert(code);
        let control = self.control_held();
        if let Some(editor) = self.parent_fleet_editor.as_mut()
            && !editor.pending
        {
            match code {
                KeyCode::Escape => {
                    self.parent_fleet_editor = None;
                    if let Some(w) = &self.window {
                        w.set_ime_allowed(false);
                    }
                }
                KeyCode::Backspace => editor.backspace(),
                KeyCode::KeyA if control => editor.name.clear(),
                _ if !control => {
                    if let Some(text) = text {
                        editor.type_text(text);
                    }
                }
                _ => {}
            }
        }
        self.overlay_dirty = true;
    }

    fn input_key_air_batches(&mut self, code: KeyCode, state: ElementState, text: Option<&str>) {
        if state == ElementState::Released {
            self.keys.remove(&code);
            return;
        }
        self.keys.insert(code);
        if self.air_batches_reply.is_some() {
            return;
        }
        let control = self.control_held();
        if let Some(editor) = self.air_batches.as_mut() {
            match code {
                KeyCode::Escape => {
                    if editor.editing.is_some() {
                        editor.editing = None;
                        editor.input.clear();
                    } else {
                        self.air_batches = None;
                    }
                }
                KeyCode::Enter | KeyCode::NumpadEnter if editor.editing.is_some() => self.click("air_batches_number_accept"),
                KeyCode::Backspace => editor.backspace(),
                KeyCode::KeyA if control => editor.input.clear(),
                _ if !control => {
                    if let Some(text) = text {
                        editor.type_text(text);
                    }
                }
                _ => {}
            }
        }
        self.overlay_dirty = true;
    }

    fn input_key_name_edit(&mut self, code: KeyCode, state: ElementState, text: Option<&str>) {
        if state == ElementState::Pressed {
            self.keys.insert(code);
            let control = self.control_held();
            if let Some(editor) = self.name_edit.as_mut() {
                match code {
                    KeyCode::Escape if !editor.pending => self.name_edit = None,
                    KeyCode::Enter | KeyCode::NumpadEnter => self.submit_name_edit(),
                    KeyCode::Backspace => editor.backspace(),
                    KeyCode::KeyA if control => editor.clear(),
                    _ if !control => {
                        if let Some(text) = text {
                            editor.type_text(text);
                        }
                    }
                    _ => {}
                }
            }
            self.overlay_dirty = true;
        }
    }

    fn input_key_modal_escape(&mut self, code: KeyCode, state: ElementState) -> bool {
        if !(self.licenses_ui.is_some()
            || self.market_ui.is_some()
            || self.game_rules_ui.is_some()
            || self.fleet_editor.is_some()
            || self.parent_fleet_editor.is_some()
            || self.lend_lease_ui.is_some()
            || self.deploy.colonial.is_some()
            || self.prod.conversion_open)
        {
            return false;
        }
        if state == ElementState::Pressed && code == KeyCode::Escape {
            if self.licenses_ui.as_ref().is_none_or(|s| s.pending.is_none()) {
                self.licenses_ui = None;
                self.licenses_cache = None;
            }
            if self.market_ui.as_ref().is_none_or(|s| !s.pending) {
                self.market_ui = None;
            }
            if self.lend_lease_ui.as_ref().is_none_or(|s| !s.pending) {
                self.lend_lease_ui = None;
            }
            self.game_rules_ui = None;
            self.deploy.colonial = None;
            self.prod.conversion_open = false;
            if self.fleet_editor.as_ref().is_none_or(|state| !state.pending) {
                self.fleet_editor = None;
            }
            self.overlay_dirty = true;
        }
        true
    }

    fn input_key_save_dialog(&mut self, code: KeyCode, text: Option<&str>) {
        let control = self.control_held();
        let Some(dialog) = self.save_dialog.as_mut() else {
            return;
        };
        let outcome = match code {
            KeyCode::Escape => save_ui::Outcome::Cancel,
            KeyCode::Enter | KeyCode::NumpadEnter => dialog.confirm(),
            KeyCode::Backspace => {
                dialog.backspace();
                save_ui::Outcome::None
            }
            _ => {
                if let Some(text) = text
                    && !control
                {
                    dialog.type_text(text);
                }
                save_ui::Outcome::None
            }
        };
        self.apply_save_outcome(outcome);
    }

    fn input_key_production_designer(&mut self, code: KeyCode, text: Option<&str>) -> bool {
        let control = self.control_held();
        if let Some(state) = self.prod.naval.as_mut() {
            match code {
                KeyCode::Escape if state.editing_name => state.editing_name = false,
                KeyCode::Escape if state.slot.is_some() => state.slot = None,
                KeyCode::Escape if state.choosing_mio => state.choosing_mio = false,
                KeyCode::Escape => self.prod.naval = None,
                KeyCode::Enter | KeyCode::NumpadEnter => state.editing_name = false,
                KeyCode::Backspace if state.editing_name => {
                    state.name.pop();
                }
                KeyCode::KeyA if state.editing_name && control => state.name.clear(),
                _ if state.editing_name && !control => {
                    if let Some(text) = text {
                        state.type_text(text);
                    }
                }
                _ => {}
            }
            if let Some(window) = &self.window {
                window.set_ime_allowed(self.prod.naval.as_ref().is_some_and(|s| s.editing_name));
            }
            self.overlay_dirty = true;
            return true;
        }
        if let Some(state) = self.prod.air.as_mut() {
            match code {
                KeyCode::Escape if state.editing_name => state.editing_name = false,
                KeyCode::Escape if state.slot.is_some() => state.slot = None,
                KeyCode::Escape => self.prod.air = None,
                KeyCode::Enter | KeyCode::NumpadEnter => state.editing_name = false,
                KeyCode::Backspace if state.editing_name => {
                    state.name.pop();
                }
                KeyCode::KeyA if state.editing_name && control => state.name.clear(),
                _ if state.editing_name && !control => {
                    if let Some(text) = text {
                        state.type_text(text);
                    }
                }
                _ => {}
            }
            self.overlay_dirty = true;
            return true;
        }
        if let Some(state) = self.prod.tank.as_mut() {
            match code {
                KeyCode::Escape if state.editing_name => state.editing_name = false,
                KeyCode::Escape if state.slot.is_some() => state.slot = None,
                KeyCode::Escape => self.prod.tank = None,
                KeyCode::Enter | KeyCode::NumpadEnter => state.editing_name = false,
                KeyCode::Backspace if state.editing_name => {
                    state.name.pop();
                }
                KeyCode::KeyA if state.editing_name && control => state.name.clear(),
                _ if state.editing_name && !control => {
                    if let Some(text) = text {
                        state.type_text(text);
                    }
                }
                _ => {}
            }
            self.overlay_dirty = true;
            return true;
        }
        false
    }

    fn input_key_division_designer(&mut self, code: KeyCode, text: Option<&str>) {
        let control = self.control_held();
        if code == KeyCode::Escape && self.designer.as_ref().is_some_and(|d| d.models.is_some()) {
            if let Some(state) = self.designer.as_mut() {
                state.models = None;
            }
        } else if code == KeyCode::Escape && self.designer.as_ref().is_some_and(|d| d.line_cell.is_some()) {
            if let Some(state) = self.designer.as_mut() {
                state.line_cell = None;
            }
        } else if code == KeyCode::Escape && !self.designer.as_ref().is_some_and(|d| d.editing_name) {
            self.panel = self.designer.as_ref().map(|d| d.return_panel.into());
            self.designer = None;
        } else if let Some(state) = self.designer.as_mut() {
            match code {
                KeyCode::Escape | KeyCode::Enter | KeyCode::NumpadEnter => state.editing_name = false,
                KeyCode::Backspace if state.editing_name => {
                    state.draft.name.pop();
                }
                KeyCode::KeyA if state.editing_name && control => state.draft.name.clear(),
                _ if state.editing_name && !control => {
                    if let Some(text) = text {
                        for ch in text.chars().filter(|c| !c.is_control()) {
                            if state.draft.name.chars().count() < 40 {
                                state.draft.name.push(ch);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        self.overlay_dirty = true;
    }

    fn input_key_find(&mut self, code: KeyCode, text: Option<&str>) {
        let control = self.control_held();
        match code {
            KeyCode::Escape => self.set_find_open(false),
            KeyCode::Backspace => {
                self.find_query.pop();
            }
            KeyCode::Enter | KeyCode::NumpadEnter => {
                if let Some((_, province)) = self.find_results().first() {
                    self.jump_to_province(*province);
                    self.set_find_open(false);
                }
            }
            _ => {
                if let Some(text) = text
                    && !control
                {
                    for ch in text.chars().filter(|c| !c.is_control()) {
                        if self.find_query.chars().count() < 40 {
                            self.find_query.push(ch);
                        }
                    }
                }
            }
        }
        self.overlay_dirty = true;
    }

    fn input_key_game_escape(&mut self) {
        if self.army_abilities.open {
            self.army_abilities.open = false;
            self.overlay_dirty = true;
        } else if self.raids.open {
            if self.raids.picking_map {
                self.raids.picking_map = false;
            } else {
                self.raids.open = false;
            }
            self.overlay_dirty = true;
        } else if self.paradrop.open {
            if self.paradrop.picking_map {
                self.paradrop.picking_map = false;
            } else if self.paradrop.picker.take().is_none() {
                self.paradrop.open = false;
            }
            self.overlay_dirty = true;
        } else if self.invasion.open {
            if self.invasion.picking_map {
                self.invasion.picking_map = false;
            } else if self.invasion.picker.take().is_none() {
                self.invasion.open = false;
            }
            self.overlay_dirty = true;
        } else if self.help {
            self.help = false;
            self.overlay_dirty = true;
        } else if self.panel.as_deref() == Some(politics_ui::PANEL)
            && (self.politics.advisor_picker.is_some() || self.politics.picker.is_some())
        {
            self.politics.advisor_picker = None;
            self.politics.advisor_scroll = 0;
            self.politics.picker = None;
            self.overlay_dirty = true;
        } else if self.panel.as_deref() == Some(production_ui::PANEL) && self.prod.picker.is_some() {
            self.prod.open_picker(None, None);
            self.overlay_dirty = true;
        } else if self.settings.take().is_some()
            || self.plan_draw.take().is_some()
            || self.unit_map_order.take().is_some()
            || self.occupation_picker.take().is_some()
        {
            self.overlay_dirty = true;
        } else if self.mapmode_menu {
            self.mapmode_menu = false;
            self.overlay_dirty = true;
        } else if !self.selection.is_empty() {
            self.selection.clear();
            self.overlay_dirty = true;
        } else if self.panel.take().is_some() {
            self.overlay_dirty = true;
        } else {
            // The game's in-game menu.
            self.ingame_menu = true;
            self.overlay_dirty = true;
        }
    }

    fn input_key_gameplay(&mut self, code: KeyCode) {
        match code {
            KeyCode::KeyH
                if self.panel.as_deref() == Some(navy_air_ui::NAVY_PANEL)
                    && self.selected_fleet.is_some()
                    && self.settings.is_none()
                    && !self.help
                    && self.save_dialog.is_none() =>
            {
                self.click_unit_orders("fleet_mission_0");
            }
            KeyCode::Enter | KeyCode::NumpadEnter if self.plan_draw.is_some() => {
                self.finish_plan_draw();
            }
            // The game's battle-plan keys: Z front line, X offensive
            // line, Shift+X spearhead.
            KeyCode::KeyZ | KeyCode::KeyX if self.save_dialog.is_none() && !self.find_open => {
                let button = match (code, self.shift()) {
                    (KeyCode::KeyZ, _) => "cmdbar_drawdefence",
                    (_, true) => "cmdbar_drawspearhead",
                    _ => "cmdbar_drawoffence",
                };
                self.click_command_bar(button);
            }
            KeyCode::KeyR if !self.selection.is_empty() => {
                self.sim.command(crate::sim::Command::Army(crate::sim::ArmyCommand::Release {
                    owner: CountryId(self.player),
                    divisions: self.selection.clone(),
                }));
            }
            KeyCode::Escape => self.input_key_game_escape(),
            KeyCode::Space => self.sim.toggle_pause(),
            KeyCode::Equal | KeyCode::NumpadAdd => self.sim.change_speed(1),
            KeyCode::Minus | KeyCode::NumpadSubtract => self.sim.change_speed(-1),
            KeyCode::KeyM => self.set_mode(self.mode.next()),
            KeyCode::Comma => self.click("button_counters_color_mode"),
            KeyCode::KeyF => {
                self.set_find_open(true);
                self.mapmode_menu = false;
                self.overlay_dirty = true;
            }
            // The national focus window.
            KeyCode::KeyN => {
                self.panel = if self.panel.as_deref() == Some("nationalfocusview") { None } else { Some("nationalfocusview".into()) };
                self.overlay_dirty = true;
            }
            // The game's map-mode shortcuts.
            KeyCode::F1 => self.set_mode(MapMode::Political),
            KeyCode::F2 => self.set_mode(MapMode::Naval),
            KeyCode::F3 => self.set_mode(MapMode::Air),
            KeyCode::F4 => self.set_mode(MapMode::Supply),
            KeyCode::F5 => self.set_mode(MapMode::Terrain),
            KeyCode::F6 => self.set_mode(MapMode::Resistance),
            KeyCode::F7 => self.set_mode(MapMode::Compliance),
            KeyCode::F8 => self.set_mode(MapMode::Resources),
            KeyCode::F9 => self.set_mode(MapMode::Infrastructure),
            KeyCode::F10 => self.set_mode(MapMode::Factions),
            KeyCode::F11 => {
                let (message, target) = self
                    .command_notices
                    .review(&self.ui.loc, self.player)
                    .unwrap_or_else(|| (self.ui.loc.text("ENGINE_NO_REFUSALS"), None));
                if let Some(p) = target {
                    self.jump_to_province(p);
                }
                self.notice = Some((message, Instant::now()));
                self.overlay_dirty = true;
            }
            // Ctrl+S saves the game (F1..F10 are taken by map modes).
            KeyCode::KeyS if self.control_held() => {
                self.sim.command(crate::sim::Command::Country(crate::sim::CountryCommand::SaveGame { path: "save.aoww".into() }));
            }
            _ => {}
        }
    }
    pub(super) fn input_scroll(&mut self, delta: MouseScrollDelta) {
        if self.audio.open || self.ingame_menu || self.settings.is_some() || self.help || self.save_dialog.is_some() {
            return;
        }
        if self.name_edit.is_some()
            || self.licenses_ui.is_some()
            || self.market_ui.is_some()
            || self.game_rules_ui.is_some()
            || self.fleet_editor.is_some()
            || self.parent_fleet_editor.is_some()
            || self.lend_lease_ui.is_some()
            || self.air_batches.is_some()
            || self.deploy.colonial.is_some()
            || self.prod.conversion_open
        {
            return;
        }
        let steps = match delta {
            MouseScrollDelta::LineDelta(_, y) => y,
            MouseScrollDelta::PixelDelta(p) => aoww_types::cast::f64_to_f32(p.y / 60.0),
        };
        let step_dir = aoww_types::cast::f64_to_i64(f64::from(steps.signum()));
        let scroll_step = |current: usize, delta_rows: i64, max: usize| -> usize {
            aoww_types::cast::to_usize((aoww_types::cast::to_i64(current) - delta_rows).clamp(0, aoww_types::cast::to_i64(max)))
        };
        if crate::query::presentation::peace_pending(&self.world, self.player).is_some()
            && !self.ingame_menu
            && self.settings.is_none()
            && !self.help
            && self.save_dialog.is_none()
        {
            let n = crate::query::presentation::peace_panel(&crate::query::RULES, &self.world, self.player)
                .map_or(0, |p| peace_ui::row_count(&p));
            self.peace_scroll = scroll_step(
                self.peace_scroll,
                step_dir,
                n.saturating_sub(peace_ui::page_size(self.ui_canvas.as_ref().map_or(720, |c| c.height))),
            );
            self.overlay_dirty = true;
            return;
        }
        if self.snap.player_event.is_some() || self.snap.operative_event.is_some() {
            let max =
                event_ui::page_count(&mut self.ui, &self.windows, &self.snap, &self.data.events, &self.data, self.player).saturating_sub(1);
            self.event_scroll = scroll_step(self.event_scroll, step_dir, max);
            self.overlay_dirty = true;
            return;
        }
        // Over the technology tree the wheel scrolls it (Shift: sideways).
        if self.panel.as_deref() == Some(research_ui::PANEL) && self.research.facilities_open && self.over_ui() {
            self.research.projects.page =
                aoww_types::cast::to_usize((aoww_types::cast::to_i64(self.research.projects.page) - step_dir).max(0));
            self.overlay_dirty = true;
            return;
        }
        if self.panel.as_deref() == Some(research_ui::PANEL) && self.research.tree_open && self.over_ui() {
            let sideways = self.shift();
            let (x, y) = &mut self.research.scroll;
            let d = -steps * 120.0;
            if sideways {
                *x = (*x + d).clamp(0.0, 1400.0)
            } else {
                *y = (*y + d).clamp(0.0, 1275.0)
            }
            self.overlay_dirty = true;
            return;
        }
        // Over the decisions the wheel scrolls them.
        if self.panel.as_deref() == Some(decision_ui::PANEL) && self.over_ui() {
            self.decision.scroll =
                scroll_step(self.decision.scroll, 2 * step_dir, crate::query::government::decision_scroll_limit(&self.world, &self.snap));
            self.overlay_dirty = true;
            return;
        }
        // Over the officer corps picker, the wheel scrolls the candidates.
        if self.panel.as_deref() == Some(officer_ui::PANEL)
            && let Some((k, ..)) = self.officers.picker
            && self.over_ui()
        {
            let n = self.snap.advisor_slots.get(k).map_or(0, |(_, _, c)| c.len());
            self.officers.scroll = scroll_step(self.officers.scroll, step_dir, n);
            self.overlay_dirty = true;
            return;
        }
        if self.panel.as_deref() == Some(politics_ui::PANEL) && self.politics.exiles_open && self.over_ui() {
            let n = crate::query::government::exile_count(&self.world, self.player);
            self.politics.exile_scroll = scroll_step(self.politics.exile_scroll, step_dir, n.saturating_sub(5));
            self.overlay_dirty = true;
            return;
        }
        if self.panel.as_deref() == Some(politics_ui::PANEL) && self.politics.subjects_open && self.over_ui() {
            let n = crate::query::government::subject_count(&self.world, self.player);
            self.politics.subject_scroll = scroll_step(self.politics.subject_scroll, step_dir, n.saturating_sub(7));
            self.overlay_dirty = true;
            return;
        }
        if self.panel.as_deref() == Some(politics_ui::PANEL) && self.politics.advisor_picker.is_some() && self.over_ui() {
            let n = crate::query::government::political_advisor_candidate_count(&self.snap);
            self.politics.advisor_scroll = scroll_step(self.politics.advisor_scroll, step_dir, n);
            self.overlay_dirty = true;
            return;
        }
        if self.panel.as_deref() == Some(politics_ui::PANEL)
            && self.politics.picker.is_none()
            && let Some(canvas) = &self.ui_canvas
            && self.ui_cursor().x >= 6.0
            && self.ui_cursor().x < 556.0
            && self.ui_cursor().y >= 128.0
            && self.ui_cursor().y < canvas.height as f32 - 6.0
        {
            let max = politics_ui::max_scroll(canvas.height);
            self.politics.scroll = (self.politics.scroll - steps * 48.0).clamp(0.0, max);
            self.overlay_dirty = true;
            return;
        }
        // Over the trade panel's seller list, the wheel scrolls it.
        if self.panel.as_deref() == Some(trade_ui::PANEL) && self.over_ui() {
            let units = self.snap.res_units.get(self.trade.selected).copied().unwrap_or(0);
            let sellers = self.snap.trade_offers.iter().filter(|o| o.get(self.trade.selected).copied().unwrap_or(0) >= units).count();
            self.trade.scroll = scroll_step(self.trade.scroll, 2 * step_dir, sellers);
            self.overlay_dirty = true;
            return;
        }
        // Over the diplomacy list the wheel scrolls it.
        if self.panel.as_deref() == Some(diplomacy_ui::PANEL) && self.diplo_target == self.player && self.over_ui() {
            self.diplomacy.scroll = scroll_step(self.diplomacy.scroll, 3 * step_dir, self.data.countries.len());
            self.overlay_dirty = true;
            return;
        }
        if self.panel.as_deref() == Some(diplomacy_ui::PANEL) && self.diplo_target != self.player && self.over_ui() {
            self.diplomacy.action_scroll = scroll_step(self.diplomacy.action_scroll, step_dir, 8);
            self.overlay_dirty = true;
            return;
        }
        // Over the construction panel the wheel scrolls the queue.
        if self.panel.as_deref() == Some(construction_ui::PANEL) && self.over_ui() {
            let n = self.snap.build_queue.len();
            self.construction.scroll = scroll_step(self.construction.scroll, step_dir, n.saturating_sub(1));
            self.overlay_dirty = true;
            return;
        }
        // Over the deployment panel the wheel scrolls the queue.
        if self.panel.as_deref() == Some(deployment_ui::PANEL) && self.over_ui() {
            let n = self.snap.training.len();
            self.deploy.scroll = scroll_step(self.deploy.scroll, step_dir, n.saturating_sub(1));
            self.overlay_dirty = true;
            return;
        }
        // Over the production panel the wheel scrolls its lines.
        if self.panel.as_deref() == Some(logistics_ui::PANEL) && self.over_ui() {
            self.prod.logistics_page = if steps > 0.0 {
                self.prod.logistics_page.saturating_sub(1)
            } else {
                (self.prod.logistics_page + 1).min(logistics_ui::LAST_PAGE)
            };
            self.overlay_dirty = true;
            return;
        }
        if self.panel.as_deref() == Some(production_ui::PANEL)
            && (self.prod.mio.is_some() || self.prod.tank.is_some() || self.prod.air.is_some() || self.prod.naval.is_some())
        {
            return;
        }
        if self.panel.as_deref() == Some(intelligence_ui::PANEL) && self.operative_mission_ui.is_some() {
            return;
        }
        if self.panel.as_deref() == Some(production_ui::PANEL) && self.over_ui() {
            if let Some(category) = self.prod.picker
                && let Some(area) =
                    self.ui.hits.iter().find(|h| h.name == "prod_picker_area" && h.rect.contains(self.ui_cursor().x, self.ui_cursor().y))
            {
                let count =
                    crate::query::economy_ui::production_choices(&crate::query::RULES, &self.world, self.player, category.core()).len();
                let top = area.rect.y + 85.0;
                let height = self.ui_viewport().logical.1;
                let max_page = count.div_ceil(production_ui::picker_page_size(height, top)).saturating_sub(1);
                self.prod.picker_page =
                    if steps > 0.0 { self.prod.picker_page.saturating_sub(1) } else { (self.prod.picker_page + 1).min(max_page) };
                self.overlay_dirty = true;
                return;
            }
            let n = self.snap.production_lines.get(self.player as usize).map_or(0, |l| l.len());
            let s = &mut self.prod.scroll;
            *s = if steps > 0.0 { s.saturating_sub(1) } else { (*s + 1).min(n.saturating_sub(1)) };
            self.overlay_dirty = true;
            return;
        }
        // Over the focus window the wheel scrolls the tree (Shift: sideways).
        if self.panel.as_deref() == Some("nationalfocusview") && self.over_ui() {
            let sideways = self.shift();
            if let Some(sc) = &mut self.focus_scroll {
                let d = steps * 90.0;
                if sideways {
                    sc.x += d
                } else {
                    sc.y += d
                }
                self.overlay_dirty = true;
            }
            return;
        }
        if self.panel.as_deref() == Some(politics_ui::PANEL) && (self.politics.picker.is_some() || self.politics.advisor_picker.is_some()) {
            return;
        }
        self.zoom_at_cursor(steps);
    }
    pub(super) fn input_cursor(&mut self, position: winit::dpi::PhysicalPosition<f64>) {
        let cursor = Vec2::new(aoww_types::cast::f64_to_f32(position.x), aoww_types::cast::f64_to_f32(position.y));
        if cursor != self.cursor {
            self.qol_map_dirty = true;
        }
        self.cursor = cursor;
        if self.minimap_drag {
            self.jump_to_minimap_cursor();
            return;
        }
        // Button hit rectangles are authoritative. Some buttons
        // draw transparent pixels (or sit over transparent panels),
        // so testing the composited pixel alpha first makes them
        // impossible to hover or click.
        let hover = self.button_at_cursor();
        if hover != self.ui.hovered {
            if let Some(button) = hover.as_deref() {
                self.ui_sound(button, true);
            }
            self.ui.hovered = hover;
            self.overlay_dirty = true;
        }
        if self.box_start.is_some() || self.plan_draw.is_some() {
            self.overlay_dirty = true;
        }
        if self.plan_draw.is_some() && !self.over_ui() {
            let partial = self.plan_draw.as_ref().is_some_and(|d| d.drag_anchor.is_some());
            self.plan_preview_to_cursor(partial);
        }
        if let (Some(anchor), Some(r)) = (self.drag_anchor, &self.renderer) {
            let (w, h) = r.size();
            if let Some(now) = self.camera.pick(self.cursor, Vec2::new(w as f32, h as f32)) {
                // Keep the grabbed map point under the cursor.
                self.camera.target += anchor - now;
                self.camera.clamp();
            }
        }
    }
    pub(super) fn input_mouse(&mut self, state: ElementState, button: MouseButton) {
        if self.file_alert_takes_mouse(state, button) {
            return;
        }
        if self.audio.open && button != MouseButton::Left {
            return;
        }
        if self.snap.player_event.is_some() || self.snap.operative_event.is_some() {
            if button == MouseButton::Left
                && state == ElementState::Released
                && let Some(option) = self.button_at_cursor()
            {
                self.ui_sound(&option, false);
                self.click(&option);
            }
            return;
        }
        let size = self.renderer.as_ref().map(|r| r.size()).unwrap_or((1, 1));
        let size = Vec2::new(size.0 as f32, size.1 as f32);
        // The UI takes clicks over its drawn areas; the map gets the rest.
        if button == MouseButton::Left && state == ElementState::Released && self.minimap_drag {
            self.minimap_drag = false;
            return;
        }
        // A plan line can be drawn with one drag. Single clicks still
        // add waypoints, with Enter/right click completing the line.
        if button == MouseButton::Left
            && state == ElementState::Released
            && self.plan_draw.as_ref().is_some_and(|d| !d.uses_border())
            && self.press.is_some()
        {
            if !self.over_ui() {
                self.plan_add_point();
            }
            self.press = None;
            self.box_start = None;
            self.ui_press = None;
            self.overlay_dirty = true;
            return;
        }
        if button == MouseButton::Left && state == ElementState::Released && self.plan_draw.is_some() && self.press.is_some() {
            if !self.over_ui() {
                self.plan_preview_to_cursor(false);
            }
            self.press = None;
            self.box_start = None;
            self.ui_press = None;
            if self.plan_draw.as_ref().is_some_and(|d| d.points.len() >= 2) {
                self.finish_plan_draw();
            } else {
                self.notice = Some((self.ui.loc.text("ENGINE_PLAN_CANNOT_REACH"), Instant::now()));
            }
            self.overlay_dirty = true;
            return;
        }
        // A selection drag can end over a counter or panel. Finish it
        // before the generic UI branch returns, or the box persists.
        if button == MouseButton::Left
            && state == ElementState::Released
            && let Some(a) = self.box_start.take()
        {
            let clicked = self.press.is_some_and(|p| p.distance(self.cursor) < 4.0);
            if clicked {
                if !self.over_ui() && self.button_at_cursor().is_none() {
                    self.click_map();
                }
            } else {
                self.select_box(a, self.cursor);
            }
            self.press = None;
            self.ui_press = None;
            self.overlay_dirty = true;
            return;
        }
        // A right click on a UI element (removing factories from a line,
        // dismissing an alert).
        if button == MouseButton::Right && (self.button_at_cursor().is_some() || self.over_ui()) {
            if state == ElementState::Released
                && let Some(b) = self.button_at_cursor()
            {
                if self.click_alerts(&b) {
                    return;
                }
                if !self.click_production(&b, true) {
                    self.click_research(&b, true);
                }
            }
            return;
        }
        if button == MouseButton::Left && (self.button_at_cursor().is_some() || self.over_ui()) {
            match state {
                ElementState::Pressed if self.button_at_cursor().as_deref() == Some(MINIMAP) => {
                    self.minimap_drag = true;
                    self.jump_to_minimap_cursor();
                }
                ElementState::Pressed => self.ui_press = self.button_at_cursor(),
                ElementState::Released => {
                    if let Some(b) = self.ui_press.take().filter(|b| Some(b) == self.button_at_cursor().as_ref()) {
                        self.ui_sound(&b, false);
                        self.click(&b);
                    }
                }
            }
            return;
        }
        match self.screen {
            frontend::Screen::Game if !self.ingame_menu => {}
            frontend::Screen::Countries if button == MouseButton::Left && state == ElementState::Released => {
                // As in the game: any country can be picked on the map.
                let p = self.province_at(self.cursor);
                let c = self.snap.controller.get(p as usize).copied().unwrap_or(NONE);
                if let Some(country) = self.data.countries.get(usize::from(c)) {
                    self.front.country = country.tag.clone();
                    self.overlay_dirty = true;
                }
                return;
            }
            _ => return,
        }
        // As in the game: left drags a selection box, right and middle
        // drag the map; a right click orders the selection there.
        match (button, state) {
            (MouseButton::Left, ElementState::Pressed) => {
                self.press = Some(self.cursor);
                if self.plan_draw.is_some() {
                    self.box_start = None;
                    if self.plan_draw.as_ref().is_some_and(|draw| !draw.uses_border()) {
                        self.plan_add_point();
                    }
                } else {
                    self.box_start = Some(self.cursor);
                }
            }
            (MouseButton::Right, ElementState::Pressed) if self.plan_draw.as_ref().is_some_and(|d| !d.uses_border()) => {
                self.press = Some(self.cursor);
            }
            (MouseButton::Right, ElementState::Pressed) if self.plan_draw.is_some() => {
                self.press = Some(self.cursor);
                let target = self.plan_target_at_cursor();
                if let Some(draw) = self.plan_draw.as_mut() {
                    draw.drag_anchor = target.map(|(_, p)| p);
                    draw.enemy = target.map(|(enemy, _)| enemy);
                }
                self.drag_anchor = None;
            }
            (MouseButton::Right | MouseButton::Middle, ElementState::Pressed) => {
                self.press = Some(self.cursor);
                self.drag_anchor = self.camera.pick(self.cursor, size);
            }
            (_, ElementState::Released) => {
                let clicked = self.press.is_some_and(|p| p.distance(self.cursor) < 4.0);
                match button {
                    MouseButton::Left if clicked => self.click_map(),
                    MouseButton::Left => {
                        if let Some(a) = self.box_start {
                            self.select_box(a, self.cursor);
                        }
                    }
                    MouseButton::Right if self.plan_draw.as_ref().is_some_and(|d| !d.uses_border()) => {
                        // A right click ends an advance line.
                        if self.plan_draw.as_ref().is_some_and(|d| !d.points.is_empty()) {
                            self.finish_plan_draw();
                        } else {
                            self.notice = Some((self.ui.loc.text("ENGINE_PLAN_NEED_TWO"), Instant::now()));
                        }
                    }
                    MouseButton::Right if self.plan_draw.is_some() => {
                        if self.plan_draw.as_ref().is_some_and(|d| d.drag_anchor.is_some()) {
                            self.plan_preview_to_cursor(true);
                            if self.plan_draw.as_ref().is_some_and(|d| d.points.len() >= 2) {
                                self.finish_plan_draw();
                            } else {
                                self.notice = Some((self.ui.loc.text("ENGINE_PLAN_NEED_TWO"), Instant::now()));
                            }
                        }
                        if let Some(draw) = self.plan_draw.as_mut() {
                            draw.drag_anchor = None;
                        }
                    }
                    MouseButton::Right if clicked => {
                        if self.selection.is_empty() {
                            // Nothing to order: the map context menu, as in
                            // the game.
                            let p = self.province_at(self.cursor);
                            if p != 0 && crate::query::presentation::is_land(&self.world, p as usize) {
                                self.context_menu = Some((self.cursor, p));
                                self.overlay_dirty = true;
                            }
                        } else {
                            self.order_to_cursor();
                        }
                    }
                    _ => {}
                }
                self.press = None;
                self.drag_anchor = None;
                self.box_start = None;
                self.overlay_dirty = true;
            }
            _ => {}
        }
    }
}
