//! Player army, group, commander-candidate and live battle-tactic queries.

use crate::view::army::{
    ArmyEnemyView, ArmyGroupView, ArmyPanelView, ArmyPlanView, ArmyView, BattlePhaseView, BattleTacticView, CommanderAssignment,
    CommanderSkills, CommanderView,
};
use aoww_tactics::land_tactics_runtime::PhaseName;
use aoww_world::{NONE, World, types::PlanKind};

pub struct Rules {
    pub leader_sickness_info: fn(&World, u32) -> Option<aoww_types::LeaderHealthView>,
    pub army_division_capacity: fn(&World, Option<u32>) -> Option<usize>,
    pub army_group_capacity: fn(&World) -> Option<usize>,
}

/// Copy the player's army-panel semantics in the simulation's existing order.
/// Localisation, missing-value labels and picker pagination belong to consumers.
pub fn assemble(w: &World, player: u16, rules: &Rules) -> ArmyPanelView {
    let characters = &w.people.character_data.characters;
    let armies = w
        .army_command
        .armies
        .iter()
        .filter(|a| a.owner == player)
        .map(|a| ArmyView {
            commander_health: a.general.and_then(|ch| (rules.leader_sickness_info)(w, ch)),
            id: a.id,
            name: a.name.clone(),
            general_name_key: a.general.and_then(|g| characters.get(g as usize)).map(|c| c.name.clone()),
            divisions: a.divisions.len(),
            division_capacity: (rules.army_division_capacity)(w, a.general),
            plan: a.plan.map(|p| match p.kind {
                PlanKind::Front => ArmyPlanView::Front {
                    enemy: (p.enemy != NONE).then(|| ArmyEnemyView { id: p.enemy, name_key: w.st.tags.get(p.enemy as usize).cloned() }),
                },
                PlanKind::Move => ArmyPlanView::Move,
            }),
            executing: a.plan.is_some_and(|p| p.executing),
            exercising: a.exercising,
            group_name: w.army_command.army_groups.iter().find(|g| g.owner == player && g.armies.contains(&a.id)).map(|g| g.name.clone()),
        })
        .collect();
    let groups = w
        .army_command
        .army_groups
        .iter()
        .filter(|g| g.owner == player)
        .map(|g| ArmyGroupView {
            commander_health: g.marshal.and_then(|ch| (rules.leader_sickness_info)(w, ch)),
            id: g.id,
            name: g.name.clone(),
            marshal_name_key: g.marshal.and_then(|m| characters.get(m as usize)).map(|c| c.name.clone()),
            armies: g.armies.len(),
            army_capacity: (rules.army_group_capacity)(w),
        })
        .collect();
    let recruited = w.people.characters.get(player as usize);
    let commanders = characters
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            let leader = c.leader.as_ref()?;
            if !recruited.is_some_and(|r| r.contains(&c.id))
                || !aoww_world::inspection::army_leader_available(w, aoww_types::CountryId(player), aoww_types::cast::to_u32(i))
            {
                return None;
            }
            let id = aoww_types::cast::to_u32(i);
            let assignment = w
                .army_command
                .armies
                .iter()
                .find(|a| a.owner == player && a.general == Some(id))
                .map(|a| CommanderAssignment::Army(a.name.clone()))
                .or_else(|| {
                    w.army_command
                        .army_groups
                        .iter()
                        .find(|g| g.owner == player && g.marshal == Some(id))
                        .map(|g| CommanderAssignment::Group(g.name.clone()))
                });
            Some(CommanderView {
                health: (rules.leader_sickness_info)(w, id),
                id,
                name_key: c.name.clone(),
                field_marshal: leader.is_field_marshal(),
                // Preserve the panel's base-file skills, without changing its
                // display to include simulation-earned leader progress.
                skills: CommanderSkills {
                    attack: leader.attack_skill,
                    defense: leader.defense_skill,
                    planning: leader.planning_skill,
                    logistics: leader.logistics_skill,
                },
                assignment,
            })
        })
        .collect();
    let tactics = w
        .combat
        .tactics
        .land_tactics
        .iter()
        .enumerate()
        .filter_map(|(province, state)| {
            let state = state.as_ref()?;
            if state.attacker_country != player && state.defender_country != player {
                return None;
            }
            Some(BattleTacticView {
                province,
                attacker_tactic_key: state.attacker_tactic.clone(),
                defender_tactic_key: state.defender_tactic.clone(),
                phase: match &state.phase {
                    PhaseName::Standard => BattlePhaseView::Standard,
                    PhaseName::Named(id) => BattlePhaseView::Named(id.clone()),
                },
            })
        })
        .collect();
    ArmyPanelView { armies, groups, commanders, tactics }
}
