//! Paid army/group abilities bound to a real commander, with native-hour expiry.
use crate::{LandCommandError, LandHost};
use aoww_data::army_ability_data::ArmyAbilityDef;
use aoww_data::characters::Character;
use aoww_data::modifiers::CountryMods;
use aoww_save::Bin;
use aoww_tactics::land_combat::AbilityMarch;
use aoww_types::{CountryId, NONE, cast};
pub use aoww_world::state::army_abilities::{ActiveArmyAbility, ArmyAbilityScope};
use aoww_world::state::division_template::DivisionTemplate;
use aoww_world::types::Division;
use aoww_world::{ArmyCommandState, World, template_of};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArmyAbilityActivationPlan {
    pub commander: u32,
    pub battalions: u32,
    pub cost_cp: i32,
    pub started_hour: u64,
    pub expires_hour: u64,
    pub cooldown_until_hour: u64,
    pub next_charge_hour: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AbilityCombatModifiers {
    pub offence: f32,
    pub defence: f32,
    pub breakthrough: f32,
    pub entrenchment: f32,
    pub land_reinforce_rate: f32,
    pub casualty_trickleback: f32,
    pub org_damage: f32,
    pub str_damage: f32,
    pub cannot_retreat_attacking: bool,
    pub cannot_retreat_defending: bool,
    /// Engine rules (docs/land.md#ability-modifiers): river and fort attack.
    pub river_attack: f32,
    pub fort_attack: f32,
    pub river_crossing: f32,
    pub fortification_damage: f32,
    pub fortification_collateral: f32,
    pub previous_battle: Option<u32>,
}

fn army_ability_scope_summary(
    army_command: &ArmyCommandState,
    templates: &[Vec<DivisionTemplate>],
    divisions: &[Division],
    owner: CountryId,
    scope: ArmyAbilityScope,
    count_battalions: bool,
) -> (Vec<u32>, u32) {
    let mut valid_pairs = HashSet::new();
    match scope {
        ArmyAbilityScope::Army(id) => {
            for a in &army_command.armies {
                if a.owner == owner && a.id == id {
                    for &div_id in &a.divisions {
                        valid_pairs.insert((a.id, div_id));
                    }
                }
            }
        }
        ArmyAbilityScope::Group(id) => {
            if let Some(g) = army_command.army_groups.iter().find(|g| g.owner == owner && g.id == id) {
                for a in &army_command.armies {
                    if a.owner == owner && g.armies.contains(&a.id) {
                        for &div_id in &a.divisions {
                            valid_pairs.insert((a.id, div_id));
                        }
                    }
                }
            }
        }
    }
    if valid_pairs.is_empty() {
        return (Vec::new(), 0);
    }
    let owner_templates = count_battalions.then(|| templates.get(owner.index())).flatten();
    let mut ids = Vec::new();
    let mut battalions = 0u32;
    for d in divisions {
        if d.owner == owner && d.strength > 0 && d.army != NONE && valid_pairs.contains(&(d.army as u32, d.id)) {
            ids.push(d.id);
            if count_battalions {
                let count = owner_templates
                    .and_then(|t| t.get(d.template_id as usize))
                    .map_or(0, |t| t.sub_units().iter().map(|&(_, count)| count).sum());
                battalions = battalions.saturating_add(count);
            }
        }
    }
    ids.sort_unstable();
    ids.dedup();
    (ids, battalions)
}

fn scope_strength(paid_battalions: u32, current_battalions: u32) -> f32 {
    cast::f64_to_f32((f64::from(paid_battalions) / f64::from(current_battalions.max(1))).min(1.0))
}

fn close_army_ability(abilities: &BTreeMap<String, ArmyAbilityDef>, activations: &mut [ActiveArmyAbility], i: usize, hour: u64) {
    let Some(r) = activations.get_mut(i) else { return };
    let cooldown = abilities.get(&r.ability).map_or(0, |d| d.cooldown);
    r.expires_hour = hour.max(r.started_hour + 1);
    r.cooldown_until_hour = r.expires_hour.saturating_add(cooldown);
    r.next_charge_hour = 0;
}

fn army_ability_records_structurally_valid(
    now: u64,
    n_countries: usize,
    activations: &[ActiveArmyAbility],
    characters: &[Character],
    abilities: &BTreeMap<String, ArmyAbilityDef>,
) -> bool {
    !activations.windows(2).any(|w| matches!(w, [a, b] if (a.owner, a.scope, &a.ability) >= (b.owner, b.scope, &b.ability)))
        && activations.iter().all(|r| {
            (r.owner as usize) < n_countries
                && characters
                    .get(r.commander as usize)
                    .and_then(|c| c.leader.as_ref())
                    .is_some_and(|l| matches!(l.rank.as_str(), "corps_commander" | "field_marshal"))
                && r.scope.id() != 0
                && r.started_hour <= now
                && r.started_hour < r.expires_hour
                && r.expires_hour <= r.cooldown_until_hour
                && r.paid_battalions > 0
                && abilities.get(&r.ability).is_some_and(|d| {
                    d.runtime_supported(&r.ability)
                        && if d.is_toggle() {
                            // Open: no end and a pending charge within a day. Closed: the cooldown after its end.
                            (r.next_charge_hour > r.started_hour
                                && r.next_charge_hour <= now.max(r.started_hour) + 24
                                && r.expires_hour == u64::MAX
                                && r.cooldown_until_hour == u64::MAX)
                                || (r.next_charge_hour == 0
                                    && r.expires_hour < u64::MAX
                                    && r.cooldown_until_hour - r.expires_hour == d.cooldown)
                        } else {
                            r.next_charge_hour == 0
                                && u64::try_from(d.duration).ok() == Some(r.expires_hour - r.started_hour)
                                && r.cooldown_until_hour - r.expires_hour == d.cooldown
                        }
                })
        })
}

/// Each paid ability contributes its strongest valid scope once per division.
pub fn ability_combat_snapshot(w: &World, host: &dyn LandHost, hour: u64) -> Vec<(u32, AbilityCombatModifiers)> {
    ability_combat_snapshot_with_distances(w, host, hour, None)
}

pub fn ability_combat_snapshot_with_distances(
    w: &World,
    host: &dyn LandHost,
    hour: u64,
    precomputed_distances: Option<&HashMap<u32, u32>>,
) -> Vec<(u32, AbilityCombatModifiers)> {
    if w.army_command.army_ability_activations.is_empty() {
        return Vec::new();
    }
    let mut scope_cache = BTreeMap::<(u16, ArmyAbilityScope), (Vec<u32>, u32)>::new();
    let mut strengths = BTreeMap::<(u32, &str), f32>::new();
    for record in &w.army_command.army_ability_activations {
        if hour < record.started_hour || hour >= record.expires_hour || !army_ability_source_valid(w, host, record) {
            continue;
        }
        let (ids, battalions) = scope_cache.entry((record.owner, record.scope)).or_insert_with(|| {
            army_ability_scope_summary(
                &w.army_command,
                &w.training_state.templates,
                &w.divisions,
                CountryId(record.owner),
                record.scope,
                true,
            )
        });
        let strength = scope_strength(record.paid_battalions, *battalions);
        if strength <= 0.0 {
            continue;
        }
        for &id in ids.iter() {
            strengths.entry((id, &record.ability)).and_modify(|s| *s = s.max(strength)).or_insert(strength);
        }
    }
    if strengths.is_empty() {
        return Vec::new();
    }
    let has_thunder = w.st.installed_dlcs.contains("Thunder at Our Gates");
    let owned_distances;
    let distances = if !has_thunder {
        None
    } else if let Some(d) = precomputed_distances {
        Some(d)
    } else {
        owned_distances = crate::army_hq::army_hq_communications_snapshot(w, host, hour);
        Some(&owned_distances)
    };
    let rules = &w.st.defines.army_hq;
    let mut out = BTreeMap::<u32, AbilityCombatModifiers>::new();
    for ((id, ability), strength) in strengths {
        let Some(def) = w.st.border_war_traits.abilities.get(ability) else {
            continue;
        };
        let scale = if let Some(dists) = distances {
            let dist = dists.get(&id).copied();
            cast::f64_to_f32(rules.communications(&rules.ability, dist, rules.no_hq_ability))
        } else {
            1.0
        };
        let strength = strength * scale;
        let row = out.entry(id).or_insert_with(|| AbilityCombatModifiers {
            previous_battle: (!w.army_command.land_reserve_front.is_empty())
                .then(|| {
                    w.army_command
                        .land_reserve_front
                        .binary_search_by_key(&id, |r| r.0)
                        .ok()
                        .and_then(|i| w.army_command.land_reserve_front.get(i).map(|r| r.1))
                })
                .flatten(),
            ..Default::default()
        });
        let value = |key: &str| def.modifiers.get(key).copied().map_or(0.0, cast::f64_to_f32) * strength;
        row.offence += value("offence");
        row.defence += value("defence");
        row.breakthrough += value("breakthrough_factor");
        row.entrenchment += value("combat_entrenchment");
        row.land_reinforce_rate += value("land_reinforce_rate");
        row.casualty_trickleback += value("casualty_trickleback");
        row.org_damage += value("org_damage_multiplier");
        row.str_damage += value("str_damage_multiplier");
        row.cannot_retreat_attacking |= value("cannot_retreat_while_attacking") > 0.0;
        row.cannot_retreat_defending |= value("cannot_retreat_while_defending") > 0.0;
        row.river_attack += value("river_attack");
        row.fort_attack += value("fort_attack");
        row.river_crossing += value("river_crossing_factor");
        row.fortification_damage += value("fortification_damage");
        row.fortification_collateral += value("fortification_collateral_chance");
    }
    out.into_iter().collect()
}

pub fn army_ability_hour(w: &World) -> u64 {
    w.event_queue.script_military_hour.unwrap_or(w.day as u64 * 24)
}

pub fn army_ability_commander(w: &World, host: &dyn LandHost, owner: CountryId, scope: ArmyAbilityScope) -> Option<u32> {
    let commander = match scope {
        ArmyAbilityScope::Army(id) => w.army_command.armies.iter().find(|a| a.owner == owner && a.id == id)?.general?,
        ArmyAbilityScope::Group(id) => w.army_command.army_groups.iter().find(|g| g.owner == owner && g.id == id)?.marshal?,
    };
    if !host.army_leader_available(w, owner, commander) {
        return None;
    }
    if matches!(scope, ArmyAbilityScope::Group(_))
        && !w.people.character_data.characters.get(commander as usize)?.leader.as_ref()?.is_field_marshal()
    {
        return None;
    }
    Some(commander)
}

pub fn army_ability_battalions(w: &World, owner: CountryId, scope: ArmyAbilityScope) -> u32 {
    army_ability_scope_summary(&w.army_command, &w.training_state.templates, &w.divisions, owner, scope, true).1
}

pub fn army_ability_cost(w: &World, host: &dyn LandHost, owner: CountryId, scope: ArmyAbilityScope, ability: &str) -> Option<i32> {
    let definition = w.st.border_war_traits.abilities.get(ability)?;
    let commander = army_ability_commander(w, host, owner, scope)?;
    let factor = w.countries.country_mods.get(owner.index())?.command_abilities_cost_factor as f64
        + army_ability_personal_modifier(w, host, commander, "command_abilities_cost_factor");
    Some(cast::f64_to_i32(
        (definition.cost * f64::from(army_ability_battalions(w, owner, scope)) * (1.0 + factor).max(0.0) * 100.0)
            .round()
            .clamp(0.0, f64::from(i32::MAX)),
    ))
}

pub fn army_ability_activation_check(
    w: &World,
    host: &dyn LandHost,
    owner: CountryId,
    scope: ArmyAbilityScope,
    ability: &str,
) -> Result<ArmyAbilityActivationPlan, LandCommandError> {
    let definition =
        w.st.border_war_traits.abilities.get(ability).ok_or_else(|| LandCommandError::not_found("ability definition is unavailable"))?;
    if !definition.runtime_supported(ability) {
        return Err(LandCommandError::Invalid("ability has unsupported runtime effects or HQ requirements".into()));
    }
    let commander = army_ability_commander(w, host, owner, scope)
        .ok_or_else(|| LandCommandError::Forbidden("command has no available recruited army leader".into()))?;
    if definition.requires_deployed_hq && !army_ability_has_ready_hq(w, host, owner, scope, army_ability_hour(w)) {
        return Err(LandCommandError::Forbidden("ability requires a deployed and ready HQ in this command".into()));
    }
    if !unit_leader_has_scoped_ability(w, host, owner, scope, commander, ability) {
        return Err(LandCommandError::Forbidden("commander has not unlocked this ability".into()));
    }
    if crate::border_war::character_in_border_war(w, host, commander) {
        return Err(LandCommandError::Forbidden("border war commanders cannot activate this ability".into()));
    }
    if army_ability_personal_modifier(w, host, commander, "cannot_use_abilities") > 0.0 {
        return Err(LandCommandError::Forbidden("commander cannot use abilities while sick, wounded or reassigned".into()));
    }
    if host.character_scope_trigger(w, &definition.allowed, owner, commander) != Some(true) {
        return Err(LandCommandError::Invalid("ability allowed condition is false or unsupported".into()));
    }
    let battalions = army_ability_battalions(w, owner, scope);
    if battalions == 0 {
        return Err(LandCommandError::Forbidden("command contains no deployed battalions".into()));
    }
    let now = army_ability_hour(w);
    let members = army_ability_scope_divisions(w, owner, scope);
    for r in &w.army_command.army_ability_activations {
        if r.owner != owner || r.ability != ability || !army_ability_source_valid(w, host, r) {
            continue;
        }
        if r.scope == scope && now < r.cooldown_until_hour {
            return Err(if now < r.expires_hour {
                LandCommandError::Conflict("ability is already active".into())
            } else {
                LandCommandError::Forbidden("ability is in cooldown".into())
            });
        }
        if now < r.expires_hour && army_ability_scope_divisions(w, owner, r.scope).iter().any(|id| members.binary_search(id).is_ok()) {
            return Err(LandCommandError::Conflict("ability is already active in an overlapping army or army group".into()));
        }
    }
    let cost_cp =
        army_ability_cost(w, host, owner, scope, ability).ok_or_else(|| LandCommandError::Invalid("ability cost is unavailable".into()))?;
    if w.experience.command_power.get(owner.index()).copied().unwrap_or(0) < cost_cp {
        return Err(LandCommandError::Insufficient("command power for ability".into()));
    }
    // A toggle stays open until closed; it pays again every 24 hours.
    let (expires_hour, cooldown_until_hour, next_charge_hour) = if definition.is_toggle() {
        (u64::MAX, u64::MAX, now + 24)
    } else {
        let expires_hour = u64::try_from(definition.duration)
            .ok()
            .and_then(|d| now.checked_add(d))
            .ok_or_else(|| LandCommandError::Invalid("ability expiry overflow".into()))?;
        (
            expires_hour,
            expires_hour.checked_add(definition.cooldown).ok_or_else(|| LandCommandError::Invalid("ability cooldown overflow".into()))?,
            0,
        )
    };
    Ok(ArmyAbilityActivationPlan { commander, battalions, cost_cp, started_hour: now, expires_hour, cooldown_until_hour, next_charge_hour })
}

/// Engine rule (docs/land.md#toggle-abilities): only an open toggle can be closed.
pub fn army_ability_cancel_check(w: &World, owner: CountryId, scope: ArmyAbilityScope, ability: &str) -> Result<usize, LandCommandError> {
    w.army_command
        .army_ability_activations
        .iter()
        .position(|r| r.owner == owner && r.scope == scope && r.ability == ability && r.next_charge_hour > 0)
        .ok_or_else(|| LandCommandError::not_found("no open toggle ability to close"))
}

pub fn army_ability_strength(w: &World, host: &dyn LandHost, r: &ActiveArmyAbility, hour: u64) -> f32 {
    if hour < r.started_hour || hour >= r.expires_hour || !army_ability_source_valid(w, host, r) {
        return 0.0;
    }
    let current = army_ability_battalions(w, CountryId(r.owner), r.scope);
    scope_strength(r.paid_battalions, current)
}

pub fn unit_leader_has_ability(w: &World, host: &dyn LandHost, commander: u32, ability: &str) -> bool {
    // Native RAJ_abilities quinine is unlocked by OWNER.has_quinine,
    // rather than a trait/HQ has_ability clause. Activation still checks
    // the original allowed tree and pays the existing scope bill.
    if ability == "quinine" {
        let owner = host.character_country(w, commander);
        return w.st.border_war_traits.abilities.get(ability).is_some_and(|d| d.runtime_supported(ability))
            && w.people.character_data.characters.get(commander as usize).and_then(|c| c.leader.as_ref()).is_some()
            && w.script_vars.flags.get(owner.index()).is_some_and(|flags| flags.contains("has_quinine"));
    }
    if matches!(ability, "force_attack" | "last_stand" | "staff_office_plan") {
        return w.st.border_war_traits.abilities.contains_key(ability)
            && w.people
                .character_data
                .characters
                .get(commander as usize)
                .and_then(|c| c.leader.as_ref())
                .is_some_and(|l| matches!(l.rank.as_str(), "corps_commander" | "field_marshal"));
    }
    w.st.border_war_traits.abilities.contains_key(ability)
        && army_ability_traits(w, host, commander)
            .iter()
            .any(|name| w.st.border_war_traits.traits.get(*name).is_some_and(|t| t.enabled_abilities.contains(ability)))
        || (w.st.border_war_traits.abilities.contains_key(ability)
            && w.army_command.army_hq_deployments.iter().any(|record| {
                record.commander == commander
                    && army_hq_enables_ability(w, host, CountryId(record.owner), record.scope, commander, ability, army_ability_hour(w))
            }))
}

pub fn unit_leader_leading_army_group(w: &World, host: &dyn LandHost, commander: u32) -> bool {
    w.army_command.army_groups.iter().any(|g| g.marshal == Some(commander) && host.army_leader_available(w, CountryId(g.owner), commander))
}

pub fn activate_army_ability(
    w: &mut World,
    host: &dyn LandHost,
    owner: CountryId,
    scope: ArmyAbilityScope,
    ability: &str,
) -> Result<(), LandCommandError> {
    let plan = army_ability_activation_check(w, host, owner, scope, ability)?;
    host.advance_air_invasion_preparation(w, plan.started_hour);
    w.experience.spend_command_power(owner.index(), plan.cost_cp);
    reconcile_army_abilities(w, host);
    w.army_command.army_ability_activations.push(ActiveArmyAbility {
        owner: owner.raw(),
        commander: plan.commander,
        scope,
        ability: ability.into(),
        started_hour: plan.started_hour,
        expires_hour: plan.expires_hour,
        cooldown_until_hour: plan.cooldown_until_hour,
        paid_battalions: plan.battalions,
        next_charge_hour: plan.next_charge_hour,
    });
    w.army_command.army_ability_activations.sort_by(|a, b| (a.owner, a.scope, &a.ability).cmp(&(b.owner, b.scope, &b.ability)));
    Ok(())
}

/// Closing never refunds; the ability's cooldown starts now.
pub fn cancel_army_ability(
    w: &mut World,
    host: &dyn LandHost,
    owner: CountryId,
    scope: ArmyAbilityScope,
    ability: &str,
) -> Result<(), LandCommandError> {
    let i = army_ability_cancel_check(w, owner, scope, ability)?;
    let now = army_ability_hour(w);
    close_army_ability(&w.st.border_war_traits.abilities, &mut w.army_command.army_ability_activations, i, now);
    // Without a cooldown nothing of it remains, even within its opening hour.
    if w.army_command.army_ability_activations.get(i).is_some_and(|r| r.cooldown_until_hour == r.expires_hour) {
        w.army_command.army_ability_activations.remove(i);
    }
    reconcile_army_abilities(w, host);
    Ok(())
}

/// Active values of `keys` per division: each paid ability counts its
/// strongest valid scope once, as in `ability_combat_snapshot`.
pub fn ability_values_by_division(w: &World, host: &dyn LandHost, keys: &[&str], hour: u64) -> BTreeMap<u32, Vec<f32>> {
    if w.army_command.army_ability_activations.is_empty() {
        return BTreeMap::new();
    }
    let mut scope_cache = BTreeMap::<(u16, ArmyAbilityScope), (Vec<u32>, u32)>::new();
    let mut strengths = BTreeMap::<(u32, &str), f32>::new();
    for record in &w.army_command.army_ability_activations {
        if hour < record.started_hour || hour >= record.expires_hour || !army_ability_source_valid(w, host, record) {
            continue;
        }
        let (ids, battalions) = scope_cache.entry((record.owner, record.scope)).or_insert_with(|| {
            army_ability_scope_summary(
                &w.army_command,
                &w.training_state.templates,
                &w.divisions,
                CountryId(record.owner),
                record.scope,
                true,
            )
        });
        let strength = scope_strength(record.paid_battalions, *battalions);
        if strength <= 0.0 {
            continue;
        }
        for &id in ids.iter() {
            strengths.entry((id, &record.ability)).and_modify(|s| *s = s.max(strength)).or_insert(strength);
        }
    }
    let mut out = BTreeMap::<u32, Vec<f32>>::new();
    for ((id, ability), strength) in strengths {
        let Some(def) = w.st.border_war_traits.abilities.get(ability) else {
            continue;
        };
        let values = keys.iter().map(|key| def.modifiers.get(*key).copied().map_or(0.0, cast::f64_to_f32) * strength).collect::<Vec<_>>();
        if values.iter().all(|&v| v == 0.0) {
            continue;
        }
        let row = out.entry(id).or_insert_with(|| vec![0.0; keys.len()]);
        for (sum, value) in row.iter_mut().zip(values) {
            *sum += value;
        }
    }
    out
}

/// Engine rule (docs/land.md#ability-modifiers): the hourly march and
/// supply effects of active abilities, sorted by division ID.
pub fn ability_march_snapshot(w: &World, host: &dyn LandHost, hour: u64) -> Vec<(u32, AbilityMarch)> {
    if w.army_command.army_ability_activations.is_empty() {
        return Vec::new();
    }
    let keys = ["org_loss_when_moving", "dont_lose_dig_in_on_attack", "heat_attrition_factor", "attrition"];
    let mut scope_cache = BTreeMap::<(u16, ArmyAbilityScope), (Vec<u32>, u32)>::new();
    let mut strengths = BTreeMap::<(u32, &str), f32>::new();
    let mut supplied_until = BTreeMap::<u32, u64>::new();
    for record in &w.army_command.army_ability_activations {
        if hour < record.started_hour || hour >= record.expires_hour || !army_ability_source_valid(w, host, record) {
            continue;
        }
        let (ids, battalions) = scope_cache.entry((record.owner, record.scope)).or_insert_with(|| {
            army_ability_scope_summary(
                &w.army_command,
                &w.training_state.templates,
                &w.divisions,
                CountryId(record.owner),
                record.scope,
                true,
            )
        });
        let strength = scope_strength(record.paid_battalions, *battalions);
        if strength <= 0.0 {
            continue;
        }
        for &id in ids.iter() {
            strengths.entry((id, &record.ability)).and_modify(|s| *s = s.max(strength)).or_insert(strength);
        }
        if let Some(def) = w.st.border_war_traits.abilities.get(&record.ability) {
            // The grace hours and a one-time `supply_units` both keep the scope supplied.
            let grace = def
                .modifiers
                .get("no_supply_grace")
                .copied()
                .filter(|g| g.is_finite() && *g > 0.0)
                .map_or(0, |g| cast::f64_to_u64(g.round()));
            let hours = grace.max(def.supply_hours);
            if hours > 0 {
                let until = record.started_hour.saturating_add(hours);
                for &id in ids.iter() {
                    supplied_until.entry(id).and_modify(|u| *u = (*u).max(until)).or_insert(until);
                }
            }
        }
    }
    let mut out = BTreeMap::<u32, AbilityMarch>::new();
    let mut per_id_vals = BTreeMap::<u32, [f32; 4]>::new();
    for ((id, ability), strength) in strengths {
        let Some(def) = w.st.border_war_traits.abilities.get(ability) else {
            continue;
        };
        let values = keys.map(|k| def.modifiers.get(k).copied().map_or(0.0, cast::f64_to_f32) * strength);
        if values.iter().all(|&v| v == 0.0) {
            continue;
        }
        let sum = per_id_vals.entry(id).or_insert([0.0; 4]);
        for (dst, src) in sum.iter_mut().zip(values) {
            *dst += src;
        }
    }
    for (id, v) in per_id_vals {
        out.insert(
            id,
            AbilityMarch {
                org_loss_when_moving: v[0],
                keep_dig_in: v[1] > 0.0,
                heat_attrition: v[2],
                attrition: v[3],
                supplied_until_hour: 0,
            },
        );
    }
    for (id, until) in supplied_until {
        let row = out.entry(id).or_default();
        row.supplied_until_hour = row.supplied_until_hour.max(until);
    }
    out.into_iter().collect()
}

/// Engine rule (docs/land.md#ability-modifiers): men lost by divisions
/// under `war_support_reduction_on_damage` cost their country war support,
/// 0.1% per 1,000 men times the value, rounded per settled batch.
pub fn settle_ability_war_support(w: &mut World, host: &dyn LandHost, lost: &[i32], hour: u64) {
    if w.army_command.army_ability_activations.is_empty() || !lost.iter().any(|&l| l > 0) {
        return;
    }
    let values = ability_values_by_division(w, host, &["war_support_reduction_on_damage"], hour);
    if values.is_empty() {
        return;
    }
    let mut men = vec![0f64; w.st.n_countries];
    for (d, &loss) in w.divisions.iter().zip(lost) {
        let Some(v) = values.get(&d.id).and_then(|v| v.first().copied()).filter(|v| *v > 0.0) else { continue };
        if loss <= 0 || d.owner.index() >= men.len() {
            continue;
        }
        let manpower = w
            .training_state
            .templates
            .get(d.owner.index())
            .and_then(|list| list.get(d.template_id as usize))
            .map_or(10_000, |t| t.manpower_cost_from(&w.st.unit_data));
        if let Some(m) = men.get_mut(d.owner.index()) {
            *m += f64::from(loss) / 1000.0 * manpower as f64 * f64::from(v);
        }
    }
    for (c, &n) in men.iter().enumerate() {
        let drop = cast::f64_to_i32((n / 1000.0).round().min(f64::from(i32::MAX)));
        if drop > 0 {
            w.politics.cut_war_support(c, drop);
        }
    }
}

/// A requires-deployed-HQ ability can be activated only after the real HQ
/// for this scope has completed deployment and remains active.
pub fn army_ability_has_ready_hq(w: &World, host: &dyn LandHost, owner: CountryId, scope: ArmyAbilityScope, hour: u64) -> bool {
    w.army_command.army_hq_deployments.iter().any(|r| {
        r.owner == owner
            && r.scope == scope
            && r.ready_hour <= hour
            && r.withdraw_hour.is_none()
            && army_ability_commander(w, host, owner, scope) == Some(r.commander)
            && w.divisions.iter().any(|d| {
                d.id == r.division
                    && d.owner == owner
                    && d.strength > 0
                    && d.army as u32 == scope.id()
                    && template_of(&w.training_state.templates, d).is_some_and(|t| t.is_army_hq)
            })
    })
}

pub fn army_ability_scope_divisions(w: &World, owner: CountryId, scope: ArmyAbilityScope) -> Vec<u32> {
    army_ability_scope_summary(&w.army_command, &w.training_state.templates, &w.divisions, owner, scope, false).0
}

fn army_ability_traits<'a>(w: &'a World, host: &dyn LandHost, commander: u32) -> BTreeSet<&'a str> {
    host.unit_leader_active_trait_names(w, commander)
}

