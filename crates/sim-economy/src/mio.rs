//! Military industrial organizations at play: each country's organizations (created where their
//! `allowed` holds at the start), their funds from the production lines they manufacture for,
//! size-ups and trait points, unlocked traits, and the production bonuses of those traits on
//! their lines, and research design teams with daily political costs and completion funds.
//! See docs/equipment.md#military-industrial-organizations.
use crate::{Bin, CommandError, EconomyHost, EquipmentType, KINDS, World};
use aoww_data::mio::{MioDef, MioTrait};
use aoww_types::{CountryId, NONE};

/// Resolve the optional organization before the staged design transaction.
pub fn create_design(
    w: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    equipment: &str,
    name: &str,
    parent: Option<u32>,
    modules: &std::collections::BTreeMap<String, String>,
    upgrades: &std::collections::BTreeMap<String, u32>,
    organization: Option<&str>,
) -> Result<(), CommandError> {
    let team =
        organization.map(|token| mio_of(w, owner, token).ok_or_else(|| CommandError::not_found("design organization"))).transpose()?;
    crate::equipment_designs::create_player_design_with_upgrades_and_mio(w, host, owner, equipment, name, parent, modules, upgrades, team)?;
    Ok(())
}

/// Preserve command semantics for an unknown trait on a known organization.
pub fn unlock_named_trait(
    w: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    organization: &str,
    token: &str,
) -> Result<(), CommandError> {
    let m = mio_of(w, owner, organization).ok_or_else(|| CommandError::not_found("trait organization"))?;
    if let Some(t) = mio_def(w, m).and_then(|def| def.trait_index(token)) {
        unlock_mio_trait(w, host, m, t, false);
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum ResearchCallback {
    Assigned,
    Cancelled,
    Completed,
    VariantAssigned,
    ManufacturerAssigned,
    ManufacturerUnassigned,
}

pub use aoww_economy::mio::{
    MioEquipmentBonus, MioInstance, MioPolicyAdjustment, MioProduction, MioResearchWork, MioVariableReference, RESEARCH_WORK_SCALE,
    ResearchTeamChange, mio_reference_number,
};

mod research_and_production;
pub use research_and_production::*;
use research_and_production::{changed_research_work, mio_model_covers, mio_types_cover_equipment};

/// The sim's equipment kind of an equipment type an organization names (an archetype or an
/// equipment category); ships and others the production lines do not make have none.
pub fn mio_type_kind(token: &str) -> Option<EquipmentType> {
    use EquipmentType as E;
    Some(match token {
        "infantry_equipment" => E::InfantryWeapons,
        "support_equipment" => E::SupportEquipment,
        "artillery_equipment" | "artillery" => E::Artillery,
        "anti_tank_equipment" | "anti_tank" => E::AntiTank,
        "anti_air_equipment" | "anti_air" => E::AntiAir,
        "rocket_artillery_equipment" | "motorized_rocket_equipment" | "rocket_artillery" => E::RocketArtillery,
        "motorized_equipment" | "motorized" => E::Motorized,
        "mechanized_equipment" | "amphibious_mechanized_equipment" | "mechanized" => E::Mechanized,
        "train_equipment" | "train" => E::Train,
        "armor" | "armored_car_equipment" => E::Tanks,
        t if t.ends_with("_chassis") && t.contains("tank") => E::Tanks,
        t => return aoww_world::types::plane_kind(t),
    })
}

pub fn mio_country(w: &World, m: u32) -> u16 {
    w.production.mio.mios.get(m as usize).map_or(NONE, |i| i.country)
}

pub fn mio_def(w: &World, m: u32) -> Option<&MioDef> {
    mio_def_of(&w.production, &w.st, m)
}

/// [`mio_def`] over the production state and the static data.
pub fn mio_def_of<'a>(production: &aoww_world::ProductionState, st: &'a aoww_world::Static, m: u32) -> Option<&'a MioDef> {
    st.mio.organizations.get(production.mio.mios.get(m as usize)?.org as usize)
}

