//! Army ability projections and shared activation preflight; query never spends CP.
use crate::view::army_abilities::*;
use aoww_commands::Command;
use aoww_sim_land::army_abilities::{
    army_ability_activation_check, army_ability_battalions, army_ability_cancel_check, army_ability_commander, army_ability_cost,
    army_ability_hour, army_ability_strength,
};
use aoww_sim_land::army_hq::{army_hq_deployment_check, army_hq_redeployment_check, army_hq_roots};
use aoww_types::CountryId;
use aoww_world::{World, state::army_abilities::ArmyAbilityScope};
#[derive(Clone, Copy)]
pub struct Rules {
    pub host: &'static dyn aoww_sim_land::LandHost,
    pub reason: fn(aoww_sim_land::LandCommandError) -> String,
}

pub fn panel(rules: Rules, w: &World, owner: u16) -> ArmyAbilitiesPanel {
    let hour = army_ability_hour(w);
    let mut scopes: Vec<_> = w
        .army_command
        .armies
        .iter()
        .filter(|a| a.owner == owner)
        .map(|a| (ArmyAbilityScope::Army(a.id), a.name.clone()))
        .chain(w.army_command.army_groups.iter().filter(|g| g.owner == owner).map(|g| (ArmyAbilityScope::Group(g.id), g.name.clone())))
        .collect();
    scopes.sort_by_key(|(scope, _)| *scope);
    ArmyAbilitiesPanel {
        owner,
        hour,
        command_power: w.experience.command_power.get(owner as usize).copied().unwrap_or(0),
        scopes: scopes
            .into_iter()
            .map(|(scope, name)| {
                let commander = army_ability_commander(w, rules.host, CountryId(owner), scope);
                let mut abilities: Vec<_> =
                    w.st.border_war_traits
                        .abilities
                        .iter()
                        .map(|(id, def)| {
                            let record = w
                                .army_command
                                .army_ability_activations
                                .iter()
                                .find(|r| r.owner == owner && r.scope == scope && r.ability == *id);
                            let strength = record.map_or(0.0, |r| army_ability_strength(w, rules.host, r, hour));
                            let unsupported_modifiers = def.unsupported_modifiers.clone();
                            ArmyAbilityView {
                                id: id.clone(),
                                name_key: def.name.clone(),
                                description_key: def.description.clone(),
                                cost_cp: army_ability_cost(w, rules.host, CountryId(owner), scope, id),
                                duration_hours: (def.duration > 0).then_some(aoww_types::cast::to_u64(def.duration)),
                                active_hours_left: record.filter(|_| strength > 0.0).map_or(0, |r| r.expires_hour.saturating_sub(hour)),
                                cooldown_hours_left: record.map_or(0, |r| r.cooldown_until_hour.saturating_sub(hour)),
                                strength_per_mille: aoww_types::cast::f32_to_u16((strength * 1000.0).round().clamp(0.0, 1000.0)),
                                blocked: army_ability_activation_check(w, rules.host, CountryId(owner), scope, id).err().map(rules.reason),
                                unsupported_modifiers,
                            }
                        })
                        .collect();
                let mut hq_action = |id: String, label: String, blocked: Option<String>, active_hours_left: u64| {
                    abilities.push(ArmyAbilityView {
                        id,
                        name_key: label,
                        description_key: String::new(),
                        cost_cp: None,
                        duration_hours: None,
                        active_hours_left,
                        cooldown_hours_left: 0,
                        strength_per_mille: 0,
                        blocked,
                        unsupported_modifiers: Vec::new(),
                    })
                };
                // An open toggle is closed through its own row.
                for r in w
                    .army_command
                    .army_ability_activations
                    .iter()
                    .filter(|r| r.owner == owner && r.scope == scope && r.next_charge_hour > 0)
                {
                    let name = w.st.border_war_traits.abilities.get(&r.ability).map_or(r.ability.clone(), |d| d.name.clone());
                    hq_action(format!("ability_cancel:{}", r.ability), format!("Close {name}"), None, 0);
                }
                if let Some(hq) = w.army_command.army_hq_deployments.iter().find(|r| r.owner == owner && r.scope == scope) {
                    hq_action(
                        "hq_withdraw".into(),
                        format!("Withdraw HQ #{}", hq.division),
                        hq.withdraw_hour.map(|_| "HQ already withdrawing".into()),
                        hq.ready_hour.saturating_sub(hour),
                    );
                    for division in w.divisions.iter().filter(|d| {
                        d.owner == owner
                            && d.id != hq.division
                            && w.training_state
                                .templates
                                .get(owner as usize)
                                .and_then(|ts| ts.get(d.template_id as usize))
                                .is_some_and(|t| t.is_army_hq)
                    }) {
                        hq_action(
                            format!("hq_redeploy:{}", division.id),
                            format!("Redeploy commander to HQ #{}", division.id),
                            army_hq_redeployment_check(w, rules.host, CountryId(owner), scope, division.id).err().map(rules.reason),
                            0,
                        );
                    }
                    for proximity in 1..=3 {
                        hq_action(format!("hq_proximity:{proximity}"), format!("HQ proximity {proximity}"), None, 0);
                    }
                    for root in army_hq_roots(w, CountryId(owner), scope).into_iter().chain(std::iter::once(u32::MAX)) {
                        hq_action(
                            format!("hq_root:{root}"),
                            if root == u32::MAX { "Unbind HQ front".into() } else { format!("HQ front root #{root}") },
                            None,
                            0,
                        );
                    }
                    if let Some(row) = abilities.iter_mut().find(|a| a.id == format!("hq_proximity:{}", hq.proximity)) {
                        row.strength_per_mille = 1000;
                    }
                    if let Some(row) = abilities.iter_mut().find(|a| a.id == format!("hq_root:{}", hq.root_order)) {
                        row.strength_per_mille = 1000;
                    }
                } else if matches!(scope, ArmyAbilityScope::Army(_)) {
                    let province = w.capital.get(owner as usize).copied().unwrap_or(aoww_types::ProvinceId(0));
                    for (template, t) in
                        w.training_state.templates.get(owner as usize).into_iter().flatten().enumerate().filter(|(_, t)| t.is_army_hq)
                    {
                        if let Ok(template) = u8::try_from(template) {
                            hq_action(
                                format!("hq_deploy:{template}:{province}"),
                                format!("Deploy HQ: {}", t.name),
                                army_hq_deployment_check(w, rules.host, CountryId(owner), scope, template, province.raw())
                                    .err()
                                    .map(rules.reason),
                                0,
                            );
                        }
                    }
                }
                ArmyAbilityScopeView {
                    kind: scope.kind().into(),
                    id: scope.id(),
                    name,
                    commander,
                    commander_name_key: commander
                        .and_then(|ch| w.people.character_data.characters.get(ch as usize))
                        .map(|c| c.name.clone()),
                    battalions: army_ability_battalions(w, CountryId(owner), scope),
                    abilities,
                }
            })
            .collect(),
    }
}