pub fn army_hq_enables_ability(
    w: &World,
    host: &dyn LandHost,
    owner: CountryId,
    scope: ArmyAbilityScope,
    commander: u32,
    ability: &str,
    hour: u64,
) -> bool {
    w.army_command.army_hq_deployments.iter().any(|record| {
        if record.owner != owner
            || record.scope != scope
            || record.commander != commander
            || record.ready_hour > hour
            || record.withdraw_hour.is_some()
            || army_ability_commander(w, host, owner, scope) != Some(commander)
        {
            return false;
        }
        w.divisions
            .iter()
            .find(|d| d.id == record.division && d.owner == owner && d.strength > 0 && d.army as u32 == scope.id())
            .and_then(|d| template_of(&w.training_state.templates, d))
            .filter(|template| template.is_army_hq && template.hq_requirements_error(&w.st.unit_data, &w.st.defines.army_hq).is_none())
            .is_some_and(|template| {
                template.sub_units().iter().any(|&(name, count)| {
                    count > 0
                        && w.st
                            .unit_data
                            .get(name)
                            .is_some_and(|unit| unit.is_support && unit.enable_abilities.iter().any(|enabled| enabled == ability))
                })
            })
    })
}

/// A command's paid activation can use only a trait or HQ provider in that
/// same scope; the generic character trigger above is intentionally wider.
pub fn unit_leader_has_scoped_ability(
    w: &World,
    host: &dyn LandHost,
    owner: CountryId,
    scope: ArmyAbilityScope,
    commander: u32,
    ability: &str,
) -> bool {
    if matches!(ability, "force_attack" | "last_stand" | "staff_office_plan" | "quinine") {
        return unit_leader_has_ability(w, host, commander, ability);
    }
    w.st.border_war_traits.abilities.contains_key(ability)
        && (army_ability_traits(w, host, commander)
            .iter()
            .any(|name| w.st.border_war_traits.traits.get(*name).is_some_and(|t| t.enabled_abilities.contains(ability)))
            || army_hq_enables_ability(w, host, owner, scope, commander, ability, army_ability_hour(w)))
}