/// The instance of organization `token` owned by `country`.
pub fn mio_of(w: &World, country: CountryId, token: &str) -> Option<u32> {
    let country = country.raw();
    let org = *w.st.mio.by_token.get(token)?;
    w.production.mio.mios.binary_search_by_key(&(country, org), |i| (i.country, i.org)).ok().map(|k| aoww_types::cast::to_u32(k))
}

pub fn mio_task_capacity(w: &World, m: u32) -> u32 {
    let Some(i) = w.production.mio.mios.get(m as usize) else { return 0 };
    let base = mio_def(w, m).and_then(|d| d.task_capacity).unwrap_or(w.st.defines.mio_initial_task_capacity);
    aoww_types::cast::to_u32(
        (i64::from(base)
            + i64::from(i.task_capacity)
            + aoww_types::cast::f32_to_i64(mio_modifier(w, m, "military_industrial_organization_task_capacity").round()))
        .clamp(0, i64::from(u32::MAX)),
    )
}

pub fn mio_tasks(w: &World, m: u32) -> u32 {
    let Some(i) = w.production.mio.mios.get(m as usize) else { return 0 };
    aoww_types::cast::to_u32(
        (i.lines.len()
            + w.production.mio.mio_research_teams.iter().filter(|t| (t.0, t.2) == (i.country, i.org)).count()
            + w.naval.work.iter().filter(|w| w.owner == i.country && w.manufacturer == Some(i.org) && w.status != "completed").count())
        .min(u32::MAX as usize),
    )
}

/// Exact cost in PP hundredths and remaining days, without changing policy or running callbacks.
pub fn mio_policy_terms(w: &World, m: u32, policy: Option<u16>) -> Option<(i32, u32)> {
    let i = w.production.mio.mios.get(m as usize)?;
    let old = i.policy;
    let adjustment = |id| i.policy_adjustments.iter().find(|a| a.policy == id);
    let cooldown = old
        .and_then(|id| {
            w.st.mio.policies.get(id as usize).map(|p| {
                aoww_types::cast::f64_to_u64(
                    ((f64::from(p.cooldown.unwrap_or(w.st.defines.mio_policy_cooldown))
                        + adjustment(id).map_or(0.0, |a| f64::from(a.cooldown)))
                    .max(0.0)
                        * (1.0 + f64::from(mio_modifier(w, m, "military_industrial_organization_policy_cooldown"))).max(0.0))
                    .round()
                    .clamp(0.0, f64::from(u32::MAX)),
                )
            })
        })
        .unwrap_or(0);
    let remaining = aoww_types::cast::to_u32(
        i.policy_change_day.map_or(0, |d| (d as u64 + cooldown).saturating_sub(w.day as u64)).min(u32::MAX as u64),
    );
    let cost = if i.policy == policy {
        0
    } else if let Some(id) = policy {
        let p = w.st.mio.policies.get(id as usize)?;
        let value = (p.cost.unwrap_or(w.st.defines.mio_policy_attach_cost) as f64 + adjustment(id).map_or(0.0, |a| a.cost as f64 / 1000.0))
            .max(0.0)
            * (1.0 + mio_modifier(w, m, "military_industrial_organization_policy_cost") as f64).max(0.0);
        if !value.is_finite() || value * 100.0 > i32::MAX as f64 {
            return None;
        }
        aoww_types::cast::f64_to_i32((value * 100.0).round())
    } else {
        0
    };
    Some((cost, remaining))
}

