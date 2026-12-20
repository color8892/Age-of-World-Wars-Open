//! Real army-HQ divisions, native deployment cooldowns and commander communications.
use crate::{LandCommandError, LandHost};
use aoww_data::modifiers::CountryMods;
use aoww_data::units_data::UnitData;
use aoww_logistics::lots::{EquipmentDeficit, EquipmentLots};
use aoww_save::Bin;
use aoww_types::{CountryId, NONE, Pairs};
use aoww_world::state::army_abilities::ArmyAbilityScope;
pub use aoww_world::state::army_hq::ArmyHqDeployment;
use aoww_world::state::battle_plan::LineKind;
use aoww_world::state::division_template::DivisionTemplate;
use aoww_world::types::Division;
use aoww_world::{FULL, KINDS, NO_HOP, World, template_of};
use std::collections::{BTreeSet, HashMap, HashSet};

#[derive(Clone, Debug, Default)]
pub struct DeployedHqStats {
    pub cas_damage_reduction: f32,
    pub army_speed_factor: f64,
    pub land_reinforce_terms: Vec<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct DeployedHqIndex {
    entries: HashMap<(u32, u16, u32), usize>,
    stats: Vec<DeployedHqStats>,
}

impl DeployedHqIndex {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, d: &Division) -> Option<&DeployedHqStats> {
        if self.entries.is_empty() {
            return None;
        }
        self.entries.get(&(d.id, d.owner.raw(), d.army as u32)).and_then(|&idx| self.stats.get(idx))
    }
}

fn army_hq_requisition_strength_floor(requisition_min_remaining: f64, unit_data: &UnitData, t: &DivisionTemplate) -> i32 {
    aoww_tactics::land_combat::army_hq_requisition_strength_floor(
        requisition_min_remaining,
        FULL,
        t.equipment_costs_from(unit_data).into_iter().chain([t.manpower_cost_from(unit_data)]),
    )
}

pub fn army_hq_roots(w: &World, owner: CountryId, scope: ArmyAbilityScope) -> Vec<u32> {
    let Some(army) = w.army_command.armies.iter().find(|a| a.owner == owner && ArmyAbilityScope::Army(a.id) == scope) else {
        return vec![];
    };
    let members: BTreeSet<_> = army.divisions.iter().copied().collect();
    let mut roots: Vec<_> = w
        .army_command
        .battle_plans
        .iter()
        .filter(|p| {
            p.owner == owner
                && p.kind == LineKind::Front
                && p.parent.is_none()
                && !p.path.is_empty()
                && p.divisions.iter().any(|id| members.contains(id))
        })
        .map(|p| p.id)
        .collect();
    roots.sort_unstable();
    roots
}

pub fn army_hq_deployment_check(
    w: &World,
    host: &dyn LandHost,
    owner: CountryId,
    scope: ArmyAbilityScope,
    template: u8,
    province: u32,
) -> Result<(), LandCommandError> {
    if !matches!(scope, ArmyAbilityScope::Army(_)) {
        return Err(LandCommandError::Invalid("native army HQ deployment requires an army scope".into()));
    }
    let commander = crate::army_abilities::army_ability_commander(w, host, owner, scope)
        .ok_or_else(|| LandCommandError::Forbidden("army has no available commander".into()))?;
    if !w.st.installed_dlcs.contains("Thunder at Our Gates") {
        return Err(LandCommandError::Forbidden("army HQ rules are not enabled in this data set".into()));
    }
    if crate::border_war::character_in_border_war(w, host, commander) {
        return Err(LandCommandError::Forbidden("border-war commander cannot deploy HQ".into()));
    }
    if w.controller.get(province as usize) != Some(&owner) || !w.st.land.get(province as usize).copied().unwrap_or(false) {
        return Err(LandCommandError::Forbidden("HQ deployment requires controlled land".into()));
    }
    if w.army_command.army_hq_deployments.iter().any(|r| r.owner == owner && r.scope == scope) {
        return Err(LandCommandError::Conflict("army already has a deployed or withdrawing HQ".into()));
    }
    let t = w
        .training_state
        .templates
        .get(owner.index())
        .and_then(|ts| ts.get(template as usize))
        .ok_or(LandCommandError::NotFound("HQ template".into()))?;
    if let Some(error) = t.hq_requirements_error(&w.st.unit_data, &w.st.defines.army_hq) {
        return Err(LandCommandError::forbidden(error));
    }
    if t.sub_units()
        .iter()
        .filter(|&&(_, n)| n > 0)
        .any(|&(name, _)| w.st.unit_data.get(name).is_none_or(|u| u.required_dlc.iter().any(|name| !w.st.installed_dlcs.contains(name))))
    {
        return Err(LandCommandError::Forbidden("HQ subunit DLC is unavailable".into()));
    }
    let manpower = t.hq_manpower(&w.st.unit_data);
    let costs = t.equipment_costs_from(&w.st.unit_data);
    let (requisition_men, requisition_equipment) = army_hq_requisition_potential(w, host, owner, scope, template);
    let mp_owner = w.pools.manpower.get(owner.index()).copied().unwrap_or(0);
    if manpower <= 0 || mp_owner.saturating_add(requisition_men) < manpower {
        return Err(LandCommandError::insufficient("insufficient reserve or requisitionable manpower for HQ"));
    }
    for (k, &need) in costs.iter().enumerate() {
        let req_k = requisition_equipment.get(k).copied().unwrap_or(0);
        if host.template_equipment_available(w, owner.index(), template, k, true).saturating_add(req_k) < need {
            return Err(LandCommandError::insufficient(format!("insufficient reserve or requisitionable HQ equipment in slot {k}")));
        }
    }
    u16::try_from(scope.id()).map_err(|_| LandCommandError::Invalid("army ID exceeds division assignment range".into()))?;
    crate::army_abilities::army_ability_hour(w)
        .checked_add(w.st.defines.army_hq.cooldown_hours(manpower, false))
        .ok_or_else(|| LandCommandError::Invalid("HQ deployment deadline overflow".into()))?;
    Ok(())
}