fn army_ability_personal_modifier(w: &World, host: &dyn LandHost, commander: u32, key: &str) -> f64 {
    army_ability_traits(w, host, commander)
        .iter()
        .filter_map(|name| w.st.border_war_traits.traits.get(*name))
        .map(|t| {
            t.personal_modifiers.get(key).copied().unwrap_or(0.0)
                + t.modifiers.get(key).copied().unwrap_or(0.0)
                + t.marshal_modifiers.get(key).copied().unwrap_or(0.0)
        })
        .sum()
}

fn army_ability_source_valid(w: &World, host: &dyn LandHost, r: &ActiveArmyAbility) -> bool {
    // Recheck the same owner's command source for this paid scope. HQ
    // post-withdrawal persistence is not established by the native data;
    // this follows the existing engine source-validity contract.
    army_ability_commander(w, host, CountryId(r.owner), r.scope) == Some(r.commander)
        && unit_leader_has_scoped_ability(w, host, CountryId(r.owner), r.scope, r.commander, &r.ability)
        && !crate::border_war::character_in_border_war(w, host, r.commander)
        && army_ability_personal_modifier(w, host, r.commander, "cannot_use_abilities") <= 0.0
        && army_ability_battalions(w, CountryId(r.owner), r.scope) > 0
}

pub fn has_due_army_ability_charge(w: &World, hour: u64) -> bool {
    w.army_command.army_ability_activations.iter().any(|r| r.next_charge_hour > 0 && r.next_charge_hour <= hour)
}

