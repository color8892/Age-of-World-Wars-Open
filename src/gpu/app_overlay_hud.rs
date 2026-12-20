//! Overlay HUD composition, modal overlays, map annotations, and post-map UI helpers.
use super::*;

// Preserve input pixels only on the first passive draw. Scaled views
// already have an independent logical layer.
pub(super) fn passive_canvas<'a>(canvas: &'a mut Image, lower_ui: &mut Option<Image>) -> &'a mut Image {
    lower_ui.get_or_insert_with(|| canvas.clone());
    canvas
}

impl App {
    pub(super) fn refresh_frontend_overlay(&mut self, force: bool, viewport: ui_scale::Viewport, ui_cursor: Vec2) {
        if !force && !self.overlay_dirty {
            return;
        }
        let Some(r) = &mut self.renderer else { return };
        let (w, h) = viewport.logical;
        self.ui.clear_controls();
        let mut canvas = Image::new(w, h);
        frontend::draw(
            &mut self.ui,
            &mut canvas,
            &self.windows,
            &mut self.front,
            self.screen,
            &self.game_dir,
            &self.data,
            &crate::query::presentation::country_appearances(&self.world),
        );
        audio_ui::draw(&mut self.ui, &mut canvas, &self.audio, true);
        if let Some(s) = self.settings.as_ref() {
            draw_modal_settings(&mut self.ui, &mut canvas, &self.windows, s, viewport);
        }
        if self.help {
            self.ui.clear_controls();
            help_ui::prepare(&mut self.ui);
            help_ui::draw(&mut self.ui, &mut canvas, &self.windows);
        }
        if let Some(credits) = &self.credits {
            credits_ui::draw(&mut self.ui, &mut canvas, credits);
        }
        if let Some(nudge) = &self.nudge {
            let geom = crate::query::app::map_geometry(&self.world);
            let p = nudge.province.min(aoww_types::cast::to_u32(geom.num_provinces().saturating_sub(1)));
            let idx = p as usize;
            let state_name = self
                .data
                .states
                .iter()
                .find(|s| s.provinces.contains(&p))
                .and_then(|s| self.state_names.get(&s.id))
                .cloned()
                .unwrap_or_else(|| "-".into());
            let centroid = geom.centroid.get(idx).copied().unwrap_or((0.0, 0.0));
            let anchor = self.unit_pos.get(idx).map_or(centroid, |v| (v[0], v[1]));
            let def = geom.defs.get(idx);
            let info = nudge_ui::ProvinceInfo {
                id: p,
                total_provinces: aoww_types::cast::to_u32(geom.num_provinces()),
                state_name,
                centroid,
                unit_anchor: anchor,
                is_sea: def.is_some_and(|d| d.kind == crate::map::ProvKind::Sea),
                is_coastal: def.is_some_and(|d| d.coastal),
            };
            nudge_ui::draw(&mut self.ui, &mut canvas, nudge, &info);
        }
        if let Some((text, _)) = &self.notice {
            draw_tooltip(&mut self.ui, &mut canvas, ui_cursor.x + 16.0, ui_cursor.y + 16.0, text);
        }
        if let Some(alert) = &self.file_alert {
            file_alert::draw(&mut self.ui, &mut canvas, alert);
        }
        if viewport.identity() {
            r.set_overlay(&canvas);
        } else {
            r.set_overlay(&viewport.present(&canvas));
        }
        self.ui_canvas = Some(canvas);
        self.overlay_dirty = false;
    }