pub fn army_hq_redeployment_check(
    w: &World,
    host: &dyn LandHost,
    owner: CountryId,
    scope: ArmyAbilityScope,
    division: u32,
) -> Result<(), LandCommandError> {
    let now = crate::army_abilities::army_ability_hour(w);
    let record = w
        .army_command
        .army_hq_deployments
        .iter()
        .find(|r| r.owner == owner && r.scope == scope)
        .ok_or_else(|| LandCommandError::not_found("army has no deployed HQ"))?;
    if record.division == division {
        return Err(LandCommandError::Conflict("commander is already deployed to that HQ".into()));
    }
    if record.ready_hour > now || record.withdraw_hour.is_some() {
        return Err(LandCommandError::Forbidden("HQ is deploying or withdrawing".into()));
    }
    if crate::army_abilities::army_ability_commander(w, host, owner, scope) != Some(record.commander) {
        return Err(LandCommandError::Forbidden("HQ commander is unavailable".into()));
    }
    if w.army_command.army_hq_deployments.iter().any(|r| r.division == division) {
        return Err(LandCommandError::Conflict("target HQ already has a deployed commander".into()));
    }
    let target = w
        .divisions
        .iter()
        .find(|d| d.id == division && d.owner == owner && d.strength > 0)
        .ok_or_else(|| LandCommandError::NotFound("target HQ division".into()))?;
    if target.army != NONE && target.army as u32 != scope.id() {
        return Err(LandCommandError::Forbidden("target HQ belongs to another army".into()));
    }
    if host.division_at_sea(w, division) || w.controller.get(target.loc as usize) != Some(&owner) {
        return Err(LandCommandError::Forbidden("target HQ must be on controlled land".into()));
    }
    let template =
        template_of(&w.training_state.templates, target).ok_or_else(|| LandCommandError::NotFound("target HQ template".into()))?;
    if let Some(error) = template.hq_requirements_error(&w.st.unit_data, &w.st.defines.army_hq) {
        return Err(LandCommandError::forbidden(error));
    }
    now.checked_add(aoww_types::cast::f64_to_u64((w.st.defines.army_hq.redeploy_days * 24.0).ceil().min(u64::MAX as f64)))
        .ok_or_else(|| LandCommandError::Invalid("HQ redeployment deadline overflow".into()))?;
    Ok(())
}

pub fn set_army_hq_root(w: &mut World, owner: CountryId, scope: ArmyAbilityScope, root: u32) -> Result<(), LandCommandError> {
    if root != u32::MAX && army_hq_roots(w, owner, scope).binary_search(&root).is_err() {
        return Err(LandCommandError::Forbidden("HQ root must be this army's own front line".into()));
    }
    let r = w
        .army_command
        .army_hq_deployments
        .iter_mut()
        .find(|r| r.owner == owner && r.scope == scope)
        .ok_or_else(|| LandCommandError::NotFound("HQ deployment".into()))?;
    r.root_order = root;
    Ok(())
}

pub fn deploy_army_hq(
    w: &mut World,
    host: &dyn LandHost,
    owner: CountryId,
    scope: ArmyAbilityScope,
    template: u8,
    province: u32,
) -> Result<u32, LandCommandError> {
    army_hq_deployment_check(w, host, owner, scope, template, province)?;
    let required = w
        .training_state
        .templates
        .get(owner.index())
        .and_then(|ts| ts.get(template as usize))
        .ok_or_else(|| LandCommandError::NotFound("HQ template".into()))?;
    let costs = required.equipment_costs_from(&w.st.unit_data);
    let mp_owner = w.pools.manpower.get(owner.index()).copied().unwrap_or(0);
    if mp_owner < required.hq_manpower(&w.st.unit_data)
        || costs.iter().enumerate().any(|(k, &c_k)| host.template_equipment_available(w, owner.index(), template, k, true) < c_k)
    {
        let backup = w.clone();
        if let Err(error) = requisition_army_hq(w, host, owner, scope, template) {
            *w = backup;
            return Err(error);
        }
    }
    let commander = crate::army_abilities::army_ability_commander(w, host, owner, scope)
        .ok_or_else(|| LandCommandError::Forbidden("HQ deployment requires an assigned commander".into()))?;
    let t = w
        .training_state
        .templates
        .get(owner.index())
        .and_then(|ts| ts.get(template as usize))
        .ok_or_else(|| LandCommandError::NotFound("HQ template".into()))?;
    let manpower = t.hq_manpower(&w.st.unit_data);
    let costs = t.equipment_costs_from(&w.st.unit_data);
    let kind = t.kind;
    let now = crate::army_abilities::army_ability_hour(w);
    let ready = now
        .checked_add(w.st.defines.army_hq.cooldown_hours(manpower, false))
        .ok_or_else(|| LandCommandError::Invalid("HQ deployment deadline overflow".into()))?;
    let army_id = u16::try_from(scope.id()).map_err(|_| LandCommandError::Invalid("army ID exceeds division assignment range".into()))?;
    let mut d = host.new_division(w, owner, province, kind, template);
    let id = d.id;
    d.army = army_id;
    let rank = host.leader_level(w, commander) as f64;
    let level = aoww_types::cast::f64_to_usize((rank * w.st.defines.army_hq.rank_exp_level_factor).ceil());
    d.exp = if level == 0 {
        0
    } else {
        let exp_lvl = w.st.defines.unit_exp_levels.get((level - 1).min(3)).copied().unwrap_or(0.0);
        aoww_types::cast::f32_to_u16((exp_lvl * 10_000.0).round())
    };
    let mut lots = EquipmentLots::default();
    for (k, &need) in costs.iter().enumerate() {
        let (drawn, batch) = host.draw_template_equipment(w, owner.index(), template, k, need, true);
        assert_eq!(drawn, need, "HQ validated stock is available");
        lots.merge(batch);
    }
    if let Some(mp) = w.pools.manpower_mut(owner.index()) {
        *mp -= manpower;
    }
    host.assign_named_equipment(w, id, d.strength, lots);
    w.divisions.push(d);
    if let Some(army) = w.army_command.armies.iter_mut().find(|a| a.owner == owner && a.id == scope.id()) {
        army.divisions.push(id);
    }
    let roots = army_hq_roots(w, owner, scope);
    let root_order = if roots.len() == 1 { roots.first().copied().unwrap_or(u32::MAX) } else { u32::MAX };
    w.army_command.army_hq_deployments.push(ArmyHqDeployment {
        owner: owner.raw(),
        commander,
        scope,
        division: id,
        started_hour: now,
        ready_hour: ready,
        withdraw_hour: None,
        proximity: 1,
        root_order,
    });
    w.army_command.army_hq_deployments.sort_by_key(|r| (r.owner, r.scope));
    host.refresh_template_combat_of(w, owner);
    Ok(id)
}

