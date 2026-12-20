//! Raid, naval invasion and airborne operation controls.
use super::*;
use crate::sim::CountryId;

impl App {
    /// Rebuild only on published state or draft changes, never on cursor/hover frames.
    pub(super) fn refresh_raids(&mut self) {
        if self.raids.open
            && ((self.snap.player_event.is_some() || self.snap.operative_event.is_some())
                || crate::query::presentation::peace_pending(&self.world, self.player).is_some())
        {
            self.raids.open = false;
            self.raids.picking_map = false;
        }
        if !self.raids.open {
            return;
        }
        if self.raids.version.is_some() && self.raids.panel.country != self.player {
            self.raids = raids_ui::RaidsUi { open: true, ..Default::default() };
        }
        if !self.raids.dirty && self.raids.version == Some(self.seen_version) {
            return;
        }
        let changed = self.raids.version.is_some_and(|v| v != self.seen_version);
        self.raids.panel = crate::query::raids::panel(&crate::query::RULES, &self.world, self.player);
        if changed {
            self.raids.observe_pending(self.ui.loc.language.contains("chinese"));
        }
        self.raids.targets.clear();
        self.raids.leader_targets.clear();
        self.raids.candidates.clear();
        self.raids.create_error = None;
        if let Some(raid_type) = self.raids.raid_type.as_deref() {
            self.raids.leader_targets =
                crate::query::raids::captured_leader_targets(&crate::query::RULES, &self.world, self.player, raid_type).unwrap_or_default();
            self.raids.targets =
                crate::query::raids::targets(&crate::query::RULES, &self.world, self.player, raid_type).unwrap_or_default();
            if self
                .raids
                .selected_leader
                .is_some_and(|(ch, capture)| !self.raids.leader_targets.iter().any(|r| r.character == ch && r.capture_id == capture))
            {
                self.raids.selected_leader = None;
                self.raids.target = None;
                self.raids.unit = None;
                self.raids.source_ship = None;
            }
            if let Some((ch, capture)) = self.raids.selected_leader {
                self.raids.target =
                    self.raids.leader_targets.iter().find(|r| r.character == ch && r.capture_id == capture).map(|r| r.province);
            }
            if self.raids.selected_leader.is_none() && self.raids.target.is_some_and(|target| !self.raids.targets.contains(&target)) {
                self.raids.target = None;
                self.raids.unit = None;
                self.raids.source_ship = None;
                if self.raids.tab == raids_ui::Tab::Units {
                    self.raids.tab = raids_ui::Tab::Targets;
                }
            }
            if let Some(target) = self.raids.target {
                self.raids.candidates = if let Some((leader, capture)) = self.raids.selected_leader {
                    crate::query::raids::captured_leader_candidates(
                        &crate::query::RULES,
                        &self.world,
                        self.player,
                        raid_type,
                        leader,
                        capture,
                    )
                    .unwrap_or_default()
                } else {
                    crate::query::raids::candidates(&crate::query::RULES, &self.world, self.player, raid_type, target).unwrap_or_default()
                };
                if self.raids.selected_leader.is_none() {
                    self.raids.candidates.extend(
                        crate::query::raids::ship_candidates(&crate::query::RULES, &self.world, self.player, raid_type, target)
                            .unwrap_or_default(),
                    );
                }
                if let Some((kind, unit, source)) = self.raids.unit.as_ref() {
                    self.raids.create_error = if let Some((leader, capture)) = self.raids.selected_leader {
                        crate::query::raids::create_captured_leader_command(
                            &crate::query::RULES,
                            &self.world,
                            self.player,
                            raid_type,
                            leader,
                            capture,
                            *source,
                            kind,
                            *unit,
                            self.raids.risk,
                        )
                        .err()
                    } else if let Some(ship) = self.raids.source_ship {
                        crate::query::raids::create_ship_command(
                            &crate::query::RULES,
                            &self.world,
                            self.player,
                            raid_type,
                            target,
                            ship,
                            kind,
                            *unit,
                            self.raids.risk,
                        )
                        .err()
                    } else {
                        crate::query::raids::create_command(
                            &crate::query::RULES,
                            &self.world,
                            self.player,
                            raid_type,
                            target,
                            *source,
                            kind,
                            *unit,
                            self.raids.risk,
                        )
                        .err()
                    };
                }
            }
        }
        self.raids.names.clear();
        for province in self
            .raids
            .targets
            .iter()
            .copied()
            .chain(self.raids.leader_targets.iter().map(|r| r.province))
            .chain(self.raids.candidates.iter().map(|c| c.source))
            .chain(self.raids.panel.active.iter().map(|r| r.target))
            .chain(self.raids.panel.history.iter().map(|r| r.target))
        {
            let state_name = self
                .prov_state
                .get(province as usize)
                .and_then(|&s| self.data.states.get(s as usize))
                .and_then(|s| self.state_names.get(&s.id))
                .cloned()
                .unwrap_or_default();
            self.raids.names.insert(province, format!("{state_name} #{province}"));
        }
        self.raids.dirty = false;
        self.raids.version = Some(self.seen_version);
    }