    pub(super) fn selected_units_summary(&self) -> Option<String> {
        let chosen: Vec<_> = self.selected_units().collect();
        let n = aoww_types::cast::to_u32(chosen.len());
        (n > 0).then(|| {
            let strength: u32 = chosen.iter().map(|u| u.strength as u32).sum::<u32>() / n / 10;
            let org: u32 = chosen.iter().map(|u| u.org as u32).sum::<u32>() / n / 10;
            let armor = chosen.iter().filter(|u| u.kind == crate::sim::DivisionKind::Armor).count();
            let cav = chosen.iter().filter(|u| u.kind == crate::sim::DivisionKind::Cavalry).count();
            let inf = chosen.len() - armor - cav;
            let front = chosen.iter().filter(|u| u.front != NONE).count();
            let moving = chosen.iter().filter(|u| u.front == NONE && u.order != u32::MAX).count();
            let holding = chosen.iter().filter(|u| u.manual && u.front == NONE && u.order == u32::MAX).count();
            let auto = chosen.len() - front - moving - holding;
            let comp = match (armor > 0, cav > 0) {
                (true, true) => format!(" (裝甲 {armor} · 騎兵 {cav} · 步兵 {inf})"),
                (true, false) => format!(" (裝甲 {armor} · 步兵 {inf})"),
                (false, true) => format!(" (騎兵 {cav} · 步兵 {inf})"),
                (false, false) => String::new(),
            };
            let fa = chosen.iter().filter(|u| u.directive == crate::sim::TacticalDirective::ForceAttack).count();
            let ls = chosen.iter().filter(|u| u.directive == crate::sim::TacticalDirective::LastStand).count();
            let dir_str = match (fa > 0, ls > 0) {
                (true, true) => format!(" | 特技: 強攻 {fa} · 決死 {ls}"),
                (true, false) => format!(" | 特技: 強攻 {fa}"),
                (false, true) => format!(" | 特技: 決死 {ls}"),
                (false, false) => String::new(),
            };
            format!("已選 {n} 個師{comp}{dir_str} | 平均兵力 {strength}% | 組織度 {org}% | 戰線 {front} · 行軍 {moving} · 駐守 {holding} · AI 指揮 {auto}")
        })
    }

