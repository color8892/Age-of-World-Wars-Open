//! Repair priority/split controls and explicit refit-scuttle confirmation rows.
use crate::assets::loc::Loc;
use crate::player::{Action, ActionRequest};
use crate::view::economy_ui::NavalPolicyPanel;

pub fn port_rows(panel: &NavalPolicyPanel, port: Option<u32>, loc: &Loc) -> Vec<(String, String)> {
    let Some(port) = port else {
        return Vec::new();
    };
    let Some(p) = panel.ports.iter().find(|p| p.port == port) else {
        return vec![(String::new(), loc.text("ENGINE_NAVPOL_OWN_PORT"))];
    };
    let mut rows = Vec::new();
    for (priority, key) in ["ENGINE_NAVPOL_LOW", "ENGINE_NAVPOL_MEDIUM", "ENGINE_NAVPOL_HIGH"].into_iter().enumerate() {
        rows.push((
            format!("navpol_port_{}_{}", port, priority),
            format!("{}{}", if p.priority == aoww_types::cast::to_u8(priority) { "● " } else { "" }, loc.text(key)),
        ));
    }
    rows.push((
        format!("navpol_port_toggle_{port}"),
        loc.text(if p.enabled { "ENGINE_NAVPOL_PORT_DISABLE" } else { "ENGINE_NAVPOL_PORT_ENABLE" }),
    ));
    rows
}

pub fn fleet_rows(panel: &NavalPolicyPanel, fleet: u32, loc: &Loc) -> Vec<(String, String)> {
    let Some(p) = panel.fleets.iter().find(|p| p.fleet == fleet) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    for (priority, key) in
        ["ENGINE_NAVPOL_NEVER", "ENGINE_NAVPOL_LOW", "ENGINE_NAVPOL_MEDIUM", "ENGINE_NAVPOL_HIGH"].into_iter().enumerate()
    {
        rows.push((
            format!("navpol_fleet_{}_{}", fleet, priority),
            format!("{}{}", if p.priority == aoww_types::cast::to_u8(priority) { "● " } else { "" }, loc.text(key)),
        ));
    }
    rows.push((
        format!("navpol_fleet_split_{fleet}"),
        loc.text(if p.split { "ENGINE_NAVPOL_WHOLE_FLEET" } else { "ENGINE_NAVPOL_SPLIT_FLEET" }),
    ));
    if let Some(reason) = &p.aggression_error {
        rows.push((String::new(), reason.clone()));
    } else {
        for (level, key) in [
            "ENGINE_NAVPOL_ENGAGE_NEVER",
            "ENGINE_NAVPOL_ENGAGE_LOW",
            "ENGINE_NAVPOL_ENGAGE_MEDIUM",
            "ENGINE_NAVPOL_ENGAGE_HIGH",
            "ENGINE_NAVPOL_ENGAGE_ALWAYS",
        ]
        .into_iter()
        .enumerate()
        {
            rows.push((
                format!("navpol_aggression_{fleet}_{level}"),
                format!("{}{}", if p.aggression == aoww_types::cast::to_u8(level) { "● " } else { "" }, loc.text(key)),
            ));
        }
    }
    if let Some(reason) = &p.readiness_error {
        rows.push((String::new(), reason.clone()));
    }
    rows
}

pub fn scuttle_rows(panel: &NavalPolicyPanel, id: u64, confirmation: Option<u64>, loc: &Loc) -> Vec<(String, String)> {
    let Some((_, name)) = panel.scuttle_refits.iter().find(|(order, _)| *order == id) else {
        return Vec::new();
    };
    if confirmation == Some(id) {
        vec![
            (String::new(), loc.template("ENGINE_NAVPOL_SCUTTLE_WARNING", &[("NAME", name)])),
            (format!("navpol_scuttle_confirm_{id}"), loc.text("ENGINE_NAVPOL_SCUTTLE_CONFIRM")),
            ("navpol_scuttle_cancel".into(), loc.text("ENGINE_NAVPOL_SCUTTLE_CANCEL")),
        ]
    } else {
        vec![(format!("navpol_scuttle_{id}"), loc.template("ENGINE_NAVPOL_SCUTTLE", &[("NAME", name)]))]
    }
}