/// Engine rule: each due day an open toggle pays its activation cost for
/// the command's current battalions, or closes when it cannot.
pub fn charge_toggle_army_abilities(w: &mut World, host: &dyn LandHost, hour: u64) {
    for i in 0..w.army_command.army_ability_activations.len() {
        while let Some(r) =
            w.army_command.army_ability_activations.get(i).filter(|r| r.next_charge_hour > 0 && r.next_charge_hour <= hour).cloned()
        {
            let cost = army_ability_cost(w, host, CountryId(r.owner), r.scope, &r.ability);
            match cost {
                Some(cost)
                    if army_ability_source_valid(w, host, &r)
                        && w.experience.command_power.get(r.owner as usize).copied().unwrap_or(0) >= cost =>
                {
                    w.experience.spend_command_power(r.owner as usize, cost);
                    let battalions = army_ability_battalions(w, CountryId(r.owner), r.scope);
                    if let Some(row) = w.army_command.army_ability_activations.get_mut(i) {
                        row.next_charge_hour += 24;
                        row.paid_battalions = battalions.max(1);
                    }
                }
                _ => {
                    let at = r.next_charge_hour;
                    close_army_ability(&w.st.border_war_traits.abilities, &mut w.army_command.army_ability_activations, i, at);
                }
            }
        }
    }
}

