//! Own-country land force queries and atomic preflight for existing army commands.
use super::{Action, Query};
use crate::sim::CountryId;
use crate::sim::{Army, Command, Division, NO_HOP, NONE, World};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub(super) fn army(w: &World, owner: u16, id: u32) -> Result<&Army, String> {
    w.army_command.armies.iter().find(|a| a.owner == owner && a.id == id).ok_or_else(|| "army not found in your country".into())
}

pub(super) fn selection<'a>(w: &'a World, owner: u16, ids: &[u32]) -> Result<Vec<&'a Division>, String> {
    if ids.is_empty() || ids.len() > 1000 || ids.iter().collect::<BTreeSet<_>>().len() != ids.len() {
        return Err("select 1..1000 distinct divisions".into());
    }
    ids.iter()
        .map(|id| {
            let d = w
                .divisions
                .iter()
                .find(|d| d.owner == owner && d.id == *id && d.strength > 0)
                .ok_or("division not found among your living forces")?;
            if crate::query::client::division_at_sea(w, *id) {
                return Err("division is at sea".into());
            }
            Ok(d)
        })
        .collect()
}

pub(super) fn name(value: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 128 || trimmed.chars().any(char::is_control) {
        return Err("army name requires 1..128 printable characters".into());
    }
    Ok(trimmed.into())
}

pub(super) fn plan(w: &World, owner: u16, action: &Action) -> Result<Command, String> {
    Ok(match action {
        Action::ArmyCreate { name: value, divisions } => {
            let name = name(value)?;
            // Division.army is u16 with NONE reserved, even though Army.id is u32.
            if w.army_command.next_army_id >= NONE as u32 || w.army_command.armies.iter().any(|a| a.id == w.army_command.next_army_id) {
                return Err("army id exhausted".into());
            }
            selection(w, owner, divisions)?;
            Command::Army(crate::sim::ArmyCommand::CreateArmyWithDivisions { owner: CountryId(owner), name, divisions: divisions.clone() })
        }
        Action::ArmyRename { army_id, name: value } => {
            army(w, owner, *army_id)?;
            Command::Army(crate::sim::ArmyCommand::RenameArmy { owner: CountryId(owner), army_id: *army_id, name: name(value)? })
        }
        Action::ArmyDelete { army_id } => {
            let a = army(w, owner, *army_id)?;
            if a.divisions.iter().any(|id| crate::query::client::division_at_sea(w, *id)) {
                return Err("army has divisions at sea".into());
            }
            Command::Army(crate::sim::ArmyCommand::DeleteArmy { owner: CountryId(owner), army_id: *army_id })
        }
        Action::ArmyAssign { army_id, divisions } => {
            let a = army(w, owner, *army_id)?;
            if *army_id >= NONE as u32 {
                return Err("army id cannot be assigned to divisions".into());
            }
            selection(w, owner, divisions)?;
            let added = divisions.iter().filter(|id| !a.divisions.contains(id)).count();
            if aoww_core::sim::world_army::army_division_capacity(w, a.general).is_some_and(|cap| a.divisions.len() + added > cap) {
                return Err("army commander division capacity exceeded".into());
            }
            Command::Army(crate::sim::ArmyCommand::AddToArmy { owner: CountryId(owner), army_id: *army_id, divisions: divisions.clone() })
        }
        Action::ArmyUnassign { divisions } => {
            let selected = selection(w, owner, divisions)?;
            if selected.iter().any(|d| d.army == NONE) {
                return Err("division is not assigned to an army".into());
            }
            Command::Army(crate::sim::ArmyCommand::RemoveFromArmy { owner: CountryId(owner), divisions: divisions.clone() })
        }
        Action::ArmyGeneral { army_id, general } => {
            let a = army(w, owner, *army_id)?;
            if let Some(g) = general {
                let eligible =
                    w.people.character_data.characters.get(*g as usize).is_some_and(|c| {
                        c.leader.is_some() && w.people.characters.get(usize::from(owner)).is_some_and(|r| r.contains(&c.id))
                    });
                if !eligible {
                    return Err("commander not found in your roster".into());
                }
                if aoww_core::sim::world_army::army_division_capacity(w, Some(*g)).is_some_and(|cap| a.divisions.len() > cap) {
                    return Err("army commander division capacity exceeded".into());
                }
            }
            Command::Army(crate::sim::ArmyCommand::SetArmyGeneral { owner: CountryId(owner), army_id: *army_id, general: *general })
        }
        Action::ArmyExercise { army_id, exercising } => {
            let a = army(w, owner, *army_id)?;
            if *exercising {
                selection(w, owner, &a.divisions)?;
            }
            Command::Army(crate::sim::ArmyCommand::SetArmyExercise { owner: CountryId(owner), army_id: *army_id, exercising: *exercising })
        }
        Action::DivisionsMove { divisions, target } => {
            let selected = selection(w, owner, divisions)?;
            // Use the same land/political passage rules as plan_orders. Validate every
            // origin before detaching any division from its existing battle plan.
            let origins: Vec<_> = selected.iter().map(|d| d.loc).collect();
            crate::query::client::validate_division_move(w, owner, &origins, *target)?;
            Command::Army(crate::sim::ArmyCommand::Move { owner: CountryId(owner), divisions: divisions.clone(), target: *target })
        }
        Action::DivisionsFront { divisions, enemy } => {
            selection(w, owner, divisions)?;
            let enemy = super::diplomacy::target(w, owner, enemy)?;
            if !w.wars.at_war(owner, enemy) {
                return Err("front requires an active enemy".into());
            }
            Command::Army(crate::sim::ArmyCommand::Front { owner: CountryId(owner), divisions: divisions.clone(), enemy: CountryId(enemy) })
        }
        Action::DivisionsDirective { divisions, directive } => {
            selection(w, owner, divisions)?;
            if w.experience.command_power.get(usize::from(owner)).copied().unwrap_or_default() < w.st.defines.directive_cost_pp {
                return Err("directive rejected: insufficient command power".into());
            }
            Command::Army(crate::sim::ArmyCommand::Directive {
                owner: CountryId(owner),
                divisions: divisions.clone(),
                directive: *directive,
            })
        }
        Action::ArmyPlan { army_id, enemy, province } => {
            army(w, owner, *army_id)?;
            let plan = match (enemy, province) {
                (Some(enemy), None) => {
                    let enemy = super::diplomacy::target(w, owner, enemy)?;
                    crate::sim::ArmyPlan { kind: crate::sim::PlanKind::Front, enemy, target: 0, executing: true }
                }
                (None, Some(p)) if (*p as usize) < w.controller.len() && w.st.is_land(*p as usize) => {
                    crate::sim::ArmyPlan { kind: crate::sim::PlanKind::Move, enemy: NONE, target: *p, executing: true }
                }
                (None, Some(_)) => return Err("army move plan requires a valid land province".into()),
                _ => return Err("select exactly one of enemy or province".into()),
            };
            Command::Army(crate::sim::ArmyCommand::SetArmyPlan { owner: CountryId(owner), army_id: *army_id, plan })
        }
        Action::ArmyPlanExecute { army_id, executing } => {
            if army(w, owner, *army_id)?.plan.is_none() {
                return Err("army has no plan".into());
            }
            Command::Army(crate::sim::ArmyCommand::SetArmyPlanExecuting {
                owner: CountryId(owner),
                army_id: *army_id,
                executing: *executing,
            })
        }
        Action::DivisionsRelease { divisions } => {
            selection(w, owner, divisions)?;
            Command::Army(crate::sim::ArmyCommand::Release { owner: CountryId(owner), divisions: divisions.clone() })
        }
        _ => return Err("unsupported army action".into()),
    })
}

