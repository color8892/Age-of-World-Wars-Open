//! Own-country repair-policy controls; authoritative command validation stays in core.
use crate::view::economy_ui::*;
use aoww_types::CountryId;
use aoww_world::World;

pub struct Rules {
    pub aggression_error: fn(&World, CountryId, u32, u8) -> Option<String>,
    pub fleet_combat_readiness: fn(&World, u32) -> Result<(), String>,
}

pub fn assemble(w: &World, owner: u16, rules: &Rules) -> NavalPolicyPanel {
    let mut panel = NavalPolicyPanel { owner, revision: w.session.player_command_journal.revision, ..Default::default() };
    if w.alive.get(owner as usize) != Some(&true) {
        return panel;
    }
    panel.ports = w
        .controller
        .iter()
        .enumerate()
        .filter(|&(p, &ctrl)| ctrl == owner && aoww_world::built_naval_base_level(w, aoww_types::cast::to_u32(p)) > 0)
        .map(|(p, _)| {
            let p_u32 = aoww_types::cast::to_u32(p);
            let policy = w.naval.port_repair_policies.get(&p_u32).filter(|p| p.owner == owner);
            NavalPortPolicyView { port: p_u32, priority: policy.map_or(1, |p| p.priority), enabled: policy.is_none_or(|p| p.enabled) }
        })
        .collect();
    panel.fleets = w
        .naval
        .fleet_registry
        .fleets
        .iter()
        .filter(|f| f.owner == owner && w.naval.fleets.contains_key(&f.id))
        .map(|f| {
            let policy = w.naval.fleet_repair_policies.get(&f.id).filter(|p| p.owner == owner);
            NavalFleetPolicyView {
                fleet: f.id,
                priority: policy.map_or(0, |p| p.priority),
                split: policy.is_some_and(|p| p.split),
                aggression: aoww_sim_naval_air::naval_engagement_policy::fleet_aggression(w, f.id).unwrap_or(2),
                aggression_error: (rules.aggression_error)(w, CountryId(owner), f.id, 2),
                readiness_error: (rules.fleet_combat_readiness)(w, f.id).err(),
            }
        })
        .collect();
    panel.scuttle_refits = w
        .naval
        .work
        .iter()
        .filter(|q| q.owner == owner && q.status != "completed")
        .filter(|q| {
            q.ship
                .and_then(|ship| w.naval.runtime.ship(aoww_navy::naval_ship_runtime::ShipId(ship)))
                .is_some_and(|ship| ship.owner == owner && ship.status != aoww_navy::naval_ship_runtime::ShipStatus::Sunk)
        })
        .map(|q| (q.id, q.name.clone()))
        .collect();
    panel
}