/// Integrate the finite active window against this particular game day.
/// A noon activation or expiry cannot receive a whole day's planning gain.
pub fn army_ability_planning_speed_for_day(w: &World, host: &dyn LandHost, d: &Division, day: u32) -> f32 {
    let begin = day as u64 * 24;
    let end = begin + 24;
    let mut abilities = BTreeMap::<&str, f32>::new();
    for r in w.army_command.army_ability_activations.iter().filter(|r| r.owner == d.owner && r.started_hour < end && r.expires_hour > begin)
    {
        if !army_ability_source_valid(w, host, r)
            || army_ability_scope_divisions(w, CountryId(r.owner), r.scope).binary_search(&d.id).is_err()
        {
            continue;
        }
        let duration = r.expires_hour.min(end).saturating_sub(r.started_hour.max(begin));
        let strength = scope_strength(r.paid_battalions, army_ability_battalions(w, CountryId(r.owner), r.scope));
        let amount =
            w.st.border_war_traits
                .abilities
                .get(&r.ability)
                .and_then(|def| def.modifiers.get("planning_speed"))
                .copied()
                .map_or(0.0, cast::f64_to_f32)
                * strength
                * duration as f32
                / 24.0;
        abilities.entry(&r.ability).and_modify(|value| *value = value.max(amount)).or_insert(amount);
    }
    abilities.values().sum()
}

