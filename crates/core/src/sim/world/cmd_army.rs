//! Player and AI commands: land forces: templates, orders, armies, army groups and plans.
//! Routed here from `World::apply_command`.

use super::{Army, ArmyCommand, ArmyGroup, Command, CommandError, CountryId, DivisionTemplate, NO_HOP, NO_SLOT, NONE, World};
use crate::sim::battle_plan::detach_from_plans;
use crate::sim::equipment_refit::clear_incompatible_equipment_policies;
use crate::sim::equipment_refit::retool;
use crate::sim::world_commands::apply_command;
use crate::sim::world_commands::for_divisions;
use crate::sim::world_commands::order_divisions;

pub(super) fn apply_army(w: &mut World, cmd: &ArmyCommand) -> Result<(), CommandError> {
    match cmd {
        ArmyCommand::ConvertDivisions { owner, template, divisions } => {
            crate::sim::equipment_refit::convert_divisions(w, *owner, *template, divisions)?;
        }
        ArmyCommand::CopyTemplate { owner, index, expected, name } => army_copy_template(w, *owner, index, expected, name)?,
        ArmyCommand::SetTemplateEquipmentPolicy { owner, index, expected, kind, design, automatic, strict } => {
            if w.training_state.templates.get(owner.index()).and_then(|ts| ts.get(*index as usize)) != Some(expected) {
                return Err(CommandError::Stale("template changed; refresh equipment policy"));
            }
            crate::sim::equipment_refit::set_equipment_policy_mode(w, *owner, *index, *kind, *design, *automatic, *strict)?;
        }
        ArmyCommand::SetTemplateEquipmentPriority { owner, index, expected, kind, order, blocked, automatic, strict } => {
            army_set_template_equipment_priority(w, *owner, index, expected, kind, order, blocked, automatic, strict)?
        }
        ArmyCommand::Directive { owner, divisions, directive } => {
            let directive_cost = w.st.defines.directive_cost_pp;
            if let Some(cp) = w.experience.command_power.get_mut(owner.index())
                && *cp >= directive_cost
            {
                *cp -= directive_cost;
                let until = w.day + 7;
                for_divisions(w, *owner, divisions, |d| {
                    d.directive = *directive;
                    d.directive_until_day = until;
                });
            }
        }
        ArmyCommand::CreateTemplate { owner, template } => army_create_template(w, *owner, template)?,
        ArmyCommand::UpdateTemplate { owner, index, template } => army_update_template(w, *owner, index, template)?,
        ArmyCommand::DeleteTemplate { owner, index } => army_delete_template(w, *owner, index)?,
        ArmyCommand::SetGarrisonTemplate { owner, template } => {
            if w.training_state.templates.get(owner.index()).and_then(|v| v.get(*template as usize)).is_some_and(|t| !t.mixed_armor())
                && let Some(gt) = w.occupation.garrison_template.get_mut(owner.index())
            {
                *gt = *template;
            }
        }
        ArmyCommand::Move { owner, divisions, target } => order_divisions(w, *owner, divisions, *target, NONE),
        ArmyCommand::Front { owner, divisions, enemy } => order_divisions(w, *owner, divisions, NO_HOP, enemy.raw()),
        ArmyCommand::Release { owner, divisions } => army_release(w, *owner, divisions)?,
        ArmyCommand::CreateArmy { owner, name } => army_create_army(w, *owner, name)?,
        ArmyCommand::CreateArmyWithDivisions { owner, name, divisions } => {
            let previous = w.army_command.next_army_id;
            apply_command(w, &Command::Army(crate::sim::ArmyCommand::CreateArmy { owner: *owner, name: name.clone() }))?;
            if w.army_command.next_army_id != previous {
                apply_command(
                    w,
                    &Command::Army(crate::sim::ArmyCommand::AddToArmy {
                        owner: *owner,
                        army_id: w.army_command.next_army_id - 1,
                        divisions: divisions.clone(),
                    }),
                )?;
            }
        }
        ArmyCommand::RenameArmy { owner, army_id, name } => {
            let name = name.trim();
            if name.is_empty() {
                return Err(CommandError::Invalid("army name cannot be empty"));
            }
            if let Some(a) = w.army_command.armies.iter_mut().find(|a| a.id == *army_id && a.owner == *owner) {
                a.name = name.to_owned();
            }
        }
        ArmyCommand::DeleteArmy { owner, army_id } => army_delete_army(w, *owner, army_id)?,
        ArmyCommand::SetArmyGeneral { owner, army_id, general } => army_set_army_general(w, *owner, army_id, general)?,
        ArmyCommand::CreateArmyGroup { owner, name } => army_create_army_group(w, *owner, name)?,
        ArmyCommand::RenameArmyGroup { owner, group_id, name } => {
            let name = name.trim();
            if name.is_empty() {
                return Err(CommandError::Invalid("army group name cannot be empty"));
            }
            if let Some(g) = w.army_command.army_groups.iter_mut().find(|g| g.id == *group_id && g.owner == *owner) {
                g.name = name.to_owned();
            }
        }
        ArmyCommand::DeleteArmyGroup { owner, group_id } => {
            w.army_command.army_groups.retain(|g| !(g.id == *group_id && g.owner == *owner));
        }
        ArmyCommand::SetGroupMarshal { owner, group_id, marshal } => army_set_group_marshal(w, *owner, group_id, marshal)?,
        ArmyCommand::AddArmiesToGroup { owner, group_id, armies } => army_add_armies_to_group(w, *owner, group_id, armies)?,
        ArmyCommand::RemoveArmyFromGroup { owner, army_id } => {
            for group in w.army_command.army_groups.iter_mut().filter(|g| g.owner == *owner) {
                group.armies.retain(|id| id != army_id);
            }
        }
        ArmyCommand::AddToArmy { owner, army_id, divisions } => army_add_to_army(w, *owner, army_id, divisions)?,
        ArmyCommand::RemoveFromArmy { owner, divisions } => army_remove_from_army(w, *owner, divisions)?,
        ArmyCommand::SetArmyPlan { owner, army_id, plan } => {
            if let Some(a) = w.army_command.armies.iter_mut().find(|a| a.id == *army_id && a.owner == *owner) {
                a.plan = Some(*plan);
                if plan.executing {
                    a.exercising = false;
                }
            }
        }
        ArmyCommand::SetArmyPlanExecuting { owner, army_id, executing } => {
            if let Some(a) = w.army_command.armies.iter_mut().find(|a| a.id == *army_id && a.owner == *owner)
                && let Some(p) = a.plan.as_mut()
            {
                p.executing = *executing;
                if *executing {
                    a.exercising = false;
                }
            }
        }
        ArmyCommand::SetArmyExercise { owner, army_id, exercising } => army_set_army_exercise(w, *owner, army_id, exercising)?,
    }
    Ok(())
}