    pub(super) fn click_raids(&mut self, button: &str) {
        use raids_ui::{Action, Pending};
        let Some(action) = raids_ui::click(button, &mut self.raids) else {
            self.overlay_dirty = true;
            return;
        };
        let (command, pending) = match action {
            Action::Create => {
                let (Some(raid_type), Some(target), Some((kind, unit, source))) =
                    (self.raids.raid_type.as_deref(), self.raids.target, self.raids.unit.as_ref())
                else {
                    return;
                };
                if let Some((leader, capture_id)) = self.raids.selected_leader {
                    (
                        crate::query::raids::create_captured_leader_command(
                            &crate::query::RULES,
                            &self.world,
                            self.player,
                            raid_type,
                            leader,
                            capture_id,
                            *source,
                            kind,
                            *unit,
                            self.raids.risk,
                        ),
                        Pending::CreateLeader { target, leader, capture_id, kind: kind.clone(), unit: *unit },
                    )
                } else if let Some(ship) = self.raids.source_ship {
                    (
                        crate::query::raids::create_ship_command(
                            &crate::query::RULES,
                            &self.world,
                            self.player,
                            raid_type,
                            target,
                            ship,
                            kind,
                            *unit,
                            self.raids.risk,
                        ),
                        Pending::CreateShip { target, ship, kind: kind.clone(), unit: *unit },
                    )
                } else {
                    (
                        crate::query::raids::create_command(
                            &crate::query::RULES,
                            &self.world,
                            self.player,
                            raid_type,
                            target,
                            *source,
                            kind,
                            *unit,
                            self.raids.risk,
                        ),
                        Pending::Create { target, kind: kind.clone(), unit: *unit },
                    )
                }
            }
            Action::Launch(id) => {
                (crate::query::raids::launch_command(&crate::query::RULES, &self.world, self.player, id), Pending::Launch(id))
            }
            Action::Cancel(id) => (crate::query::raids::cancel_command(&self.world, self.player, id), Pending::Cancel(id)),
            Action::MissileCreate { state, ship, slot } => (
                crate::query::raids::missile_create_command(&crate::query::RULES, &self.world, self.player, state, ship, slot),
                Pending::MissileCreate { state, ship, slot },
            ),
            Action::MissileLoad { launcher, design, amount } => {
                let Some(before) = self.raids.panel.missile_launchers.iter().find(|l| l.id == launcher).map(|l| l.count) else {
                    return;
                };
                (
                    crate::query::raids::missile_load_command(&crate::query::RULES, &self.world, self.player, launcher, design, amount),
                    Pending::MissileLoad { launcher, design, amount, before },
                )
            }
            Action::MissileUnload { launcher, amount } => {
                let Some(before) = self.raids.panel.missile_launchers.iter().find(|l| l.id == launcher).map(|l| l.count) else {
                    return;
                };
                (
                    crate::query::raids::missile_unload_command(&crate::query::RULES, &self.world, self.player, launcher, amount),
                    Pending::MissileUnload { launcher, amount, before },
                )
            }
            Action::MissileProduction { equipment, factories } => {
                let before = self.raids.panel.missile_production.iter().map(|l| l.id).collect();
                (
                    crate::query::raids::missile_production_command(&crate::query::RULES, &self.world, self.player, &equipment, factories),
                    Pending::MissileProduction { equipment, factories, before },
                )
            }
            Action::SamPolicy { mapping, targets } => (
                crate::query::raids::sam_policy_command(&self.world, self.player, mapping, &targets),
                Pending::SamPolicy { mapping, targets },
            ),
            Action::SamLauncher { launcher, enabled } => (
                crate::query::raids::sam_launcher_command(&crate::query::RULES, &self.world, self.player, launcher, enabled),
                Pending::SamLauncher { launcher, enabled },
            ),
            Action::MissileLaunch { launcher, target, amount } => {
                let before = self.raids.panel.missile_flights.iter().chain(&self.raids.panel.missile_results).map(|s| s.id).collect();
                (
                    crate::query::raids::missile_launch_command(&crate::query::RULES, &self.world, self.player, launcher, target, amount),
                    Pending::MissileLaunch { launcher, target, amount, before },
                )
            }
        };
        match command {
            Ok(command) => {
                self.sim.command(command);
                self.raids.pending = Some(pending);
                self.raids.feedback = if self.ui.loc.language.contains("chinese") {
                    "命令已排隊，等待狀態更新"
                } else {
                    "Order queued; waiting for published state"
                }
                .into();
            }
            Err(error) => {
                self.raids.feedback = error;
                self.raids.dirty = true;
            }
        }
        self.overlay_dirty = true;
    }