/// Shared live preflight for the policy command and all player front ends.
pub fn preview_mio_policy(w: &World, host: &dyn EconomyHost, owner: CountryId, m: u32, policy: Option<u16>) -> Result<i32, &'static str> {
    let owner = owner.raw();
    let i = w.production.mio.mios.get(m as usize).ok_or("ENGINE_MIO_UNAVAILABLE")?;
    if i.country != owner || w.alive.get(owner as usize) != Some(&true) {
        return Err("ENGINE_MIO_UNAVAILABLE");
    }
    if i.policy == policy {
        return Ok(0);
    }
    let (cost, remaining) = mio_policy_terms(w, m, policy).ok_or("ENGINE_MIO_UNAVAILABLE")?;
    if remaining > 0 {
        return Err("ENGINE_MIO_COOLDOWN");
    }
    if policy.is_some_and(|id| !mio_policy_available(w, host, m, id)) {
        return Err("ENGINE_MIO_REQUIREMENTS");
    }
    if w.politics.political_power.get(owner as usize).copied().unwrap_or(0) < cost {
        return Err("ENGINE_MIO_PP");
    }
    Ok(cost)
}

/// Visible and available: the organization can be used.
pub fn mio_enabled(w: &World, host: &dyn EconomyHost, m: u32) -> bool {
    let Some(d) = mio_def(w, m) else { return false };
    [&d.visible, &d.available].iter().all(|t| t.as_ref().is_none_or(|t| host.mio_trigger(w, t, m) == Some(true)))
}

/// The initial trait and the unlocked ones.
fn mio_traits(w: &World, m: u32) -> Vec<&MioTrait> {
    mio_traits_of(&w.production, &w.st, m)
}

fn mio_traits_of<'a>(production: &aoww_world::ProductionState, st: &'a aoww_world::Static, m: u32) -> Vec<&'a MioTrait> {
    let (Some(i), Some(d)) = (production.mio.mios.get(m as usize), mio_def_of(production, st, m)) else { return Vec::new() };
    d.initial_trait.iter().chain(i.traits.iter().filter_map(|&t| d.traits.get(t as usize))).collect()
}

/// Whether a domestic, available organization covers this technology's categories/folder.
pub fn mio_can_research(w: &World, host: &dyn EconomyHost, country: CountryId, tech: u16, m: u32) -> bool {
    let country = country.raw();
    mio_country(w, m) == country
        && mio_enabled(w, host, m)
        && w.st.tech.get(tech).is_some_and(|t| {
            mio_def(w, m).is_some_and(|d| d.research_categories.iter().any(|cat| cat == &t.folder || t.categories.contains(cat)))
        })
}

/// Design-team research speed, including the organization definition, traits, country and script.
pub fn mio_research_bonus(w: &World, m: u32) -> f32 {
    let (Some(d), Some(i)) = (mio_def(w, m), w.production.mio.mios.get(m as usize)) else { return 0.0 };
    (d.research_bonus.unwrap_or(w.st.defines.mio_design_team_research_bonus)
        + mio_modifier(w, m, "military_industrial_organization_research_bonus")
        + i.research_bonus as f32 / 1000.0)
        .max(0.0)
}

pub fn mio_research_team(w: &World, country: CountryId, slot: u8) -> Option<u32> {
    let country = country.raw();
    let &(_, _, org) = w.production.mio.mio_research_teams.iter().find(|t| (t.0, t.1) == (country, slot))?;
    w.production.mio.mios.binary_search_by_key(&(country, org), |i| (i.country, i.org)).ok().map(|i| aoww_types::cast::to_u32(i))
}

pub fn preview_research_team_change(
    world: &World,
    host: &dyn EconomyHost,
    country: CountryId,
    slot: u8,
    tech: u16,
    mio: Option<u32>,
) -> Option<ResearchTeamChange> {
    let country = country.raw();
    let w = changed_research_work(world, host, CountryId(country), slot, tech, mio)?;
    let (_, progress, days) = w.project();
    Some(ResearchTeamChange {
        progress,
        days,
        remaining_days: aoww_types::cast::to_u32((w.total - w.completed).div_ceil(w.daily as u64).min(u32::MAX as u64)),
        pp_per_day: mio.map_or(0.0, |m| mio_research_pp_cost(world, m)),
    })
}

