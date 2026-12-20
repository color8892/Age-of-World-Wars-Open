//! Modal sub-UI and peace conference click dispatch helpers.
use super::*;
use crate::sim::CountryId;

impl App {
    pub(super) fn click_modal_overlays(&mut self, button: &str) -> bool {
        if let Some(state) = self.lend_lease_ui.as_mut() {
            if button == "ll_close" && !state.pending {
                self.lend_lease_ui = None;
            } else {
                let panel = crate::query::lend_lease_ui::panel(&crate::query::RULES, &self.world, self.player, state.target);
                match lend_lease_ui::click(state, &panel, button) {
                    Ok(Some(action)) => {
                        if matches!(&action, crate::player::Action::LendLease { .. })
                            && let Err(error) = crate::query::lend_lease_ui::validate(
                                &crate::query::RULES,
                                &self.world,
                                self.player,
                                state.target,
                                &state.lines,
                            )
                        {
                            state.error = Some(error);
                            self.overlay_dirty = true;
                            return true;
                        }
                        let revision = crate::query::client::player_command_revision(&self.world);
                        let hash = super::player_actions::action_hash(&action);
                        let request = crate::player::ActionRequest {
                            command_id: format!("gui-lend-lease-{revision}-{hash:016x}"),
                            player_revision: revision,
                            action,
                        };
                        let (_, reply) = self.sim.player_action(self.player, request);
                        self.lend_lease_reply = Some(reply);
                        state.pending = true;
                    }
                    Ok(None) => {}
                    Err(error) => state.error = Some(error),
                }
            }
            self.overlay_dirty = true;
            return true;
        }
        if button == "lend_lease_open" {
            self.sim.paused.store(true, Ordering::Relaxed);
            let panel = crate::query::lend_lease_ui::panel(&crate::query::RULES, &self.world, self.player, self.diplo_target);
            self.lend_lease_ui = Some(lend_lease_ui::LendLeaseUi::open(&panel));
            self.overlay_dirty = true;
            return true;
        }
        if let Some(state) = self.air_batches.as_mut() {
            if self.air_batches_reply.is_some() {
                return true;
            }
            if button == "air_batches_close" {
                self.air_batches = None;
            } else {
                let queries = crate::query::client::AirBatchQueries::new(&crate::query::RULES, &self.world, self.player, state.wing);
                match state.click(&queries, button) {
                    Ok(Some(action)) => {
                        let revision = crate::query::client::player_command_revision(&self.world);
                        let hash = super::player_actions::action_hash(&action);
                        let request = crate::player::ActionRequest {
                            command_id: format!("gui-air-batches-{revision}-{hash:016x}"),
                            player_revision: revision,
                            action,
                        };
                        let (_, reply) = self.sim.player_action(self.player, request);
                        self.air_batches_reply = Some(reply);
                    }
                    Ok(None) => {}
                    Err(error) => self.notice = Some((self.ui.loc.text(&error), Instant::now())),
                }
            }
            self.overlay_dirty = true;
            return true;
        }
        if button == "air_batches_open" {
            self.sim.paused.store(true, Ordering::Relaxed);
            if let Some(wing) = self.selected_air_wing {
                match air_batches_ui::AirBatchesUi::open(&crate::query::client::AirBatchQueries::new(
                    &crate::query::RULES,
                    &self.world,
                    self.player,
                    wing,
                )) {
                    Ok(state) => self.air_batches = Some(state),
                    Err(error) => self.notice = Some((error, Instant::now())),
                }
            }
            self.overlay_dirty = true;
            return true;
        }
        if let Some(state) = self.parent_fleet_editor.as_mut() {
            if button == "parent_fleet_close" && !state.pending {
                self.parent_fleet_editor = None;
                if let Some(w) = &self.window {
                    w.set_ime_allowed(false);
                }
            } else {
                let panel = crate::query::naval_organization::panel(&crate::query::RULES, &self.world, self.player);
                match parent_fleet_editor_ui::click(state, &panel, button) {
                    Ok(Some(action)) => {
                        let revision = crate::query::client::player_command_revision(&self.world);
                        let hash = super::player_actions::action_hash(&action);
                        let request = crate::player::ActionRequest {
                            command_id: format!("gui-parent-fleet-{revision}-{hash:016x}"),
                            player_revision: revision,
                            action,
                        };
                        let (_, reply) = self.sim.player_action(self.player, request);
                        self.parent_fleet_editor_reply = Some(reply);
                        state.pending = true;
                    }
                    Ok(None) => {}
                    Err(error) => state.error = Some(error),
                }
            }
            self.overlay_dirty = true;
            return true;
        }
        if button == "parent_fleet_open" {
            self.sim.paused.store(true, Ordering::Relaxed);
            self.parent_fleet_editor = Some(Default::default());
            if let Some(w) = &self.window {
                w.set_ime_allowed(true);
            }
            self.overlay_dirty = true;
            return true;
        }
        if let Some(state) = self.fleet_editor.as_mut() {
            if button == "fleet_editor_close" && !state.pending {
                self.fleet_editor = None;
            } else {
                let yard = crate::query::presentation::naval_yard(&crate::query::RULES, &self.world, self.player);
                let fleets = crate::query::client::fleet_management_targets(&self.world, self.player);
                match fleet_editor_ui::click(state, &yard, &fleets, button) {
                    Ok(Some(action)) => {
                        let revision = crate::query::client::player_command_revision(&self.world);
                        let hash = super::player_actions::action_hash(&action);
                        let request = crate::player::ActionRequest {
                            command_id: format!("gui-fleet-{revision}-{hash:016x}"),
                            player_revision: revision,
                            action,
                        };
                        let (_, reply) = self.sim.player_action(self.player, request);
                        self.fleet_editor_reply = Some(reply);
                        state.pending = true;
                    }
                    Ok(None) => {}
                    Err(error) => state.error = Some(error),
                }
            }
            self.overlay_dirty = true;
            return true;
        }
        if button == "fleet_editor_open" {
            self.sim.paused.store(true, Ordering::Relaxed);
            self.fleet_editor = Some(Default::default());
            self.overlay_dirty = true;
            return true;
        }
        if self.sea_refuel_ui.is_some() {
            if button == "searf_close" {
                self.sea_refuel_ui = None;
                self.overlay_dirty = true;
                return true;
            }
            let busy = self.player_ui_actions.busy();
            let per_page = aoww_types::cast::f32_to_usize(((self.ui_viewport().logical.1 as f32 - 109.0) / 25.0).floor()).clamp(1, 12);
            let Some(state) = self.sea_refuel_ui.as_mut() else {
                return true;
            };
            let action = match crate::query::client::sea_refuel_panel(
                &crate::query::RULES,
                &self.world,
                self.player,
                state.fleet,
                state.port,
                state.fuel,
            ) {
                Ok(panel) => match state.click(&panel, button, busy, per_page) {
                    Ok(action) => action,
                    Err(error) => {
                        state.error = Some(error);
                        None
                    }
                },
                Err(error) => {
                    state.error = Some(error);
                    None
                }
            };
            if let Some(action) = action {
                self.queue_player_ui_action(action);
            }
            self.overlay_dirty = true;
            return true;
        }
        if button == "fleet_refuel_open" {
            if self.player_ui_actions.busy() {
                self.notice = Some(("等待目前玩家命令收據後再開補油列表".into(), Instant::now()));
                self.overlay_dirty = true;
                return true;
            }
            if let Some(fleet) = self.selected_fleet {
                match crate::query::client::sea_refuel_panel(&crate::query::RULES, &self.world, self.player, fleet, None, 0) {
                    Ok(panel) => {
                        self.sim.paused.store(true, Ordering::Relaxed);
                        self.sea_refuel_ui = Some(sea_refuel_ui::SeaRefuelUi::open(&panel));
                    }
                    Err(error) => self.notice = Some((error, Instant::now())),
                }
            }
            self.overlay_dirty = true;
            return true;
        }
        if button.starts_with("navpol_") {
            let panel = crate::query::naval_policy::panel(&crate::query::RULES, &self.world, self.player);
            if !self.player_ui_actions.busy() {
                match naval_policy_ui::click(&panel, button, &mut self.nav_scuttle_confirm) {
                    Ok(Some(request)) => {
                        self.queue_player_ui_action(request.action);
                        self.nav_scuttle_confirm = None;
                    }
                    Ok(None) => {}
                    Err(error) => self.notice = Some((error, Instant::now())),
                }
            }
            self.overlay_dirty = true;
            return true;
        }
        if let Some(state) = self.name_edit.as_ref() {
            if button == "name_edit_cancel" && !state.pending {
                self.name_edit = None;
            } else if button == "name_edit_confirm" {
                self.submit_name_edit();
            }
            self.overlay_dirty = true;
            return true;
        }
        let target = button
            .strip_prefix("army_rename_")
            .and_then(|id| id.parse().ok())
            .map(name_edit_ui::Target::Army)
            .or_else(|| button.strip_prefix("group_rename_").and_then(|id| id.parse().ok()).map(name_edit_ui::Target::Group));
        if let Some(target) = target {
            let panel = crate::query::army_panel(&crate::query::RULES, &self.world, self.player);
            let name = match target {
                name_edit_ui::Target::Army(id) => panel.armies.iter().find(|a| a.id == id).map(|a| a.name.clone()),
                name_edit_ui::Target::Group(id) => panel.groups.iter().find(|g| g.id == id).map(|g| g.name.clone()),
            };
            if let Some(name) = name {
                self.sim.paused.store(true, Ordering::Relaxed);
                self.name_edit = Some(name_edit_ui::NameEditUi::new(target, name));
            }
            self.overlay_dirty = true;
            return true;
        }
        if let Some(state) = self.game_rules_ui.as_mut() {
            if button == "rules_close" {
                self.game_rules_ui = None;
            } else {
                let rows = crate::query::client::game_rule_options(&self.world);
                if let Some(action) = game_rules_ui::click(state, &rows, button) {
                    self.queue_player_ui_action(action);
                }
            }
            self.overlay_dirty = true;
            return true;
        }
        if button == "rules_open" {
            self.sim.paused.store(true, Ordering::Relaxed);
            self.game_rules_ui = Some(Default::default());
            self.overlay_dirty = true;
            return true;
        }
        if let Some(state) = self.licenses_ui.as_mut() {
            if button == "licenses_close" && state.pending.is_none() {
                self.licenses_ui = None;
                self.licenses_cache = None;
            } else {
                let panel =
                    crate::query::production_licenses::panel(&crate::query::RULES, &self.world, self.player, state.selected.as_deref());
                match licenses_ui::click(state, &panel, button) {
                    Ok(Some(request)) => {
                        let (_, reply) = self.sim.player_action(self.player, request);
                        state.pending = Some(reply);
                    }
                    Ok(None) => {}
                    Err(error) => state.feedback = error,
                }
            }
            self.overlay_dirty = true;
            return true;
        }
        if let Some(state) = self.market_ui.as_mut() {
            if button == "market_close" && !state.pending {
                self.market_ui = None;
            } else {
                let panel = crate::query::market_ui::panel(&crate::query::RULES, &self.world, self.player, state.amount, state.factories);
                match market_ui::click(state, &panel, button) {
                    Ok(Some(request)) => {
                        let (_, reply) = self.sim.player_action(self.player, request);
                        self.market_reply = Some(reply);
                        state.pending = true;
                    }
                    Ok(None) => {}
                    Err(error) => self.notice = Some((error, Instant::now())),
                }
            }
            self.overlay_dirty = true;
            return true;
        }
        if button == "licenses_open" || button == "market_open" {
            self.sim.paused.store(true, Ordering::Relaxed);
            if button == "licenses_open" {
                self.licenses_ui = Some(Default::default());
                self.licenses_cache = None;
            } else {
                self.market_ui = Some(Default::default());
            }
            self.overlay_dirty = true;
            return true;
        }
        if let Some(dialog) = self.save_dialog.as_mut() {
            // Modal: only the dialog's own controls take clicks.
            let outcome = dialog.click(button);
            self.apply_save_outcome(outcome);
            self.overlay_dirty = true;
            return true;
        }
        false
    }