    pub(super) fn refresh_invasion(&mut self) {
        if self.invasion.open
            && ((self.snap.player_event.is_some() || self.snap.operative_event.is_some())
                || crate::query::presentation::peace_pending(&self.world, self.player).is_some())
        {
            self.invasion.open = false;
            self.invasion.picker = None;
            self.invasion.picking_map = false;
        }
        if !self.invasion.open || self.panel.as_deref() != Some(navy_air_ui::NAVY_PANEL) {
            return;
        }
        let changed = self.invasion.version.is_some_and(|v| v != self.seen_version);
        if !self.invasion.dirty && self.invasion.version == Some(self.seen_version) {
            return;
        }
        if self.invasion.version != Some(self.seen_version) {
            self.invasion.catalog = crate::query::naval_invasion::catalog(&crate::query::RULES, &self.world, self.player);
            self.invasion.overview = crate::query::naval_invasion::overview(&crate::query::RULES, &self.world, self.player);
            self.invasion.names.clear();
            self.invasion.countries.clear();
            for coast in self.invasion.catalog.sources.iter().chain(&self.invasion.catalog.targets) {
                let name = self
                    .prov_state
                    .get(coast.province as usize)
                    .and_then(|&s| self.data.states.get(s as usize))
                    .and_then(|s| self.state_names.get(&s.id))
                    .cloned()
                    .unwrap_or_default();
                self.invasion.names.insert(coast.province, format!("{name} #{}", coast.province));
                self.invasion.countries.insert(coast.controller, country_name(&self.ui.loc, &self.world, coast.controller));
            }
            if changed {
                self.invasion.observe_pending(&self.ui.loc);
            }
            self.invasion.version = Some(self.seen_version);
        }
        self.invasion.assessment = self.invasion.target.map(|target| {
            crate::query::naval_invasion::assessment(&crate::query::RULES, &self.world, self.player, target, &self.invasion.divisions)
        });
        self.invasion.dirty = false;
    }