pub fn research_team_start_check(
    w: &World,
    host: &dyn EconomyHost,
    country: CountryId,
    slot: u8,
    tech: u16,
    mio: u32,
) -> Result<(), String> {
    let country = country.raw();
    let c = country as usize;
    if w.alive.get(c) != Some(&true) || slot >= w.research.research_slots.get(c).copied().unwrap_or(0) {
        return Err("invalid research owner or slot".into());
    }
    let Some(slots) = w.research.current_research.get(c) else {
        return Err("invalid research owner or slot".into());
    };
    if slots.get(slot as usize).copied().flatten().is_some() {
        return Err("research slot occupied".into());
    }
    if !host.research_allowed(w, CountryId(country), tech) || slots.iter().flatten().any(|p| p.0 == tech) {
        return Err("technology unavailable or already being researched".into());
    }
    if !mio_can_research(w, host, aoww_types::CountryId(country), tech, mio) {
        return Err("organization unavailable, unknown conditions or incompatible technology".into());
    }
    if !mio_task_room(w, mio, false) {
        return Err("organization task capacity exhausted".into());
    }
    if host.preview_research_days_with_mio(w, CountryId(country), tech, Some(mio)).is_none() {
        return Err("research duration unresolved".into());
    }
    Ok(())
}

/// Per land equipment slot, the bonus of country `c`'s equipment: each organization's
/// `equipment_bonus` (initial and unlocked traits that reach the slot) times the share of the
/// slot's equipment it made. The game puts the bonus on the pieces an organization made; the
/// engine's equipment is not told apart by maker, so the share spreads it over all of them.
pub fn mio_equipment_bonus(w: &World, c: u16) -> [MioEquipmentBonus; KINDS] {
    let mut out = [MioEquipmentBonus::default(); KINDS];
    for (m, i) in w.production.mio.mios.iter().enumerate().filter(|(_, i)| i.country == c && !i.shares.is_empty()) {
        let Some(d) = mio_def(w, aoww_types::cast::to_u32(m)) else { continue };
        let traits = mio_traits(w, aoww_types::cast::to_u32(m));
        for &(slot, ppm) in &i.shares {
            let (Some(&kind), Some(out_slot), share) =
                (EquipmentType::LAND.get(slot as usize), out.get_mut(slot as usize), ppm as f32 / 1_000_000.0)
            else {
                continue;
            };
            for t in traits.iter().filter(|t| trait_covers(w, d, t, kind)) {
                for (key, v) in &t.equipment_bonus {
                    out_slot.add(key, v * share);
                }
            }
            for (key, value) in mio_policy_bonus(w, aoww_types::cast::to_u32(m), kind, true, None) {
                out_slot.add(&key, aoww_types::cast::f64_to_f32(value) * share);
            }
        }
    }
    out
}

/// Funds a size-up needs: `FUNDS_FOR_SIZE_UP` + `FUNDS_FOR_SIZE_UP_LEVEL_FACTOR` × size ^
/// `FUNDS_FOR_SIZE_UP_LEVEL_POW`, scaled by `military_industrial_organization_size_up_requirement`
/// (hundredths).
pub fn mio_size_up_cost(w: &World, m: u32) -> i64 {
    mio_size_up_cost_of(&w.production, &w.st, &w.countries.country_mods, m)
}

/// [`mio_size_up_cost`] over the production state, the static data and the country modifiers.
pub fn mio_size_up_cost_of(
    production: &aoww_world::ProductionState,
    st: &aoww_world::Static,
    country_mods: &[aoww_data::modifiers::CountryMods],
    m: u32,
) -> i64 {
    let Some(i) = production.mio.mios.get(m as usize) else { return i64::MAX };
    let d = &st.defines;
    aoww_economy::mio::mio_size_up_cost(
        i.size.into(),
        d.mio_funds_for_size_up,
        d.mio_size_up_level_factor,
        d.mio_size_up_level_pow,
        mio_modifier_of(production, st, country_mods, m, "military_industrial_organization_size_up_requirement"),
    )
}