pub fn add_active_army_ability_modifiers(w: &World, host: &dyn LandHost, mods: &mut CountryMods, division: &Division, keys: &[&str]) {
    add_active_army_ability_modifiers_at(w, host, mods, division, keys, army_ability_hour(w));
}

pub fn add_active_army_ability_modifiers_at(
    w: &World,
    host: &dyn LandHost,
    mods: &mut CountryMods,
    division: &Division,
    keys: &[&str],
    hour: u64,
) {
    add_active_army_ability_modifiers_at_scaled(w, host, mods, division, keys, hour, 1.0);
}

pub fn add_active_army_ability_modifiers_at_scaled(
    w: &World,
    host: &dyn LandHost,
    mods: &mut CountryMods,
    division: &Division,
    keys: &[&str],
    hour: u64,
    factor: f32,
) {
    // A later reassignment can make two independently paid scopes overlap.
    // One ability contributes at most its strongest valid scope, never twice.
    let mut strengths = BTreeMap::<&str, f32>::new();
    for r in w.army_command.army_ability_activations.iter().filter(|r| r.owner == division.owner) {
        let strength = army_ability_strength(w, host, r, hour);
        if strength <= 0.0 || army_ability_scope_divisions(w, CountryId(r.owner), r.scope).binary_search(&division.id).is_err() {
            continue;
        }
        strengths.entry(&r.ability).and_modify(|value| *value = value.max(strength)).or_insert(strength);
    }
    for (ability, strength) in strengths {
        if let Some(def) = w.st.border_war_traits.abilities.get(ability) {
            for &key in keys {
                mods.add(key, def.modifiers.get(key).copied().map_or(0.0, cast::f64_to_f32) * strength * factor);
            }
        }
    }
}

