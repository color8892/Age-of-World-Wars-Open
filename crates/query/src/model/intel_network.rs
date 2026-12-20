//! Network display, assignments and command validation using the simulation rules.
use crate::view::{
    Snapshot,
    government::{IntelligenceNetworkView, NetworkAnchorView, NetworkStateView, OperationTokenView, OperativeModifierView},
};
use aoww_commands::{Command, IntelligenceCommand, OperationsCommand};
use aoww_types::CountryId;
use aoww_world::{World, types::Agency};
pub fn agency_emblems(w: &World) -> Vec<String> {
    aoww_sim_intel::intelligence_coordination::agency_emblems(w)
}

pub fn is_coordinated_strike_operation(w: &World, operation: usize) -> bool {
    w.st.intel_data.operations.get(operation).is_some_and(|d| d.id == "operation_coordinated_strike")
}

pub fn idle_agency_slots(agency: &Agency) -> Vec<u8> {
    let mut slots: Vec<_> = agency
        .operatives
        .iter()
        .filter(|o| o.ready && o.captured.is_none() && !agency.operations.iter().any(|op| op.operatives.contains(&o.slot)))
        .map(|o| o.slot)
        .collect();
    slots.sort_unstable();
    slots
}

pub fn idle_ready_slots(w: &World, owner: u16) -> Vec<u8> {
    w.people
        .agency
        .get(owner as usize)
        .and_then(Option::as_ref)
        .map(idle_agency_slots)
        .unwrap_or_default()
        .into_iter()
        .filter(|&slot| !aoww_sim_intel::operative_missions::operative_mission_busy(w, CountryId(owner), slot))
        .collect()
}
/// Only the player's own agents, geographic nodes and target-bound tokens.
pub fn intelligence_network_view(w: &World, owner: u16, target: u16) -> Option<IntelligenceNetworkView> {
    if owner == target || w.alive.get(owner as usize) != Some(&true) || w.alive.get(target as usize) != Some(&true) {
        return None;
    }
    let agency = w.people.agency.get(owner as usize).and_then(Option::as_ref);
    let row = w.intel.network_state.networks.iter().find(|n| n.owner == owner && n.target == target);
    let mut anchors = Vec::new();
    for (s, state) in w.st.states.iter().enumerate() {
        let eligible = aoww_sim_intel::intel_networks::network_anchor_eligible(w, CountryId(owner), target, aoww_types::cast::to_u16(s));
        let local = row.and_then(|r| r.nodes.iter().find(|n| n.state as usize == s)).map_or(0.0, |n| n.strength_micro as f64 / 1_000_000.0);
        let slots = row
            .into_iter()
            .flat_map(|r| &r.agents)
            .filter(|a| {
                a.anchor as usize == s && aoww_sim_intel::intel_networks::network_operative_posted(w, CountryId(owner), target, a.slot)
            })
            .map(|a| a.slot)
            .collect::<Vec<_>>();
        if eligible || !slots.is_empty() || local > 0.0 {
            anchors.push(NetworkAnchorView {
                state: aoww_types::cast::to_u16(s),
                id: state.id,
                name: format!("STATE_{}", state.id),
                eligible,
                strength: local,
                slots,
            });
        }
    }
    anchors.sort_by_key(|a| a.id);
    let nodes = row
        .into_iter()
        .flat_map(|r| &r.nodes)
        .filter_map(|n| {
            let id = w.st.states.get(n.state as usize)?.id;
            Some(NetworkStateView {
                id,
                name: format!("STATE_{id}"),
                strength: n.strength_micro as f64 / 1_000_000.0,
                target_controlled: aoww_world::state_holder(w, n.state as usize) == target,
            })
        })
        .collect();
    let legacy_unlocated = agency.is_some_and(|a| {
        a.operations
            .iter()
            .filter(|op| op.def == u16::MAX && op.target == target)
            .flat_map(|op| &op.operatives)
            .any(|&slot| !aoww_sim_intel::intel_networks::network_operative_posted(w, CountryId(owner), target, slot))
            || row.is_none() && a.networks.iter().any(|&(t, v)| t == target && v > 0)
    });
    let tokens = w
        .intel
        .network_state
        .tokens
        .iter()
        .filter(|t| t.owner == owner && t.target == target)
        .filter_map(|t| {
            let def = w.st.intel_data.token_defs.get(&t.id)?;
            Some(OperationTokenView {
                id: t.id.clone(),
                name: def.name.clone(),
                category: def.category.map(|c| c.modifier_prefix().into()),
                intel_gain: def.intel_gain,
                targeted_modifiers: def.targeted_modifiers.clone(),
                targeted_modifier_error: aoww_sim_intel::intel_networks::operation_token_targeted_bonus(w, &t.id).err(),
            })
        })
        .collect();
    Some(IntelligenceNetworkView {
        quiet: aoww_sim_intel::intel_networks::intel_network_quiet(w, CountryId(owner), target),
        target,
        strength: aoww_sim_intel::intel_networks::network_operation_strength(w, CountryId(owner), target),
        coverage: aoww_sim_intel::intel_networks::intel_network_coverage(w, CountryId(owner), target),
        legacy_unlocated,
        legacy_tokens: agency.map(|a| a.tokens.clone()).unwrap_or_default(),
        anchors,
        nodes,
        tokens,
    })
}