    pub(super) fn compose_game_overlay(&mut self, size: (u32, u32), view: Option<[f32; 4]>, alert_list: &[Alert]) -> Image {
        let values = topbar_values(&self.ui, self.player, &self.data, &self.snap, self.date);
        set_focus_overrides(&mut self.ui, &self.world, &self.snap, &self.data, self.player);
        let names = &self.state_names;
        let state_name = |id: u32| names.get(&id).cloned();
        let scroll = *self.focus_scroll.get_or_insert_with(|| {
            crate::query::app::focus_tree(&self.world, self.player).map_or(Vec2::ZERO, |tree| focus_ui::initial_scroll(tree, size))
        });
        let fv = focus_view(&self.world, &self.snap, self.player, scroll, &state_name);
        let tag = self.data.countries.get(usize::from(self.player)).map(|c| c.tag.clone()).unwrap_or_default();
        let leader = self.front.info(&self.game_dir, &self.data, &tag);
        let catalog = if self.panel.as_deref() == Some(construction_ui::PANEL) {
            let panel = crate::query::catalog_construction::panel(
                &crate::query::RULES,
                &self.world,
                self.player,
                self.construction.catalog_province,
                self.construction.catalog_open,
            );
            self.construction.catalog_revision = Some(panel.revision);
            let count = if self.construction.catalog_queue { panel.projects.len() } else { panel.choices.len() };
            self.construction.catalog_page =
                self.construction.catalog_page.min(count.div_ceil(construction_ui::CATALOG_PAGE_SIZE).max(1) - 1);
            panel
        } else {
            self.construction.catalog_revision = None;
            Default::default()
        };
        let build_state_name =
            |s: u32| self.data.states.get(s as usize).and_then(|st| self.state_names.get(&st.id)).cloned().unwrap_or_default();
        let target = if (self.diplo_target as usize) < self.data.countries.len() { self.diplo_target } else { self.player };
        let target_tag = self.data.countries.get(usize::from(target)).map(|c| c.tag.clone()).unwrap_or_default();
        let target_info = self.front.info(&self.game_dir, &self.data, &target_tag);
        // Panel data below is built only for the panel that is open: the overlay is
        // recomposed whenever the camera moves, so closed panels must cost nothing.
        let panel_open = self.panel.clone();
        let open = |name: &str| panel_open.as_deref() == Some(name);
        let diplomacy_panel = open(diplomacy_ui::PANEL)
            .then(|| crate::query::government::diplomacy_panel(&crate::query::RULES, &self.world, &self.snap, self.player, target));
        let target_flag = live_flag(&mut self.front, &self.game_dir, &self.world, target);
        let diplomacy = diplomacy_panel.as_ref().map(|panel| diplomacy_ui::Diplo {
            snap: &self.snap,
            panel,
            action_scroll: self.diplomacy.action_scroll,
            player: self.player,
            target,
            tag: &target_tag,
            info: &target_info,
            flag: target_flag,
            focus: crate::query::app::focus_tree(&self.world, target),
            ideas: &self.data.idea_data,
            colors: self.party_colors,
            list: if target == self.player {
                let rows: Vec<u16> = crate::query::government::diplomacy_countries(&self.world, &self.snap, self.player)
                    .into_iter()
                    .skip(self.diplomacy.scroll)
                    .take(diplomacy_ui::LIST_ROWS)
                    .collect();
                rows.into_iter()
                    .map(|c| (c, country_name(&self.ui.loc, &self.world, c), live_flag(&mut self.front, &self.game_dir, &self.world, c)))
                    .collect()
            } else {
                Vec::new()
            },
        });
        let (subject_rows, exile_rows, politics_panel) = if open(politics_ui::PANEL) {
            let subjects = crate::query::government::subjects(&self.world, self.player);
            let exiles = crate::query::government::exiles(&crate::query::RULES, &self.world, self.player);
            (
                politics_ui::subject_rows(&subjects, &mut self.front, &self.game_dir, &self.ui.loc),
                politics_ui::exile_rows(&exiles, &mut self.front, &self.game_dir, &self.ui.loc),
                Some(crate::query::government::politics_panel(&self.world, &self.snap, self.player)),
            )
        } else {
            (Vec::new(), Vec::new(), None)
        };
        let politics = politics_panel.as_ref().map(|panel| politics_ui::Politics {
            snap: &self.snap,
            panel,
            player: self.player,
            tag: &tag,
            leader: &leader,
            focus: crate::query::app::focus_tree(&self.world, self.player),
            ideas: &self.data.idea_data,
            colors: self.party_colors,
            subjects: &subject_rows,
            exiles: &exile_rows,
        });
        let trade_rows = open(trade_ui::PANEL)
            .then(|| trade_rows_for(&self.ui, &self.snap, &self.world, &mut self.front, &self.game_dir, self.player, &self.trade));
        let tension_rows = open(tension_ui::PANEL).then(|| {
            tension_rows_for(
                &self.ui,
                &self.world,
                &mut self.front,
                &self.game_dir,
                crate::query::app::tension_history(&self.world),
                &self.tension,
            )
        });
        let mut faction = if open(faction_ui::PANEL) {
            faction_ui::build(
                &self.ui,
                crate::query::presentation::faction_panel(&crate::query::RULES, &self.world, &self.snap, &self.data, self.player).as_ref(),
                &mut self.front,
                &self.game_dir,
            )
        } else {
            None
        };
        if let Some(f) = &mut faction {
            f.editor = self.faction_editor.clone();
        }
        let war = if open(war_ui::PANEL) {
            war_ui::build(
                &self.ui,
                crate::query::presentation::war_panel(&crate::query::RULES, &self.world, &self.snap, self.player).as_ref(),
                &mut self.front,
                &self.game_dir,
            )
        } else {
            None
        };
        let occupation = if open(occupation_ui::PANEL) {
            occupation_ui::build(
                &self.ui,
                &crate::query::government::occupation_panel(&self.world, &self.snap, self.player),
                &mut self.front,
                &self.game_dir,
                &self.state_names,
                self.occupation_tab,
            )
        } else {
            None
        };
        let doctrine = open(doctrine_ui::PANEL).then(|| {
            let mut doctrine = doctrine_ui::build(
                &self.ui,
                &crate::query::presentation::doctrine_panel(&crate::query::RULES, &self.world, self.player, self.doctrine_folder),
                self.doctrine_picker,
            );
            doctrine.bank_page = self.doctrine_bank_page;
            doctrine.sub_page = self.doctrine_sub_page;
            doctrine
        });
        let state_view = if self.panel.as_deref() == Some(state_ui::PANEL) && self.state_view_prov != 0 {
            state_view(
                &self.ui,
                &self.snap,
                &self.world,
                &self.data,
                &mut self.front,
                &self.game_dir,
                &self.state_names,
                self.player,
                self.state_view_prov,
            )
        } else {
            None
        };
        let navy_air = if self.panel.as_deref() == Some(navy_air_ui::NAVY_PANEL) || self.panel.as_deref() == Some(navy_air_ui::AIR_PANEL) {
            Some(navy_air_ui::build(&crate::query::presentation::navy_air_panel(&self.world, self.player)))
        } else {
            None
        };
        let army = if self.panel.as_deref() == Some(army_ui::PANEL) {
            let name = self.data.countries.get(usize::from(self.player)).map(|c| self.ui.loc.resolve(&c.tag)).unwrap_or_default();
            Some(army_ui::build(&self.ui, &self.snap, self.player, &name))
        } else {
            None
        };
        let live_armies = (self.panel.as_deref() == Some(army_ui::PANEL)).then(|| {
            let army_view = crate::query::army_panel(&crate::query::RULES, &self.world, self.player);
            army_ui::build_armies(&self.ui, &army_view)
        });
        if self.panel.as_deref() == Some(officer_ui::PANEL) {
            let (tactic, cost) = crate::query::government::officer_tactic_info(&crate::query::RULES, &self.world, self.player);
            self.officers.tactic = tactic;
            self.officers.tactic_cost = cost;
        }
        if self.panel.as_deref() == Some(deployment_ui::PANEL) && self.deploy.colonial.is_some() {
            self.deploy.colonial = Some(crate::query::government::colonial_recruitment_panel(&self.world, self.player));
        }
        compose_overlay(
            &mut self.ui,
            &self.windows,
            self.panel.as_deref(),
            &values,
            size,
            view,
            alert_list,
            fv.as_ref(),
            Some(PanelData {
                snap: &self.snap,
                player: self.player,
                prod: &self.prod,
                production: crate::query::economy_ui::production_panel(
                    &crate::query::RULES,
                    &self.world,
                    &self.snap,
                    self.player,
                    self.prod.picker.map(production_ui::Category::core),
                    self.prod.target_line,
                ),
                designers: crate::query::designers::DesignerQueries::new(&self.world, self.player),
                naval_designers: crate::query::naval_designer::NavalDesignerQueries::new(&self.world, self.player),
                research: &self.research,
                tech: &self.data.tech,
                events: &self.data.events,
                game_data: &self.data,
                event_scroll: self.event_scroll,
                politics: politics.map(|p| (p, &self.politics)),
                deploy: Some((&self.deploy, &self.data.unit_data)),
                designer: self.designer.as_ref().map(|s| (s, &self.data.unit_data)),
                construction: Some((&self.construction, &build_state_name, catalog)),
                diplomacy,
                player_flag: live_flag(&mut self.front, &self.game_dir, &self.world, self.player),
                decisions: Some((&self.decision, &self.data.decision_data)),
                trade: trade_rows.map(|rows| (&self.trade, rows)),
                officers: Some(&self.officers),
                spirits: if self.panel.as_deref() == Some(officer_ui::PANEL) {
                    crate::query::government::military_spirits(&crate::query::RULES, &self.world, self.player)
                } else {
                    Vec::new()
                },
                faction,
                war,
                occupation,
                doctrine,
                intelligence: open(intelligence_ui::PANEL).then(|| {
                    (
                        crate::query::government::intelligence_panel(
                            &crate::query::RULES,
                            &self.world,
                            &self.snap,
                            self.player,
                            self.intelligence_ui.target,
                        ),
                        &self.intelligence_ui,
                    )
                }),
                state_view,
                state_detail_page: self.state_detail_page,
                navy_air,
                army,
                armies: live_armies,
                army_picking: self.army_picking,
                army_scroll: self.army_scroll,
                general_scroll: self.general_scroll,
                group_picking: self.group_picking,
                marshal_picking: self.marshal_picking,
                other_picker_scroll: self.other_picker_scroll,
                group_list_scroll: self.group_list_scroll,
                tension: tension_rows.map(|rows| (&self.tension, rows)),
            }),
        )
    }