    pub(super) fn click_invasion(&mut self, button: &str) {
        use crate::sim::Command;
        use naval_invasion_ui::{Pending, Picker};
        let mut command = None;
        match button {
            "invasion_open" => {
                self.invasion.open = true;
                self.invasion.dirty = true;
                self.panel = Some(navy_air_ui::NAVY_PANEL.into());
                self.naval_yard_open = false;
                self.selected_fleet = None;
                self.fleet_picker = false;
                self.unit_map_order = None;
            }
            "invasion_back" => {
                self.invasion.open = false;
                self.invasion.picker = None;
                self.invasion.picking_map = false;
            }
            "invasion_tab_draft" | "invasion_tab_plans" => {
                self.invasion.plans_tab = button == "invasion_tab_plans";
                self.invasion.picker = None;
                self.invasion.picking_map = false;
            }
            "invasion_sources" => self.invasion.pick(Picker::Sources),
            "invasion_divisions" => self.invasion.pick(Picker::Divisions),
            "invasion_targets" => self.invasion.pick(Picker::Targets),
            "invasion_target_country" => self.invasion.pick(Picker::Countries),
            "invasion_picker_prev" => self.invasion.page = self.invasion.page.saturating_sub(8),
            "invasion_picker_next" => self.invasion.page += 8,
            "invasion_picker_back" => self.invasion.picker = None,
            "invasion_status_prev" => self.invasion.status_page = self.invasion.status_page.saturating_sub(6),
            "invasion_status_next" => self.invasion.status_page += 6,
            "invasion_clear" => {
                self.invasion.divisions.clear();
                self.invasion.dirty = true;
            }
            "invasion_target_map" => {
                self.invasion.picking_map = !self.invasion.picking_map;
                self.invasion.feedback.clear();
            }
            "invasion_plan_next" => {
                let plans = &self.invasion.overview.plans;
                if !plans.is_empty() {
                    let i = plans.iter().position(|p| Some(p.id) == self.invasion.plan).unwrap_or(0);
                    self.invasion.plan = plans.get((i + 1) % plans.len()).map(|p| p.id);
                }
            }
            "invasion_create" if self.invasion.pending.is_none() => {
                if let Some(target) = self.invasion.target {
                    let mut divisions = self.invasion.divisions.clone();
                    divisions.sort_unstable();
                    divisions.dedup();
                    command = Some((
                        Command::NavalInvasion(crate::sim::NavalInvasionCommand::CreateNavalInvasion {
                            owner: CountryId(self.player),
                            target,
                            divisions: divisions.clone(),
                        }),
                        Pending::Create { target, divisions },
                    ));
                }
            }
            "invasion_execute" | "invasion_cancel" if self.invasion.pending.is_none() => {
                let plan = self
                    .invasion
                    .plan
                    .and_then(|id| self.invasion.overview.plans.iter().find(|p| p.id == id))
                    .or_else(|| self.invasion.overview.plans.first());
                if let Some(plan) = plan {
                    command = Some(if button == "invasion_execute" {
                        (
                            Command::NavalInvasion(crate::sim::NavalInvasionCommand::ExecuteNavalInvasion {
                                owner: CountryId(self.player),
                                plan: plan.id,
                            }),
                            Pending::Execute { plan: plan.id, target: plan.target, divisions: plan.divisions.clone() },
                        )
                    } else {
                        (
                            Command::NavalInvasion(crate::sim::NavalInvasionCommand::CancelNavalInvasion {
                                owner: CountryId(self.player),
                                plan: plan.id,
                            }),
                            Pending::Cancel(plan.id),
                        )
                    });
                }
            }
            _ => {
                if let Some(p) = button.strip_prefix("invasion_source_").and_then(|s| s.parse::<u32>().ok()) {
                    self.invasion.source = Some(p);
                    self.invasion.picker = None;
                } else if let Some(id) = button.strip_prefix("invasion_division_").and_then(|s| s.parse::<u32>().ok()) {
                    if self.invasion.divisions.contains(&id)
                        || self.invasion.catalog.divisions.iter().any(|d| d.id == id && d.eligibility.is_none())
                    {
                        if self.invasion.divisions.contains(&id) {
                            self.invasion.divisions.retain(|d| *d != id);
                        } else {
                            self.invasion.divisions.push(id);
                        }
                        self.invasion.dirty = true;
                    }
                } else if let Some(c) = button.strip_prefix("invasion_target_country_").and_then(|s| s.parse::<u16>().ok()) {
                    self.invasion.target_country = Some(c);
                    self.invasion.pick(Picker::Targets);
                } else if let Some(p) = button.strip_prefix("invasion_target_").and_then(|s| s.parse::<u32>().ok()) {
                    self.invasion.choose_target(p);
                } else if let Some(id) = button.strip_prefix("invasion_plan_").and_then(|s| s.parse::<u32>().ok()) {
                    self.invasion.plan = Some(id);
                }
            }
        }
        if let Some((command, pending)) = command {
            match crate::query::naval_invasion::validate_command(&crate::query::RULES, &self.world, &command) {
                Ok(()) => {
                    self.sim.command(command);
                    self.invasion.pending = Some(pending);
                    self.invasion.plans_tab = true;
                    self.invasion.feedback = self.ui.loc.text("ENGINE_INV_QUEUED");
                }
                Err(_) => {
                    let reason = match command {
                        Command::NavalInvasion(crate::sim::NavalInvasionCommand::CreateNavalInvasion { target, ref divisions, .. }) => {
                            crate::query::naval_invasion::assessment(&crate::query::RULES, &self.world, self.player, target, divisions)
                                .create_error
                        }
                        Command::NavalInvasion(crate::sim::NavalInvasionCommand::ExecuteNavalInvasion { plan, .. }) => {
                            crate::query::naval_invasion::plan_assessment(&crate::query::RULES, &self.world, self.player, plan)
                                .execute_error
                        }
                        _ => None,
                    };
                    self.invasion.feedback = self.ui.loc.text(reason.map_or("ENGINE_INV_NOT_APPLIED", naval_invasion_ui::error_key));
                    self.invasion.dirty = true;
                }
            }
        }
        self.overlay_dirty = true;
    }