pub fn activate_command(rules: Rules, w: &World, owner: u16, scope: ArmyAbilityScope, ability: &str) -> Result<Command, String> {
    if let Some(id) = ability.strip_prefix("ability_cancel:") {
        army_ability_cancel_check(w, CountryId(owner), scope, id).map_err(rules.reason)?;
        return Ok(Command::Operations(aoww_commands::OperationsCommand::CancelArmyAbility {
            owner: CountryId(owner),
            scope,
            ability: id.into(),
        }));
    }
    if ability == "hq_withdraw" {
        return hq_withdraw_command(w, owner, scope);
    }
    if let Some(value) = ability.strip_prefix("hq_redeploy:") {
        return hq_redeploy_command(rules, w, owner, scope, value.parse().map_err(|_| "invalid HQ division")?);
    }
    if let Some(value) = ability.strip_prefix("hq_root:") {
        return hq_root_command(w, owner, scope, value.parse().map_err(|_| "invalid HQ root")?);
    }
    if let Some(value) = ability.strip_prefix("hq_proximity:") {
        return hq_proximity_command(w, owner, scope, value.parse().map_err(|_| "invalid HQ proximity")?);
    }
    if let Some(value) = ability.strip_prefix("hq_deploy:") {
        let (template, province) = value.split_once(':').ok_or("invalid HQ deployment")?;
        return hq_deploy_command(
            rules,
            w,
            owner,
            scope,
            template.parse().map_err(|_| "invalid HQ template")?,
            province.parse().map_err(|_| "invalid HQ province")?,
        );
    }
    army_ability_activation_check(w, rules.host, CountryId(owner), scope, ability).map_err(rules.reason)?;
    Ok(Command::Operations(aoww_commands::OperationsCommand::ActivateArmyAbility {
        owner: CountryId(owner),
        scope,
        ability: ability.into(),
    }))
}
pub fn hq_deploy_command(
    rules: Rules,
    w: &World,
    owner: u16,
    scope: ArmyAbilityScope,
    template: u8,
    province: u32,
) -> Result<Command, String> {
    army_hq_deployment_check(w, rules.host, CountryId(owner), scope, template, province).map_err(rules.reason)?;
    Ok(Command::Operations(aoww_commands::OperationsCommand::DeployArmyHq { owner: CountryId(owner), scope, template, province }))
}
pub fn hq_redeploy_command(rules: Rules, w: &World, owner: u16, scope: ArmyAbilityScope, division: u32) -> Result<Command, String> {
    army_hq_redeployment_check(w, rules.host, CountryId(owner), scope, division).map_err(rules.reason)?;
    Ok(Command::Operations(aoww_commands::OperationsCommand::RedeployArmyHq { owner: CountryId(owner), scope, division }))
}
pub fn hq_withdraw_command(w: &World, owner: u16, scope: ArmyAbilityScope) -> Result<Command, String> {
    let hq = w.army_command.army_hq_deployments.iter().find(|r| r.owner == owner && r.scope == scope).ok_or("deployed HQ not found")?;
    if hq.withdraw_hour.is_some() {
        return Err("HQ already withdrawing".into());
    }
    if !w.divisions.iter().any(|d| d.id == hq.division) {
        return Err("HQ division no longer exists".into());
    }
    Ok(Command::Operations(aoww_commands::OperationsCommand::WithdrawArmyHq { owner: CountryId(owner), scope }))
}
pub fn hq_proximity_command(w: &World, owner: u16, scope: ArmyAbilityScope, proximity: u8) -> Result<Command, String> {
    if !(1..=3).contains(&proximity) {
        return Err("HQ proximity must be 1, 2 or 3".into());
    }
    if !w.army_command.army_hq_deployments.iter().any(|r| r.owner == owner && r.scope == scope) {
        return Err("deployed HQ not found".into());
    }
    Ok(Command::Operations(aoww_commands::OperationsCommand::SetArmyHqProximity { owner: CountryId(owner), scope, proximity }))
}
pub fn hq_root_command(w: &World, owner: u16, scope: ArmyAbilityScope, root: u32) -> Result<Command, String> {
    if !w.army_command.army_hq_deployments.iter().any(|r| r.owner == owner && r.scope == scope) {
        return Err("deployed HQ not found".into());
    }
    if root != u32::MAX && !army_hq_roots(w, CountryId(owner), scope).contains(&root) {
        return Err("HQ root is not a front of this army".into());
    }
    Ok(Command::Operations(aoww_commands::OperationsCommand::SetArmyHqRoot { owner: CountryId(owner), scope, root }))
}

pub fn validate_command(rules: Rules, w: &World, command: &Command) -> Result<(), String> {
    if let Command::Operations(aoww_commands::OperationsCommand::ActivateArmyAbility { owner: CountryId(owner), scope, ability }) = command
    {
        army_ability_activation_check(w, rules.host, CountryId(*owner), *scope, ability).map_err(rules.reason)?;
    }
    if let Command::Operations(aoww_commands::OperationsCommand::CancelArmyAbility { owner: CountryId(owner), scope, ability }) = command {
        army_ability_cancel_check(w, CountryId(*owner), *scope, ability).map_err(rules.reason)?;
    }
    Ok(())
}