/// Handles `ArmyCommand::CopyTemplate`.
#[allow(clippy::ptr_arg)]
fn army_copy_template(w: &mut World, owner: CountryId, index: &u8, expected: &DivisionTemplate, name: &String) -> Result<(), CommandError> {
    let c = owner.index();
    if w.training_state.templates.get(c).and_then(|ts| ts.get(*index as usize)) != Some(expected) {
        return Err(CommandError::Stale("template changed; refresh before copying"));
    }
    let mut copy = expected.clone();
    copy.name = name.clone();
    let previous = w.training_state.templates.get(c).map_or(0, Vec::len);
    apply_army(w, &ArmyCommand::CreateTemplate { owner, template: copy })?;
    let Some(new_id) = w.training_state.templates.get(c).filter(|ts| ts.len() == previous + 1).and_then(|ts| ts.last().map(|t| t.id))
    else {
        return Err(CommandError::Invalid("template copy was not created"));
    };
    let policies: Vec<_> =
        w.equipment.equipment_policies.iter().filter(|p| p.owner == owner && p.template == expected.id).cloned().collect();
    for mut policy in policies {
        policy.template = new_id;
        w.equipment.equipment_policies.push(policy);
    }
    w.equipment.equipment_policies.sort_by_key(|p| (p.owner, p.template, p.kind));
    Ok(())
}

/// Handles `ArmyCommand::SetTemplateEquipmentPriority`.
#[allow(clippy::too_many_arguments)]
#[allow(clippy::ptr_arg)]
fn army_set_template_equipment_priority(
    w: &mut World,
    owner: CountryId,
    index: &u8,
    expected: &DivisionTemplate,
    kind: &usize,
    order: &Vec<u32>,
    blocked: &Vec<u32>,
    automatic: &bool,
    strict: &bool,
) -> Result<(), CommandError> {
    if w.training_state.templates.get(owner.index()).and_then(|ts| ts.get(*index as usize)) != Some(expected) {
        return Err(CommandError::Stale("template changed; refresh equipment priority"));
    }
    crate::sim::equipment_refit::set_equipment_priority(w, owner, *index, *kind, order, blocked, *automatic, *strict)?;
    Ok(())
}