    /// Rebuild only on published state or draft changes, never on cursor/hover frames.
    pub(super) fn refresh_paradrop(&mut self) {
        if self.paradrop.open
            && ((self.snap.player_event.is_some() || self.snap.operative_event.is_some())
                || crate::query::presentation::peace_pending(&self.world, self.player).is_some())
        {
            self.paradrop.open = false;
            self.paradrop.picker = None;
            self.paradrop.picking_map = false;
        }
        if !self.paradrop.open || self.panel.as_deref() != Some(navy_air_ui::AIR_PANEL) {
            return;
        }
        let changed = self.paradrop.version.is_some_and(|v| v != self.seen_version);
        if !self.paradrop.dirty && self.paradrop.version == Some(self.seen_version) {
            return;
        }
        if self.paradrop.version != Some(self.seen_version) {
            self.paradrop.catalog = crate::query::paradrop::catalog(&crate::query::RULES, &self.world, self.player);
            self.paradrop.overview = crate::query::paradrop::overview(&crate::query::RULES, &self.world, self.player);
            self.paradrop.names.clear();
            self.paradrop.countries.clear();
            self.paradrop.base_names.clear();
            for wing in &self.paradrop.catalog.transports {
                if let Some(state) = self.data.states.get(wing.base_state as usize) {
                    let name = self.state_names.get(&state.id).cloned().unwrap_or_else(|| format!("#{}", state.id));
                    self.paradrop.base_names.insert(wing.base_state, name);
                }
            }
            let provinces: Vec<_> =
                self.paradrop.catalog.sources.iter().copied().chain(self.paradrop.catalog.targets.iter().map(|t| t.province)).collect();
            for province in provinces {
                let name = self
                    .prov_state
                    .get(province as usize)
                    .and_then(|&s| self.data.states.get(s as usize))
                    .and_then(|s| self.state_names.get(&s.id))
                    .cloned()
                    .unwrap_or_default();
                self.paradrop.names.insert(province, format!("{name} #{province}"));
            }
            for target in &self.paradrop.catalog.targets {
                self.paradrop
                    .countries
                    .entry(target.controller)
                    .or_insert_with(|| country_name(&self.ui.loc, &self.world, target.controller));
            }
            if changed {
                self.paradrop.observe_pending(&self.ui.loc);
            }
            self.paradrop.version = Some(self.seen_version);
        }
        self.paradrop.assessment = self.paradrop.target.map(|target| {
            crate::query::paradrop::assessment(&crate::query::RULES, &self.world, self.player, target, &self.paradrop.divisions)
        });
        self.paradrop.dirty = false;
    }

