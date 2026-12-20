//! Map picking, selection, navigation and direct unit orders.
use super::*;
use crate::sim::CountryId;

impl App {
    /// Whether the cursor is over drawn UI (so the map should not get the input).
    pub(super) fn over_ui(&self) -> bool {
        // The settings and help windows are modal: the whole screen is theirs.
        if self.audio.open
            || self.settings.is_some()
            || self.help
            || self.save_dialog.is_some()
            || self.licenses_ui.is_some()
            || self.market_ui.is_some()
            || self.game_rules_ui.is_some()
            || self.name_edit.is_some()
            || self.fleet_editor.is_some()
            || self.parent_fleet_editor.is_some()
            || self.lend_lease_ui.is_some()
            || self.air_batches.is_some()
            || self.deploy.colonial.is_some()
            || self.prod.conversion_open
        {
            return true;
        }
        let Some(c) = &self.ui_canvas else { return false };
        let Some((x, y)) = self.ui_viewport().logical_pixel(self.cursor) else { return false };
        x < c.width && y < c.height && c.pixel(x, y)[3] > 8
    }

    /// Topmost clickable element under the cursor.
    pub(super) fn button_at_cursor(&self) -> Option<String> {
        let cursor = self.ui_cursor();
        self.ui.hits.iter().rev().find(|h| h.rect.contains(cursor.x, cursor.y)).map(|h| h.name.clone())
    }

    /// Centres the camera on the map point under the cursor on the minimap.
    pub(super) fn jump_to_minimap_cursor(&mut self) {
        let Some(mm) = minimap_rect(&self.ui) else { return };
        let cursor = self.ui_cursor();
        let fx = ((cursor.x - mm.x) / mm.w).clamp(0.0, 1.0);
        let fy = ((cursor.y - mm.y) / mm.h).clamp(0.0, 1.0);
        self.camera.target = Vec2::new(fx, fy) * self.camera.map_size;
        self.camera.clamp();
    }

    pub(super) fn find_results(&self) -> Vec<(String, u32)> {
        let query = self.find_query.trim().to_lowercase();
        if query.is_empty() {
            return Vec::new();
        }
        let mut results = Vec::new();
        let candidates = crate::query::government::find_candidates(&self.world, &self.snap, &self.data);
        for country in &candidates.countries {
            let name = self.ui.loc.resolve(&country.tag);
            if (country.tag.to_lowercase().contains(&query) || name.to_lowercase().contains(&query))
                && let Some(province) = country.capital
            {
                results.push((format!("國家 · {name} ({})", country.tag), province));
            }
            if results.len() == 8 {
                return results;
            }
        }
        for state in &candidates.states {
            let name = self.state_names.get(&state.id).cloned().unwrap_or_else(|| format!("州 {}", state.id));
            if (name.to_lowercase().contains(&query) || state.id.to_string() == query)
                && let Some(capital) = state.capital
            {
                results.push((format!("州 · {name}"), capital));
            }
            if results.len() == 8 {
                break;
            }
        }
        results
    }

    pub(super) fn jump_to_province(&mut self, province: u32) {
        if let Some((x, y)) = crate::query::government::province_center(&self.world, province) {
            self.camera.target = Vec2::new(x, y);
            self.camera.clamp();
            self.overlay_dirty = true;
        }
    }

    pub(super) fn set_find_open(&mut self, open: bool) {
        self.find_open = open;
        if let Some(window) = &self.window {
            window.set_ime_allowed(open);
        }
    }