/// Handles `ArmyCommand::CreateTemplate`.
fn army_create_template(w: &mut World, owner: CountryId, template: &DivisionTemplate) -> Result<(), CommandError> {
    let mut template = template.clone();
    template.discard_stale_layout();
    if !template.layout_valid(&w.st.unit_data) || template.support_slots_used() > DivisionTemplate::SUPPORT_SLOTS {
        return Err(CommandError::Invalid("invalid template layout or too many support slots"));
    }
    if template.unit_requirements_error(&w.st.unit_data).is_some() {
        return Err(CommandError::Forbidden("template subunit requirements are not met"));
    }
    if template.name.trim().is_empty() || template.battalion_counts().iter().map(|&n| n as u16).sum::<u16>() == 0 {
        return Err(CommandError::Forbidden("template requires a name and at least one battalion"));
    }
    let c = owner.index();
    let Some(templates) = w.training_state.templates.get(c) else {
        return Err(CommandError::InvalidOwner(owner));
    };
    if templates.len() >= 256 {
        return Err(CommandError::Forbidden("template limit reached"));
    }
    let researched = w.research.researched.get(c).map_or(&[][..], Vec::as_slice);
    if template.newly_unavailable_subunit(templates, None, &w.st.tech, researched, &w.st.unit_data, &w.st.installed_dlcs).is_some() {
        return Err(CommandError::Forbidden("template uses an unavailable subunit"));
    }
    let cost = template.save_xp_cost(templates, None, &w.st.defines).unwrap_or(0).saturating_mul(100);
    if w.experience.army_experience.get(c).copied().unwrap_or(0) < cost {
        return Err(CommandError::Insufficient("army experience"));
    }
    let Some(next) = w.training_state.next_template_id.checked_add(1) else {
        return Err(CommandError::Invalid("template id exhausted"));
    };
    if w.training_state.templates.iter().flatten().any(|t| t.id == w.training_state.next_template_id) {
        return Err(CommandError::Conflict("template id already in use"));
    }
    if let Some(xp) = w.experience.army_experience.get_mut(c) {
        *xp -= cost;
    }
    let mut tmpl = template.clone();
    tmpl.id = w.training_state.next_template_id;
    w.training_state.next_template_id = next;
    if let Some(ts) = w.training_state.templates.get_mut(c) {
        ts.push(tmpl);
    }
    crate::sim::world_country::refresh_template_combat_of(w, owner.raw());
    Ok(())
}