pub fn withdraw_army_hq(w: &mut World, host: &dyn LandHost, owner: CountryId, scope: ArmyAbilityScope) -> Result<(), LandCommandError> {
    let i = w
        .army_command
        .army_hq_deployments
        .iter()
        .position(|r| r.owner == owner && r.scope == scope)
        .ok_or_else(|| LandCommandError::NotFound("deployed HQ".into()))?;
    let dep = w.army_command.army_hq_deployments.get(i).ok_or_else(|| LandCommandError::NotFound("deployed HQ".into()))?;
    if dep.withdraw_hour.is_some() {
        return Err(LandCommandError::Conflict("HQ already withdrawing".into()));
    }
    let dep_div = dep.division;
    let d = w.divisions.iter().find(|d| d.id == dep_div).ok_or_else(|| LandCommandError::not_found("HQ division no longer exists"))?;
    let manpower = template_of(&w.training_state.templates, d)
        .ok_or_else(|| LandCommandError::not_found("HQ template unavailable"))?
        .hq_manpower(&w.st.unit_data);
    let until = crate::army_abilities::army_ability_hour(w)
        .checked_add(w.st.defines.army_hq.cooldown_hours(manpower, true))
        .ok_or_else(|| LandCommandError::Invalid("HQ withdrawal deadline overflow".into()))?;
    if let Some(dep_mut) = w.army_command.army_hq_deployments.get_mut(i) {
        dep_mut.withdraw_hour = Some(until);
    }
    crate::army_abilities::reconcile_army_abilities(w, host);
    Ok(())
}

pub fn set_army_hq_proximity(w: &mut World, owner: CountryId, scope: ArmyAbilityScope, proximity: u8) -> Result<(), LandCommandError> {
    if !(1..=3).contains(&proximity) {
        return Err(LandCommandError::Invalid("HQ proximity must be close 1, medium 2 or far 3".into()));
    }
    let r = w
        .army_command
        .army_hq_deployments
        .iter_mut()
        .find(|r| r.owner == owner && r.scope == scope)
        .ok_or_else(|| LandCommandError::NotFound("HQ deployment".into()))?;
    r.proximity = proximity;
    Ok(())
}

/// Native redeployment moves the leader to a new real unit. The old unit
/// survives with its men and equipment; no reserve resources are minted.
pub fn redeploy_army_hq(
    w: &mut World,
    host: &dyn LandHost,
    owner: CountryId,
    scope: ArmyAbilityScope,
    division: u32,
) -> Result<(), LandCommandError> {
    army_hq_redeployment_check(w, host, owner, scope, division)?;
    let now = crate::army_abilities::army_ability_hour(w);
    let ready = now + aoww_types::cast::f64_to_u64((w.st.defines.army_hq.redeploy_days * 24.0).ceil());
    let Some(record) = w.army_command.army_hq_deployments.iter_mut().find(|r| r.owner == owner && r.scope == scope) else {
        return Err(LandCommandError::not_found("army has no deployed HQ"));
    };
    record.division = division;
    record.started_hour = now;
    record.ready_hour = ready;
    let Some(d) = w.divisions.iter_mut().find(|d| d.id == division) else {
        return Err(LandCommandError::NotFound("target HQ division".into()));
    };
    d.army = aoww_types::cast::to_u16(scope.id());
    if let Some(army) = w.army_command.armies.iter_mut().find(|a| a.owner == owner && a.id == scope.id())
        && !army.divisions.contains(&division)
    {
        army.divisions.push(division);
        army.divisions.sort_unstable();
    }
    crate::army_abilities::reconcile_army_abilities(w, host);
    Ok(())
}

/// Called by the combat death path before removing the real HQ division.
/// `captor` is the opposing war participant, including volunteer receivers.
pub fn army_hq_defeat_receipt(w: &World, d: &Division, captor: u16, hour: u64) -> Option<(u16, u32, u16, u32, u64)> {
    let r = w
        .army_command
        .army_hq_deployments
        .iter()
        .find(|r| r.division == d.id && r.owner == d.owner && r.ready_hour <= hour && r.withdraw_hour.is_none())?;
    if !w.wars.at_war(r.owner, captor) || !template_of(&w.training_state.templates, d).is_some_and(|t| t.is_army_hq) {
        return None;
    }
    Some((r.owner, r.commander, captor, d.loc, hour))
}

/// One bounded BFS per HQ to its root front, shared by its army's units.
pub fn army_hq_communications_snapshot(w: &World, host: &dyn LandHost, hour: u64) -> HashMap<u32, u32> {
    let mut out = HashMap::new();
    if w.army_command.army_hq_deployments.is_empty() {
        return out;
    }
    let max = w.st.defines.army_hq.comms_max_distance;
    let n_prov = w.controller.len();
    let mut goal_stamp = Vec::new();
    let mut vis_stamp = Vec::new();
    let mut stamp: u32 = 0;
    let mut frontier = Vec::new();
    let mut next = Vec::new();
    for r in w.army_command.army_hq_deployments.iter().filter(|r| {
        r.ready_hour <= hour
            && r.withdraw_hour.is_none()
            && crate::army_abilities::army_ability_commander(w, host, CountryId(r.owner), r.scope) == Some(r.commander)
    }) {
        let Some(root) = w
            .army_command
            .battle_plans
            .iter()
            .find(|p| p.id == r.root_order && p.owner == r.owner && p.kind == LineKind::Front && p.parent.is_none())
        else {
            continue;
        };
        let Some(hq) = w.divisions.iter().find(|d| d.id == r.division && d.strength > 0) else { continue };
        if goal_stamp.is_empty() {
            goal_stamp.resize(n_prov, 0);
            vis_stamp.resize(n_prov, 0);
        }
        stamp += 1;
        for &gp in &root.path {
            if let Some(slot) = goal_stamp.get_mut(gp as usize) {
                *slot = stamp;
            }
        }
        frontier.clear();
        if let Some(slot) = vis_stamp.get_mut(hq.loc as usize) {
            *slot = stamp;
            frontier.push(hq.loc);
        }
        let mut distance = max;
        for n in 0..=max {
            if frontier.iter().any(|&p| goal_stamp.get(p as usize).copied() == Some(stamp)) {
                distance = n;
                break;
            }
            if n == max {
                break;
            }
            next.clear();
            for &p in &frontier {
                for &q in w.st.map.neighbors(p as usize) {
                    let qu = q as usize;
                    if w.st.land.get(qu).copied().unwrap_or(false)
                        && w.controller.get(qu).copied() == Some(aoww_types::CountryId(r.owner))
                        && let Some(slot) = vis_stamp.get_mut(qu)
                        && *slot != stamp
                    {
                        *slot = stamp;
                        next.push(q);
                    }
                }
            }
            if next.is_empty() {
                break;
            }
            std::mem::swap(&mut frontier, &mut next);
        }
        let members: std::collections::HashSet<u32> = w
            .army_command
            .armies
            .iter()
            .find(|a| a.owner == r.owner && a.id == r.scope.id())
            .into_iter()
            .flat_map(|a| a.divisions.iter().copied())
            .collect();
        for &id in &root.divisions {
            if members.contains(&id) {
                out.insert(id, distance);
            }
        }
    }
    out
}

