//! Production, research, decisions, trade and construction controls.
use super::*;
use crate::sim::CountryId;

impl App {
    /// A click in the production panel: `right` for the right mouse button.
    /// Returns whether it was one.
    pub(super) fn click_production(&mut self, button: &str, right: bool) -> bool {
        if self.panel.as_deref() == Some(production_ui::PANEL) && self.prod.mio.is_some() {
            if right {
                return true;
            }
            if button == "mio_close" {
                self.prod.mio = None;
            } else if let Some(state) = self.prod.mio.as_mut() {
                let panel = crate::query::economy_ui::mio_line_panel(
                    &crate::query::RULES,
                    &self.world,
                    self.player,
                    state.selected.as_deref(),
                    state.assignment_line,
                );
                match mio_ui::click(state, &panel, button) {
                    Ok(Some(request)) => {
                        let (_, reply) = self.sim.player_ui_action(self.player, request);
                        state.pending = Some(reply);
                    }
                    Ok(None) => {}
                    Err(reason) => self.notice = Some((self.ui.loc.text(&reason), Instant::now())),
                }
            }
            self.overlay_dirty = true;
            return true;
        }
        if button == "mio_open" && !right && self.panel.as_deref() == Some(production_ui::PANEL) {
            self.sim.paused.store(true, Ordering::Relaxed);
            self.prod.open_picker(None, None);
            self.prod.tank = None;
            self.prod.air = None;
            self.prod.naval = None;
            self.prod.mio = Some(Default::default());
            self.overlay_dirty = true;
            return true;
        }
        if button == "naval_designer_open" && !right {
            self.panel = Some(production_ui::PANEL.into());
            self.prod.open_picker(None, None);
            self.prod.air = None;
            self.prod.tank = None;
            self.prod.naval =
                Some(naval_designer_ui::NavalUi::open(&crate::query::naval_designer::NavalDesignerQueries::new(&self.world, self.player)));
            self.overlay_dirty = true;
            return true;
        }
        if self.panel.as_deref() != Some(production_ui::PANEL) {
            return false;
        }
        if let Some(state) = self.prod.naval.as_mut() {
            if right {
                return true;
            }
            if button == "naval_close" {
                self.prod.naval = None;
            } else {
                match state.click(&crate::query::naval_designer::NavalDesignerQueries::new(&self.world, self.player), button) {
                    Ok(Some(action)) => {
                        let revision = crate::query::client::player_command_revision(&self.world);
                        let hash = super::player_actions::action_hash(&action);
                        let request = crate::player::ActionRequest {
                            command_id: format!("gui-designer-{revision}-{hash:016x}"),
                            player_revision: revision,
                            action,
                        };
                        let _ = self.sim.player_ui_action(self.player, request);
                        self.prod.naval = None;
                        self.notice = Some((self.ui.loc.text("ENGINE_NAVAL_SUBMITTED"), Instant::now()));
                    }
                    Ok(None) => {}
                    Err(reason) => self.notice = Some((naval_designer_ui::error_text(&self.ui, &reason), Instant::now())),
                }
            }
            if let Some(window) = &self.window {
                window.set_ime_allowed(self.prod.naval.as_ref().is_some_and(|s| s.editing_name));
            }
            self.overlay_dirty = true;
            return true;
        }
        if let Some(state) = self.prod.air.as_mut() {
            if right {
                return true;
            }
            if button == "air_close" {
                self.prod.air = None;
            } else {
                match state.click(&crate::query::designers::DesignerQueries::new(&self.world, self.player), button) {
                    Ok(Some(action)) => {
                        let revision = crate::query::client::player_command_revision(&self.world);
                        let hash = super::player_actions::action_hash(&action);
                        let request = crate::player::ActionRequest {
                            command_id: format!("gui-designer-{revision}-{hash:016x}"),
                            player_revision: revision,
                            action,
                        };
                        let _ = self.sim.player_ui_action(self.player, request);
                        self.prod.air = None;
                        self.notice = Some((self.ui.loc.text("ENGINE_TANK_SUBMITTED"), Instant::now()));
                    }
                    Ok(None) => {}
                    Err(reason) => self.notice = Some((air_designer_ui::error_text(&self.ui, &reason), Instant::now())),
                }
            }
            self.overlay_dirty = true;
            return true;
        }
        if button == "air_designer_open" {
            self.prod.open_picker(None, None);
            self.prod.air = Some(air_designer_ui::AirUi::open(&crate::query::designers::DesignerQueries::new(&self.world, self.player)));
            self.overlay_dirty = true;
            return true;
        }
        if let Some(state) = self.prod.tank.as_mut() {
            if right {
                return true;
            }
            if button == "tank_close" {
                self.prod.tank = None;
            } else {
                match state.click(&crate::query::designers::DesignerQueries::new(&self.world, self.player), button) {
                    Ok(Some(action)) => {
                        let revision = crate::query::client::player_command_revision(&self.world);
                        let hash = super::player_actions::action_hash(&action);
                        let request = crate::player::ActionRequest {
                            command_id: format!("gui-designer-{revision}-{hash:016x}"),
                            player_revision: revision,
                            action,
                        };
                        let _ = self.sim.player_ui_action(self.player, request);
                        self.prod.tank = None;
                        self.notice = Some((self.ui.loc.text("ENGINE_TANK_SUBMITTED"), Instant::now()));
                    }
                    Ok(None) => {}
                    Err(reason) => self.notice = Some((self.ui.loc.text(tank_designer_ui::error_key(&reason)), Instant::now())),
                }
            }
            self.overlay_dirty = true;
            return true;
        }
        if button == "tank_designer_open" {
            self.prod.open_picker(None, None);
            self.prod.tank = Some(tank_designer_ui::TankUi::open(&crate::query::designers::DesignerQueries::new(&self.world, self.player)));
            self.overlay_dirty = true;
            return true;
        }
        let Some(action) = production_ui::click(button, right, self.shift(), &self.prod) else { return false };
        let owner = self.player;
        match action {
            production_ui::Action::MioAssignOpen(line) => {
                self.sim.paused.store(true, Ordering::Relaxed);
                self.prod.open_picker(None, None);
                self.prod.conversion_open = false;
                self.prod.mio = Some(mio_ui::MioUi { assignment_line: Some(line), ..Default::default() });
            }
            production_ui::Action::ConversionOpen(line) => {
                self.prod.open_picker(None, Some(line));
                self.prod.conversion_open = true;
                self.prod.conversion_page = 0;
            }
            production_ui::Action::ConversionClose => {
                self.prod.conversion_open = false;
                self.prod.target_line = None;
            }
            production_ui::Action::ConversionPage(delta) => {
                self.prod.conversion_page = self.prod.conversion_page.saturating_add_signed(delta as isize);
            }
            production_ui::Action::ConversionSource(source) => {
                if !self.player_ui_actions.busy()
                    && let Some(line_id) = self.prod.target_line
                {
                    self.queue_player_ui_action(crate::player::Action::ProductionConversion { line_id, source });
                }
            }
            production_ui::Action::EnergyPriorities(ranks) => {
                let mode = if ranks.is_some() { "project_priority_v1" } else { "common_coverage" };
                match crate::query::client::energy_priority_command(&self.world, owner, mode, ranks) {
                    Ok(command) => self.sim.command(command),
                    Err(error) => self.notice = Some((error, Instant::now())),
                }
            }
            production_ui::Action::Picker(c) => self.prod.open_picker(c, None),
            production_ui::Action::Ignore => {}
            production_ui::Action::Add(kind) => self.choose_production(production_ui::Choice::Default(kind)),
            production_ui::Action::Model(id) => self.choose_production(production_ui::Choice::Model(id)),
            production_ui::Action::Retool(id) => {
                if let Some(equipment) = crate::query::economy_ui::production_line_equipment(&self.snap, owner, id) {
                    self.prod.open_picker(Some(production_ui::Category::for_equipment(equipment)), Some(id));
                }
            }
            production_ui::Action::Page(delta) => self.prod.picker_page = self.prod.picker_page.saturating_add_signed(delta as isize),
            production_ui::Action::Remove(line_id) => {
                self.sim.command(crate::sim::Command::Economy(crate::sim::EconomyCommand::RemoveProductionLine {
                    owner: CountryId(owner),
                    line_id,
                }))
            }
            production_ui::Action::Factories(id, delta) => {
                if let Some(adjustment) =
                    crate::query::economy_ui::production_factory_adjustment(&crate::query::RULES, &self.world, &self.snap, owner, id, delta)
                {
                    let (requested, factories) = (adjustment.requested, adjustment.factories);
                    self.sim.command(crate::sim::Command::Economy(crate::sim::EconomyCommand::SetProductionLine {
                        owner: CountryId(owner),
                        line_id: id,
                        equipment_type: adjustment.equipment_type,
                        factories,
                    }));
                    if factories < requested {
                        self.notice = Some((self.ui.loc.text("ENGINE_PROD_FACTORY_LIMIT"), Instant::now()));
                    } else if factories == 0 && adjustment.previous > 0 {
                        self.notice = Some((self.ui.loc.text("ENGINE_PROD_ZERO_FACTORIES"), Instant::now()));
                    }
                }
            }
            production_ui::Action::Filter(c) => {
                self.prod.toggle_filter(c);
                // The switches only filter the list, so say which view is on.
                let text = match self.prod.filter {
                    Some(c) => {
                        let category = self.ui.loc.text(c.label());
                        self.ui.loc.template("只显示$CATEGORY$生产线", &[("CATEGORY", &category)])
                    }
                    None => self.ui.loc.text("显示全部生产线"),
                };
                self.notice = Some((text, Instant::now()));
            }
        }
        self.overlay_dirty = true;
        true
    }