/// Handles `ArmyCommand::UpdateTemplate`.
fn army_update_template(w: &mut World, owner: CountryId, index: &u8, template: &DivisionTemplate) -> Result<(), CommandError> {
    let Some(original) = w.training_state.templates.get(owner.index()).and_then(|rows| rows.get(*index as usize)) else {
        return Err(CommandError::NotFound("template"));
    };
    if template.is_army_hq != original.is_army_hq {
        return Err(CommandError::Forbidden("cannot change army headquarters status"));
    }
    let mut template = template.clone();
    template.discard_stale_layout();
    if !template.layout_valid(&w.st.unit_data) || template.support_slots_used() > DivisionTemplate::SUPPORT_SLOTS {
        return Err(CommandError::Invalid("invalid template layout or too many support slots"));
    }
    if template.unit_requirements_error(&w.st.unit_data).is_some() {
        return Err(CommandError::Forbidden("template subunit requirements are not met"));
    }
    if template.name.trim().is_empty() || template.battalion_counts().iter().map(|&n| n as u16).sum::<u16>() == 0 {
        return Err(CommandError::Forbidden("template requires a name and at least one battalion"));
    }
    let c = owner.index();
    let Some(templates) = w.training_state.templates.get(c) else {
        return Err(CommandError::InvalidOwner(owner));
    };
    let researched = w.research.researched.get(c).map_or(&[][..], Vec::as_slice);
    if template
        .newly_unavailable_subunit(templates, Some(*index as usize), &w.st.tech, researched, &w.st.unit_data, &w.st.installed_dlcs)
        .is_some()
    {
        return Err(CommandError::Forbidden("template uses an unavailable subunit"));
    }
    let Some(cost) = template.save_xp_cost(templates, Some(*index as usize), &w.st.defines) else {
        return Err(CommandError::Forbidden("template edit cost is unavailable"));
    };
    let cost = cost.saturating_mul(100);
    if w.experience.army_experience.get(c).copied().unwrap_or(0) < cost {
        return Err(CommandError::Insufficient("army experience"));
    }
    let Some(old) = templates.get(*index as usize).cloned() else {
        return Err(CommandError::NotFound("template"));
    };
    // Editing a template changes every division and queued run that uses it: the new battalions must fit the special forces cap.
    let users = w.divisions.iter().filter(|d| d.owner == owner && d.strength > 0 && d.template_id == *index).count()
        + w.training_state.training.get(c).map_or(0, |q| q.iter().filter(|t| t.template_id == *index).count());
    let (old_split, new_split) = (old.special_forces_split(&w.st.unit_data), template.special_forces_split(&w.st.unit_data));
    if !crate::sim::special_forces::special_forces_change_allowed(
        w,
        owner,
        (new_split.0 as i64 - old_split.0 as i64) * aoww_types::cast::to_i64(users),
        (new_split.1 as i64 - old_split.1 as i64) * aoww_types::cast::to_i64(users),
    ) {
        return Err(CommandError::Invalid("template change exceeds special forces capacity"));
    }
    let garrison_template = w.occupation.garrison_template.get(c).copied().unwrap_or(0);
    let garrison_manpower = w.occupation.garrison_manpower.get(c).copied().unwrap_or(0);
    if garrison_template == *index && template.mixed_armor() {
        return Err(CommandError::Forbidden("garrison template cannot use mixed armor"));
    }
    if garrison_template == *index
        && garrison_manpower > 0
        && (old.equipment_costs_from(&w.st.unit_data) != template.equipment_costs_from(&w.st.unit_data)
            || (old.armor_counts() != template.armor_counts()))
    {
        return Err(CommandError::Forbidden("cannot change equipment requirements of a staffed garrison template"));
    }
    let mut edited = template.clone();
    edited.id = old.id;
    let changes: Vec<_> =
        w.divisions.iter().filter(|d| d.owner == owner && d.template_id == *index).map(|d| (d.id, old.clone(), edited.clone())).collect();
    retool(w, owner, &changes, Some((*index, &old, &edited)))?;
    if let Some(xp) = w.experience.army_experience.get_mut(c) {
        *xp -= cost;
    }
    if let Some(existing) = w.training_state.templates.get_mut(c).and_then(|ts| ts.get_mut(*index as usize)) {
        let mut updated = template.clone();
        updated.id = existing.id;
        *existing = updated;
        for d in w.divisions.iter_mut().filter(|d| d.owner == owner && d.template_id == *index) {
            d.kind = template.kind;
        }
        crate::sim::world_country::refresh_template_combat_of(w, owner.raw());
    }
    clear_incompatible_equipment_policies(w, owner, *index);
    Ok(())
}

