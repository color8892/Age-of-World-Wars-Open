//! Own-country army groups and drawn plans, with atomic membership and route preflight.
use super::{Action, army};
use crate::sim::CountryId;
use crate::sim::{ArmyGroup, Command, LineKind, World};
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn group(w: &World, owner: u16, id: u32) -> Result<&ArmyGroup, String> {
    w.army_command.army_groups.iter().find(|g| g.id == id && g.owner == owner).ok_or_else(|| "army group not found in your country".into())
}

fn line_kind(value: &str) -> Result<LineKind, String> {
    match value {
        "front" => Ok(LineKind::Front),
        "fallback" => Ok(LineKind::Fallback),
        "offensive" => Ok(LineKind::Offensive),
        "spearhead" => Ok(LineKind::Spearhead),
        "area_defense" => Ok(LineKind::AreaDefense),
        _ => Err("unknown battle plan kind".into()),
    }
}

pub(super) fn query(w: &World, owner: u16, topic: &str, matches: &impl Fn(&str) -> bool) -> Vec<Value> {
    if topic == "army_groups" {
        w.army_command
            .army_groups
            .iter()
            .filter(|g| g.owner == owner && matches(&g.name))
            .map(|g| json!({"id":g.id,"name":g.name,"marshal":g.marshal,"armies":g.armies,"capacity":aoww_core::sim::world_army::army_group_capacity(w)}))
            .collect()
    } else {
        w.army_command.battle_plans.iter().filter(|p| p.owner == owner && matches(&p.id.to_string())).map(|p|
            json!({"id":p.id,"kind":match p.kind { LineKind::Front=>"front",LineKind::Fallback=>"fallback",LineKind::Offensive=>"offensive",LineKind::Spearhead=>"spearhead",LineKind::AreaDefense=>"area_defense"},
                "path":p.path,"parent":p.parent,"divisions":p.divisions,"active":p.active})).collect()
    }
}

pub(super) fn plan(w: &World, owner: u16, action: &Action) -> Result<Command, String> {
    Ok(match action {
        Action::ArmyGroupCreate { name } => {
            if w.army_command.next_army_group_id == u32::MAX
                || w.army_command.army_groups.iter().any(|g| g.id == w.army_command.next_army_group_id)
            {
                return Err("army group id exhausted".into());
            }
            Command::Army(crate::sim::ArmyCommand::CreateArmyGroup { owner: CountryId(owner), name: army::name(name)? })
        }
        Action::ArmyGroupRename { group_id, name } => {
            group(w, owner, *group_id)?;
            Command::Army(crate::sim::ArmyCommand::RenameArmyGroup {
                owner: CountryId(owner),
                group_id: *group_id,
                name: army::name(name)?,
            })
        }
        Action::ArmyGroupDelete { group_id } => {
            group(w, owner, *group_id)?;
            Command::Army(crate::sim::ArmyCommand::DeleteArmyGroup { owner: CountryId(owner), group_id: *group_id })
        }
        Action::ArmyGroupMarshal { group_id, marshal } => {
            group(w, owner, *group_id)?;
            if marshal.is_some_and(|m| {
                !w.people.character_data.characters.get(m as usize).is_some_and(|c| {
                    c.leader.as_ref().is_some_and(|l| l.is_field_marshal())
                        && w.people.characters.get(usize::from(owner)).is_some_and(|r| r.contains(&c.id))
                })
            }) {
                return Err("field marshal not found in your roster".into());
            }
            Command::Army(crate::sim::ArmyCommand::SetGroupMarshal { owner: CountryId(owner), group_id: *group_id, marshal: *marshal })
        }
        Action::ArmyGroupAssign { group_id, armies } => {
            let g = group(w, owner, *group_id)?;
            if armies.is_empty() || armies.len() > 1000 || armies.iter().collect::<BTreeSet<_>>().len() != armies.len() {
                return Err("select 1..1000 distinct armies".into());
            }
            for &id in armies {
                army::army(w, owner, id)?;
            }
            let members = g.armies.iter().chain(armies).collect::<BTreeSet<_>>().len();
            if aoww_core::sim::world_army::army_group_capacity(w).is_some_and(|cap| members > cap) {
                return Err("army group capacity exceeded".into());
            }
            Command::Army(crate::sim::ArmyCommand::AddArmiesToGroup {
                owner: CountryId(owner),
                group_id: *group_id,
                armies: armies.clone(),
            })
        }
        Action::ArmyGroupUnassign { army_id } => {
            army::army(w, owner, *army_id)?;
            if !w.army_command.army_groups.iter().any(|g| g.owner == owner && g.armies.contains(army_id)) {
                return Err("army is not assigned to a group".into());
            }
            Command::Army(crate::sim::ArmyCommand::RemoveArmyFromGroup { owner: CountryId(owner), army_id: *army_id })
        }
        Action::BattlePlanCreate { line_kind: value, points, divisions, parent } => {
            let kind = line_kind(value)?;
            if w.army_command.next_plan_id == u32::MAX || w.army_command.battle_plans.iter().any(|p| p.id == w.army_command.next_plan_id) {
                return Err("battle plan id exhausted".into());
            }
            aoww_core::sim::battle_plan::preview_battle_plan_path(w, CountryId(owner), kind, points, *parent)?;
            if kind.is_advance() {
                if !divisions.is_empty() {
                    return Err("advance inherits divisions from its parent; select no divisions".into());
                }
                let id = parent
                    .or_else(|| points.first().copied().and_then(|pt| aoww_core::sim::battle_plan::nearest_line(w, CountryId(owner), pt)))
                    .ok_or("advance requires a parent")?;
                let root = aoww_core::sim::battle_plan::plan_root(w, id).ok_or("invalid parent chain")?;
                army::selection(w, owner, &root.divisions)?;
            } else {
                army::selection(w, owner, divisions)?;
            }
            Command::BattlePlan(crate::sim::BattlePlanCommand::CreateBattlePlan {
                owner: CountryId(owner),
                kind,
                points: points.clone(),
                divisions: divisions.clone(),
                parent: *parent,
            })
        }
        Action::BattlePlansExecute { execute } => {
            let plans: Vec<_> = w.army_command.battle_plans.iter().filter(|p| p.owner == owner && !p.kind.is_advance()).collect();
            if plans.is_empty() {
                return Err("no battle plans in your country".into());
            }
            if *execute {
                for p in plans {
                    army::selection(w, owner, &p.divisions)?;
                }
            }
            Command::BattlePlan(crate::sim::BattlePlanCommand::ExecuteBattlePlans { owner: CountryId(owner), execute: *execute })
        }
        Action::BattlePlanDelete { plan_id } => {
            if !w.army_command.battle_plans.iter().any(|p| p.id == *plan_id && p.owner == owner) {
                return Err("battle plan not found in your country".into());
            }
            Command::BattlePlan(crate::sim::BattlePlanCommand::DeleteBattlePlan { owner: CountryId(owner), plan_id: *plan_id })
        }
        _ => return Err("not an army group or battle plan action".into()),
    })
}