    pub(super) fn draw_mapmode_find_context(
        &mut self,
        canvas: &mut Image,
        viewport: ui_scale::Viewport,
        size: (u32, u32),
        search_results: Option<Vec<(String, u32)>>,
        search_title: &str,
        ctx_entries: &[(&str, &str)],
    ) {
        if self.mapmode_menu
            && let Some(anchor) = self.ui.hits.iter().find(|h| h.name == "mapmodes_all").map(|h| h.rect)
        {
            let entries: Vec<_> = MAPMODE_MENU
                .iter()
                .enumerate()
                .map(|(i, &(mode, name))| (format!("select_mapmode_{i}"), format!("{} {name}", if mode == self.mode { "●" } else { "  " })))
                .collect();
            draw_toolbar_list(&mut self.ui, canvas, anchor, "地图模式", &entries);
        }
        if let Some(results) = search_results
            && let Some(win) = self.windows.get("find_view").cloned()
        {
            // The vanilla find view: query box, result rows, buttons.
            self.ui
                .text_overrides
                .insert("to_find_text".into(), if self.find_query.is_empty() { search_title.to_owned() } else { self.find_query.clone() });
            let screen = assets::ui::Rect { x: 0.0, y: 0.0, w: size.0 as f32, h: size.1 as f32 };
            self.ui.clickable.insert("results_grid_box".into());
            self.ui.draw_element(canvas, &win, screen);
            let grid = self.ui.hits.iter().position(|h| h.name == "results_grid_box").map(|i| self.ui.hits.remove(i).rect);
            self.ui.clickable.remove("results_grid_box");
            if let (Some(at), Some(item)) = (grid, self.windows.get("find_view_item").cloned()) {
                for (i, (name, _)) in results.iter().enumerate() {
                    let key = format!("r{i}");
                    let mut e = keyed_entry(&item, &key);
                    if let Some(b) = find_mut_named(&mut e, &format!("name_{key}")) {
                        b.name = format!("find_result_{i}");
                        self.ui.clickable.insert(b.name.clone());
                    }
                    self.ui.text_overrides.insert(format!("name_{key}"), name.clone());
                    self.ui.draw_element(canvas, &e, assets::ui::Rect { x: at.x, y: at.y + 30.0 * i as f32, w: 255.0, h: 30.0 });
                }
            }
        }
        if let (Some((pos, _)), Some(tpl)) = (&self.context_menu, self.windows.get("right_click_entry").cloned()) {
            draw_context_entries(&mut self.ui, canvas, &tpl, viewport.logical_point(*pos), ctx_entries);
        }
    }