/// Handles `ArmyCommand::DeleteTemplate`.
fn army_delete_template(w: &mut World, owner: CountryId, index: &u8) -> Result<(), CommandError> {
    let c = owner.index();
    let i = *index as usize;
    let Some(last) = w.training_state.templates.get(c).and_then(|ts| ts.len().checked_sub(1)) else {
        return Err(CommandError::NotFound("template"));
    };
    if i > last {
        return Err(CommandError::NotFound("template"));
    }
    // A template in use cannot be deleted: divisions and the
    // training queue refer to templates by their place in the
    // list, so the reference would dangle.
    let garrison_template = w.occupation.garrison_template.get(c).copied().unwrap_or(0) as usize;
    let garrison_manpower = w.occupation.garrison_manpower.get(c).copied().unwrap_or(0);
    let in_use = w
        .divisions
        .iter()
        .chain(w.people.exile.escapes.iter().map(|e| &e.division))
        .chain(w.war.conflicts.active_raids.iter().filter_map(|r| r.division.as_ref()))
        .any(|d| d.owner == owner && d.template_id as usize == i)
        || w.training_state.training.get(c).is_some_and(|q| q.iter().any(|t| t.template_id as usize == i))
        || (garrison_template == i && garrison_manpower > 0);
    if in_use {
        return Err(CommandError::Conflict("template is in use"));
    }
    let Some(deleted_id) = w.training_state.templates.get(c).and_then(|ts| ts.get(i)).map(|t| t.id) else {
        return Err(CommandError::NotFound("template"));
    };
    w.equipment.equipment_policies.retain(|p| p.owner != owner || p.template != deleted_id);
    // Swap-remove, then point whatever referred to the last
    // template at the freed slot; indices stay valid and dense.
    if let Some(combat) = w.countries.template_combat.get_mut(c) {
        combat.swap_remove(i);
    }
    if let Some(ts) = w.training_state.templates.get_mut(c) {
        ts.swap_remove(i);
    }
    if last != i {
        if garrison_template == last
            && let Some(gt) = w.occupation.garrison_template.get_mut(c)
        {
            *gt = aoww_types::cast::to_u8(i);
        }
        for d in w
            .divisions
            .iter_mut()
            .chain(w.people.exile.escapes.iter_mut().map(|e| &mut e.division))
            .chain(w.war.conflicts.active_raids.iter_mut().filter_map(|r| r.division.as_mut()))
            .filter(|d| d.owner == owner && d.template_id as usize == last)
        {
            d.template_id = aoww_types::cast::to_u8(i);
        }
        if let Some(q) = w.training_state.training.get_mut(c) {
            for t in q.iter_mut().filter(|t| t.template_id as usize == last) {
                t.template_id = aoww_types::cast::to_u8(i);
            }
        }
    }
    if last == i
        && garrison_template == i
        && let Some(gt) = w.occupation.garrison_template.get_mut(c)
    {
        *gt = 0;
    }
    Ok(())
}

/// Handles `ArmyCommand::Release`.
#[allow(clippy::ptr_arg)]
fn army_release(w: &mut World, owner: CountryId, divisions: &Vec<u32>) -> Result<(), CommandError> {
    // Divisions at sea take no orders; the rest of the selection still does.
    let divisions: Vec<u32> = divisions.iter().copied().filter(|&id| !crate::sim::naval_invasion::division_at_sea(w, id)).collect();
    if divisions.is_empty() {
        return Ok(());
    }
    detach_from_plans(w, owner, &divisions);
    for_divisions(w, owner, &divisions, |d| {
        d.manual = false;
        d.order = NO_HOP;
        d.front = aoww_types::CountryId(NONE);
        d.order_slot = NO_SLOT;
    });
    Ok(())
}

/// Handles `ArmyCommand::CreateArmy`.
#[allow(clippy::ptr_arg)]
fn army_create_army(w: &mut World, owner: CountryId, name: &String) -> Result<(), CommandError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(CommandError::Invalid("army name cannot be empty"));
    }
    let id = w.army_command.next_army_id;
    w.army_command.next_army_id += 1;
    w.army_command.armies.push(Army {
        id,
        owner: owner.raw(),
        name: name.to_owned(),
        general: None,
        divisions: Vec::new(),
        plan: None,
        exercising: false,
    });
    Ok(())
}

/// Handles `ArmyCommand::DeleteArmy`.
fn army_delete_army(w: &mut World, owner: CountryId, army_id: &u32) -> Result<(), CommandError> {
    if let Some(pos) = w.army_command.armies.iter().position(|a| a.id == *army_id && a.owner == owner) {
        let army = w.army_command.armies.remove(pos);
        // Its divisions go back to the AI, holding where they are.
        let ids = army.divisions;
        for_divisions(w, owner, &ids, |d| {
            d.army = NONE;
            d.leader_attack = 0;
            d.leader_defense = 0;
            d.manual = false;
            d.order = NO_HOP;
            d.front = aoww_types::CountryId(NONE);
            d.order_slot = NO_SLOT;
        });
        for group in w.army_command.army_groups.iter_mut().filter(|g| g.owner == owner) {
            group.armies.retain(|id| id != army_id);
        }
    }
    Ok(())
}