    /// The player's selected divisions as the last snapshot has them.
    pub(super) fn selected_units(&self) -> impl Iterator<Item = &crate::render::Unit> + '_ {
        let ids: HashSet<u32> = self.selection.iter().copied().collect();
        self.snap.units.iter().filter(move |u| u.owner == self.player && ids.contains(&u.id))
    }

    /// Screen position of a province's unit counter anchor, if in front of the camera.
    pub(super) fn project(&self, p: u32) -> Option<Vec2> {
        let r = self.renderer.as_ref()?;
        let (w, h) = r.size();
        let [x, y, z] = *self.unit_pos.get(p as usize)?;
        let map_w = crate::query::app::map_geometry(&self.world).width as f32;
        let x = x + ((self.camera.target.x - x) / map_w).round() * map_w;
        let c = self.camera.view_proj() * glam::Vec4::new(x, y, z, 1.0);
        if c.w <= 0.0 {
            return None;
        }
        Some(Vec2::new((c.x / c.w * 0.5 + 0.5) * w as f32, (0.5 - c.y / c.w * 0.5) * h as f32))
    }

    pub(super) fn alt(&self) -> bool {
        self.keys.contains(&KeyCode::AltLeft) || self.keys.contains(&KeyCode::AltRight)
    }

    pub(super) fn shift(&self) -> bool {
        self.keys.contains(&KeyCode::ShiftLeft) || self.keys.contains(&KeyCode::ShiftRight)
    }

    /// Left click on the map: select the player's divisions in the province
    /// (shift adds), or, if there are none, select the province.
    pub(super) fn click_map(&mut self) {
        if self.raids.open {
            if self.raids.picking_map {
                let province = self.province_at(self.cursor);
                if !self.raids.choose_target(province) {
                    self.raids.feedback = if self.ui.loc.language.contains("chinese") {
                        "這裡不是可用的突襲目標"
                    } else {
                        "This is not an eligible raid target"
                    }
                    .into();
                }
                self.overlay_dirty = true;
            }
            return;
        }
        if self.paradrop.open {
            if self.paradrop.picking_map {
                let province = self.province_at(self.cursor);
                if !self.paradrop.choose_target(province) {
                    self.paradrop.feedback = self.ui.loc.text("ENGINE_PARA_MAP_INVALID");
                }
                self.overlay_dirty = true;
            }
            return;
        }
        if self.invasion.open {
            if self.invasion.picking_map {
                let province = self.province_at(self.cursor);
                if !self.invasion.choose_target(province) {
                    self.invasion.feedback = self.ui.loc.text("ENGINE_INV_MAP_INVALID");
                }
                self.overlay_dirty = true;
            }
            return;
        }
        if self.plan_draw.is_some() {
            if self.plan_draw.as_ref().is_some_and(|d| !d.uses_border()) {
                self.plan_add_point();
                return;
            }
            self.plan_preview_to_cursor(false);
            if self.plan_draw.as_ref().is_some_and(|d| d.points.len() >= 2) {
                self.finish_plan_draw();
            }
            return;
        }
        if self.context_menu.take().is_some() {
            self.overlay_dirty = true;
            return;
        }
        if self.click_map_construction() {
            return;
        }
        if self.click_map_unit_orders() {
            return;
        }
        if self.click_supply_hub_motorization() || self.click_map_diplomacy() {
            return;
        }
        let p = self.province_at(self.cursor);
        let here: Vec<u32> = crate::query::presentation::units_at(&self.snap, self.player, p);
        if !self.shift() {
            self.selection.clear();
        }
        for id in &here {
            if !self.selection.contains(id) {
                self.selection.push(*id);
            }
        }
        self.selected = p;
        println!("{}", self.describe(p));
        // Clicking land with no divisions to pick shows the state view, as
        // in the game.
        if here.is_empty() && !self.shift() && crate::query::presentation::is_land(&self.world, p as usize) {
            self.state_view_prov = p;
            self.state_detail_page = 0;
            self.occupation_picker = None;
            self.panel = Some(state_ui::PANEL.into());
        }
        self.overlay_dirty = true;
    }

    /// In supply map mode, clicking one of the player's hub icons cycles its
    /// motorization state (off, half, full). Hit testing uses the rendered hub position so
    /// it is not confused by the province bitmap's pixel rounding.
    pub(super) fn click_supply_hub_motorization(&mut self) -> bool {
        if self.mode != MapMode::Supply {
            return false;
        }
        let Some(renderer) = self.renderer.as_ref() else { return false };
        let (screen_w, screen_h) = renderer.size();
        let map = crate::query::app::map_geometry(&self.world);
        let map_w = map.width as f32;
        let view_proj = self.camera.view_proj();
        let mut nearest: Option<(f32, u32)> = None;
        for (province, (x, z)) in crate::query::app::supply_hub_positions(&self.world, &self.snap, self.player) {
            let p = province as usize;
            let x = x + ((self.camera.target.x - x) / map_w).round() * map_w;
            let y = self.unit_pos.get(p).map_or(0.0, |pos| pos[1]);
            let clip = view_proj * glam::Vec4::new(x, y, z, 1.0);
            if clip.w <= 0.0 {
                continue;
            }
            let point = Vec2::new((clip.x / clip.w * 0.5 + 0.5) * screen_w as f32, (0.5 - clip.y / clip.w * 0.5) * screen_h as f32);
            let distance = point.distance(self.cursor);
            if distance <= 22.0 && nearest.is_none_or(|(best, _)| distance < best) {
                nearest = Some((distance, province));
            }
        }
        let Some((_, province)) = nearest else { return false };
        let Some(preview) = crate::query::app::hub_motorization(&self.world, self.player, province) else { return false };
        let next_level = preview.next_level;
        let delta = preview.cost_delta;
        let cost_text = delta.unsigned_abs().to_string();
        if !preview.affordable {
            let trucks = preview.trucks;
            let stock_text = trucks.to_string();
            let message = self.ui.loc.template("ENGINE_SUPPLY_MOTORIZATION_SHORT", &[("COST", &cost_text), ("STOCK", &stock_text)]);
            self.notice = Some((message, Instant::now()));
            self.overlay_dirty = true;
            return true;
        }
        self.sim.command(crate::sim::Command::Economy(crate::sim::EconomyCommand::SetHubMotorization {
            owner: CountryId(self.player),
            province,
            level: next_level,
        }));
        let message = if next_level == 0 {
            self.ui.loc.template("ENGINE_SUPPLY_MOTORIZATION_OFF", &[("COST", &cost_text)])
        } else {
            let level_text = next_level.to_string();
            self.ui.loc.template("ENGINE_SUPPLY_MOTORIZATION_LEVEL", &[("LEVEL", &level_text), ("COST", &cost_text)])
        };
        self.notice = Some((message, Instant::now()));
        self.overlay_dirty = true;
        true
    }

    pub(super) fn click_map_unit_orders(&mut self) -> bool {
        let Some(order) = self.unit_map_order else { return false };
        let p = self.province_at(self.cursor) as usize;
        let owner = self.player;
        use crate::view::client::{MapUnitOrder as CoreOrder, MapUnitOrderBlock};
        let core_order = match order {
            UnitMapOrder::AirTarget(id) => CoreOrder::AirTarget(id),
            UnitMapOrder::AirRebase(id) => CoreOrder::AirRebase(id),
            UnitMapOrder::AirDeploy(kind) => CoreOrder::AirDeploy(kind),
            UnitMapOrder::AirDeployBatch(kind, model, count) => CoreOrder::AirDeployBatch(kind, model, count),
            UnitMapOrder::FleetTarget(id) => CoreOrder::FleetTarget(id),
            UnitMapOrder::FleetRebase(id) => CoreOrder::FleetRebase(id),
            UnitMapOrder::FleetDeploy(submarines) => CoreOrder::FleetDeploy(submarines),
            UnitMapOrder::TrainingDeploy(index, count) => CoreOrder::TrainingDeploy(index, count),
            UnitMapOrder::ArmyFront(id) => CoreOrder::ArmyFront(id),
            UnitMapOrder::ArmyMove(id) => CoreOrder::ArmyMove(id),
            UnitMapOrder::SelectionMove => CoreOrder::SelectionMove,
        };
        let state = self.prov_state.get(p).copied().unwrap_or(u32::MAX);
        let command = match crate::query::client::map_unit_command(
            &crate::query::RULES,
            &self.world,
            &self.snap,
            owner,
            core_order,
            p,
            state,
            &self.selection,
        ) {
            Ok(command) => command,
            Err(reason) => {
                let key = match reason {
                    MapUnitOrderBlock::AirOutOfRange => "ENGINE_AIR_OUT_OF_RANGE",
                    MapUnitOrderBlock::NoAirBase => "ENGINE_AIR_NO_BASE",
                    MapUnitOrderBlock::NavyOutOfRange => "ENGINE_NAVY_OUT_OF_RANGE",
                    MapUnitOrderBlock::NeedEnemy => "ENGINE_CMD_NEED_ENEMY",
                };
                self.notice = Some((self.ui.loc.text(key), Instant::now()));
                self.overlay_dirty = true;
                return true;
            }
        };
        if let Some(command) = command {
            self.sim.command(command);
            self.unit_map_order = None;
            let message = if matches!(order, UnitMapOrder::TrainingDeploy(..)) {
                let state = self.prov_state.get(p).copied().unwrap_or(u32::MAX);
                let name = self
                    .data
                    .states
                    .get(state as usize)
                    .and_then(|s| self.state_names.get(&s.id))
                    .cloned()
                    .unwrap_or_else(|| format!("州 {}", state));
                self.ui.loc.template("ENGINE_DEPLOY_LOCATION_SET", &[("STATE", &name)])
            } else {
                self.ui.loc.text("命令已下达")
            };
            self.notice = Some((message, Instant::now()));
        } else {
            self.notice = Some(("请选择有效的目标地区或基地，Esc 可取消".into(), Instant::now()));
        }
        self.overlay_dirty = true;
        true
    }

    /// Box selection: the player's divisions whose counters lie in the box.
    pub(super) fn select_box(&mut self, a: Vec2, b: Vec2) {
        let (lo, hi) = (a.min(b), a.max(b));
        let mut provinces: HashMap<u32, bool> = HashMap::new();
        let picked: Vec<u32> = self
            .snap
            .units
            .iter()
            .filter(|u| u.owner == self.player)
            .filter(|u| {
                *provinces
                    .entry(u.loc)
                    .or_insert_with(|| self.project(u.loc).is_some_and(|s| s.x >= lo.x && s.y >= lo.y && s.x <= hi.x && s.y <= hi.y))
            })
            .map(|u| u.id)
            .collect();
        if !self.shift() {
            self.selection.clear();
        }
        for id in picked {
            if !self.selection.contains(&id) {
                self.selection.push(id);
            }
        }
        self.overlay_dirty = true;
    }

    /// Right click on the map: order the selection to the province under the
    /// cursor; with Ctrl on another country's land, put it on a front line
    /// along the border with that country.
    pub(super) fn order_to_cursor(&mut self) {
        let target = self.province_at(self.cursor);
        if self.selection.is_empty() {
            return;
        }
        let ctrl = self.keys.contains(&KeyCode::ControlLeft) || self.keys.contains(&KeyCode::ControlRight);
        let Some(order) = crate::query::presentation::selection_order_target(
            &self.world,
            &self.snap,
            &self.data,
            &self.prov_state,
            self.player,
            target,
            ctrl,
        ) else {
            return;
        };
        let divisions = self.selection.clone();
        let count = divisions.len().to_string();
        if let crate::view::presentation::SelectionOrderTarget::Front { enemy, country_tag } = order {
            self.sim.command(crate::sim::Command::Army(crate::sim::ArmyCommand::Front {
                owner: CountryId(self.player),
                divisions,
                enemy: CountryId(enemy),
            }));
            let country = self.ui.loc.resolve(&country_tag);
            self.notice_loc("ENGINE_ORDER_FRONT", &[("N", &count), ("COUNTRY", &country)]);
        } else if let crate::view::presentation::SelectionOrderTarget::Move { state_id } = order {
            self.sim.command(crate::sim::Command::Army(crate::sim::ArmyCommand::Move { owner: CountryId(self.player), divisions, target }));
            let place = state_id.and_then(|id| self.state_names.get(&id)).cloned().unwrap_or_else(|| format!("#{target}"));
            self.notice_loc("ENGINE_ORDER_MOVE", &[("N", &count), ("PLACE", &place)]);
        }
    }

    pub(super) fn set_mode(&mut self, mode: MapMode) {
        self.mode = mode;
        self.mapmode_menu = false;
        self.mode_changed = true;
        set_mapmode_buttons(&mut self.ui, mode);
        // Supply guidance is drawn inside its mode-specific legend. A mode
        // change must not overwrite or clear an unrelated command/error notice.
        self.overlay_dirty = true;
    }

    /// A click on the map while the diplomacy panel is open shows that
    /// province's country. Returns whether it was one.
    pub(super) fn click_map_diplomacy(&mut self) -> bool {
        if self.panel.as_deref() != Some(diplomacy_ui::PANEL) {
            return false;
        }
        let p = self.province_at(self.cursor);
        if let Some(&c) = self.snap.controller.get(p as usize).filter(|&&c| (c as usize) < self.data.countries.len()) {
            self.diplo_target = c;
            self.diplomacy.action_scroll = 0;
            self.overlay_dirty = true;
        }
        true
    }

    /// A click on the map while a building is picked: build it in that
    /// state (Shift: five). Returns whether it was one.
    pub(super) fn click_map_construction(&mut self) -> bool {
        if self.panel.as_deref() == Some(construction_ui::PANEL) && self.construction.catalog_open {
            let province = self.province_at(self.cursor);
            self.construction.catalog_province = Some(province);
            self.construction.catalog_page = 0;
            self.construction.catalog_queue = false;
            self.construction.catalog_revision = None;
            self.overlay_dirty = true;
            return true;
        }
        let (Some(kind), Some(construction_ui::PANEL)) = (self.construction.picking, self.panel.as_deref()) else { return false };
        let p = self.province_at(self.cursor);
        if kind == crate::country_ai::BuildingKind::Railway {
            if let Some(start) = self.construction.railway_start {
                if start == p {
                    self.construction.railway_start = None;
                    self.notice = Some(("已取消鐵路起點選擇".into(), Instant::now()));
                    return true;
                }
                let Some(preview) =
                    crate::query::app::railway_build(&crate::query::RULES, &self.world, self.player, start, p, self.shift())
                else {
                    self.notice = Some(("無法在同一片可建造領土內連接這兩個省份".into(), Instant::now()));
                    return true;
                };
                let levels = preview.levels;
                let projects = preview.projects;
                if projects == 0 {
                    self.notice = Some(("鐵路路線已達到等級上限，或同等級工程已經排隊".into(), Instant::now()));
                    return true;
                }
                self.sim.command(crate::sim::Command::Economy(crate::sim::EconomyCommand::BuildRailway {
                    owner: CountryId(self.player),
                    start,
                    target: p,
                    levels,
                }));
                self.construction.railway_start = None;
                self.notice = Some((format!("已加入 {projects} 段鐵路升級工程"), Instant::now()));
                self.overlay_dirty = true;
            } else {
                if !crate::query::app::railway_start_allowed(&crate::query::RULES, &self.world, self.player, p) {
                    self.notice = Some(("請選擇可建造的己方或附庸陸地省份作為鐵路起點".into(), Instant::now()));
                } else {
                    self.construction.railway_start = Some(p);
                    self.notice = Some((format!("鐵路起點：省份 {p}；請點選終點"), Instant::now()));
                }
            }
            return true;
        }
        let (state, available) = match crate::query::app::map_building(&crate::query::RULES, &self.world, &self.data, self.player, p, kind)
        {
            crate::view::app::MapBuildingPreview::NoState => return true,
            crate::view::app::MapBuildingPreview::NotAllowed => {
                self.notice = Some(("只能在本國或允許宗主建造的附庸州建造".into(), Instant::now()));
                return true;
            }
            crate::view::app::MapBuildingPreview::Available { state, levels } => (state, levels),
        };
        let count = if self.shift() { 5 } else { 1 };
        if available <= 0 {
            self.notice = Some((format!("{}：位置無效或已達等級上限", construction_ui::building_label(kind)), Instant::now()));
            return true;
        }
        self.sim.command(crate::sim::Command::Economy(crate::sim::EconomyCommand::Build {
            owner: CountryId(self.player),
            state,
            province: p,
            kind,
            count,
        }));
        self.notice = Some((
            format!(
                "{}：已加入 {} 級建造佇列",
                construction_ui::building_label(kind),
                count.min(u16::try_from(available.max(0)).unwrap_or(u16::MAX))
            ),
            Instant::now(),
        ));
        self.overlay_dirty = true;
        true
    }

    pub(super) fn zoom_at_cursor(&mut self, steps: f32) {
        let size = self.renderer.as_ref().map(|r| r.size()).unwrap_or((1, 1));
        let size = Vec2::new(size.0 as f32, size.1 as f32);
        let before = self.camera.pick(self.cursor, size);
        self.camera.zoom(self.config.zoom_step.powf(steps));
        let after = self.camera.pick(self.cursor, size);
        if let (Some(b), Some(a)) = (before, after) {
            self.camera.target += b - a;
        }
        self.camera.clamp();
    }
}