    pub(super) fn choose_production(&mut self, choice: production_ui::Choice) {
        match crate::query::economy_ui::production_selection_commands(
            &crate::query::RULES,
            &self.world,
            self.player,
            self.prod.picker.map(production_ui::Category::core),
            self.prod.target_line,
            choice,
        ) {
            Ok(commands) => {
                for command in commands {
                    self.sim.command(command);
                }
                self.prod.open_picker(None, None);
            }
            Err(reason) => {
                let key = if reason.starts_with("ENGINE_") { &reason } else { production_ui::model_status(&reason) };
                self.notice = Some((self.ui.loc.text(key).to_owned(), Instant::now()));
            }
        }
    }

    /// A click in the research panel or its tree. Returns whether it was one.
    pub(super) fn click_research(&mut self, button: &str, right: bool) -> bool {
        if self.panel.as_deref() != Some(research_ui::PANEL) {
            return false;
        }
        if button.starts_with("research_mio_") {
            if let Some(slot) = button.strip_prefix("research_mio_open_").and_then(|s| s.parse().ok()) {
                self.research.team_slot = Some(slot);
                self.research.team_scroll = 0;
            } else if button == "research_mio_close" {
                self.research.team_slot = None;
            } else if button == "research_mio_prev" {
                self.research.team_scroll = self.research.team_scroll.saturating_sub(4);
            } else if button == "research_mio_next" {
                let count = self.research.team_slot.map_or(0, |slot| {
                    crate::query::designers::DesignerQueries::new(&self.world, self.player).research_team_choices(slot).len()
                });
                if self.research.team_scroll + 4 < count {
                    self.research.team_scroll += 4;
                }
            } else {
                let selection = button
                    .strip_prefix("research_mio_select_")
                    .and_then(|s| s.split_once(':'))
                    .and_then(|(slot, token)| slot.parse::<u8>().ok().map(|s| (s, Some(token))))
                    .or_else(|| button.strip_prefix("research_mio_clear_").and_then(|s| s.parse::<u8>().ok()).map(|s| (s, None)));
                if let Some((slot, organization)) = selection {
                    match crate::query::designers::DesignerQueries::new(&self.world, self.player).research_team_command(slot, organization)
                    {
                        Ok(command) => {
                            self.sim.command(command);
                            self.research.team_slot = None;
                        }
                        Err(error) => self.notice = Some((error, Instant::now())),
                    }
                }
            }
            self.overlay_dirty = true;
            return true;
        }
        if self.research.facilities_open
            && let Some(panel) = &self.snap.special_projects
            && let Some(command) = special_projects_ui::click(button, panel, &mut self.research.projects)
        {
            if let Some(command) = command {
                self.sim.command(command);
            }
            self.overlay_dirty = true;
            return true;
        }
        let Some(action) = research_ui::click(
            button,
            right,
            &self.research,
            &self.snap,
            self.player,
            crate::query::client::technology_catalog(&self.world),
        ) else {
            return false;
        };
        let owner = self.player;
        match action {
            research_ui::Action::Facilities(open) => {
                self.research.facilities_open = open;
                self.research.tree_open = false;
            }
            research_ui::Action::OpenTree(slot) => {
                self.research.tree_open = true;
                self.research.slot = slot;
                if let Some(f) = research_ui::folder_of_slot(&self.snap, owner, crate::query::client::technology_catalog(&self.world), slot)
                {
                    self.research.folder = f;
                }
            }
            research_ui::Action::CloseTree => self.research.tree_open = false,
            research_ui::Action::Folder(f) => {
                self.research.folder = f;
                self.research.scroll = (0.0, 0.0);
            }
            research_ui::Action::Research(slot, tech) => {
                self.sim.command(crate::sim::Command::Country(crate::sim::CountryCommand::Research {
                    owner: CountryId(owner),
                    slot,
                    tech,
                }));
                self.research.tree_open = false;
            }
            research_ui::Action::Cancel(slot) => {
                self.sim.command(crate::sim::Command::Country(crate::sim::CountryCommand::CancelResearch { owner: CountryId(owner), slot }))
            }
            research_ui::Action::Unavailable => {
                let text = button
                    .strip_prefix("tech_")
                    .and_then(|s| s.parse::<u16>().ok())
                    .map(|tech| research_ui::unavailable_reason(&self.ui.loc, &self.snap, owner, tech))
                    .unwrap_or_else(|| self.ui.loc.text("ENGINE_RESEARCH_ALLOW_UNKNOWN"));
                self.notice = Some((text, Instant::now()));
            }
        }
        self.overlay_dirty = true;
        true
    }

