//! Top-level named-control dispatch and name edit submission.
use super::*;

impl App {
    pub(super) fn submit_name_edit(&mut self) {
        let Some(state) = self.name_edit.as_mut() else {
            return;
        };
        match state.action() {
            Ok(action) => {
                let revision = crate::query::client::player_command_revision(&self.world);
                let hash = super::player_actions::action_hash(&action);
                let request = crate::player::ActionRequest {
                    command_id: format!("gui-rename-{revision}-{hash:016x}"),
                    player_revision: revision,
                    action,
                };
                let (_, reply) = self.sim.player_action(self.player, request);
                self.name_edit_reply = Some(reply);
                state.pending = true;
            }
            Err(error) => state.error = Some(error),
        }
        self.overlay_dirty = true;
    }
    pub(super) fn click(&mut self, button: &str) {
        if self.click_modal_overlays(button) {
            return;
        }
        if self.settings.is_some() {
            self.click_menu(button);
            return;
        }
        if self.click_audio(button) {
            return;
        }
        if self.help {
            if button == "close_button" || button == "close" {
                self.help = false;
                self.overlay_dirty = true;
            }
            return;
        }
        if self.army_abilities.open {
            self.click_army_abilities(button);
            return;
        }
        if self.raids.open {
            self.click_raids(button);
            return;
        }
        if matches!(button, "mapmode_button_12" | "mapmode_button_12_s") {
            self.raids.open = true;
            self.raids.dirty = true;
            self.invasion.open = false;
            self.paradrop.open = false;
            self.mapmode_menu = false;
            self.context_menu = None;
            self.overlay_dirty = true;
            return;
        }
        if button == "invasion_open" || self.invasion.open {
            self.click_invasion(button);
            return;
        }
        if button == "paradrop_open" || self.paradrop.open {
            self.click_paradrop(button);
            return;
        }
        if self.click_peace_conference(button) || self.click_hud_and_events(button) {
            return;
        }
        if self.click_army_abilities(button)
            || self.click_command_bar(button)
            || self.click_menu(button)
            || self.click_armies(button)
            || self.click_designer(button)
            || self.click_unit_orders(button)
            || self.click_production(button, false)
            || self.click_research(button, false)
            || self.click_politics(button)
            || self.click_occupation(button)
            || self.click_deployment(button)
            || self.click_construction(button)
            || self.click_diplomacy(button)
            || self.click_decision(button)
            || self.click_trade(button)
            || self.click_officer(button)
            || self.click_intelligence(button)
            || self.click_faction(button)
            || self.click_war(button)
            || self.click_doctrine(button)
            || self.click_tension(button)
        {
            return;
        }
        self.click_general_controls(button);
    }
}