    pub(super) fn click_paradrop(&mut self, button: &str) {
        use crate::sim::Command;
        use paradrop_ui::{Pending, Picker};
        let mut command = None;
        match button {
            "paradrop_open" => {
                self.paradrop.open = true;
                self.paradrop.dirty = true;
                self.panel = Some(navy_air_ui::AIR_PANEL.into());
                self.invasion.open = false;
                self.selected_air_wing = None;
                self.air_picker = false;
                self.air_carrier_picker = false;
                self.unit_map_order = None;
                self.plan_draw = None;
                self.context_menu = None;
                self.selection.clear();
            }
            "paradrop_back" => {
                self.paradrop.open = false;
                self.paradrop.picker = None;
                self.paradrop.picking_map = false;
            }
            "paradrop_tab_draft" | "paradrop_tab_plans" => {
                self.paradrop.plans_tab = button == "paradrop_tab_plans";
                self.paradrop.status_page = 0;
                self.paradrop.picker = None;
                self.paradrop.picking_map = false;
            }
            "paradrop_sources" => self.paradrop.pick(Picker::Sources),
            "paradrop_divisions" => self.paradrop.pick(Picker::Divisions),
            "paradrop_targets" => self.paradrop.pick(Picker::Targets),
            "paradrop_target_country" => self.paradrop.pick(Picker::Countries),
            "paradrop_plans" => self.paradrop.pick(Picker::Plans),
            "paradrop_members" => self.paradrop.pick(Picker::Members),
            "paradrop_transports" => self.paradrop.pick(Picker::Transports),
            "paradrop_picker_prev" => self.paradrop.page = self.paradrop.page.saturating_sub(8),
            "paradrop_picker_next" => self.paradrop.page += 8,
            "paradrop_picker_back" => self.paradrop.picker = None,
            "paradrop_status_prev" => {
                self.paradrop.status_page = self.paradrop.status_page.saturating_sub(if self.paradrop.plans_tab { 7 } else { 3 })
            }
            "paradrop_status_next" => self.paradrop.status_page += if self.paradrop.plans_tab { 7 } else { 3 },
            "paradrop_source_all" => {
                self.paradrop.source = None;
                self.paradrop.picker = None;
            }
            "paradrop_target_country_all" => {
                self.paradrop.target_country = None;
                self.paradrop.pick(Picker::Targets);
            }
            "paradrop_clear" => {
                self.paradrop.divisions.clear();
                self.paradrop.dirty = true;
            }
            "paradrop_target_map" => {
                self.paradrop.picking_map = !self.paradrop.picking_map;
                self.paradrop.feedback.clear();
            }
            "paradrop_plan_next" => {
                let plans = &self.paradrop.overview.plans;
                if !plans.is_empty() {
                    let i = plans.iter().position(|p| Some(p.id) == self.paradrop.plan).unwrap_or(0);
                    self.paradrop.plan = plans.get((i + 1) % plans.len()).map(|p| p.id);
                }
            }
            "paradrop_create" if self.paradrop.pending.is_none() => {
                if let Some(target) = self.paradrop.target {
                    let mut divisions = self.paradrop.divisions.clone();
                    divisions.sort_unstable();
                    divisions.dedup();
                    command = Some((
                        Command::Paradrop(crate::sim::ParadropCommand::CreateAirInvasion {
                            owner: CountryId(self.player),
                            target,
                            divisions: divisions.clone(),
                        }),
                        Pending::Create { target, divisions },
                    ));
                }
            }
            "paradrop_execute" | "paradrop_cancel" if self.paradrop.pending.is_none() => {
                let plan = self
                    .paradrop
                    .plan
                    .and_then(|id| self.paradrop.overview.plans.iter().find(|p| p.id == id))
                    .or_else(|| self.paradrop.overview.plans.first());
                if let Some(plan) = plan {
                    command = Some(if button == "paradrop_execute" {
                        (
                            Command::Paradrop(crate::sim::ParadropCommand::ExecuteAirInvasion {
                                owner: CountryId(self.player),
                                plan: plan.id,
                            }),
                            Pending::Execute { plan: plan.id, target: plan.target, divisions: plan.divisions.clone() },
                        )
                    } else {
                        (
                            Command::Paradrop(crate::sim::ParadropCommand::CancelAirInvasion {
                                owner: CountryId(self.player),
                                plan: plan.id,
                            }),
                            Pending::Cancel(plan.id),
                        )
                    });
                }
            }
            _ => {
                if let Some(flight) = button.strip_prefix("paradrop_cancel_flight_").and_then(|s| s.parse::<u64>().ok()) {
                    if self.paradrop.pending.is_none() {
                        match crate::query::paradrop::cancel_flight_command(&self.world, self.player, flight) {
                            Ok(cancel) => command = Some((cancel, Pending::CancelFlight(flight))),
                            Err(error) => self.paradrop.feedback = error,
                        }
                    }
                } else if let Some(p) = button.strip_prefix("paradrop_source_").and_then(|s| s.parse::<u32>().ok()) {
                    self.paradrop.source = Some(p);
                    self.paradrop.picker = None;
                } else if let Some(id) = button.strip_prefix("paradrop_division_").and_then(|s| s.parse::<u32>().ok()) {
                    if self.paradrop.divisions.contains(&id)
                        || self.paradrop.catalog.divisions.iter().any(|d| d.id == id && d.eligibility.is_none())
                    {
                        if self.paradrop.divisions.contains(&id) {
                            self.paradrop.divisions.retain(|d| *d != id);
                        } else {
                            self.paradrop.divisions.push(id);
                        }
                        self.paradrop.dirty = true;
                    }
                } else if let Some(wing) = button.strip_prefix("paradrop_wing_").and_then(|s| s.parse::<u32>().ok()) {
                    if self.paradrop.pending.is_none()
                        && self.paradrop.plans_tab
                        && let Some(plan) = self
                            .paradrop
                            .plan
                            .and_then(|id| self.paradrop.overview.plans.iter().find(|p| p.id == id))
                            .or_else(|| self.paradrop.overview.plans.first())
                    {
                        let mut wings = plan.selected_wings.clone();
                        if wings.contains(&wing) {
                            wings.retain(|id| *id != wing);
                        } else {
                            wings.push(wing);
                        }
                        wings.sort_unstable();
                        wings.dedup();
                        command = Some((
                            Command::Paradrop(crate::sim::ParadropCommand::SetAirInvasionTransports {
                                owner: CountryId(self.player),
                                plan: plan.id,
                                wings: wings.clone(),
                            }),
                            Pending::Transports { plan: plan.id, wings },
                        ));
                    }
                } else if let Some(c) = button.strip_prefix("paradrop_target_country_").and_then(|s| s.parse::<u16>().ok()) {
                    self.paradrop.target_country = Some(c);
                    self.paradrop.pick(Picker::Targets);
                } else if let Some(p) = button.strip_prefix("paradrop_target_").and_then(|s| s.parse::<u32>().ok()) {
                    self.paradrop.choose_target(p);
                } else if let Some(id) = button.strip_prefix("paradrop_plan_").and_then(|s| s.parse::<u32>().ok()) {
                    self.paradrop.plan = Some(id);
                    self.paradrop.picker = None;
                    self.paradrop.status_page = 0;
                }
            }
        }
        if let Some((command, pending)) = command {
            match crate::query::paradrop::validate_command(&crate::query::RULES, &self.world, &command) {
                Ok(()) => {
                    self.sim.command(command);
                    self.paradrop.pending = Some(pending);
                    self.paradrop.plans_tab = true;
                    self.paradrop.feedback = self.ui.loc.text("ENGINE_PARA_QUEUED");
                }
                Err(_) => {
                    let reason = match command {
                        Command::Paradrop(crate::sim::ParadropCommand::CreateAirInvasion { target, ref divisions, .. }) => {
                            crate::query::paradrop::assessment(&crate::query::RULES, &self.world, self.player, target, divisions)
                                .create_error
                        }
                        Command::Paradrop(crate::sim::ParadropCommand::ExecuteAirInvasion { plan, .. }) => {
                            crate::query::paradrop::plan_assessment(&crate::query::RULES, &self.world, self.player, plan).execute_error
                        }
                        _ => None,
                    };
                    self.paradrop.feedback = self.ui.loc.text(reason.map_or("ENGINE_PARA_NOT_APPLIED", paradrop_ui::error_key));
                    self.paradrop.dirty = true;
                }
            }
        }
        self.overlay_dirty = true;
    }

    /// A notice whose text is a key with `$NAME$` placeholders: the game's own
    /// localisation first, then the engine's table (`Loc::template`).
    pub(super) fn notice_loc(&mut self, key: &str, args: &[(&str, &str)]) {
        let text = self.ui.loc.template(key, args);
        self.notice = Some((text, Instant::now()));
    }
}