pub fn army_hq_modifier_scalings(w: &World, host: &dyn LandHost, hour: u64) -> Vec<(u32, f32, f32)> {
    if !w.st.installed_dlcs.contains("Thunder at Our Gates") {
        return vec![];
    }
    let distances = army_hq_communications_snapshot(w, host, hour);
    let rules = &w.st.defines.army_hq;
    let mut out: Vec<_> = w
        .divisions
        .iter()
        .filter_map(|d| {
            let distance = distances.get(&d.id).copied();
            let leader = aoww_types::cast::f64_to_f32(rules.communications(&rules.leader_mod, distance, rules.no_hq_leader_mod));
            let ability = aoww_types::cast::f64_to_f32(rules.communications(&rules.ability, distance, rules.no_hq_ability));
            (leader != 1.0 || ability != 1.0).then_some((d.id, leader, ability))
        })
        .collect();
    out.sort_unstable_by_key(|r| r.0);
    out
}

fn army_hq_requisition_units(w: &World, host: &dyn LandHost, owner: CountryId, scope: ArmyAbilityScope) -> Vec<u32> {
    let mut ids: Vec<_> = w
        .divisions
        .iter()
        .filter(|d| {
            d.owner == owner
                && d.army as u32 == scope.id()
                && d.strength > 0
                && !host.division_at_sea(w, d.id)
                && !host.division_in_airborne_transit(w, d.id)
                && template_of(&w.training_state.templates, d).is_some_and(|t| !t.is_army_hq)
        })
        .map(|d| d.id)
        .collect();
    ids.sort_unstable();
    ids
}

fn army_hq_requisition_potential(
    w: &World,
    host: &dyn LandHost,
    owner: CountryId,
    scope: ArmyAbilityScope,
    template: u8,
) -> (i64, [i64; KINDS]) {
    let minimum = w.st.defines.army_hq.requisition_min_remaining;
    let kinds = host.named_equipment_kinds(w);
    let mut men = 0i64;
    let mut equipment = [0i64; KINDS];
    for id in army_hq_requisition_units(w, host, owner, scope) {
        let Some(d) = w.divisions.iter().find(|d| d.id == id) else {
            continue;
        };
        let Some(t) = template_of(&w.training_state.templates, d) else {
            continue;
        };
        let full_men = t.manpower_cost_from(&w.st.unit_data);
        let actual = full_men * d.strength as i64 / FULL as i64;
        let strength_floor = army_hq_requisition_strength_floor(w.st.defines.army_hq.requisition_min_remaining, &w.st.unit_data, t);
        men = men.saturating_add((actual - full_men * strength_floor as i64 / FULL as i64).max(0));
        let held = host.division_equipment_held(w, d);
        let full = t.equipment_costs_from(&w.st.unit_data);
        for (k, eq_k) in equipment.iter_mut().enumerate() {
            let a = w.equipment.named_inventory.divisions.get(&id);
            let named = a.map_or(0, |a| a.lots.0.iter().filter(|(id, _)| kinds.get(id) == Some(&k)).map(|(_, n)| *n).sum::<i64>());
            let (allowed, anonymous_ok) = host.army_hq_requisition_allowed(w, owner, template, k);
            let compatible = a.map_or(0, |a| a.lots.0.iter().filter(|(id, _)| allowed.contains(id)).map(|(_, n)| *n).sum::<i64>());
            let held_k = held.get(k).copied().unwrap_or(0);
            let full_k = full.get(k).copied().unwrap_or(0);
            let available = (held_k - aoww_types::cast::f64_to_i64((full_k as f64 * minimum).ceil())).max(0);
            let anonymous = if anonymous_ok { (held_k - named).max(0) } else { 0 };
            *eq_k = eq_k.saturating_add(available.min(anonymous.saturating_add(compatible)));
        }
    }
    (men, equipment)
}