pub(super) fn query(w: &World, owner: u16, q: &Query, matches: &impl Fn(&str) -> bool, label: &impl Fn(&str) -> String) -> Vec<Value> {
    match q.topic.as_str() {
        "divisions" => w
            .divisions
            .iter()
            .filter(|d| d.owner == owner && d.strength > 0)
            .filter(|d| matches(&d.id.to_string()))
            .filter_map(|d| {
                let available = !crate::query::client::division_at_sea(w, d.id);
                if q.available_only && !available {
                    return None;
                }
                Some(json!({"id":d.id,"province":d.loc,"army_id":(d.army != NONE).then_some(d.army),
                    "strength":d.strength,"organization":d.org,"template_index":d.template_id,
                    "manual":d.manual,"move_target":(d.order != NO_HOP).then_some(d.order),
                    "front_enemy":w.st.tags.get(d.front.index()),"at_sea":!available,"available":available}))
            })
            .collect(),
        "armies" => w
            .army_command
            .armies
            .iter()
            .filter(|a| a.owner == owner)
            .filter(|a| matches(&a.name) || matches(&a.id.to_string()))
            .map(|a| {
                json!({
                    "id":a.id,"name":a.name,"general":a.general,"divisions":a.divisions,
                    "division_capacity":aoww_core::sim::world_army::army_division_capacity(w, a.general),"exercising":a.exercising
                })
            })
            .collect(),
        "commanders" => w
            .people
            .character_data
            .characters
            .iter()
            .enumerate()
            .filter(|(_, c)| c.leader.is_some() && w.people.characters.get(usize::from(owner)).is_some_and(|r| r.contains(&c.id)))
            .filter(|(_, c)| matches(&c.id))
            .map(|(i, c)| {
                let health = aoww_core::sim::leader_sickness::leader_sickness_info(w, aoww_types::cast::to_u32(i)).map(|h| {
                    json!({
                        "status_traits": h.status_traits,
                        "checked_today": h.checked_today,
                        "eligibility": h.eligibility,
                        "sick": h.sick,
                        "sick_hours_left": h.sick_hours_left,
                        "immune_hours_left": h.immune_hours_left,
                        "daily_probability": h.daily_probability,
                        "exposure": h.exposure,
                        "skill_bonus_factor": h.skill_bonus_factor,
                        "cannot_use_abilities": h.cannot_use_abilities,
                    })
                });
                json!({"id":i,"key":c.id,"name":label(&c.name),
                    "health":health,
                    "division_capacity":aoww_core::sim::world_army::army_division_capacity(w, Some(aoww_types::cast::to_u32(i))),
                    "army_id":w.army_command.armies.iter().find(|a| a.owner == owner && a.general == Some(aoww_types::cast::to_u32(i))).map(|a| a.id),
                    "group_id":w.army_command.army_groups.iter().find(|g| g.owner == owner && g.marshal == Some(aoww_types::cast::to_u32(i))).map(|g| g.id)
                })
            })
            .collect(),
        "owned_provinces" => w
            .controller
            .iter()
            .enumerate()
            .filter(|(p, c)| **c == owner && w.st.map.defs.get(*p).is_some_and(|d| d.kind == crate::map::ProvKind::Land) && matches(&p.to_string()))
            .map(|(p, _)| {
                let adjacent_owned: Vec<_> =
                    w.st.map
                        .neighbors(p)
                        .iter()
                        .copied()
                        .filter(|&n| {
                            w.controller.get(n as usize) == Some(&aoww_types::CountryId(owner))
                                && w.st.map.defs.get(n as usize).is_some_and(|d| d.kind == crate::map::ProvKind::Land)
                        })
                        .collect();
                json!({"id":p,"adjacent_owned":adjacent_owned})
            })
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
#[path = "army_sickness_query_tests.rs"]
mod sickness_query_tests;
