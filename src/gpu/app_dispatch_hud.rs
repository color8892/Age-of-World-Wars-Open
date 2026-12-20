//! HUD, context menu, event, logistics, and general control click dispatch helpers.
use super::*;
use crate::sim::CountryId;

impl App {
    pub(super) fn click_hud_and_events(&mut self, button: &str) -> bool {
        match button {
            "open_designer_button" if self.panel.as_deref() == Some("countryofficercorpview") => {
                self.designer = Some(division_designer_ui::DesignerUi::new(
                    None,
                    crate::sim::DivisionTemplate::standard_infantry(),
                    "countryofficercorpview",
                ));
                self.panel = Some(division_designer_ui::PANEL.into());
                self.overlay_dirty = true;
                return true;
            }
            "menu_button" => {
                self.ingame_menu = true;
                self.mapmode_menu = false;
                self.set_find_open(false);
                self.overlay_dirty = true;
                return true;
            }
            "mapmodes_all" => {
                self.mapmode_menu = !self.mapmode_menu;
                self.set_find_open(false);
                self.overlay_dirty = true;
                return true;
            }
            "open_find_view_button" => {
                self.set_find_open(!self.find_open);
                self.mapmode_menu = false;
                self.overlay_dirty = true;
                return true;
            }
            _ => {}
        }
        if let Some(country) = button.strip_prefix("state_country_").and_then(|s| s.parse::<u16>().ok()) {
            if self.panel.as_deref() == Some(state_ui::PANEL) && (country as usize) < self.data.countries.len() {
                self.diplo_target = country;
                self.panel = Some(diplomacy_ui::PANEL.into());
                self.overlay_dirty = true;
            }
            return true;
        }
        if let Some(index) = button.strip_prefix("select_mapmode_").and_then(|s| s.parse::<usize>().ok())
            && let Some(&(mode, _)) = MAPMODE_MENU.get(index)
        {
            self.set_mode(mode);
            return true;
        }
        if let Some(rest) = button.strip_prefix("ctx_") {
            let province = self.context_menu.map(|(_, p)| p).unwrap_or(0);
            self.context_menu = None;
            // Only what the menu offered for this province counts.
            if !self.context_entries(province).iter().any(|(id, _)| id.strip_prefix("ctx_") == Some(rest)) {
                self.overlay_dirty = true;
                return true;
            }
            match rest {
                "state" => {
                    self.state_view_prov = province;
                    self.state_detail_page = 0;
                    self.occupation_picker = None;
                    self.panel = Some(state_ui::PANEL.into());
                }
                "select" => {
                    self.selection = self.snap.units.iter().filter(|u| u.owner == self.player && u.loc == province).map(|u| u.id).collect();
                    self.selected = province;
                }
                "build" => self.panel = Some(construction_ui::PANEL.into()),
                "country" => {
                    if let Some(&c) = self.snap.controller.get(province as usize).filter(|&&c| c != NONE) {
                        self.diplo_target = c;
                        self.panel = Some(diplomacy_ui::PANEL.into());
                    }
                }
                "declare" => {
                    if let Some(&c) = self.snap.controller.get(province as usize).filter(|&&c| c != NONE) {
                        self.sim.command(crate::sim::Command::Diplomacy(crate::sim::DiplomacyCommand::DeclareWar {
                            owner: CountryId(self.player),
                            target: c,
                        }));
                    }
                }
                "delplan" => {
                    for plan_id in crate::query::app::plans_through(&self.world, self.player, province) {
                        self.sim.command(crate::sim::Command::BattlePlan(crate::sim::BattlePlanCommand::DeleteBattlePlan {
                            owner: CountryId(self.player),
                            plan_id,
                        }));
                    }
                }
                "center" => {
                    if let Some(&(x, y)) = crate::query::app::map_geometry(&self.world).centroid.get(province as usize) {
                        self.camera.target = Vec2::new(x, y);
                        self.camera.clamp();
                    }
                }
                _ => {}
            }
            self.overlay_dirty = true;
            return true;
        }
        if let Some(index) = button.strip_prefix("find_result_").and_then(|s| s.parse::<usize>().ok()) {
            let province = self.find_results().get(index).map(|x| x.1);
            if let Some(province) = province {
                self.jump_to_province(province);
            }
            self.set_find_open(false);
            self.overlay_dirty = true;
            return true;
        }
        if let Some(index) = button.strip_prefix("alert_").and_then(|s| s.parse::<usize>().ok()) {
            if let Some(alert) = self.player_alerts().get(index) {
                if alert.dismissed {
                    // A dismissed alert comes back when clicked.
                    let key = alert.key.clone();
                    self.config.dismissed_alerts.retain(|k| !alert_key_matches(k, &key));
                    if let Err(e) = self.persist_settings() {
                        self.notice = Some((e, Instant::now()));
                    }
                } else {
                    self.panel = Some(alert.panel.to_owned());
                    if alert.panel == diplomacy_ui::PANEL {
                        self.diplo_target = alert
                            .key
                            .strip_prefix("diplomacy_request_")
                            .and_then(|s| s.split('_').next())
                            .and_then(|s| s.parse().ok())
                            .unwrap_or(self.player);
                    }
                }
            }
            self.overlay_dirty = true;
            return true;
        }
        if self.snap.player_event.is_some() || self.snap.operative_event.is_some() {
            if let Some(option) = event_ui::click(button) {
                if self.event_news_context.is_none()
                    && self.snap.player_event_choices.contains(&option)
                    && let Some((event, from)) = self.snap.player_event
                {
                    let context = crate::runner::EventChoiceContext {
                        owner: self.player,
                        event,
                        from,
                        option,
                        day: crate::query::client::world_day(&self.world),
                        revision: crate::query::client::player_command_revision(&self.world),
                    };
                    let ticket = self.sim.choose_displayed_event(context);
                    self.event_news_context = Some((ticket, context));
                }
            } else if self.snap.player_event.is_none()
                && let Some(event) = &self.snap.operative_event
                && let Some(option) = event_ui::operative_click(button)
            {
                self.sim.command(crate::sim::Command::Intelligence(crate::sim::IntelligenceCommand::OperativeEventChoice {
                    owner: CountryId(self.player),
                    dispatch_id: event.dispatch_id,
                    option,
                }));
            }
            return true;
        }
        if self.panel.as_deref() == Some(logistics_ui::PANEL)
            && let Some(page) = logistics_ui::page_from_button(button, self.prod.logistics_page)
        {
            self.prod.logistics_page = page;
            self.overlay_dirty = true;
            return true;
        }
        if self.panel.as_deref() == Some(logistics_ui::PANEL) && button == "supply_shortage_jump_button" {
            let (count, province) = logistics_ui::supply_shortage(&self.snap, self.player);
            self.panel = None;
            self.set_mode(MapMode::Supply);
            if let Some(province) = province {
                self.jump_to_province(province);
                let message = self.ui.loc.template("ENGINE_SUPPLY_MAP_JUMPED", &[("COUNT", &count.to_string())]);
                self.notice = Some((message, Instant::now()));
            } else {
                self.notice = Some((self.ui.loc.text("ENGINE_SUPPLY_NO_SHORTAGE"), Instant::now()));
            }
            self.overlay_dirty = true;
            return true;
        }
        if self.panel.as_deref() == Some(logistics_ui::PANEL)
            && let Some(equipment) = logistics_ui::equipment_from_button(button)
        {
            let category = production_ui::Category::for_equipment(equipment);
            let line_pos = self.snap.production_lines.get(self.player as usize).and_then(|lines| {
                lines
                    .iter()
                    .filter(|line| production_ui::Category::for_equipment(line.equipment_type) == category)
                    .position(|line| line.equipment_type == equipment)
            });
            self.prod.filter = Some(category);
            self.prod.scroll = line_pos.unwrap_or(0);
            self.prod.open_picker(line_pos.is_none().then_some(category), None);
            self.panel = Some(production_ui::PANEL.into());
            if line_pos.is_none() {
                self.notice = Some((self.ui.loc.text("ENGINE_LOGISTICS_NO_LINE"), Instant::now()));
            }
            self.overlay_dirty = true;
            return true;
        }
        false
    }