pub fn intelligence_network_slots(w: &World, owner: u16, target: u16) -> Vec<u8> {
    let Some(a) = w.people.agency.get(owner as usize).and_then(Option::as_ref) else {
        return Vec::new();
    };
    let idle = idle_agency_slots(a)
        .into_iter()
        .filter(|&slot| !aoww_sim_intel::operative_missions::operative_mission_busy(w, CountryId(owner), slot))
        .collect::<Vec<_>>();
    if !idle.is_empty() {
        return idle;
    }
    // Rebind a legacy assignment or move an existing same-target network explicitly.
    a.operatives
        .iter()
        .filter(|o| {
            o.ready
                && o.captured.is_none()
                && a.operations.iter().any(|op| op.def == u16::MAX && op.target == target && op.operatives.contains(&o.slot))
                && !a.operations.iter().any(|op| op.operatives.contains(&o.slot) && (op.def != u16::MAX || op.target != target))
        })
        .filter(|o| !aoww_sim_intel::operative_missions::operative_mission_busy(w, CountryId(owner), o.slot))
        .map(|o| o.slot)
        .collect()
}
pub fn intelligence_quiet_network_command(w: &World, owner: u16, target: u16) -> Result<Command, aoww_sim_intel::IntelCommandError> {
    aoww_sim_intel::intel_networks::can_quiet_intel_network(w, CountryId(owner), target)?;
    Ok(Command::Operations(OperationsCommand::SetIntelNetworkQuiet {
        owner: CountryId(owner),
        target,
        quiet: !aoww_sim_intel::intel_networks::intel_network_quiet(w, CountryId(owner), target),
    }))
}
pub fn intelligence_network_command(w: &World, owner: u16, target: u16, state: u16) -> Result<Command, aoww_sim_intel::IntelCommandError> {
    let operatives = intelligence_network_slots(w, owner, target);
    aoww_sim_intel::intel_networks::can_assign_network_at(w, CountryId(owner), target, state, &operatives)?;
    Ok(Command::Intelligence(IntelligenceCommand::AssignOperativesAt { owner: CountryId(owner), target, state, operatives }))
}

pub fn intelligence_operation_assignment(w: &World, snap: &Snapshot, owner: u16, operation: usize) -> Vec<u8> {
    let mut slots = snap.agencies.get(owner as usize).and_then(Option::as_ref).map(idle_agency_slots).unwrap_or_default();
    slots.retain(|&slot| !aoww_sim_intel::operative_missions::operative_mission_busy(w, CountryId(owner), slot));
    if let Some(def) = w.st.intel_data.operations.get(operation) {
        slots.truncate(def.operatives as usize);
    }
    slots
}

pub fn operative_modifier_rows(w: &World, traits: &[String]) -> Vec<OperativeModifierView> {
    let mut ids = traits.to_vec();
    ids.sort();
    ids.dedup();
    ids.iter()
        .flat_map(|id| {
            w.st.intel_data.operative_traits.get(id).into_iter().flat_map(move |def| {
                def.modifiers.iter().map(move |(key, value)| OperativeModifierView {
                    trait_id: id.clone(),
                    key: key.clone(),
                    value: *value,
                    supported: aoww_intel::data::operative_modifier_supported(key) && !def.unsupported.contains(key),
                })
            })
        })
        .collect()
}

pub fn intelligence_target_last_page(w: &World, owner: u16) -> usize {
    w.alive.iter().enumerate().filter(|&(i, alive)| *alive && i != owner as usize).count().saturating_sub(1) / 17
}

pub fn operative_slot_upgrade(w: &World) -> Option<usize> {
    w.st.intel_data.upgrades.iter().position(|u| u.id == "upgrade_training_centers")
}

pub fn agency_absent(snap: &Snapshot, owner: u16) -> bool {
    snap.agencies.get(owner as usize).is_some_and(Option::is_none)
}

pub fn recruitment_days(w: &World) -> u16 {
    w.st.defines.operative_recruitment_days
}

pub fn snapshot_intelligence_target_allowed(snap: &Snapshot, owner: u16, target: u16) -> bool {
    owner != target && snap.country_alive.get(target as usize).copied().unwrap_or(false)
}