pub fn click(panel: &NavalPolicyPanel, id: &str, confirmation: &mut Option<u64>) -> Result<Option<ActionRequest>, String> {
    if id == "navpol_scuttle_cancel" {
        *confirmation = None;
        return Ok(None);
    }
    if let Some(token) = id.strip_prefix("navpol_scuttle_confirm_") {
        let order = token.parse::<u64>().map_err(|_| "ENGINE_NAVPOL_UNAVAILABLE")?;
        if *confirmation != Some(order) || !panel.scuttle_refits.iter().any(|(id, _)| *id == order) {
            return Err("ENGINE_NAVPOL_UNAVAILABLE".into());
        }
        return Ok(Some(request(panel, Action::NavyRefitScuttle { id: order })));
    }
    if let Some(token) = id.strip_prefix("navpol_scuttle_") {
        let order = token.parse::<u64>().map_err(|_| "ENGINE_NAVPOL_UNAVAILABLE")?;
        if !panel.scuttle_refits.iter().any(|(id, _)| *id == order) {
            return Err("ENGINE_NAVPOL_UNAVAILABLE".into());
        }
        *confirmation = Some(order);
        return Ok(None);
    }
    let action = if let Some(token) = id.strip_prefix("navpol_aggression_") {
        let (fleet, level) = token.split_once('_').ok_or("ENGINE_NAVPOL_UNAVAILABLE")?;
        let fleet_id = fleet.parse::<u32>().map_err(|_| "ENGINE_NAVPOL_UNAVAILABLE")?;
        let level = level.parse::<u8>().map_err(|_| "ENGINE_NAVPOL_UNAVAILABLE")?;
        let p = panel.fleets.iter().find(|p| p.fleet == fleet_id).ok_or("ENGINE_NAVPOL_UNAVAILABLE")?;
        if level > 4 || p.aggression_error.is_some() {
            return Err(p.aggression_error.clone().unwrap_or_else(|| "ENGINE_NAVPOL_UNAVAILABLE".into()));
        }
        Action::FleetAggression { fleet_id, level }
    } else if let Some(token) = id.strip_prefix("navpol_port_toggle_") {
        let port = token.parse::<u32>().map_err(|_| "ENGINE_NAVPOL_UNAVAILABLE")?;
        let p = panel.ports.iter().find(|p| p.port == port).ok_or("ENGINE_NAVPOL_UNAVAILABLE")?;
        Action::NavyPortRepair { port, priority: p.priority, enabled: !p.enabled }
    } else if let Some(token) = id.strip_prefix("navpol_port_") {
        let (port, priority) = token.split_once('_').ok_or("ENGINE_NAVPOL_UNAVAILABLE")?;
        let port = port.parse::<u32>().map_err(|_| "ENGINE_NAVPOL_UNAVAILABLE")?;
        let priority = priority.parse::<u8>().map_err(|_| "ENGINE_NAVPOL_UNAVAILABLE")?;
        let p = panel.ports.iter().find(|p| p.port == port).ok_or("ENGINE_NAVPOL_UNAVAILABLE")?;
        if priority > 2 {
            return Err("ENGINE_NAVPOL_UNAVAILABLE".into());
        }
        Action::NavyPortRepair { port, priority, enabled: p.enabled }
    } else if let Some(token) = id.strip_prefix("navpol_fleet_split_") {
        let fleet_id = token.parse::<u32>().map_err(|_| "ENGINE_NAVPOL_UNAVAILABLE")?;
        let p = panel.fleets.iter().find(|p| p.fleet == fleet_id).ok_or("ENGINE_NAVPOL_UNAVAILABLE")?;
        Action::FleetRepairPolicy { fleet_id, priority: p.priority, split: !p.split }
    } else if let Some(token) = id.strip_prefix("navpol_fleet_") {
        let (fleet, priority) = token.split_once('_').ok_or("ENGINE_NAVPOL_UNAVAILABLE")?;
        let fleet_id = fleet.parse::<u32>().map_err(|_| "ENGINE_NAVPOL_UNAVAILABLE")?;
        let priority = priority.parse::<u8>().map_err(|_| "ENGINE_NAVPOL_UNAVAILABLE")?;
        let p = panel.fleets.iter().find(|p| p.fleet == fleet_id).ok_or("ENGINE_NAVPOL_UNAVAILABLE")?;
        if priority > 3 {
            return Err("ENGINE_NAVPOL_UNAVAILABLE".into());
        }
        Action::FleetRepairPolicy { fleet_id, priority, split: p.split }
    } else {
        return Ok(None);
    };
    Ok(Some(request(panel, action)))
}

fn request(panel: &NavalPolicyPanel, action: Action) -> ActionRequest {
    let hash = super::player_actions::action_hash(&action);
    ActionRequest {
        command_id: format!("gui-navpol-{}-{}-{hash:016x}", panel.owner, panel.revision),
        player_revision: panel.revision,
        action,
    }
}

#[cfg(test)]
#[path = "naval_policy_ui_unit_tests.rs"]
mod tests;