    pub(super) fn draw_game_modals(&mut self, canvas: &mut Image, viewport: ui_scale::Viewport, ui_cursor: Vec2) {
        audio_ui::draw(&mut self.ui, canvas, &self.audio, false);
        if self.ingame_menu {
            // Only the menu takes clicks while it is open.
            self.ui.clear_controls();
            frontend::draw_ingame_menu(&mut self.ui, canvas, &self.windows);
            if self.playthrough_stats {
                let stats = playthrough_stats_ui::collect(&self.snap, &self.data, &self.ui, self.player, self.date);
                playthrough_stats_ui::draw(&mut self.ui, canvas, &stats);
            }
            if let Some((text, _)) = &self.notice {
                draw_tooltip(&mut self.ui, canvas, ui_cursor.x + 16.0, ui_cursor.y + 16.0, text);
            }
        }
        if let Some(s) = self.settings.as_ref() {
            draw_modal_settings(&mut self.ui, canvas, &self.windows, s, viewport);
            if let Some((text, _)) = &self.notice {
                draw_tooltip(&mut self.ui, canvas, ui_cursor.x + 16.0, ui_cursor.y + 16.0, text);
            }
        }
        if self.invasion.open
            && self.panel.as_deref() == Some(navy_air_ui::NAVY_PANEL)
            && self.settings.is_none()
            && !self.help
            && self.save_dialog.is_none()
            && !self.ingame_menu
        {
            naval_invasion_ui::draw(&mut self.ui, canvas, &self.invasion);
        }
        if self.paradrop.open
            && self.panel.as_deref() == Some(navy_air_ui::AIR_PANEL)
            && self.settings.is_none()
            && !self.help
            && self.save_dialog.is_none()
            && !self.ingame_menu
        {
            paradrop_ui::draw(&mut self.ui, canvas, &self.paradrop);
        }
        if self.raids.open && self.settings.is_none() && !self.help && self.save_dialog.is_none() && !self.ingame_menu {
            raids_ui::draw(&mut self.ui, canvas, &mut self.raids);
        }
        if self.army_abilities.open && self.settings.is_none() && !self.help && self.save_dialog.is_none() && !self.ingame_menu {
            army_abilities_ui::draw(&mut self.ui, canvas, &self.army_abilities);
        }
        if self.panel.as_deref() == Some(intelligence_ui::PANEL)
            && (self.snap.player_event.is_none() && self.snap.operative_event.is_none())
            && self.settings.is_none()
            && !self.help
            && self.save_dialog.is_none()
            && !self.ingame_menu
            && let Some(state) = &self.operative_mission_ui
        {
            operative_missions_ui::draw(
                &mut self.ui,
                canvas,
                state,
                &crate::query::operative_missions::OperativeMissionQueries::new(&self.world, self.player),
            );
        }
        if self.help {
            // Only the help window takes clicks while it is open.
            self.ui.clear_controls();
            help_ui::prepare(&mut self.ui);
            help_ui::draw(&mut self.ui, canvas, &self.windows);
        }
        if let Some(dialog) = &self.save_dialog {
            save_ui::draw(&mut self.ui, canvas, dialog);
            if let Some((text, _)) = &self.notice {
                draw_tooltip(&mut self.ui, canvas, ui_cursor.x + 16.0, ui_cursor.y + 16.0, text);
            }
        }
    }