/// Whether trait `t` of organization `m` can be unlocked now (`complete` skips the point,
/// parent and exclusion rules, as `complete_mio_trait` does).
pub fn mio_trait_open(w: &World, host: &dyn EconomyHost, m: u32, t: usize, complete: bool) -> bool {
    let (Some(i), Some(d)) = (w.production.mio.mios.get(m as usize), mio_def(w, m)) else { return false };
    let Some(tr) = d.traits.get(t) else { return false };
    if i.traits.contains(&aoww_types::cast::to_u16(t)) {
        return false;
    }
    if complete {
        return true;
    }
    let unlocked = |token: &String| d.trait_index(token).is_some_and(|k| i.traits.contains(&aoww_types::cast::to_u16(k)));
    i.points > 0
        && aoww_types::cast::to_u32(tr.parents.iter().filter(|p| unlocked(p)).count()) >= tr.parents_needed
        && !tr.mutually_exclusive.iter().any(unlocked)
        && [&tr.visible, &tr.available].iter().all(|s| s.as_ref().is_none_or(|s| host.mio_trigger(w, s, m) == Some(true)))
}

/// Existing manufacturer admission checks, shared with the player's line picker.
pub fn can_assign_mio(w: &World, host: &dyn EconomyHost, country: CountryId, line: u32, m: Option<u32>) -> Result<(), String> {
    let country = country.raw();
    if !w.alive.get(country as usize).copied().unwrap_or(false) {
        return Err("Country unavailable".into());
    }
    let Some(kind) =
        w.production.production_lines.get(country as usize).and_then(|ls| ls.iter().find(|l| l.id == line)).map(|l| l.equipment_type)
    else {
        return Err("Production line unavailable".into());
    };
    if let Some(m) = m {
        let Some(inst) = w.production.mio.mios.get(m as usize) else {
            return Err("Organization does not cover this production line".into());
        };
        let fits =
            inst.country == country && mio_def(w, m).is_some_and(|d| types_cover(w, &d.equipment_type, kind)) && mio_enabled(w, host, m);
        if !fits {
            return Err("Organization does not cover this production line".into());
        }
        if !mio_task_room(w, m, inst.lines.contains(&line)) {
            return Err("Organization task capacity reached".into());
        }
    }
    Ok(())
}

pub fn mio_can_design_equipment(
    w: &World,
    host: &dyn EconomyHost,
    country: CountryId,
    equipment: &str,
    kind: EquipmentType,
    m: u32,
) -> bool {
    let country = country.raw();
    mio_country(w, m) == country
        && mio_enabled(w, host, m)
        && mio_def(w, m).is_some_and(|d| mio_types_cover_equipment(w, &d.equipment_type, equipment, kind))
}

/// Model-based eligibility includes naval equipment, whose classes are not
/// military-factory EquipmentType slots. Categories must come from the
/// resolved model's native types, including its installed module additions.
pub fn mio_can_design_model(w: &World, host: &dyn EconomyHost, owner: CountryId, equipment: &str, categories: &[String], m: u32) -> bool {
    let owner = owner.raw();
    mio_country(w, m) == owner
        && mio_enabled(w, host, m)
        && mio_def(w, m).is_some_and(|d| mio_model_covers(w, &d.equipment_type, equipment, categories))
}

pub fn mio_policy_available(w: &World, host: &dyn EconomyHost, m: u32, policy: u16) -> bool {
    let (Some(i), Some(p)) = (w.production.mio.mios.get(m as usize), w.st.mio.policies.get(policy as usize)) else {
        return false;
    };
    i.policy_allowed.contains(&policy)
        && mio_enabled(w, host, m)
        && [&p.visible, &p.available].into_iter().all(|s| s.as_ref().is_none_or(|s| host.mio_trigger(w, s, m) == Some(true)))
}