    pub(super) fn click_general_controls(&mut self, button: &str) {
        match button {
            "dismissed_alerts_button" => {
                self.show_dismissed = !self.show_dismissed;
                self.overlay_dirty = true;
            }
            "help_button" => {
                self.help = !self.help;
                self.overlay_dirty = true;
            }
            "pause_button_date" | "pause_button_date_paused" => self.sim.toggle_pause(),
            "button_speedup" => self.sim.change_speed(1),
            "button_speeddown" => self.sim.change_speed(-1),
            b if b.starts_with("button_speedstep") => {
                if let Ok(n) = b.trim_start_matches("button_speedstep").parse::<u32>() {
                    self.sim.speed.store(n.clamp(1, 5), Ordering::Relaxed);
                }
            }
            "close_button" | "close" => self.panel = None,
            "add_national_goal_button" => self.panel = Some("nationalfocusview".into()),
            // The focus view's cancel: drop the focus in progress.
            "drop_focus_button" => {
                if self.snap.focus_current.get(self.player as usize).copied().flatten().is_some() {
                    self.sim
                        .command(crate::sim::Command::Country(crate::sim::CountryCommand::CancelFocus { owner: CountryId(self.player) }));
                    self.notice = Some(("已取消当前国策".into(), Instant::now()));
                } else {
                    self.notice = Some(("当前没有进行中的国策".into(), Instant::now()));
                }
            }
            // The state view's scorched-earth order.
            "scorched_earth_state_button" => {
                let state = self.prov_state.get(self.state_view_prov as usize).copied().unwrap_or(u32::MAX);
                let owned = state_owned_and_held_by(&self.world, state as usize, self.player);
                if owned {
                    self.sim.command(crate::sim::Command::Country(crate::sim::CountryCommand::ScorchedEarth {
                        owner: CountryId(self.player),
                        state: aoww_types::cast::to_u16(state),
                    }));
                    self.notice = Some((self.ui.loc.text("ENGINE_SCORCHED_ORDERED"), Instant::now()));
                } else {
                    self.notice = Some((self.ui.loc.text("ENGINE_SCORCHED_REQUIRES_OWNER_CONTROL"), Instant::now()));
                }
            }
            b if b.starts_with("focus_bypass_") => {
                if let Ok(focus) = b.trim_start_matches("focus_bypass_").parse::<u16>() {
                    match crate::query::client::focus_bypass_command(&crate::query::RULES, &self.world, self.player, focus) {
                        Ok(command) => self.sim.command(command),
                        Err(error) => self.notice = Some((error, Instant::now())),
                    }
                }
            }
            b if b.starts_with("focus_") => {
                if let Ok(focus) = b.trim_start_matches("focus_").parse::<u16>() {
                    self.sim.command(crate::sim::Command::Country(crate::sim::CountryCommand::StartFocus {
                        owner: CountryId(self.player),
                        focus,
                    }));
                }
            }
            b if let Some(mode) = mapmode_for(b) => self.set_mode(mode),
            // The map-mode window's display switches.
            "button_fog" => {
                self.fog_of_war = !self.fog_of_war;
                let text = if self.fog_of_war { "战争迷雾：开" } else { "战争迷雾：关（显示全部敌军）" };
                self.notice = Some((text.into(), Instant::now()));
            }
            "day_night_toggle" => {
                self.day_night = !self.day_night;
                let text = if self.day_night { "昼夜变化：开" } else { "昼夜变化：关" };
                self.notice = Some((text.into(), Instant::now()));
            }
            "player_counters_toggle" => {
                self.counters = !self.counters;
                let text = if self.counters { "单位计数器：显示" } else { "单位计数器：隐藏" };
                self.notice = Some((text.into(), Instant::now()));
            }
            "button_counters_color_mode" => {
                self.counter_color = match self.counter_color {
                    units::CounterColor::Flag => units::CounterColor::Country,
                    units::CounterColor::Country => units::CounterColor::Flag,
                };
                let text = match self.counter_color {
                    units::CounterColor::Flag => "计数器配色：国旗",
                    units::CounterColor::Country => "计数器配色：国家颜色",
                };
                // The atlas holds the tiles themselves, so it is rebuilt.
                let atlas = units::build_atlas_with_nato(
                    &mut self.ui,
                    &self.game_dir,
                    &crate::query::presentation::country_appearances(&self.world),
                    self.counter_color,
                    self.config.singleplayer[3],
                );
                if let Some(r) = &mut self.renderer {
                    r.set_counter_atlas(&atlas);
                }
                self.notice = Some((text.into(), Instant::now()));
            }
            b => {
                if let Some(w) = panel_for(b) {
                    if w == faction_ui::PANEL && self.snap.faction_leader.get(self.player as usize).copied().flatten().is_none() {
                        self.notice = Some(("尚未加入任何阵营".into(), Instant::now()));
                    } else {
                        self.panel = if self.panel.as_deref() == Some(w) { None } else { Some(w.to_owned()) };
                        // The top bar opens diplomacy on the player's own country.
                        if w == diplomacy_ui::PANEL {
                            self.diplo_target = self.player;
                        }
                    }
                } else {
                    if DISPLAY_ONLY.contains(&b) {
                        // A display frame of the original window: nothing to do
                        // and nothing to complain about.
                        return;
                    }
                    // A shown-but-unported system says which one it is; anything
                    // else names the control, so the gap is easy to find.
                    match UNSUPPORTED_SHOWN.iter().find(|(name, _)| *name == b) {
                        Some((_, text)) => self.notice = Some(((*text).to_owned(), Instant::now())),
                        None => self.notice_loc("NOTICE_BUTTON_NOT_WIRED", &[("BUTTON", b)]),
                    }
                }
            }
        }
        self.overlay_dirty = true;
    }
}
