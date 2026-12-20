//! Owner-only parent-fleet projection and shared Core command preflight.
use crate::player::Action;
use crate::sim::CountryId;
use crate::sim::{Command, World};
use serde_json::{Value, json};

/// Append only the observer's own organization. Existing `kind=fleet` rows stay physical TFs.
pub(super) fn query_rows(w: &World, owner: u16) -> Vec<Value> {
    let parents = aoww_core::sim::naval_organization::naval_parent_fleets(w, CountryId(owner));
    let mut out = vec![json!({
        "kind":"parent_fleet_coverage",
        "known":aoww_core::sim::naval_organization::naval_parent_hierarchy_known(w, CountryId(owner)),
        "unassigned_taskforce_ids":w.naval.fleet_registry.fleets.iter().filter(|tf|tf.owner==owner)
            .filter(|tf|aoww_core::sim::naval_organization::naval_taskforce_parent(w, tf.id).is_none()).map(|tf|tf.id).collect::<Vec<_>>(),
        "admiral_candidates":aoww_core::sim::naval_organization::naval_parent_admiral_candidates(w, CountryId(owner)),
    })];
    out.extend(parents.into_iter().map(|p| {
        let skills = aoww_core::sim::naval_admiral_skills::naval_parent_skill_modifiers(w, CountryId(owner), p.id);
        let traits = aoww_core::sim::naval_admiral_traits::naval_parent_trait_modifiers(w, CountryId(owner), p.id).map(|t| {
            json!({
            "active_traits":t.active,"applied_traits":t.applied_traits,"modifiers":t.modifiers,
            "unknown_traits":t.unknown_traits,"unsupported_normal_modifiers":t.unsupported,
            "source":"common/unit_leader leader_traits[type=navy|all].modifier",
            "scope":"actual named taskforce members; ordinary modifier only"})
        });
        json!({
            "kind":"parent_fleet", "parent_id":p.id, "name":p.name,
            "admiral_id":p.admiral, "taskforce_ids":p.taskforces,
            "ordinary_admiral_traits":traits,
            "ordinary_admiral_skills":{"naval_damage_factor":skills.damage,"naval_defense_factor":skills.defense,
                "source":"common/unit_leader normal navy modifier", "scope":"actual named taskforce members"},
        })
    }));
    out
}

/// Build the same authoritative Core command after preflight, so bad player requests do not
/// advance revisions or earn receipts. Core command application repeats validation atomically.
pub(super) fn plan(w: &World, owner: u16, action: &Action) -> Result<Option<Command>, String> {
    let command = match action {
        Action::ParentFleetCreate { name, taskforces } => {
            aoww_core::sim::naval_organization::check_create_parent_fleet(w, CountryId(owner), name, taskforces)?;
            Command::AirNavy(crate::sim::AirNavyCommand::CreateParentFleet {
                owner: CountryId(owner),
                name: name.clone(),
                taskforces: taskforces.clone(),
            })
        }
        Action::ParentFleetRename { parent, name } => {
            aoww_core::sim::naval_organization::check_rename_parent_fleet(w, CountryId(owner), *parent, name)?;
            Command::AirNavy(crate::sim::AirNavyCommand::RenameParentFleet { owner: CountryId(owner), parent: *parent, name: name.clone() })
        }
        Action::ParentFleetReassign { parent, taskforces } => {
            aoww_core::sim::naval_organization::check_reassign_parent_fleet(w, CountryId(owner), *parent, taskforces)?;
            Command::AirNavy(crate::sim::AirNavyCommand::ReassignParentFleetTaskforces {
                owner: CountryId(owner),
                parent: *parent,
                taskforces: taskforces.clone(),
            })
        }
        Action::ParentFleetAdmiral { parent, admiral } => {
            aoww_core::sim::naval_organization::check_set_parent_fleet_admiral(w, CountryId(owner), *parent, *admiral)?;
            Command::AirNavy(crate::sim::AirNavyCommand::SetParentFleetAdmiral {
                owner: CountryId(owner),
                parent: *parent,
                admiral: *admiral,
            })
        }
        Action::ParentFleetRemove { parent } => {
            aoww_core::sim::naval_organization::check_remove_parent_fleet(w, CountryId(owner), *parent)?;
            Command::AirNavy(crate::sim::AirNavyCommand::RemoveParentFleet { owner: CountryId(owner), parent: *parent })
        }
        _ => return Ok(None),
    };
    Ok(Some(command))
}