    /// A click on a decision. Returns whether it was one.
    pub(super) fn click_decision(&mut self, button: &str) -> bool {
        if self.panel.as_deref() != Some(decision_ui::PANEL) {
            return false;
        }
        if let Some(result) = decision_ui::launch_action(button, &self.snap) {
            match result {
                Ok((category, decision, target)) => {
                    self.sim.command(crate::sim::Command::Country(crate::sim::CountryCommand::TakeTargetedDecision {
                        owner: CountryId(self.player),
                        category,
                        decision,
                        target,
                    }))
                }
                Err(text) => self.notice = Some((self.ui.loc.text(text), Instant::now())),
            }
            self.overlay_dirty = true;
            return true;
        }
        if let Some(result) = decision_ui::mission_action(button, &self.snap) {
            match result {
                Ok(mission) => self.sim.command(crate::sim::Command::Country(crate::sim::CountryCommand::CompleteMission {
                    owner: CountryId(self.player),
                    mission,
                })),
                Err(reason) => self.notice = Some((decision_ui::mission_reason(&self.ui.loc, reason), Instant::now())),
            }
            self.overlay_dirty = true;
            return true;
        }
        if let Some(result) = decision_ui::targeted_action(button, &self.snap) {
            match result {
                Ok((category, decision, target)) => {
                    self.sim.command(crate::sim::Command::Country(crate::sim::CountryCommand::CompleteTargetedMission {
                        owner: CountryId(self.player),
                        category,
                        decision,
                        target,
                    }))
                }
                Err(reason) => self.notice = Some((decision_ui::targeted_reason(&self.ui.loc, &reason), Instant::now())),
            }
            self.overlay_dirty = true;
            return true;
        }
        let Some(decision) = decision_ui::click(button) else { return false };
        match self.snap.decisions.iter().find(|x| x.0 == decision).map(|x| x.1) {
            Some(crate::sim::decision_state::READY) => {
                self.sim.command(crate::sim::Command::Country(crate::sim::CountryCommand::TakeDecision {
                    owner: CountryId(self.player),
                    decision,
                }))
            }
            Some(crate::sim::decision_state::NO_POWER) => self.notice = Some(("政治点数不足".into(), Instant::now())),
            Some(crate::sim::decision_state::UNAVAILABLE) => self.notice = Some(("条件尚未满足".into(), Instant::now())),
            _ => {}
        }
        self.overlay_dirty = true;
        true
    }