fn requisition_army_hq(
    w: &mut World,
    host: &dyn LandHost,
    owner: CountryId,
    scope: ArmyAbilityScope,
    template: u8,
) -> Result<(), LandCommandError> {
    let c = owner.index();
    let target = w
        .training_state
        .templates
        .get(c)
        .and_then(|ts| ts.get(template as usize))
        .cloned()
        .ok_or_else(|| LandCommandError::NotFound("HQ template".into()))?;
    let costs = target.equipment_costs_from(&w.st.unit_data);
    let manpower = target.hq_manpower(&w.st.unit_data);
    let minimum = w.st.defines.army_hq.requisition_min_remaining;
    let mp_c = w.pools.manpower.get(c).copied().unwrap_or(0);
    if mp_c >= manpower && costs.iter().enumerate().all(|(k, &c_k)| host.template_equipment_available(w, c, template, k, true) >= c_k) {
        return Ok(());
    }
    host.reconcile_equipment_deficits(w);
    host.reconcile_named_divisions(w);
    let kinds = host.named_equipment_kinds(w);
    for id in army_hq_requisition_units(w, host, owner, scope) {
        let Some(d) = w.divisions.iter().find(|d| d.id == id).copied() else {
            continue;
        };
        let Some(t) = template_of(&w.training_state.templates, &d).cloned() else {
            continue;
        };
        let full = t.equipment_costs_from(&w.st.unit_data);
        for (k, &cost_k) in costs.iter().enumerate() {
            let wanted = (cost_k - host.template_equipment_available(w, c, template, k, true)).max(0);
            if wanted == 0 {
                continue;
            }
            let held = host.division_equipment_held(w, &d).get(k).copied().unwrap_or(0);
            let full_k = full.get(k).copied().unwrap_or(0);
            let capacity = (held - aoww_types::cast::f64_to_i64((full_k as f64 * minimum).ceil())).max(0);
            let mut left = wanted.min(capacity);
            let before = w.equipment.named_inventory.divisions.get(&id).map(|a| a.lots.clone()).unwrap_or_default();
            let named: i64 = before.0.iter().filter(|(model, _)| kinds.get(model) == Some(&k)).map(|(_, n)| *n).sum();
            let (allowed, anonymous_ok) = host.army_hq_requisition_allowed(w, owner, template, k);
            let anonymous = if anonymous_ok { left.min((held - named).max(0)) } else { 0 };
            if anonymous > 0 {
                let mut source = before.clone();
                let subset = source.take_anonymous_properties(k, anonymous, (held - named).max(0));
                host.lose_division_equipment_reconciled(w, id, k, anonymous, None).map_err(LandCommandError::invalid)?;
                if let Some(stock_ck) = w.equipment.stock_row_mut(c).and_then(|r| r.get_mut(k)) {
                    *stock_ck =
                        stock_ck.checked_add(anonymous).ok_or_else(|| LandCommandError::Invalid("HQ requisition stock overflow".into()))?;
                }
                if let Some(named_c) = w.equipment.named_stock_mut(c) {
                    named_c.merge(subset);
                }
                left -= anonymous;
            }
            for (&model, &count) in &before.0 {
                if left == 0 {
                    break;
                }
                if !allowed.contains(&model) {
                    continue;
                }
                let take = left.min(count);
                let mut source = before.clone();
                let subset = source.take_model_subset(model, take, count);
                host.lose_division_equipment_reconciled(w, id, k, take, Some(model)).map_err(LandCommandError::invalid)?;
                if let Some(stock_ck) = w.equipment.stock_row_mut(c).and_then(|r| r.get_mut(k)) {
                    *stock_ck =
                        stock_ck.checked_add(take).ok_or_else(|| LandCommandError::Invalid("HQ requisition stock overflow".into()))?;
                }
                if let Some(named_c) = w.equipment.named_stock_mut(c) {
                    named_c.merge(subset);
                }
                left -= take;
            }
        }
        let mp_c = w.pools.manpower.get(c).copied().unwrap_or(0);
        if mp_c < manpower {
            let full_men = t.manpower_cost_from(&w.st.unit_data);
            let current = full_men * d.strength as i64 / FULL as i64;
            let strength_floor = army_hq_requisition_strength_floor(w.st.defines.army_hq.requisition_min_remaining, &w.st.unit_data, &t);
            let floor = full_men * strength_floor as i64 / FULL as i64;
            let wanted = (manpower - mp_c).min((current - floor).max(0));
            if wanted > 0 {
                let new_strength = aoww_types::cast::to_i32(
                    (((current - wanted) as i128 * FULL as i128) / full_men.max(1) as i128).max(strength_floor as i128),
                );
                let moved = current - full_men * new_strength as i64 / FULL as i64;
                let held = host.division_equipment_held(w, &d);
                let mut after = d;
                after.strength = new_strength;
                let required = host.division_equipment_required(w, &after);
                let mut excess = [0i64; KINDS];
                for ((ex, &h), &r) in excess.iter_mut().zip(&held).zip(&required) {
                    *ex = (h - r).max(0);
                }
                let mut lots = w.equipment.named_inventory.divisions.get(&id).map(|a| a.lots.clone()).unwrap_or_default();
                host.refund_equipment(w, c, &mut lots, &held, &excess).map_err(LandCommandError::invalid)?;
                let Some(division) = w.divisions.iter_mut().find(|d| d.id == id) else {
                    return Err(LandCommandError::Invalid("requisition donor division vanished".into()));
                };
                division.strength = new_strength;
                if let Some(a) = w.equipment.division_equipment_mut(id) {
                    a.strength = new_strength;
                    a.lots = lots;
                }
                let mut missing = [0i64; KINDS];
                for ((miss, &h), &r) in missing.iter_mut().zip(&held).zip(&required) {
                    *miss = (r - h.min(r)).max(0);
                }
                if missing.iter().any(|&n| n > 0) {
                    w.equipment.set_division_deficit(id, EquipmentDeficit { division: id, strength: new_strength, missing });
                } else {
                    w.equipment.clear_division_deficit(id);
                }
                if let Some(mp) = w.pools.manpower_mut(c) {
                    *mp = mp.checked_add(moved).ok_or_else(|| LandCommandError::Invalid("HQ requisition manpower overflow".into()))?;
                }
            }
        }
    }
    w.equipment.drop_empty_division_equipment();
    let mp_c = w.pools.manpower.get(c).copied().unwrap_or(0);
    if mp_c < manpower || costs.iter().enumerate().any(|(k, &c_k)| host.template_equipment_available(w, c, template, k, true) < c_k) {
        return Err(LandCommandError::Forbidden("HQ requisition cannot meet the full native requirements".into()));
    }
    Ok(())
}

fn deployed_hq_template<'a>(w: &'a World, host: &dyn LandHost, d: &Division, hour: u64) -> Option<&'a DivisionTemplate> {
    if w.army_command.army_hq_deployments.is_empty() || !w.st.installed_dlcs.contains("Thunder at Our Gates") {
        return None;
    }
    if !w.army_command.armies.iter().any(|a| a.owner == d.owner && a.id == d.army as u32 && a.divisions.contains(&d.id)) {
        return None;
    }
    let r = w.army_command.army_hq_deployments.iter().find(|r| {
        r.owner == d.owner
            && r.scope == ArmyAbilityScope::Army(d.army as u32)
            && r.ready_hour <= hour
            && r.withdraw_hour.is_none()
            && crate::army_abilities::army_ability_commander(w, host, CountryId(r.owner), r.scope) == Some(r.commander)
    })?;
    if !w.army_command.battle_plans.iter().any(|p| {
        p.id == r.root_order && p.owner == r.owner && p.kind == LineKind::Front && p.parent.is_none() && p.divisions.contains(&d.id)
    }) {
        return None;
    }
    let hq = w.divisions.iter().find(|v| v.id == r.division && v.owner == r.owner && v.army as u32 == r.scope.id() && v.strength > 0)?;
    template_of(&w.training_state.templates, hq)
        .filter(|t| t.is_army_hq && t.hq_requirements_error(&w.st.unit_data, &w.st.defines.army_hq).is_none())
}

pub fn add_deployed_hq_modifiers(w: &World, host: &dyn LandHost, mods: &mut CountryMods, d: &Division, keys: &[&str], hour: u64) {
    let Some(t) = deployed_hq_template(w, host, d, hour) else { return };
    for (name, n) in t.sub_units().into_iter().filter(|&(_, n)| n > 0) {
        if let Some(u) = w.st.unit_data.get(name) {
            for &key in keys {
                mods.add(key, aoww_types::cast::f64_to_f32(u.deployed_leader_modifiers.get(key).copied().unwrap_or(0.0)) * n as f32);
            }
        }
    }
}

/// The existing deployed-support contract uses the native component values.
/// Exact per-key communications scaling remains unverified; this does not
/// invent a new curve or fold a command's bonuses into province modifiers.
pub fn deployed_hq_modifier(w: &World, host: &dyn LandHost, d: &Division, key: &str, hour: u64) -> f64 {
    deployed_hq_template(w, host, d, hour).map_or(0.0, |t| {
        t.sub_units()
            .into_iter()
            .filter(|&(_, n)| n > 0)
            .filter_map(|(name, n)| w.st.unit_data.get(name).and_then(|u| u.deployed_leader_modifiers.get(key)).map(|v| v * n as f64))
            .sum()
    })
}