    pub(super) fn click_peace_conference(&mut self, button: &str) -> bool {
        let Some(conference) = crate::query::presentation::peace_panel(&crate::query::RULES, &self.world, self.player) else {
            return false;
        };
        let defeated = conference.defeated;
        let command = if button == format!("peace_done_{defeated}") {
            Some(crate::sim::Command::Peace(crate::sim::PeaceCommand::PeaceDone { owner: CountryId(self.player), defeated }))
        } else if button == format!("peace_submit_{defeated}") || button == format!("peace_skip_{defeated}") {
            if button == format!("peace_skip_{defeated}") && conference.states.iter().any(|s| s.can_withdraw) {
                self.notice = Some((
                    (if self.ui.loc.language.contains("chinese") {
                        "請先撤回排隊的要求，再跳過本輪"
                    } else {
                        "Withdraw queued demands before skipping"
                    })
                    .into(),
                    Instant::now(),
                ));
                return true;
            }
            Some(crate::sim::Command::Peace(crate::sim::PeaceCommand::PeaceSubmit { owner: CountryId(self.player), defeated }))
        } else if let Some(state) = button.strip_prefix(&format!("peace_withdraw_{defeated}_")).and_then(|s| s.parse::<u32>().ok()) {
            Some(crate::sim::Command::Peace(crate::sim::PeaceCommand::PeaceWithdraw { owner: CountryId(self.player), defeated, state }))
        } else if let Some(parts) = button.strip_prefix(&format!("peace_demand_{defeated}_")) {
            let parts: Vec<_> = parts.split('_').collect();
            if let [state, recipient, action] = parts.as_slice() {
                state.parse::<u32>().ok().zip(recipient.parse::<u16>().ok()).and_then(|(state, recipient)| {
                    let action = match *action {
                        "0" => crate::sim::PeaceAction::Take,
                        "1" => crate::sim::PeaceAction::Puppet,
                        "2" => crate::sim::PeaceAction::Liberate,
                        _ => return None,
                    };
                    Some(crate::sim::Command::Peace(crate::sim::PeaceCommand::PeaceDemand {
                        owner: CountryId(self.player),
                        defeated,
                        state,
                        recipient,
                        action,
                    }))
                })
            } else {
                None
            }
        } else {
            None
        };
        if let Some(command) = command {
            match crate::query::client::peace_validate_command(&crate::query::RULES, &self.world, &command) {
                Ok(()) => {
                    self.sim.command(command);
                    self.notice = Some((
                        (if self.ui.loc.language.contains("chinese") {
                            "和平命令已排隊，會議狀態將在處理後更新"
                        } else {
                            "Peace order queued; conference reflects the published result"
                        })
                        .into(),
                        Instant::now(),
                    ));
                }
                Err(reason) => {
                    self.notice = Some((peace_ui::reason_label(&reason, self.ui.loc.language.contains("chinese")).into(), Instant::now()))
                }
            }
        }
        self.overlay_dirty = true;
        true
    }
}