    /// A click in the trade panel. Returns whether it was one.
    pub(super) fn click_trade(&mut self, button: &str) -> bool {
        if self.panel.as_deref() != Some(trade_ui::PANEL) {
            return false;
        }
        let Some(action) = trade_ui::click(button) else { return false };
        match action {
            trade_ui::Action::Select(r) => {
                self.trade.selected = r;
                self.trade.scroll = 0;
            }
            trade_ui::Action::Buy(seller) => {
                let res = aoww_types::cast::to_u8(self.trade.selected);
                let r = self.trade.selected;
                let units = self.snap.res_units.get(r).copied().unwrap_or(0);
                let sea = self.snap.trade_sea.get(seller as usize).copied().unwrap_or(false);
                let convoys = self.snap.res_convoys.get(r).copied().unwrap_or(0.0) * units as f32;
                let (offer, civs) =
                    (self.snap.trade_offers.get(seller as usize).and_then(|o| o.get(r).copied()).unwrap_or(0), self.snap.civs.0);
                let at_war = self.snap.diplo.get(seller as usize).is_some_and(|f| f & crate::sim::diplo::WAR != 0);
                if at_war {
                    self.notice = Some(("与该国交战中，无法贸易".into(), Instant::now()));
                } else if offer < units {
                    self.notice = Some(("该国没有可买的这种资源".into(), Instant::now()));
                } else if civs <= 0 {
                    self.notice = Some(("没有空闲的民用工厂".into(), Instant::now()));
                } else if sea && self.snap.trade_convoy_free < convoys {
                    self.notice = Some(("没有足够的运输船".into(), Instant::now()));
                } else {
                    self.sim.command(crate::sim::Command::Economy(crate::sim::EconomyCommand::AddTrade {
                        owner: CountryId(self.player),
                        seller: CountryId(seller),
                        res,
                    }));
                }
            }
            trade_ui::Action::CancelOf(r) => self.sim.command(crate::sim::Command::Economy(crate::sim::EconomyCommand::CancelTradesOf {
                owner: CountryId(self.player),
                res: aoww_types::cast::to_u8(r),
            })),
            trade_ui::Action::Sort(key) => {
                self.trade.sort_by(key);
                self.trade.scroll = 0;
            }
        }
        self.overlay_dirty = true;
        true
    }