/// An attachment pays PP and starts cooldown once; selecting the current policy is a no-op.
pub fn attach_mio_policy(w: &mut World, host: &dyn EconomyHost, owner: CountryId, m: u32, policy: Option<u16>) -> bool {
    let Ok(cost) = preview_mio_policy(w, host, aoww_types::CountryId(owner.raw()), m, policy) else { return false };
    let Some(i) = w.production.mio.mios.get(m as usize) else { return false };
    if i.policy == policy {
        return true;
    }
    let old = i.policy;
    let org = i.org;
    if let Some(pp) = w.politics.political_power.get_mut(owner.index()) {
        *pp -= cost;
    }
    if let Some(inst) = w.production.mio.mios.get_mut(m as usize) {
        inst.policy = policy;
        inst.policy_change_day = Some(w.day);
    }
    if let Some(script) = old.and_then(|id| w.st.mio.policies.get(id as usize)).and_then(|p| p.on_remove.clone()) {
        host.mio_effects(w, &script, m);
    }
    if let Ok(m) = w.production.mio.mios.binary_search_by_key(&(owner, org), |i| (CountryId(i.country), i.org))
        && w.production.mio.mios.get(m).is_some_and(|inst| inst.policy == policy)
        && let Some(script) = policy.and_then(|id| w.st.mio.policies.get(id as usize)).and_then(|p| p.on_add.clone())
    {
        host.mio_effects(w, &script, aoww_types::cast::to_u32(m));
    }
    host.refresh_template_combat_of(w, owner.raw());
    true
}

/// Political power deducted from daily generation per active design team.
pub fn mio_research_pp_cost(w: &World, m: u32) -> f32 {
    let Some(i) = w.production.mio.mios.get(m as usize) else { return 0.0 };
    w.st.defines.mio_design_team_pp_per_day
        * (1.0 + mio_modifier(w, m, "military_industrial_organization_design_team_assign_cost") + i.design_team_cost as f32 / 1000.0)
            .max(0.0)
}

/// Daily political-power cost of one actual manufacturer's active line.
pub fn mio_manufacturer_pp_cost(w: &World, m: u32) -> f32 {
    if w.production.mio.mios.get(m as usize).is_none() {
        return 0.0;
    }
    w.st.defines.mio_manufacturer_pp_per_day
        * (1.0 + mio_modifier(w, m, "military_industrial_organization_industrial_manufacturer_assign_cost")).max(0.0)
}

/// Each production line's manufacturer, as (country, line id) -> instance, for today.
pub fn mio_line_index(w: &World) -> std::collections::BTreeMap<(u16, u32), u32> {
    let mut out = std::collections::BTreeMap::new();
    for (m, i) in w.production.mio.mios.iter().enumerate() {
        for &l in &i.lines {
            out.insert((i.country, l), aoww_types::cast::to_u32(m));
        }
    }
    out
}

/// Called after country/global variables have been decoded, later than state_mios.
pub fn mio_reference_state_valid(w: &World) -> bool {
    w.production.mio.mios.iter().all(|i| {
        i.variable_refs.iter().all(|r| {
            let value = if r.country == NONE {
                w.script_vars.global_vars.get(&r.name).copied()
            } else {
                w.script_vars.country_vars.get(r.country as usize).and_then(|v| v.get(&r.name)).copied()
            };
            value == Some(mio_reference_number(i.country, i.org))
        })
    })
}

pub fn initialize_fixture_mio_policies(w: &mut World, host: &dyn EconomyHost) {
    for country in 0..aoww_types::cast::to_u16(w.st.n_countries) {
        initialize_mio_policies_of(w, host, CountryId(country));
    }
}

/// Creates `country`'s organizations: those whose `allowed` holds (evaluated as at the start).
fn init_mios_of(w: &mut World, host: &dyn EconomyHost, country: CountryId) {
    if w.st.mio.organizations.is_empty() {
        return;
    }
    let st = w.st.clone();
    for (org, d) in st.mio.organizations.iter().enumerate() {
        if d.allowed.as_ref().is_none_or(|a| host.script_trigger(w, a, country) == Some(true)) {
            let at = w
                .production
                .mio
                .mios
                .binary_search_by_key(&(country, aoww_types::cast::to_u16(org)), |i| (CountryId(i.country), i.org))
                .unwrap_or_else(|k| k);
            w.production
                .mio
                .mios
                .insert(at, MioInstance { country: country.raw(), org: aoww_types::cast::to_u16(org), ..Default::default() });
        }
    }
    initialize_mio_policies_of(w, host, country);
}