    pub(super) fn draw_map_annotations(
        &mut self,
        canvas: &mut Image,
        lower_ui: &mut Option<Image>,
        forecast_lines: &[(Vec<Vec2>, [u8; 3])],
        plan_lines: &[(Vec<Vec2>, [u8; 3], bool)],
    ) {
        for (points, color) in forecast_lines {
            draw_dashed_line(passive_canvas(canvas, lower_ui), points, *color);
        }
        for (points, color, arrow) in plan_lines {
            draw_plan_line(passive_canvas(canvas, lower_ui), points, *color, *arrow);
        }
        for (owner, plan) in crate::query::app::visible_battle_plan_lines(&self.world, self.player) {
            if let Some(enemy) = plan.border_enemy
                && !plan.kind.is_advance()
            {
                self.draw_border_path(
                    passive_canvas(canvas, lower_ui),
                    &plan.path,
                    enemy,
                    if owner == self.player { plan_color(plan.kind, plan.active) } else { [80, 200, 235] },
                );
            }
        }
        if let Some(draw) = self.plan_draw.as_ref()
            && let Some(enemy) = draw.enemy
            && !draw.kind.is_advance()
        {
            self.draw_border_path(passive_canvas(canvas, lower_ui), &draw.path, enemy, plan_color(draw.kind, true));
        }
        // The selection box being dragged, and the selected divisions' summary.
        if let (Some(a), Some(_)) = (self.box_start, self.press)
            && a.distance(self.cursor) >= 4.0
        {
            draw_box(passive_canvas(canvas, lower_ui), a, self.cursor);
        }
        if matches!(self.mode, MapMode::Air | MapMode::Naval)
            && self.panel.is_none()
            && !self.ingame_menu
            && self.settings.is_none()
            && !self.help
            && self.save_dialog.is_none()
        {
            for region in singleplayer_settings::regions(&self.data.regions, self.hovered, self.config.singleplayer[1]) {
                if self.mode == MapMode::Naval && !region.has_sea {
                    continue;
                }
                if let Some(province) = singleplayer_settings::region_anchor(
                    &region.provinces,
                    &self.unit_pos,
                    crate::query::app::map_geometry(&self.world).width as f32,
                ) && let Some(p) = self.project(province)
                {
                    self.ui.draw_text(
                        passive_canvas(canvas, lower_ui),
                        "hoi_18mbs",
                        &self.ui.loc.resolve(&region.name),
                        assets::ui::Rect { x: p.x - 100.0, y: p.y, w: 200.0, h: 24.0 },
                        assets::gui::TextAlign::Centre,
                        false,
                    );
                }
            }
        }
    }