    /// A click in the construction panel. Returns whether it was one.
    pub(super) fn click_construction(&mut self, button: &str) -> bool {
        if self.panel.as_deref() != Some(construction_ui::PANEL) {
            return false;
        }
        if self.click_catalog_construction(button) {
            return true;
        }
        let Some(action) = construction_ui::click(button) else { return false };
        let owner = self.player;
        match action {
            construction_ui::Action::CatalogOpen
            | construction_ui::Action::CatalogQueue
            | construction_ui::Action::CatalogPage(_)
            | construction_ui::Action::CatalogBuild(_)
            | construction_ui::Action::CatalogRepair(_)
            | construction_ui::Action::CatalogInfo(_)
            | construction_ui::Action::CatalogUp(_)
            | construction_ui::Action::CatalogDown(_)
            | construction_ui::Action::CatalogCancel(_) => return false,
            construction_ui::Action::Pick(k) => {
                self.construction.picking = if self.construction.picking == Some(k) { None } else { Some(k) };
                self.construction.railway_start = None;
                self.unit_map_order = None;
            }
            construction_ui::Action::QueueRepairs => {
                let damaged = self.snap.build_repairable;
                if damaged == 0 {
                    self.notice = Some(("目前沒有受損建築".into(), Instant::now()));
                } else {
                    self.sim.command(crate::sim::Command::Economy(crate::sim::EconomyCommand::QueueRepairs { owner: CountryId(owner) }));
                    self.notice = Some((format!("修復工程已加入建造佇列：{damaged} 級受損建築"), Instant::now()));
                }
            }
            construction_ui::Action::Up(index) => self.sim.command(crate::sim::Command::Economy(crate::sim::EconomyCommand::MoveBuild {
                owner: CountryId(owner),
                index,
                up: true,
            })),
            construction_ui::Action::Down(index) => self.sim.command(crate::sim::Command::Economy(crate::sim::EconomyCommand::MoveBuild {
                owner: CountryId(owner),
                index,
                up: false,
            })),
            construction_ui::Action::Cancel(index) => {
                self.sim.command(crate::sim::Command::Economy(crate::sim::EconomyCommand::CancelBuild { owner: CountryId(owner), index }))
            }
        }
        self.overlay_dirty = true;
        true
    }
}