fn initialize_mio_policies_of(w: &mut World, host: &dyn EconomyHost, country: CountryId) {
    let policies = w.st.mio.policies.clone();
    let ids: Vec<u32> = w
        .production
        .mio
        .mios
        .iter()
        .enumerate()
        .filter(|(_, i)| i.country == country && !i.policy_initialized)
        .map(|(m, _)| aoww_types::cast::to_u32(m))
        .collect();
    for m in ids {
        let allowed = policies
            .iter()
            .enumerate()
            .filter(|(_, p)| p.allowed.as_ref().is_some_and(|s| host.mio_trigger(w, s, m) == Some(true)))
            .map(|(p, _)| aoww_types::cast::to_u16(p))
            .collect();
        if let Some(inst) = w.production.mio.mios.get_mut(m as usize) {
            inst.policy_allowed = allowed;
            inst.policy_initialized = true;
        }
    }
}

pub fn mio_task_room(w: &World, m: u32, existing: bool) -> bool {
    !w.st.defines.mio_enable_task_capacity || existing || mio_tasks(w, m) < mio_task_capacity(w, m)
}

/// Every country's organizations, for a new game and for saves from before v127.
pub fn init_mios(w: &mut World, host: &dyn EconomyHost) {
    w.production.mio.mio_research_teams.clear();
    w.production.mio.mio_research_work.clear();
    w.production.mio.mios.clear();
    for c in 0..aoww_types::cast::to_u16(w.st.n_countries) {
        init_mios_of(w, host, CountryId(c));
    }
}

/// A country that is re-created (civil war, release) starts its organizations afresh.
pub fn reset_mios_of(w: &mut World, host: &dyn EconomyHost, country: CountryId) {
    w.production.mio.mio_research_teams.retain(|t| t.0 != country);
    w.production.mio.mio_research_work.retain(|t| t.country != country);
    let had_shares = w.production.mio.mios.iter().any(|i| i.country == country && !i.shares.is_empty());
    w.production.mio.mios.retain(|i| i.country != country);
    init_mios_of(w, host, country);
    if had_shares {
        host.refresh_template_combat_of(w, country.raw());
    }
}

/// Whether `tokens` (expanded through the equipment groups) name equipment of `kind`.
pub fn types_cover(w: &World, tokens: &[String], kind: EquipmentType) -> bool {
    w.st.mio.expand(tokens).iter().any(|t| mio_type_kind(t) == Some(kind))
}

/// Whether the trait's bonuses reach equipment of `kind` for organization `d`.
fn trait_covers(w: &World, d: &MioDef, t: &MioTrait, kind: EquipmentType) -> bool {
    if t.limit_to_equipment_type.is_empty() {
        types_cover(w, &d.equipment_type, kind)
    } else {
        types_cover(w, &t.limit_to_equipment_type, kind)
    }
}

fn mio_policy_bonus(
    w: &World,
    m: u32,
    kind: EquipmentType,
    equipment_bonus: bool,
    equipment: Option<&str>,
) -> std::collections::BTreeMap<String, f64> {
    let mut out = std::collections::BTreeMap::new();
    let Some(d) = mio_def(w, m) else { return out };
    let Some(p) = w.production.mio.mios.get(m as usize).and_then(|i| i.policy).and_then(|p| w.st.mio.policies.get(p as usize)) else {
        return out;
    };
    let source = if equipment_bonus { &p.equipment_bonus } else { &p.production_bonus };
    for (token, values) in source {
        let tokens = if token == "same_as_mio" { d.equipment_type.clone() } else { vec![token.clone()] };
        let covers = equipment.map_or_else(|| types_cover(w, &tokens, kind), |eq| mio_types_cover_equipment(w, &tokens, eq, kind));
        if covers {
            for (key, value) in values {
                *out.entry(key.clone()).or_default() += *value as f64;
            }
        }
    }
    out
}