pub fn army_hq_movement_modifiers(w: &World, host: &dyn LandHost, hour: u64) -> Vec<(u32, f32)> {
    let index = deployed_hq_index(w, host, hour);
    army_hq_movement_modifiers_with_index(w, &index)
}

pub fn army_hq_movement_modifiers_with_index(w: &World, index: &DeployedHqIndex) -> Vec<(u32, f32)> {
    if index.is_empty() {
        return Vec::new();
    }
    let mut out = w
        .divisions
        .iter()
        .filter(|d| d.strength > 0)
        .filter_map(|d| {
            let value = index.get(d)?.army_speed_factor;
            (value.is_finite() && value != 0.0).then_some((d.id, aoww_types::cast::f64_to_f32(value)))
        })
        .collect::<Vec<_>>();
    out.sort_unstable_by_key(|r| r.0);
    out
}

/// Precomputes active deployed HQ memberships and modifier terms for one simulation hour.
pub fn deployed_hq_index(w: &World, host: &dyn LandHost, hour: u64) -> DeployedHqIndex {
    if w.army_command.army_hq_deployments.is_empty() || !w.st.installed_dlcs.contains("Thunder at Our Gates") {
        return DeployedHqIndex::default();
    }
    let mut seen_army_scope = HashSet::new();
    let mut active_hqs = Vec::new();
    for r in &w.army_command.army_hq_deployments {
        let ArmyAbilityScope::Army(army_id) = r.scope else {
            continue;
        };
        if r.ready_hour <= hour
            && r.withdraw_hour.is_none()
            && crate::army_abilities::army_ability_commander(w, host, CountryId(r.owner), r.scope) == Some(r.commander)
            && seen_army_scope.insert((r.owner, army_id))
        {
            active_hqs.push(r);
        }
    }
    if active_hqs.is_empty() {
        return DeployedHqIndex::default();
    }
    let wanted_hq_ids: HashSet<u32> = active_hqs.iter().map(|r| r.division).collect();
    let mut hq_candidates = HashMap::new();
    for v in &w.divisions {
        if v.strength > 0 && wanted_hq_ids.contains(&v.id) {
            hq_candidates.entry((v.id, v.owner, v.army as u32)).or_insert(v);
        }
    }
    let mut index = DeployedHqIndex::default();
    let mut stats_by_template = HashMap::new();
    let mut army_divs = HashSet::new();
    for r in active_hqs {
        let ArmyAbilityScope::Army(army_id) = r.scope else {
            continue;
        };
        let Some(&hq) = hq_candidates.get(&(r.division, CountryId(r.owner), army_id)) else {
            continue;
        };
        let Some(t) = template_of(&w.training_state.templates, hq)
            .filter(|t| t.is_army_hq && t.hq_requirements_error(&w.st.unit_data, &w.st.defines.army_hq).is_none())
        else {
            continue;
        };
        let stats_idx = *stats_by_template.entry((hq.owner, hq.template_id)).or_insert_with(|| {
            let mut cas_damage_reduction = 0.0f32;
            let mut army_speed_factor = 0.0f64;
            let mut land_reinforce_terms = Vec::new();
            for (name, n) in t.sub_units().into_iter().filter(|&(_, n)| n > 0) {
                if let Some(u) = w.st.unit_data.get(name) {
                    cas_damage_reduction +=
                        aoww_types::cast::f64_to_f32(u.deployed_leader_modifiers.get("cas_damage_reduction").copied().unwrap_or(0.0))
                            * n as f32;
                    if let Some(v) = u.deployed_leader_modifiers.get("army_speed_factor") {
                        army_speed_factor += v * n as f64;
                    }
                    land_reinforce_terms.push(
                        aoww_types::cast::f64_to_f32(u.deployed_leader_modifiers.get("land_reinforce_rate").copied().unwrap_or(0.0))
                            * n as f32,
                    );
                }
            }
            let idx = index.stats.len();
            index.stats.push(DeployedHqStats { cas_damage_reduction, army_speed_factor, land_reinforce_terms });
            idx
        });
        army_divs.clear();
        for a in &w.army_command.armies {
            if a.owner == r.owner && a.id == army_id {
                army_divs.extend(a.divisions.iter().copied());
            }
        }
        if army_divs.is_empty() {
            continue;
        }
        for p in &w.army_command.battle_plans {
            if p.id == r.root_order && p.owner == r.owner && p.kind == LineKind::Front && p.parent.is_none() {
                for &div_id in &p.divisions {
                    if army_divs.contains(&div_id) {
                        index.entries.insert((div_id, r.owner, army_id), stats_idx);
                    }
                }
            }
        }
    }
    index
}

/// One demand path for ground supply, existing air drops and new air-drop
/// priority. Province effects keep their existing multiplicative contract;
/// command effects apply before different divisions share a province total.
pub fn division_supply_need(w: &World, host: &dyn LandHost, d: &Division, province: &[(u32, f32)], hour: u64) -> i32 {
    let base = host.supply_need_with_province_modifier(w, d, province);
    let hq = deployed_hq_modifier(w, host, d, "supply_consumption_factor", hour);
    let factor = if hq.is_finite() { (1.0 + hq).max(0.0) } else { 1.0 };
    let local = host.state_of_province(w, d.loc).map_or(1.0, |state| host.direct_state_supply_need_factor(w, state, d.owner));
    aoww_types::cast::f64_to_i32(
        (base as f64 * factor * local * crate::border_war::border_war_supply_factor(w, host, d.id)
            - host.direct_enemy_supply_grant(w, d) as f64)
            .round()
            .clamp(0.0, i32::MAX as f64),
    )
}