/// No refund or automatic transfer to a replacement commander is inferred.
pub fn reconcile_army_abilities(w: &mut World, host: &dyn LandHost) {
    let now = army_ability_hour(w);
    let records = std::mem::take(&mut w.army_command.army_ability_activations);
    w.army_command.army_ability_activations =
        records.into_iter().filter(|r| now < r.cooldown_until_hour && army_ability_source_valid(w, host, r)).collect();
}

pub fn next_army_ability_change(w: &World, after_hour: u64) -> Option<u64> {
    w.army_command
        .army_ability_activations
        .iter()
        .flat_map(|r| [r.expires_hour, r.cooldown_until_hour, r.next_charge_hour])
        .filter(|&hour| hour > after_hour)
        .min()
}

pub fn state_army_abilities(w: &mut World, host: &dyn LandHost, b: &mut Bin) {
    b.vec(&mut w.army_command.army_ability_activations);
    if !army_ability_records_structurally_valid(
        army_ability_hour(w),
        w.st.n_countries,
        &w.army_command.army_ability_activations,
        &w.people.character_data.characters,
        &w.st.border_war_traits.abilities,
    ) {
        b.fail("invalid saved army ability activation");
    }
    // Reading this section precedes captivity/border-war sections.
    // The complete-state check is called by state_validate after both.
    if b.writing() && !army_abilities_valid(w, host) {
        b.fail("invalid saved army ability source");
    }
}

/// Must run after the entire saved character/captivity/border-war state is read.
pub fn army_abilities_valid(w: &World, host: &dyn LandHost) -> bool {
    army_ability_records_structurally_valid(
        army_ability_hour(w),
        w.st.n_countries,
        &w.army_command.army_ability_activations,
        &w.people.character_data.characters,
        &w.st.border_war_traits.abilities,
    ) && w.army_command.army_ability_activations.iter().all(|r| army_ability_source_valid(w, host, r))
}