/// Country-scoped adjustments change each policy's base cost/cooldown, including disabled MIOs.
pub fn adjust_mio_policy(w: &mut World, country: CountryId, policy: u16, value: f64, cost: bool) -> bool {
    let (mut econ, read) = crate::world_view::split(w);
    adjust_mio_policy_in(&mut econ, &read, country, policy, value, cost)
}

pub fn adjust_mio_policy_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    country: CountryId,
    policy: u16,
    value: f64,
    cost: bool,
) -> bool {
    if !value.is_finite() || read.st.mio.policies.get(policy as usize).is_none() {
        return false;
    }
    let scaled = value * if cost { 1000.0 } else { 1.0 };
    if scaled.round() < i32::MIN as f64 || scaled.round() > i32::MAX as f64 {
        return false;
    }
    for i in econ.production.mio.mios.iter_mut().filter(|i| i.country == country) {
        let at = i.policy_adjustments.binary_search_by_key(&policy, |a| a.policy).unwrap_or_else(|at| {
            i.policy_adjustments.insert(at, MioPolicyAdjustment { policy, ..Default::default() });
            at
        });
        if let Some(a) = i.policy_adjustments.get_mut(at) {
            let slot = if cost { &mut a.cost } else { &mut a.cooldown };
            *slot = slot.saturating_add(aoww_types::cast::f64_to_i32(scaled.round()));
        }
        i.policy_adjustments.retain(|a| a.cost != 0 || a.cooldown != 0);
    }
    true
}

/// An organization modifier: its traits' `organization_modifier` plus the owner's modifiers.
fn mio_modifier(w: &World, m: u32, key: &str) -> f32 {
    mio_modifier_of(&w.production, &w.st, &w.countries.country_mods, m, key)
}

/// [`mio_modifier`] over the production state, the static data and the country modifiers.
fn mio_modifier_of(
    production: &aoww_world::ProductionState,
    st: &aoww_world::Static,
    country_mods: &[aoww_data::modifiers::CountryMods],
    m: u32,
    key: &str,
) -> f32 {
    let own: f32 = mio_traits_of(production, st, m)
        .iter()
        .flat_map(|t| t.organization_modifier.iter())
        .filter(|(k, _)| k == key)
        .map(|(_, v)| *v)
        .sum();
    let policy = production
        .mio
        .mios
        .get(m as usize)
        .and_then(|i| i.policy)
        .and_then(|p| st.mio.policies.get(p as usize))
        .map_or(0.0, |p| p.organization_modifier.iter().filter(|(k, _)| k == key).map(|(_, v)| *v).sum::<f32>());
    let country = production.mio.mios.get(m as usize).map_or(NONE, |i| i.country) as usize;
    let mods = country_mods.get(country);
    own + policy
        + match key {
            "military_industrial_organization_funds_gain" => mods.map_or(0.0, |x| x.mio_funds_gain),
            "military_industrial_organization_size_up_requirement" => mods.map_or(0.0, |x| x.mio_size_up_requirement),
            "military_industrial_organization_research_bonus" => mods.map_or(0.0, |x| x.mio_research_bonus),
            "military_industrial_organization_design_team_assign_cost" => mods.map_or(0.0, |x| x.mio_design_team_assign_cost),
            "military_industrial_organization_industrial_manufacturer_assign_cost" => mods.map_or(0.0, |x| x.mio_manufacturer_assign_cost),
            "military_industrial_organization_design_team_change_cost" => mods.map_or(0.0, |x| x.mio_design_team_change_cost),
            "military_industrial_organization_task_capacity" => mods.map_or(0.0, |x| x.mio_task_capacity),
            "military_industrial_organization_policy_cost" => mods.map_or(0.0, |x| x.mio_policy_cost),
            "military_industrial_organization_policy_cooldown" => mods.map_or(0.0, |x| x.mio_policy_cooldown),
            _ => 0.0,
        }
}