/// Handles `ArmyCommand::SetArmyGeneral`.
fn army_set_army_general(w: &mut World, owner: CountryId, army_id: &u32, general: &Option<u32>) -> Result<(), CommandError> {
    // Only a character of the army's own country who is actually a
    // commander can take command.
    let ok =
        general.is_none_or(|g| {
            crate::sim::captured_army_leaders::army_leader_available(w, owner, g)
                && w.people.character_data.characters.get(g as usize).is_some_and(|c| {
                    c.leader.is_some() && w.people.characters.get(owner.index()).is_some_and(|chars| chars.contains(&c.id))
                })
        });
    if !ok {
        return Err(CommandError::Forbidden("general is not available to this country"));
    }
    if !w.army_command.armies.iter().any(|a| a.id == *army_id && a.owner == owner) {
        return Err(CommandError::NotFound("army"));
    }
    if let Some(capacity) = general.as_ref().and_then(|g| crate::sim::world_army::army_division_capacity(w, Some(*g)))
        && w.army_command.armies.iter().find(|a| a.id == *army_id && a.owner == owner).is_some_and(|army| army.divisions.len() > capacity)
    {
        return Err(CommandError::Invalid("army exceeds general division capacity"));
    }
    // A commander can lead only one army at a time. Reassignment
    // releases the previous command in the same transaction.
    if let Some(g) = general {
        for army in w.army_command.armies.iter_mut().filter(|a| a.owner == owner && a.id != *army_id) {
            if army.general == Some(*g) {
                army.general = None;
            }
        }
        // The same character cannot also command an army group.
        for group in w.army_command.army_groups.iter_mut().filter(|g_| g_.owner == owner && g_.marshal == Some(*g)) {
            group.marshal = None;
        }
    }
    if let Some(a) = w.army_command.armies.iter_mut().find(|a| a.id == *army_id && a.owner == owner) {
        a.general = *general;
    }
    Ok(())
}

/// Handles `ArmyCommand::CreateArmyGroup`.
#[allow(clippy::ptr_arg)]
fn army_create_army_group(w: &mut World, owner: CountryId, name: &String) -> Result<(), CommandError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(CommandError::Invalid("army group name cannot be empty"));
    }
    let id = w.army_command.next_army_group_id;
    w.army_command.next_army_group_id += 1;
    w.army_command.army_groups.push(ArmyGroup { id, owner: owner.raw(), name: name.to_owned(), marshal: None, armies: Vec::new() });
    Ok(())
}

/// Handles `ArmyCommand::SetGroupMarshal`.
fn army_set_group_marshal(w: &mut World, owner: CountryId, group_id: &u32, marshal: &Option<u32>) -> Result<(), CommandError> {
    // Only a field marshal of the group's own country can take
    // command of an army group.
    let ok = marshal.is_none_or(|m| {
        crate::sim::captured_army_leaders::army_leader_available(w, owner, m)
            && w.people.character_data.characters.get(m as usize).is_some_and(|c| {
                c.leader.as_ref().is_some_and(|l| l.is_field_marshal())
                    && w.people.characters.get(owner.index()).is_some_and(|chars| chars.contains(&c.id))
            })
    });
    if !ok || !w.army_command.army_groups.iter().any(|g| g.id == *group_id && g.owner == owner) {
        return Err(CommandError::Forbidden("marshal is unavailable or army group not found"));
    }
    // A character holds at most one command: releasing other army
    // groups and any army command mirrors `SetArmyGeneral`.
    if let Some(m) = marshal {
        for group in w.army_command.army_groups.iter_mut().filter(|g| g.owner == owner && g.id != *group_id) {
            if group.marshal == Some(*m) {
                group.marshal = None;
            }
        }
        for army in w.army_command.armies.iter_mut().filter(|a| a.owner == owner && a.general == Some(*m)) {
            army.general = None;
        }
    }
    if let Some(g) = w.army_command.army_groups.iter_mut().find(|g| g.id == *group_id && g.owner == owner) {
        g.marshal = *marshal;
    }
    Ok(())
}