    pub(super) fn draw_post_map_ui(
        &mut self,
        canvas: &mut Image,
        summary: Option<String>,
        map_annotations_allowed: bool,
        ui_cursor: Vec2,
        clock_minute: Option<u64>,
    ) {
        let summary = summary.or_else(|| {
            (self.plan_draw.is_some() || !crate::query::app::battle_plan_lines(&self.world, self.player).is_empty())
                .then(|| self.ui.loc.text("ENGINE_PLAN_COMMANDS"))
        });
        if let Some(line) = summary
            && !self.raids.open
            && map_annotations_allowed
        {
            let active = match self.unit_map_order {
                Some(UnitMapOrder::SelectionMove) => Some(command_bar::Cmd::Move),
                _ => None,
            };
            command_bar::draw(&mut self.ui, canvas, &line, active);
        }
        if let Some((text, _)) = &self.news {
            let x = canvas.width as f32 - 440.0;
            draw_tooltip(&mut self.ui, canvas, x, 150.0, text);
        }
        if !self.ingame_menu
            && let Some((text, _)) = &self.notice
        {
            draw_tooltip(&mut self.ui, canvas, ui_cursor.x + 16.0, ui_cursor.y + 16.0, text);
        }
        if self.screen == frontend::Screen::Game
            && !self.ingame_menu
            && self.settings.is_none()
            && !self.help
            && self.save_dialog.is_none()
            && let Some(peace) = crate::query::presentation::peace_panel(&crate::query::RULES, &self.world, self.player)
        {
            peace_ui::draw(&mut self.ui, canvas, &peace, &self.state_names, self.peace_scroll);
            if let Some((text, _)) = &self.notice {
                draw_tooltip(&mut self.ui, canvas, ui_cursor.x + 16.0, ui_cursor.y + 16.0, text);
            }
        }
        if self.screen == frontend::Screen::Game
            && !self.ingame_menu
            && self.settings.is_none()
            && !self.help
            && self.save_dialog.is_none()
            && let Some(keyword) = crate::query::client::script_reward_warnings(&self.world, self.player).last()
        {
            let text = if self.ui.loc.language.contains("chinese") {
                format!("獎勵未完全執行：{keyword}")
            } else {
                format!("Reward not fully applied: {keyword}")
            };
            let width = (canvas.width as f32 - 16.0).min(540.0);
            let warning =
                assets::ui::Rect { x: canvas.width as f32 - width - 8.0, y: (canvas.height as f32 - 120.0).max(0.0), w: width, h: 54.0 };
            self.ui.draw_surface_sprite(canvas, "GFX_mini_tooltip", 1, warning);
            self.ui.draw_text(
                canvas,
                "hoi_16mbs",
                &text,
                assets::ui::Rect { x: warning.x + 10.0, y: warning.y + 6.0, w: width - 20.0, h: 42.0 },
                assets::gui::TextAlign::Left,
                true,
            );
        }

        if self.panel.as_deref() == Some(diplomacy_ui::PANEL) {
            for (i, (id, key)) in [
                ("licenses_open", "ENGINE_LICENSES_OPEN"),
                ("market_open", "ENGINE_MARKET_OPEN"),
                ("lend_lease_open", "ENGINE_LEND_LEASE_EDIT"),
            ]
            .iter()
            .enumerate()
            {
                let r = assets::ui::Rect { x: 20.0 + i as f32 * 190.0, y: canvas.height as f32 - 38.0, w: 180.0, h: 28.0 };
                self.ui.draw_surface_sprite(canvas, "GFX_standard_button_142", 1, r);
                self.ui.draw_text(canvas, "hoi_16mbs", key, r, assets::gui::TextAlign::Centre, false);
                self.ui.hits.push(assets::ui::Hit { name: (*id).into(), rect: r });
            }
        }
        if self.screen == frontend::Screen::Game && self.ingame_menu && self.settings.is_none() {
            let r = assets::ui::Rect { x: 20.0, y: canvas.height as f32 - 42.0, w: 220.0, h: 30.0 };
            self.ui.draw_surface_sprite(canvas, "GFX_standard_button_142", 1, r);
            self.ui.draw_text(canvas, "hoi_16mbs", "ENGINE_RULES_TITLE", r, assets::gui::TextAlign::Centre, false);
            self.ui.hits.push(assets::ui::Hit { name: "rules_open".into(), rect: r });
        }
        if self.panel.as_deref() == Some(navy_air_ui::NAVY_PANEL) {
            let r = assets::ui::Rect { x: 20.0, y: canvas.height as f32 - 38.0, w: 260.0, h: 28.0 };
            self.ui.draw_surface_sprite(canvas, "GFX_standard_button_142", 1, r);
            self.ui.draw_text(canvas, "hoi_16mbs", "ENGINE_FLEET_EDITOR", r, assets::gui::TextAlign::Centre, false);
            self.ui.hits.push(assets::ui::Hit { name: "fleet_editor_open".into(), rect: r });
            let r = assets::ui::Rect { x: 290.0, ..r };
            self.ui.draw_surface_sprite(canvas, "GFX_standard_button_142", 1, r);
            self.ui.draw_text(canvas, "hoi_16mbs", "ENGINE_PARENT_FLEET_TITLE", r, assets::gui::TextAlign::Centre, false);
            self.ui.hits.push(assets::ui::Hit { name: "parent_fleet_open".into(), rect: r });
        }
        if let Some(state) = self.licenses_ui.as_ref() {
            if self
                .licenses_cache
                .as_ref()
                .is_none_or(|(version, selected, _)| *version != self.seen_version || selected != &state.selected)
            {
                self.licenses_cache = Some((
                    self.seen_version,
                    state.selected.clone(),
                    crate::query::production_licenses::panel(&crate::query::RULES, &self.world, self.player, state.selected.as_deref()),
                ));
            }
            if let Some((_, _, panel)) = self.licenses_cache.as_ref() {
                licenses_ui::draw(&mut self.ui, canvas, state, panel);
            }
        }
        if let Some(state) = self.market_ui.as_ref() {
            let panel = crate::query::market_ui::panel(&crate::query::RULES, &self.world, self.player, state.amount, state.factories);
            market_ui::draw(&mut self.ui, canvas, state, &panel);
        }
        if let Some(state) = self.game_rules_ui.as_ref() {
            game_rules_ui::draw(&mut self.ui, canvas, state, &crate::query::client::game_rule_options(&self.world));
        }
        if let Some(state) = self.name_edit.as_ref() {
            name_edit_ui::draw(&mut self.ui, canvas, state);
        }
        if let Some(state) = self.parent_fleet_editor.as_ref() {
            parent_fleet_editor_ui::draw(
                &mut self.ui,
                canvas,
                state,
                &crate::query::naval_organization::panel(&crate::query::RULES, &self.world, self.player),
            );
        }
        if let Some(state) = self.fleet_editor.as_ref() {
            fleet_editor_ui::draw(
                &mut self.ui,
                canvas,
                state,
                &crate::query::presentation::naval_yard(&crate::query::RULES, &self.world, self.player),
                &crate::query::client::fleet_management_targets(&self.world, self.player),
            );
        }
        if let Some(state) = self.air_batches.as_ref() {
            let view = crate::query::client::AirBatchQueries::new(&crate::query::RULES, &self.world, self.player, state.wing).view();
            match view {
                Ok(view) => air_batches_ui::draw(&mut self.ui, canvas, state, &view),
                Err(error) => {
                    self.air_batches = None;
                    self.notice = Some((error, Instant::now()));
                }
            }
        }
        if let Some(state) = self.lend_lease_ui.as_ref() {
            let panel = crate::query::lend_lease_ui::panel(&crate::query::RULES, &self.world, self.player, state.target);
            lend_lease_ui::draw(&mut self.ui, canvas, state, &panel);
        }
        if let Some(minute) = clock_minute {
            singleplayer_settings::draw_clock(&mut self.ui, canvas, minute * 60);
        }
        if let Some(alert) = &self.file_alert {
            file_alert::draw(&mut self.ui, canvas, alert);
        }
    }
}