/// Withdrawal returns surviving men and physical holdings once the native
/// cooldown expires. A full destination stock waits instead of losing lots.
pub fn advance_army_hq(w: &mut World, host: &dyn LandHost, hour: u64) {
    if w.army_command.army_hq_deployments.is_empty() {
        return;
    }
    host.reconcile_named_divisions(w);
    let ready: Vec<_> =
        w.army_command.army_hq_deployments.iter().filter(|r| r.withdraw_hour.is_some_and(|h| h <= hour)).map(|r| r.division).collect();
    for id in ready {
        let Some(i) = w.divisions.iter().position(|d| d.id == id) else { continue };
        let Some(d) = w.divisions.get(i) else { continue };
        let c = d.owner.index();
        let held = host.division_equipment_held(w, d);
        let Some(stock_c) = w.equipment.stockpiles.get(c) else { continue };
        if held.iter().zip(stock_c.iter()).any(|(&n, &s)| s.checked_add(n).is_none()) {
            continue;
        }
        let manpower = template_of(&w.training_state.templates, d).map_or(0, |t| t.hq_manpower(&w.st.unit_data)) * d.strength.max(0) as i64
            / FULL as i64;
        let Some(mp_c) = w.pools.manpower.get(c).copied() else { continue };
        if mp_c.checked_add(manpower).is_none() {
            continue;
        }
        if let Some(stock_c_mut) = w.equipment.stock_row_mut(c) {
            for (s, &n) in stock_c_mut.iter_mut().zip(held.iter()) {
                *s += n;
            }
        }
        if let Some(a) = w.equipment.take_division_equipment(id)
            && let Some(named_c) = w.equipment.named_stock_mut(c)
        {
            named_c.merge(a.lots);
        }
        if let Some(mp) = w.pools.manpower_mut(c) {
            *mp += manpower;
        }
        w.divisions.remove(i);
        w.equipment.clear_division_deficit(id);
        for army in &mut w.army_command.armies {
            army.divisions.retain(|&d| d != id);
        }
        w.army_command.army_hq_deployments.retain(|r| r.division != id);
    }
    reconcile_army_hq(w, host);
    advance_army_hq_proximity(w, hour);
}

/// The native setting is a province distance behind the associated root.
/// Ties among legal paths use stable province order; movement still pays
/// the ordinary terrain, speed, fuel and pinning rules.
fn advance_army_hq_proximity(w: &mut World, hour: u64) {
    if w.army_command.army_hq_deployments.is_empty() {
        return;
    }
    let rows: Vec<_> = w
        .army_command
        .army_hq_deployments
        .iter()
        .filter(|r| r.ready_hour <= hour && r.withdraw_hour.is_none() && r.root_order != u32::MAX)
        .map(|r| (r.division, r.owner, r.root_order, r.proximity))
        .collect();
    if rows.is_empty() {
        return;
    }
    let div_by_id: Option<std::collections::HashMap<u32, usize>> =
        (rows.len() > 2).then(|| w.divisions.iter().enumerate().filter(|(_, d)| d.strength > 0).map(|(i, d)| (d.id, i)).collect());
    let plan_by_key: Option<std::collections::HashMap<(u32, u16), usize>> = (rows.len() > 2).then(|| {
        let mut map = std::collections::HashMap::new();
        for (i, p) in w.army_command.battle_plans.iter().enumerate() {
            if p.kind == LineKind::Front {
                map.entry((p.id, p.owner)).or_insert(i);
            }
        }
        map
    });
    let mut dist_stamp: Vec<u32> = Vec::new();
    let mut dist_val: Vec<u8> = Vec::new();
    let mut stamp: u32 = 0;
    let mut path_stamp: Vec<u32> = Vec::new();
    let mut path_first: Vec<u32> = Vec::new();
    let mut p_stamp: u32 = 0;
    let mut frontier: Vec<u32> = Vec::new();
    let mut next_frontier: Vec<u32> = Vec::new();
    let mut queue: std::collections::VecDeque<u32> = std::collections::VecDeque::new();
    for (id, owner, root, proximity) in rows {
        let index = match &div_by_id {
            Some(map) => map.get(&id).copied(),
            None => w.divisions.iter().position(|d| d.id == id && d.strength > 0),
        };
        let Some(index) = index else {
            continue;
        };
        let Some(d) = w.divisions.get(index) else {
            continue;
        };
        if d.next != NO_HOP && w.controller.get(d.next as usize) == Some(&aoww_types::CountryId(owner)) {
            continue;
        }
        let plan_idx = match &plan_by_key {
            Some(map) => map.get(&(root, owner)).copied(),
            None => w.army_command.battle_plans.iter().position(|p| p.id == root && p.owner == owner && p.kind == LineKind::Front),
        };
        let Some(plan_idx) = plan_idx else {
            continue;
        };
        if dist_stamp.is_empty() {
            let n = w.controller.len();
            dist_stamp.resize(n, 0);
            dist_val.resize(n, 0);
        }
        stamp += 1;
        frontier.clear();
        let Some(plan) = w.army_command.battle_plans.get(plan_idx) else {
            continue;
        };
        for &p in &plan.path {
            let pu = p as usize;
            if w.st.land.get(pu).copied().unwrap_or(false)
                && w.controller.get(pu).copied() == Some(aoww_types::CountryId(owner))
                && let Some(st_slot) = dist_stamp.get_mut(pu)
                && *st_slot != stamp
            {
                *st_slot = stamp;
                if let Some(v_slot) = dist_val.get_mut(pu) {
                    *v_slot = 0;
                }
                frontier.push(p);
            }
        }
        for distance in 1..=proximity {
            next_frontier.clear();
            for &p in &frontier {
                for &q in w.st.map.neighbors(p as usize) {
                    let qu = q as usize;
                    if w.st.land.get(qu).copied().unwrap_or(false)
                        && w.controller.get(qu).copied() == Some(aoww_types::CountryId(owner))
                        && let Some(st_slot) = dist_stamp.get_mut(qu)
                        && *st_slot != stamp
                    {
                        *st_slot = stamp;
                        if let Some(v_slot) = dist_val.get_mut(qu) {
                            *v_slot = distance;
                        }
                        next_frontier.push(q);
                    }
                }
            }
            std::mem::swap(&mut frontier, &mut next_frontier);
        }
        let Some(current) = w.divisions.get(index).map(|d| d.loc) else {
            continue;
        };
        if dist_stamp.get(current as usize).copied() == Some(stamp) && dist_val.get(current as usize).copied() == Some(proximity) {
            if let Some(d_mut) = w.divisions.get_mut(index) {
                d_mut.next = NO_HOP;
                d_mut.progress_m = 0;
            }
            continue;
        }
        if frontier.is_empty() {
            continue;
        }
        if path_stamp.is_empty() {
            let n = w.controller.len();
            path_stamp.resize(n, 0);
            path_first.resize(n, 0);
        }
        p_stamp += 1;
        if let Some(slot) = path_stamp.get_mut(current as usize) {
            *slot = p_stamp;
        }
        if let Some(slot) = path_first.get_mut(current as usize) {
            *slot = NO_HOP;
        }
        queue.clear();
        queue.push_back(current);
        let mut hop = None;
        while let Some(p) = queue.pop_front() {
            if dist_stamp.get(p as usize).copied() == Some(stamp) && dist_val.get(p as usize).copied() == Some(proximity) {
                hop = path_first.get(p as usize).copied();
                break;
            }
            let p_first = path_first.get(p as usize).copied().unwrap_or(NO_HOP);
            for &q in w.st.map.neighbors(p as usize) {
                let qu = q as usize;
                if w.st.land.get(qu).copied().unwrap_or(false)
                    && w.controller.get(qu).copied() == Some(aoww_types::CountryId(owner))
                    && let Some(st_slot) = path_stamp.get_mut(qu)
                    && *st_slot != p_stamp
                {
                    *st_slot = p_stamp;
                    if let Some(f_slot) = path_first.get_mut(qu) {
                        *f_slot = if p == current { q } else { p_first };
                    }
                    queue.push_back(q);
                }
            }
        }
        if let Some(next) = hop.filter(|&p| p != NO_HOP)
            && let Some(d) = w.divisions.get_mut(index)
        {
            d.manual = true;
            d.next = next;
            d.progress_m = 0;
        }
    }
}

