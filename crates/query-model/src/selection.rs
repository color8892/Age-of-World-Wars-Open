use crate::view::{Snapshot, app::BattlePlanLineView};
use aoww_world::{NONE, World};
use std::collections::HashMap;

pub fn simulation_day(w: &World) -> u32 {
    w.day
}

/// Candidate display name, present only while that candidate remains in the pool.
pub fn operative_candidate_name(w: &World, owner: u16, id: u64) -> Option<String> {
    w.intel
        .recruitment
        .pool()
        .list_candidates(owner)
        .iter()
        .find(|candidate| candidate.id.0 == id)
        .map(|candidate| candidate.spec.name.as_ref().cloned().unwrap_or_else(|| "Operative".into()))
}

/// Construction preview states retain their catalog order and capital-holder rule.
pub fn held_states(w: &World, owner: u16, limit: usize) -> Vec<u32> {
    (0..aoww_types::cast::to_u32(w.st.states.len())).filter(|&state| state_held_by(w, state as usize, owner)).take(limit).collect()
}

pub fn supply_hub_positions(w: &World, snap: &Snapshot, player: u16) -> Vec<(u32, (f32, f32))> {
    w.st.map
        .supply_nodes
        .iter()
        .filter_map(|&(_, province)| {
            (snap.controller.get(province as usize).copied() == Some(player))
                .then(|| w.st.map.node_pos.get(province as usize).copied().map(|pos| (province, pos)))
                .flatten()
        })
        .collect()
}

/// Operations follow the state capital's controller. Invalid map clicks are false.
pub fn state_held_by(w: &World, state: usize, country: u16) -> bool {
    country != NONE && state < w.st.states.len() && aoww_world::state_holder(w, state) == country
}

pub fn state_owned_and_held_by(w: &World, state: usize, country: u16) -> bool {
    state_held_by(w, state, country) && w.state_owner.get(state).copied() == Some(aoww_types::CountryId(country))
}

/// Packed controller and province-state indices for upload. Sea controller is NONE.
pub fn province_controllers(w: &World, snap: &Snapshot, province_states: &[u32]) -> Vec<u32> {
    (0..snap.controller.len())
        .map(|p| {
            let c = if w.st.is_land(p) { snap.controller.get(p).copied().unwrap_or(NONE) as u32 } else { NONE as u32 };
            let s = province_states.get(p).map_or(0xffff, |&s| s.min(0xffff));
            c | s << 16
        })
        .collect()
}

pub fn army_count(w: &World, player: u16) -> usize {
    w.army_command.armies.iter().filter(|a| a.owner == player).count()
}

pub fn army_group_count(w: &World, player: u16) -> usize {
    w.army_command.army_groups.iter().filter(|g| g.owner == player).count()
}

pub fn state_capital(w: &World, state: usize) -> Option<u32> {
    w.st.states.get(state).map(|s| s.capital)
}

pub fn focus_id(w: &World, country: u16, focus: u16) -> String {
    w.focus
        .tree
        .get(country as usize)
        .copied()
        .flatten()
        .and_then(|t| w.st.focus.trees.get(t))
        .and_then(|t| t.focuses.get(focus as usize))
        .map(|f| f.id.clone())
        .unwrap_or_default()
}

pub fn selected_plan_ids(w: &World, owner: u16, divisions: &[u32]) -> Vec<u32> {
    w.army_command
        .battle_plans
        .iter()
        .filter(|p| p.owner == owner && p.divisions.iter().any(|id| divisions.contains(id)))
        .map(|p| p.id)
        .collect()
}

pub fn directive_power_available(w: &World, owner: u16) -> bool {
    w.experience.command_power.get(owner as usize).copied().unwrap_or(0) >= w.st.defines.directive_cost_pp
}

/// Exactly one assigned army among the selected own divisions; NONE invalidates it.
pub fn selected_army_exercise(w: &World, owner: u16, divisions: &[u32]) -> Option<(u32, bool)> {
    let mut armies: Vec<u16> = w.divisions.iter().filter(|d| d.owner == owner && divisions.contains(&d.id)).map(|d| d.army).collect();
    armies.sort_unstable();
    armies.dedup();
    match armies.as_slice() {
        [army] if *army != NONE => {
            let id = *army as u32;
            Some((id, w.army_command.armies.iter().find(|a| a.id == id).is_some_and(|a| a.exercising)))
        }
        _ => None,
    }
}