/// Handles `ArmyCommand::AddArmiesToGroup`.
#[allow(clippy::ptr_arg)]
fn army_add_armies_to_group(w: &mut World, owner: CountryId, group_id: &u32, armies: &Vec<u32>) -> Result<(), CommandError> {
    if !w.army_command.army_groups.iter().any(|g| g.id == *group_id && g.owner == owner) {
        return Err(CommandError::NotFound("army group"));
    }
    // Every army must belong to the group's country; the vanilla
    // `FIELD_MARSHAL_ARMIES_CAP` limits the membership
    // (0 = unlimited, < 0 = blocked).
    let valid: Vec<u32> =
        armies.iter().copied().filter(|id| w.army_command.armies.iter().any(|a| a.id == *id && a.owner == owner)).collect();
    if valid.is_empty() {
        return Err(CommandError::Invalid("no selected armies belong to this country"));
    }
    let Some(group) = w.army_command.army_groups.iter().find(|g| g.id == *group_id && g.owner == owner) else {
        return Err(CommandError::NotFound("army group"));
    };
    let mut members: Vec<u32> = group.armies.iter().copied().filter(|id| !valid.contains(id)).collect();
    members.extend(valid.iter().copied());
    if let Some(cap) = crate::sim::world_army::army_group_capacity(w)
        && members.len() > cap
    {
        return Err(CommandError::Forbidden("army group capacity exceeded"));
    }
    // An army leaves any other group of this owner first.
    for other in w.army_command.army_groups.iter_mut().filter(|g| g.owner == owner && g.id != *group_id) {
        other.armies.retain(|id| !valid.contains(id));
    }
    if let Some(g) = w.army_command.army_groups.iter_mut().find(|g| g.id == *group_id && g.owner == owner) {
        g.armies = members;
    }
    Ok(())
}

/// Handles `ArmyCommand::AddToArmy`.
#[allow(clippy::ptr_arg)]
fn army_add_to_army(w: &mut World, owner: CountryId, army_id: &u32, divisions: &Vec<u32>) -> Result<(), CommandError> {
    let Some((general, current_len, current_divisions)) = w
        .army_command
        .armies
        .iter()
        .find(|a| a.id == *army_id && a.owner == owner)
        .map(|a| (a.general, a.divisions.len(), a.divisions.clone()))
    else {
        return Err(CommandError::NotFound("army"));
    };
    let ids: Vec<u32> = w.divisions.iter().filter(|d| d.owner == owner && divisions.contains(&d.id)).map(|d| d.id).collect();
    let added = ids.iter().filter(|id| !current_divisions.contains(*id)).count();
    if crate::sim::world_army::army_division_capacity(w, general).is_some_and(|capacity| current_len + added > capacity) {
        return Err(CommandError::Forbidden("army division capacity exceeded"));
    }
    // A division answers to one army: joining takes it out of its old one.
    for a in w.army_command.armies.iter_mut().filter(|a| a.owner == owner) {
        a.divisions.retain(|id| !ids.contains(id));
    }
    if let Some(a) = w.army_command.armies.iter_mut().find(|a| a.id == *army_id) {
        a.divisions.extend(ids.iter().copied());
        a.divisions.sort_unstable();
        a.divisions.dedup();
    }
    let army_id = aoww_types::cast::to_u16(*army_id);
    for_divisions(w, owner, &ids, |d| {
        d.army = army_id;
        d.manual = true;
    });
    Ok(())
}

/// Handles `ArmyCommand::RemoveFromArmy`.
#[allow(clippy::ptr_arg)]
fn army_remove_from_army(w: &mut World, owner: CountryId, divisions: &Vec<u32>) -> Result<(), CommandError> {
    let ids: Vec<u32> = w.divisions.iter().filter(|d| d.owner == owner && divisions.contains(&d.id)).map(|d| d.id).collect();
    for a in w.army_command.armies.iter_mut().filter(|a| a.owner == owner) {
        a.divisions.retain(|id| !ids.contains(id));
    }
    for_divisions(w, owner, &ids, |d| {
        d.army = NONE;
        d.leader_attack = 0;
        d.leader_defense = 0;
        // Out of the army but still the player's: it holds.
        d.manual = true;
        d.order = NO_HOP;
        d.front = aoww_types::CountryId(NONE);
        d.order_slot = NO_SLOT;
    });
    Ok(())
}

/// Handles `ArmyCommand::SetArmyExercise`.
fn army_set_army_exercise(w: &mut World, owner: CountryId, army_id: &u32, exercising: &bool) -> Result<(), CommandError> {
    let ids = if let Some(a) = w.army_command.armies.iter_mut().find(|a| a.id == *army_id && a.owner == owner) {
        a.exercising = *exercising;
        if *exercising && let Some(plan) = a.plan.as_mut() {
            plan.executing = false;
        }
        a.divisions.clone()
    } else {
        return Err(CommandError::NotFound("army"));
    };
    if *exercising {
        for_divisions(w, owner, &ids, |d| {
            d.manual = true;
            d.front = aoww_types::CountryId(NONE);
            d.order = NO_HOP;
            d.order_slot = NO_SLOT;
            d.next = NO_HOP;
            d.progress_m = 0;
        });
    }
    Ok(())
}