pub fn army_hq_hourly_work(w: &World) -> bool {
    if w.army_command.army_hq_deployments.is_empty() {
        return false;
    }
    let hour = crate::army_abilities::army_ability_hour(w);
    let mut div_by_id: Option<std::collections::HashMap<u32, usize>> = None;
    let mut plan_by_key: Option<std::collections::HashMap<(u32, u16), usize>> = None;
    let mut dist_stamp: Vec<u32> = Vec::new();
    let mut dist_val: Vec<u8> = Vec::new();
    let mut stamp: u32 = 0;
    let mut frontier: Vec<u32> = Vec::new();
    let mut next_frontier: Vec<u32> = Vec::new();
    let use_index = w.army_command.army_hq_deployments.len() > 2;
    for r in &w.army_command.army_hq_deployments {
        if !(r.withdraw_hour.is_none() && r.root_order != u32::MAX && r.ready_hour <= hour) {
            continue;
        }
        let d = if use_index {
            let map = div_by_id.get_or_insert_with(|| w.divisions.iter().enumerate().map(|(i, d)| (d.id, i)).collect());
            map.get(&r.division).and_then(|&i| w.divisions.get(i))
        } else {
            w.divisions.iter().find(|d| d.id == r.division)
        };
        let Some(d) = d else {
            continue;
        };
        if d.next != NO_HOP {
            return true;
        }
        let plan = if use_index {
            let map = plan_by_key.get_or_insert_with(|| {
                let mut m = std::collections::HashMap::new();
                for (i, p) in w.army_command.battle_plans.iter().enumerate() {
                    m.entry((p.id, p.owner)).or_insert(i);
                }
                m
            });
            map.get(&(r.root_order, r.owner)).and_then(|&i| w.army_command.battle_plans.get(i))
        } else {
            w.army_command.battle_plans.iter().find(|p| p.id == r.root_order && p.owner == r.owner)
        };
        let Some(plan) = plan else {
            continue;
        };
        if dist_stamp.is_empty() {
            let n = w.controller.len();
            dist_stamp.resize(n, 0);
            dist_val.resize(n, 0);
        }
        stamp += 1;
        frontier.clear();
        for &p in &plan.path {
            let pu = p as usize;
            if w.st.land.get(pu).copied().unwrap_or(false)
                && w.controller.get(pu).copied() == Some(aoww_types::CountryId(r.owner))
                && let Some(st_slot) = dist_stamp.get_mut(pu)
                && *st_slot != stamp
            {
                *st_slot = stamp;
                if let Some(v_slot) = dist_val.get_mut(pu) {
                    *v_slot = 0;
                }
                frontier.push(p);
            }
        }
        for distance in 1..=r.proximity {
            next_frontier.clear();
            for &p in &frontier {
                for &q in w.st.map.neighbors(p as usize) {
                    let qu = q as usize;
                    if w.st.land.get(qu).copied().unwrap_or(false)
                        && w.controller.get(qu).copied() == Some(aoww_types::CountryId(r.owner))
                        && let Some(st_slot) = dist_stamp.get_mut(qu)
                        && *st_slot != stamp
                    {
                        *st_slot = stamp;
                        if let Some(v_slot) = dist_val.get_mut(qu) {
                            *v_slot = distance;
                        }
                        next_frontier.push(q);
                    }
                }
            }
            std::mem::swap(&mut frontier, &mut next_frontier);
        }
        if !frontier.is_empty()
            && !(dist_stamp.get(d.loc as usize).copied() == Some(stamp) && dist_val.get(d.loc as usize).copied() == Some(r.proximity))
        {
            return true;
        }
    }
    false
}

pub fn reconcile_army_hq(w: &mut World, host: &dyn LandHost) {
    let records = std::mem::take(&mut w.army_command.army_hq_deployments);
    w.army_command.army_hq_deployments = records
        .into_iter()
        .filter(|r| {
            crate::army_abilities::army_ability_commander(w, host, CountryId(r.owner), r.scope) == Some(r.commander)
                && w.divisions.iter().any(|d| {
                    d.id == r.division
                        && d.owner == r.owner
                        && d.strength > 0
                        && template_of(&w.training_state.templates, d).is_some_and(|t| t.is_army_hq)
                })
        })
        .map(|mut r| {
            if army_hq_roots(w, CountryId(r.owner), r.scope).binary_search(&r.root_order).is_err() {
                r.root_order = u32::MAX;
            }
            r
        })
        .collect();
    crate::army_abilities::reconcile_army_abilities(w, host);
}

pub fn army_hq_valid(w: &World, host: &dyn LandHost) -> bool {
    w.army_command.army_hq_deployments.pairs().all(|r| (r[0].owner, r[0].scope) < (r[1].owner, r[1].scope))
        && w.army_command.army_hq_deployments.iter().all(|r| {
            (1..=3).contains(&r.proximity)
                && r.started_hour <= r.ready_hour
                && (r.root_order == u32::MAX || army_hq_roots(w, CountryId(r.owner), r.scope).binary_search(&r.root_order).is_ok())
                && r.withdraw_hour.is_none_or(|h| h >= r.started_hour)
                && crate::army_abilities::army_ability_commander(w, host, CountryId(r.owner), r.scope) == Some(r.commander)
                && w.divisions.iter().any(|d| {
                    d.id == r.division
                        && d.owner == r.owner
                        && d.strength > 0
                        && d.army as u32 == r.scope.id()
                        && template_of(&w.training_state.templates, d)
                            .is_some_and(|t| t.hq_requirements_error(&w.st.unit_data, &w.st.defines.army_hq).is_none())
                })
        })
}

pub fn state_army_hq(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.army_command.army_hq_deployments);
}