/// A land border click resolves to the same opponent from either side.
pub fn plan_target(w: &World, player: u16, province: u32) -> Option<(u16, u32)> {
    let p = province as usize;
    if p == 0 || !w.st.is_land(p) {
        return None;
    }
    let owner = *w.controller.get(p)?;
    if owner != player
        && owner != NONE
        && w.st
            .map
            .neighbors(p)
            .iter()
            .any(|&q| w.controller.get(q as usize).copied() == Some(aoww_types::CountryId(player)) && w.st.is_land(q as usize))
    {
        return Some((owner.raw(), province));
    }
    if owner == player {
        let mut enemies: Vec<u16> =
            w.st.map
                .neighbors(p)
                .iter()
                .filter_map(|&q| {
                    let c = w.controller.get(q as usize).copied()?;
                    (c != player && c != NONE && w.st.is_land(q as usize)).then_some(c.raw())
                })
                .collect();
        enemies.sort_unstable();
        return enemies.first().copied().map(|c| (c, province));
    }
    None
}

/// None means the army no longer exists; Some(empty) is an empty member selection.
pub fn army_removal(w: &World, player: u16, army_id: u32, selected: &[u32]) -> Option<Vec<u32>> {
    let army = w.army_command.armies.iter().find(|a| a.owner == player && a.id == army_id)?;
    Some(selected.iter().copied().filter(|id| army.divisions.contains(id)).collect())
}

pub fn commander_candidate(w: &World, player: u16, character: u32, marshal_only: bool) -> bool {
    w.people.character_data.characters.get(character as usize).is_some_and(|c| {
        c.leader.as_ref().is_some_and(|l| !marshal_only || l.is_field_marshal())
            && w.people.characters.get(player as usize).is_some_and(|r| r.contains(&c.id))
    })
}

pub fn marshal_candidate(w: &World, player: u16, character: u32) -> bool {
    commander_candidate(w, player, character, true)
}

/// None also covers an existing army without a plan, as the old click handler did.
pub fn army_plan_executing(w: &World, player: u16, army_id: u32) -> Option<bool> {
    w.army_command.armies.iter().find(|a| a.id == army_id && a.owner == player)?.plan.map(|p| p.executing)
}

pub fn army_exercising(w: &World, player: u16, army_id: u32) -> Option<bool> {
    w.army_command.armies.iter().find(|a| a.id == army_id && a.owner == player).map(|a| a.exercising)
}

/// Infer an opponent for legacy saved borders with the original tie-break by tag id.
pub fn plan_border_enemy(w: &World, player: u16, path: &[u32]) -> Option<u16> {
    let mut count = HashMap::<u16, usize>::new();
    for &p in path {
        for &q in w.st.map.neighbors(p as usize) {
            if let Some(&c) = w.controller.get(q as usize)
                && c != player
                && c != NONE
                && w.st.is_land(q as usize)
            {
                *count.entry(c.raw()).or_default() += 1;
            }
        }
    }
    let enemy = count.into_iter().max_by_key(|&(c, n)| (n, std::cmp::Reverse(c)))?.0;
    path.iter()
        .all(|&p| {
            w.st.map
                .neighbors(p as usize)
                .iter()
                .any(|&q| w.controller.get(q as usize).is_some_and(|c| *c == enemy) && w.st.is_land(q as usize))
        })
        .then_some(enemy)
}

/// Border province pairs; pixel geometry and projection stay in the app.
pub fn plan_border_pairs(w: &World, path: &[u32], enemy: u16) -> Vec<(u32, u32)> {
    let unique: std::collections::BTreeSet<u32> = path.iter().copied().collect();
    let mut out = Vec::new();
    for p in unique {
        for &q in w.st.map.neighbors(p as usize) {
            if w.controller.get(q as usize).is_some_and(|c| *c == enemy) && w.st.is_land(q as usize) {
                out.push((p, q));
            }
        }
    }
    out
}

pub fn battle_plan_lines(w: &World, player: u16) -> Vec<BattlePlanLineView> {
    w.army_command
        .battle_plans
        .iter()
        .filter(|p| p.owner == player)
        .map(|p| BattlePlanLineView {
            id: p.id,
            kind: p.kind,
            active: p.active,
            path: p.path.clone(),
            border_enemy: (!p.kind.is_advance()).then(|| plan_border_enemy(w, player, &p.path)).flatten(),
        })
        .collect()
}
