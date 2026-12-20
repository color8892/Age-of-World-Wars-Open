//! Script-granted designs and explicit named military-factory production.
use super::{CommandError, CountryId, EquipmentType, ProductionLine, World, equipment_bonuses, res};
use crate::EconomyHost;
use crate::equipment_bonuses::equipment_reward_snapshot;
use crate::equipment_conversion::equipment_conversion;
use crate::equipment_conversion::remove_equipment_conversion;
use aoww_data::equipment::DesignPlan;
pub use aoww_economy::equipment_designs::EquipmentDesign;
use aoww_world::EquipmentState;
use std::collections::BTreeMap;

fn freeze_native_train_snapshot(
    world: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    model: &str,
    maker: Option<u32>,
) -> Result<Option<u32>, CommandError> {
    let c = owner.index();
    if c >= world.st.n_countries || world.equipment.equipment_designs.get(c).is_none() {
        return Err(CommandError::invalid("invalid train snapshot owner"));
    }
    if model == EquipmentType::Train.archetype() {
        return Ok(None);
    }
    if world.st.equipment.kind_of(model) != Some(EquipmentType::Train) {
        return Err(CommandError::forbidden("selected native model is not a train"));
    }
    let plan = world.st.equipment.resolve_design(model, None, &BTreeMap::new(), &BTreeMap::new()).map_err(CommandError::invalid)?;
    if !plan.complete || plan.ic_cost <= 0 || plan.resources.iter().any(|&n| n < 0) {
        return Err(CommandError::invalid("invalid native train output model"));
    }
    // Match the anonymous line's instant-only equipment reward layer. The
    // ordinary grant helper includes non-instant grants and activates named
    // variants, so it cannot preserve this production snapshot contract.
    let equipment_rewards = equipment_reward_snapshot(world, host, owner, model, &[], None, true);
    if !equipment_bonuses::equipment_reward_snapshot_valid(&world.countries.equipment_rewards, &equipment_rewards) {
        return Err(CommandError::invalid("invalid produced train equipment rewards"));
    }
    let (team, bonus) = if let Some(m) = maker {
        let instance = world.production.mio.mios.get(m as usize).ok_or(CommandError::invalid("unknown train manufacturer"))?;
        if instance.country != owner.raw() || world.st.mio.organizations.get(instance.org as usize).is_none() {
            return Err(CommandError::invalid("invalid train manufacturer"));
        }
        (Some(instance.org), crate::mio::mio_design_equipment_bonus(world, m, model, EquipmentType::Train))
    } else {
        (None, BTreeMap::new())
    };
    if bonus.values().any(|v| !v.is_finite()) || equipment_rewards.combined(&bonus).values().any(|v| !v.is_finite()) {
        return Err(CommandError::invalid("invalid produced train equipment modifiers"));
    }
    // Compare the entire immutable equipment layer, not the display name.
    // Later reward or manufacturer changes therefore make a new identity.
    let Some(designs) = world.equipment.equipment_designs.get(c) else {
        return Err(CommandError::invalid("invalid train producer"));
    };
    if let Some(existing) = designs.iter().find(|d| {
        d.retired
            && d.kind == Some(EquipmentType::Train)
            && d.plan == plan
            && d.design_team == team
            && d.mio_equipment_bonus == bonus
            && d.equipment_rewards == equipment_rewards
    }) {
        return Ok(Some(existing.id));
    }
    let id = world.equipment.next_design_id;
    if id == 0 || world.equipment.equipment_designs.iter().flatten().any(|d| d.id == id) {
        return Err(CommandError::invalid("invalid train output design id"));
    }
    let next = id.checked_add(1).ok_or(CommandError::invalid("train output design id overflow"))?;
    let version = designs
        .iter()
        .filter(|d| d.plan.equipment == plan.equipment)
        .map(|d| d.version)
        .max()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or(CommandError::invalid("train output design version overflow"))?;
    // Physical-only historical definitions remain globally resolvable, but
    // do not enter active design/production/licensing selection namespaces.
    let design = EquipmentDesign {
        id,
        version,
        name: format!("{} produced snapshot [{id}]", plan.equipment),
        plan,
        kind: Some(EquipmentType::Train),
        ready: true,
        allow_without_tech: true,
        obsolete: true,
        retired: true,
        design_team: team,
        mio_equipment_bonus: bonus,
        equipment_rewards,
        ..Default::default()
    };
    // All fallible work is complete. No activation, callback or line change.
    if let Some(designs) = world.equipment.equipment_designs.get_mut(c) {
        designs.push(design);
    }
    world.equipment.next_design_id = next;
    Ok(Some(id))
}

fn inherited_design_mio(world: &World, owner: CountryId, parent: Option<u32>) -> Result<Option<u32>, CommandError> {
    if parent.is_some_and(|id| crate::licenses::license_versions::licensed_foreign_equipment_snapshot(world, owner, id).is_some()) {
        return Ok(None);
    }
    let org = parent
        .map(|id| {
            crate::equipment_designs::equipment_design(world, aoww_types::CountryId(owner.raw()), id)
                .ok_or(CommandError::invalid("parent design not owned by country"))
        })
        .transpose()?
        .and_then(|d| d.design_team);
    org.map(|org| {
        world
            .production
            .mio
            .mios
            .binary_search_by_key(&(owner.raw(), org), |i| (i.country, i.org))
            .map(|m| aoww_types::cast::to_u32(m))
            .map_err(|_| CommandError::not_found("parent design team"))
    })
    .transpose()
}

fn preview_land_design_cost(
    world: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    equipment: &str,
    name: &str,
    parent_id: Option<u32>,
    changes: &BTreeMap<String, String>,
    upgrades: &BTreeMap<String, u32>,
    mio: Option<u32>,
) -> Result<(DesignPlan, i32, u32, Option<u64>), CommandError> {
    if !world.alive.get(owner.index()).copied().unwrap_or(false) {
        return Err(CommandError::invalid("invalid or inactive design owner"));
    }
    let designs = world.equipment.equipment_designs.get(owner.index()).ok_or(CommandError::invalid("invalid design owner"))?;
    if name.trim().is_empty() {
        return Err(CommandError::invalid("design name cannot be empty"));
    }
    if designs.iter().any(|d| !d.retired && d.name == name) {
        return Err(CommandError::conflict("design name already exists"));
    }
    if world.st.equipment.kind_of(equipment) != Some(EquipmentType::Tanks)
        || world.st.equipment.design_slots(equipment).map_err(CommandError::invalid)?.is_empty()
    {
        return Err(CommandError::forbidden("player designer currently supports modular tank chassis only"));
    }
    let parent = parent_id
        .map(|id| {
            crate::equipment_designs::equipment_design(world, aoww_types::CountryId(owner.raw()), id)
                .ok_or(CommandError::invalid("parent design not owned by country"))
        })
        .transpose()?;
    if parent.is_some_and(|d| d.plan.equipment != equipment) {
        return Err(CommandError::forbidden("parent chassis differs"));
    }
    if mio.is_some_and(|m| {
        !crate::mio::mio_can_design_equipment(world, host, aoww_types::CountryId(owner.raw()), equipment, EquipmentType::Tanks, m)
    }) {
        return Err(CommandError::forbidden("MIO cannot design this country's equipment"));
    }
    let plan = world.st.equipment.resolve_design(equipment, parent.map(|d| &d.plan), changes, upgrades).map_err(CommandError::invalid)?;
    if !plan.complete {
        return Err(CommandError::invalid("design lacks required modules"));
    }
    let licensed = parent_id.is_some_and(|id| crate::licenses::license_versions::has_licensed_design_origin(world, owner, id));
    if !licensed && !crate::equipment_designs::design_type_unlocked(world, aoww_types::CountryId(owner.raw()), equipment) {
        return Err(CommandError::forbidden("design awaits equipment technology"));
    }
    let draft = EquipmentDesign { plan: plan.clone(), ..Default::default() };
    let missing: Vec<_> = design_missing_modules(world, host, owner, &draft)
        .into_iter()
        .filter(|m| {
            !licensed || !parent.is_some_and(|p| p.plan.modules.iter().any(|(slot, old)| old == m && plan.modules.get(slot) == Some(old)))
        })
        .collect();
    if !missing.is_empty() {
        return Err(CommandError::MissingTechnology { what: "module", items: missing });
    }
    let mut requirements = draft.clone();
    if licensed && let Some(parent) = parent {
        requirements.plan.upgrades.retain(|name, level| *level > parent.plan.upgrades.get(name).copied().unwrap_or(0));
    }
    let missing = design_missing_upgrades(world, host, owner, &requirements);
    if !missing.is_empty() {
        return Err(CommandError::MissingTechnology { what: "upgrade", items: missing });
    }
    let module_base =
        world.st.equipment.design_module_xp(parent.map(|d| &d.plan), &plan, &world.st.defines).map_err(CommandError::invalid)?;
    let license_factor = crate::licenses::license_versions::licensed_upgrade_xp_factor(world, owner, parent_id.unwrap_or(0), false);
    let upgrade_base = world.st.equipment.design_upgrade_xp(parent.map(|d| &d.plan), &plan).map_err(CommandError::invalid)?;
    let Some(mods) = world.countries.country_mods.get(owner.index()) else {
        return Err(CommandError::invalid("invalid design owner"));
    };
    let design_cost = if mods.equipment_upgrade_xp_cost == 0.0 && mods.land_equipment_upgrade_xp_cost == 0.0 {
        crate::licenses::license_versions::scale_licensed_xp(module_base, license_factor)?
            .checked_add(crate::licenses::license_versions::licensed_land_upgrade_xp(
                world,
                owner,
                parent_id.unwrap_or(0),
                &plan,
                upgrade_base,
            )?)
            .ok_or(CommandError::invalid("design experience cost overflow"))?
    } else {
        let raw = module_base as f64 * license_factor
            + crate::licenses::license_versions::licensed_land_upgrade_xp_raw(world, owner, parent_id.unwrap_or(0), &plan, upgrade_base)?;
        country_equipment_design_xp(world, owner, raw, 0)?
    };
    let categories = world.st.equipment.design_categories(&plan).map_err(CommandError::invalid)?;
    let (design_cost, bonus_id) = host.design_template_bonus_preview(world, owner, equipment, &categories, design_cost)?;
    let mio_cost = crate::licenses::license_versions::licensed_mio_change_xp(world, owner, parent_id.unwrap_or(0), false, mio);
    let cost = design_cost.checked_add(mio_cost).ok_or(CommandError::invalid("design experience cost overflow"))?;
    Ok((plan, cost, parent.map_or(0, |d| d.version), bonus_id))
}

fn create_land_design_committed(
    world: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    equipment: &str,
    name: &str,
    parent_id: Option<u32>,
    changes: &BTreeMap<String, String>,
    upgrades: &BTreeMap<String, u32>,
    mio: Option<u32>,
) -> Result<(u32, i32), CommandError> {
    let (_, cost, parent_version, bonus_id) =
        preview_land_design_cost(world, host, owner, equipment, name, parent_id, changes, upgrades, mio)?;
    let xp = world.experience.army_experience.get(owner.index()).copied().ok_or(CommandError::invalid("invalid design owner"))?;
    if xp < cost {
        return Err(CommandError::insufficient(format!(
            "insufficient army experience: need {:.2}, have {:.2}",
            cost as f64 / 100.0,
            xp as f64 / 100.0
        )));
    }
    let mut design = EquipmentDesign { name: name.into(), ..Default::default() };
    design.allow_without_tech = parent_id.is_some_and(|id| crate::licenses::license_versions::has_licensed_design_origin(world, owner, id));
    design.plan.equipment = equipment.into();
    design.design_team = mio.and_then(|m| world.production.mio.mios.get(m as usize).map(|i| i.org));
    let org = design.design_team;
    let id = grant_equipment_design_inner(world, host, owner, design, changes, upgrades, parent_version, false)?;
    if let Some(xp) = world.experience.army_experience.get_mut(owner.index()) {
        *xp -= cost;
    }
    if let Some(parent) = parent_id {
        crate::licenses::license_versions::record_licensed_derivative_with_mio(world, owner, id, parent, false, mio.is_some())?;
    }
    host.consume_design_template_bonus(world, owner, bonus_id)?;
    if let Some(org) = org {
        crate::mio::assigned_variant_mio(world, host, owner, org);
    }
    Ok((id, cost))
}

fn grant_equipment_design_inner(
    world: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    mut design: EquipmentDesign,
    modules: &BTreeMap<String, String>,
    upgrades: &BTreeMap<String, u32>,
    parent_version: u32,
    run_callback: bool,
) -> Result<u32, CommandError> {
    let c = owner.index();
    let designs = world.equipment.equipment_designs.get(c).ok_or(CommandError::invalid("invalid design owner"))?;
    if let Some(existing) = designs.iter().find(|d| !d.retired && d.name == design.name && d.plan.equipment == design.plan.equipment) {
        return Ok(existing.id);
    }
    let version = designs
        .iter()
        .filter(|d| !d.retired && d.plan.equipment == design.plan.equipment)
        .map(|d| d.version)
        .max()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or(CommandError::invalid("design version overflow"))?;
    let parent_design = designs.iter().find(|d| !d.retired && d.plan.equipment == design.plan.equipment && d.version == parent_version);
    if let Some(parent) = parent_design {
        if design.name_group.is_empty() {
            design.name_group = parent.name_group.clone();
        }
        if design.model.is_empty() {
            design.model = parent.model.clone();
        }
        if design.icon.is_empty() {
            design.icon = parent.icon.clone();
        }
    }
    let parent = parent_design.map(|d| &d.plan);
    design.plan = world.st.equipment.resolve_design(&design.plan.equipment, parent, modules, upgrades).map_err(CommandError::invalid)?;
    design.kind = world.st.equipment.kind_of(&design.plan.equipment).or_else(|| {
        let equipment = design.plan.equipment.as_str();
        if equipment.starts_with("light_tank_equipment")
            || equipment.starts_with("medium_tank_equipment")
            || equipment.starts_with("heavy_tank_equipment")
        {
            Some(EquipmentType::Tanks)
        } else if equipment.starts_with("fighter_equipment") {
            Some(EquipmentType::Fighter)
        } else if equipment.starts_with("CAS_equipment") {
            Some(EquipmentType::Cas)
        } else {
            None
        }
    });
    if design.kind == Some(EquipmentType::Fighter) && design.plan.modules.values().any(|m| m.contains("bomb") || m.contains("rocket")) {
        design.kind = Some(EquipmentType::Cas);
    }
    if let Some(org) = design.design_team {
        let m = aoww_types::cast::to_u32(
            world
                .production
                .mio
                .mios
                .binary_search_by_key(&(owner.raw(), org), |i| (i.country, i.org))
                .map_err(|_| CommandError::invalid("design MIO not owned by country"))?,
        );
        let kind = design.kind.ok_or(CommandError::forbidden("MIO design needs supported equipment"))?;
        if !crate::mio::mio_can_design_equipment(world, host, aoww_types::CountryId(owner.raw()), &design.plan.equipment, kind, m) {
            return Err(CommandError::forbidden("MIO cannot design this equipment"));
        }
        design.mio_equipment_bonus = crate::mio::mio_design_equipment_bonus(world, m, &design.plan.equipment, kind);
        if design.mio_equipment_bonus.values().any(|v| !v.is_finite()) {
            return Err(CommandError::invalid("invalid MIO equipment bonus"));
        }
    } else {
        design.mio_equipment_bonus.clear();
    }
    design.equipment_rewards =
        equipment_reward_snapshot(world, host, owner, &design.plan.equipment, &[], parent_design.map(|d| &d.equipment_rewards), false);
    design.id = world.equipment.next_design_id;
    let next = world.equipment.next_design_id.checked_add(1).ok_or(CommandError::invalid("design id overflow"))?;
    design.version = version;
    if design.name.is_empty() {
        design.name = format!("{} variant {version}", design.plan.equipment);
    }
    design.ready = design.allow_without_tech
        || crate::equipment_designs::design_type_unlocked(world, aoww_types::CountryId(owner.raw()), &design.plan.equipment);
    let id = design.id;
    let org = design.design_team;
    if let Some(designs) = world.equipment.equipment_designs.get_mut(c) {
        designs.push(design);
    }
    world.equipment.next_design_id = next;
    activate_equipment_designs(world, host, owner);
    if run_callback && let Some(org) = org {
        crate::mio::assigned_variant_mio(world, host, owner, org);
    }
    Ok(id)
}

/// Incomplete fits may be previewed; creation separately checks technology and XP.
pub fn tank_display_plan(
    w: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    equipment: &str,
    parent: Option<u32>,
    modules: &BTreeMap<String, String>,
    upgrades: &BTreeMap<String, u32>,
) -> Result<DesignPlan, CommandError> {
    tank_display_plan_with_mio(w, host, owner, equipment, parent, modules, upgrades, inherited_design_mio(w, owner, parent)?)
}

pub fn tank_display_plan_with_mio(
    w: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    equipment: &str,
    parent: Option<u32>,
    modules: &BTreeMap<String, String>,
    upgrades: &BTreeMap<String, u32>,
    mio: Option<u32>,
) -> Result<DesignPlan, CommandError> {
    if mio.is_some_and(|m| !crate::mio::mio_can_design_equipment(w, host, owner, equipment, EquipmentType::Tanks, m)) {
        return Err(CommandError::forbidden("MIO cannot design this country's equipment"));
    }
    let source =
        parent.map(|id| equipment_design(w, owner, id).ok_or(CommandError::invalid("parent design not owned by country"))).transpose()?;
    let mut plan = w.st.equipment.resolve_design(equipment, source.map(|d| &d.plan), modules, upgrades).map_err(CommandError::invalid)?;
    let mio_bonus = mio
        .map(|m| crate::mio::mio_design_equipment_bonus(w, m, equipment, EquipmentType::Tanks))
        .or_else(|| {
            parent
                .and_then(|id| crate::licenses::license_versions::licensed_foreign_equipment_snapshot(w, owner, id))
                .map(|d| d.mio_equipment_bonus.clone())
        })
        .unwrap_or_default();
    let rewards = equipment_reward_snapshot(w, host, owner, equipment, &[], source.map(|d| &d.equipment_rewards), false);
    let bonus = rewards.combined(&mio_bonus);
    aoww_economy::equipment_designs::apply_equipment_bonus_to_plan(&mut plan, &bonus);
    Ok(plan)
}

pub fn equipment_design(w: &World, owner: CountryId, id: u32) -> Option<&EquipmentDesign> {
    equipment_design_of(&w.equipment, owner, id)
}

/// [`equipment_design`] over the economy's own equipment state.
pub fn equipment_design_of(equipment: &EquipmentState, owner: CountryId, id: u32) -> Option<&EquipmentDesign> {
    let owner = owner.raw();
    equipment.equipment_designs.get(owner as usize)?.iter().find(|d| d.id == id && !d.retired)
}

pub fn design_type_unlocked(w: &World, owner: CountryId, equipment: &str) -> bool {
    let owner = owner.raw();
    let Some(researched) = w.research.researched.get(owner as usize) else {
        return false;
    };
    let enabled = |name: &str| w.st.tech.techs.iter().zip(researched).any(|(tech, &done)| done && tech.enables.iter().any(|id| id == name));
    let explicit = enabled(equipment);
    let Some(source) = w.st.equipment.duplicate_source(equipment) else {
        return explicit;
    };
    if !w.st.equipment.equipment_types(equipment).contains("armor") {
        return explicit;
    }
    // Amphibious-drive grants every role level, but its duplicated physical
    // chassis must itself be researched. A role is not a newer chassis.
    if !enabled(source) {
        return false;
    }
    if explicit {
        return true;
    }
    // Native flame projects grant the flame-only weapon and sub-units,
    // with no literal flame chassis enable list. Join that explicit module
    // entitlement to this exact declared duplicate's researched source.
    w.st.equipment.equipment_types(equipment).contains("flame")
        && w.st.tech.techs.iter().zip(researched).any(|(tech, &done)| {
            done && tech.enables_modules.iter().any(|module| w.st.equipment.module_allows_equipment_type(module, "flame"))
        })
}

pub fn design_technology_ready(w: &World, host: &dyn EconomyHost, owner: CountryId, design: &EquipmentDesign) -> bool {
    let owner = owner.raw();
    !design.retired
        && design.ready
        && (design.allow_without_tech
            || w.research.researched.get(owner as usize).is_some_and(|researched| {
                design_type_unlocked(w, aoww_types::CountryId(owner), &design.plan.equipment)
                    && design.plan.modules.values().all(|m| m == "empty" || w.st.tech.module_unlocked(researched, m))
                    && w.st
                        .equipment
                        .design_upgrade_requirements(&design.plan)
                        .all(|(_, _, condition)| host.script_trigger(w, condition, CountryId(owner)) == Some(true))
            }))
}

pub fn production_line_technology_ready(w: &World, host: &dyn EconomyHost, owner: CountryId, line: &ProductionLine) -> bool {
    let owner = owner.raw();
    if line.equipment_type.is_missile() {
        return host.missile_production_ready(w, CountryId(owner), line.design_id);
    }
    if line.design_id == 0 && line.equipment_type.requires_native_land_model() {
        return false; // A category-only line would erase the known produced model identity.
    }
    if line.design_id == 0 && (line.equipment_type.stock_slot().is_some() || line.equipment_type == EquipmentType::Train) {
        return selected_anonymous_production_model(w, host, aoww_types::CountryId(owner), line.equipment_type).is_ok();
    }
    line.design_id == 0
        || equipment_design(w, aoww_types::CountryId(owner), line.design_id).is_some_and(|d| {
            design_technology_ready(w, host, aoww_types::CountryId(owner), d)
                && (!line.equipment_type.requires_native_land_model()
                    || w.st
                        .equipment
                        .equipment_production_condition(&d.plan.equipment)
                        .is_none_or(|condition| host.script_trigger(w, condition, CountryId(owner)) == Some(true)))
        })
}

/// Exact representative for the legacy anonymous land/train production adapter.
/// Native equipment `year`, inherited `build_cost_ic`/`resources`, module
/// requirements and `can_be_produced` govern the same model at every endpoint.
/// The catalog's oldest-model fallback describes old anonymous stock; it is
/// not production authorization. Customized imports use their named IDs.
pub fn selected_anonymous_production_model(
    w: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    kind: EquipmentType,
) -> Result<DesignPlan, CommandError> {
    let owner = owner.raw();
    if w.alive.get(owner as usize) != Some(&true) || w.research.researched.get(owner as usize).is_none() {
        return Err(CommandError::invalid("invalid anonymous equipment producer"));
    }
    if kind.requires_native_land_model() || (kind.stock_slot().is_none() && kind != EquipmentType::Train) {
        return Err(CommandError::forbidden("equipment family requires a separate production adapter"));
    }
    let enabled = crate::licenses::enabled_equipment(w, owner as usize);
    let model = w.st.equipment.best_enabled_model(kind.archetype(), &enabled);
    if model == kind.archetype() || !enabled.contains(model) || w.st.equipment.kind_of(model) != Some(kind) {
        return Err(CommandError::forbidden("no unlocked exact anonymous production model"));
    }
    if w.st
        .equipment
        .equipment_production_condition(model)
        .is_some_and(|condition| host.script_trigger(w, condition, CountryId(owner)) != Some(true))
    {
        return Err(CommandError::invalid("equipment production condition is false or unknown"));
    }
    let plan = w.st.equipment.resolve_design(model, None, &BTreeMap::new(), &BTreeMap::new()).map_err(CommandError::invalid)?;
    if !plan.complete || plan.ic_cost <= 0 || plan.resources.iter().any(|&v| v < 0) {
        return Err(CommandError::forbidden("anonymous production model is incomplete"));
    }
    let probe = EquipmentDesign { plan: plan.clone(), ..Default::default() };
    if !design_missing_modules(w, host, CountryId(owner), &probe).is_empty()
        || !design_missing_upgrades(w, host, CountryId(owner), &probe).is_empty()
    {
        return Err(CommandError::forbidden("anonymous production model requires unavailable components"));
    }
    Ok(plan)
}

/// New families never inherit the legacy "oldest model is universally available" fallback.
/// An unlocked real model must resolve a complete, positive-cost native design.
pub fn native_land_production_plan(w: &World, host: &dyn EconomyHost, owner: CountryId, kind: EquipmentType) -> Option<DesignPlan> {
    let owner = owner.raw();
    if !kind.requires_native_land_model() {
        return None;
    }
    let enabled = crate::licenses::enabled_equipment(w, owner as usize);
    let model = w.st.equipment.best_enabled_model(kind.archetype(), &enabled);
    if !enabled.contains(model) || w.st.equipment.kind_of(model) != Some(kind) {
        return None;
    }
    // Imported customized licenses already have a concrete local design ID. Do not
    // reconstruct their module snapshot from a representative base-equipment key.
    if !design_type_unlocked(w, aoww_types::CountryId(owner), model) {
        return None;
    }
    if w.st
        .equipment
        .equipment_production_condition(model)
        .is_some_and(|condition| host.script_trigger(w, condition, CountryId(owner)) != Some(true))
    {
        return None;
    }
    let plan = w.st.equipment.resolve_design(model, None, &BTreeMap::new(), &BTreeMap::new()).ok()?;
    let probe = EquipmentDesign { plan: plan.clone(), ..Default::default() };
    if !design_missing_modules(w, host, CountryId(owner), &probe).is_empty()
        || !design_missing_upgrades(w, host, CountryId(owner), &probe).is_empty()
    {
        return None;
    }
    (plan.complete && plan.ic_cost > 0).then_some(plan)
}

/// Same parent-free reward snapshot and cost layer as default native acceptance.
pub fn native_land_production_cost(w: &World, host: &dyn EconomyHost, owner: CountryId, kind: EquipmentType) -> Option<i64> {
    let owner = owner.raw();
    let plan = native_land_production_plan(w, host, aoww_types::CountryId(owner), kind)?;
    let equipment_rewards = equipment_reward_snapshot(w, host, CountryId(owner), &plan.equipment, &[], None, false);
    Some(EquipmentDesign { plan, equipment_rewards, ..Default::default() }.effective_ic_cost())
}

pub fn preview_player_design_with_upgrades(
    w: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    equipment: &str,
    name: &str,
    parent_id: Option<u32>,
    changes: &BTreeMap<String, String>,
    upgrades: &BTreeMap<String, u32>,
) -> Result<(DesignPlan, i32, u32), CommandError> {
    let mio = inherited_design_mio(w, owner, parent_id)?;
    preview_player_design_with_upgrades_and_mio(w, host, owner, equipment, name, parent_id, changes, upgrades, mio)
}

pub fn preview_player_design_with_upgrades_and_mio(
    w: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    equipment: &str,
    name: &str,
    parent_id: Option<u32>,
    changes: &BTreeMap<String, String>,
    upgrades: &BTreeMap<String, u32>,
    mio: Option<u32>,
) -> Result<(DesignPlan, i32, u32), CommandError> {
    preview_land_design_cost(w, host, owner, equipment, name, parent_id, changes, upgrades, mio)
        .map(|(plan, cost, parent, _)| (plan, cost, parent))
}

#[cfg(any(test, feature = "test-support"))]
pub fn create_player_design(
    w: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    equipment: &str,
    name: &str,
    parent_id: Option<u32>,
    changes: &BTreeMap<String, String>,
) -> Result<(u32, i32), CommandError> {
    create_player_design_with_upgrades(w, host, owner, equipment, name, parent_id, changes, &BTreeMap::new())
}

pub fn create_player_design_with_upgrades(
    w: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    equipment: &str,
    name: &str,
    parent_id: Option<u32>,
    changes: &BTreeMap<String, String>,
    upgrades: &BTreeMap<String, u32>,
) -> Result<(u32, i32), CommandError> {
    let foreign = parent_id.and_then(|id| crate::licenses::license_versions::licensed_foreign_equipment_snapshot(w, owner, id)).cloned();
    let mio = inherited_design_mio(w, owner, parent_id)?;
    let result = create_player_design_with_upgrades_and_mio(w, host, owner, equipment, name, parent_id, changes, upgrades, mio)?;
    if let Some(source) = foreign
        && let Some(d) = w.equipment.equipment_designs.get_mut(owner.index()).and_then(|ds| ds.iter_mut().find(|d| d.id == result.0))
    {
        d.design_team = source.design_team;
        d.mio_equipment_bonus = source.mio_equipment_bonus;
    }
    Ok(result)
}

pub fn create_player_design_with_upgrades_and_mio(
    w: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    equipment: &str,
    name: &str,
    parent_id: Option<u32>,
    changes: &BTreeMap<String, String>,
    upgrades: &BTreeMap<String, u32>,
    mio: Option<u32>,
) -> Result<(u32, i32), CommandError> {
    let mut staged = w.clone();
    let result = create_land_design_committed(&mut staged, host, owner, equipment, name, parent_id, changes, upgrades, mio)?;
    *w = staged;
    Ok(result)
}

pub fn design_production_kind(w: &World, host: &dyn EconomyHost, owner: CountryId, id: u32) -> Result<EquipmentType, CommandError> {
    let owner = owner.raw();
    let design = equipment_design(w, aoww_types::CountryId(owner), id).ok_or(CommandError::not_found("design"))?;
    if !design.ready || (!design.allow_without_tech && !design_type_unlocked(w, aoww_types::CountryId(owner), &design.plan.equipment)) {
        return Err(CommandError::forbidden("design awaits equipment technology"));
    }
    let missing = design_missing_modules(w, host, CountryId(owner), design);
    if !missing.is_empty() {
        return Err(CommandError::MissingTechnology { what: "module", items: missing });
    }
    let missing = design_missing_upgrades(w, host, CountryId(owner), design);
    if !missing.is_empty() {
        return Err(CommandError::MissingTechnology { what: "upgrade", items: missing });
    }
    if design.obsolete {
        return Err(CommandError::forbidden("design is obsolete"));
    }
    if !design.plan.complete {
        return Err(CommandError::invalid("design lacks required modules"));
    }
    if design.kind.is_some_and(EquipmentType::is_missile) && !host.missile_production_ready(w, CountryId(owner), design.id) {
        return Err(CommandError::forbidden("actual one-use missile model or native production condition unavailable"));
    }
    if design.kind.is_some_and(EquipmentType::requires_native_land_model)
        && w.st
            .equipment
            .equipment_production_condition(&design.plan.equipment)
            .is_some_and(|condition| host.script_trigger(w, condition, CountryId(owner)) != Some(true))
    {
        return Err(CommandError::forbidden("native equipment production condition unavailable"));
    }
    design.kind.ok_or(CommandError::forbidden("this equipment needs unimplemented naval or special production"))
}

pub fn check_set_production_design(
    w: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    line_id: u32,
    design_id: u32,
) -> Result<(), CommandError> {
    let owner = owner.raw();
    let line = w
        .production
        .production_lines
        .get(owner as usize)
        .and_then(|lines| lines.iter().find(|l| l.id == line_id))
        .ok_or(CommandError::not_found("production line"))?;
    if design_id == 0 {
        let kind = line.equipment_type;
        if kind.requires_native_land_model() {
            native_land_production_plan(w, host, aoww_types::CountryId(owner), kind)
                .ok_or(CommandError::forbidden("no complete unlocked native equipment model"))?;
            return Ok(());
        }
        if kind.stock_slot().is_some() || kind == EquipmentType::Train {
            selected_anonymous_production_model(w, host, aoww_types::CountryId(owner), kind)?;
        }
        if kind.is_missile() {
            return Err(CommandError::forbidden("missile production requires an actual model"));
        }
    } else {
        design_production_kind(w, host, aoww_types::CountryId(owner), design_id)?;
    }
    Ok(())
}

pub fn check_add_design_production(
    w: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    id: u32,
    progress: f64,
) -> Result<(), CommandError> {
    let owner = owner.raw();
    design_production_kind(w, host, aoww_types::CountryId(owner), id)?;
    if !progress.is_finite() || !(0.0..=1.0).contains(&progress) {
        return Err(CommandError::invalid("invalid production progress"));
    }
    w.production.next_line_id.checked_add(1).ok_or(CommandError::invalid("line id overflow"))?;
    Ok(())
}

pub fn add_design_production(
    w: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    id: u32,
    factories: u32,
    progress: f64,
    amount: Option<u32>,
    manual: bool,
) -> Result<u32, CommandError> {
    check_add_design_production(w, host, owner, id, progress)?;
    let kind = design_production_kind(w, host, owner, id)?;
    let cost = equipment_design(w, owner, id).ok_or(CommandError::forbidden("equipment design not found"))?.effective_ic_cost();
    let line_id = w.production.next_line_id;
    let next = w.production.next_line_id + 1;
    let start_efficiency = crate::factory_capacity::production_start_efficiency(w, owner.index());
    let Some(lines) = w.production.production_lines.get_mut(owner.index()) else {
        return Err(CommandError::invalid("invalid production owner"));
    };
    lines.push(ProductionLine {
        id: line_id,
        equipment_type: kind,
        factories: if amount == Some(0) { 0 } else { factories },
        efficiency: start_efficiency,
        progress: aoww_types::cast::f64_to_i64((progress * cost as f64).round()),
        penalty: 0,
        design_id: id,
        remaining: amount,
    });
    w.production.next_line_id = next;
    if manual && let Some(flag) = w.production.production_manual.get_mut(owner.index()) {
        *flag = true;
    }
    Ok(line_id)
}

pub fn line_profile(w: &World, host: &dyn EconomyHost, c: usize, line: &ProductionLine) -> (i64, [i32; res::N]) {
    if let Some(conversion) = equipment_conversion(w, CountryId(aoww_types::cast::to_u16(c)), line.id) {
        return (conversion.ic_cost, conversion.resources.map(|v| aoww_types::cast::f64_to_i32(v.ceil().clamp(0.0, f64::from(i32::MAX)))));
    }
    if line.design_id != 0
        && let Some(design) = equipment_design(w, CountryId(aoww_types::cast::to_u16(c)), line.design_id)
    {
        return (design.effective_ic_cost(), design.plan.resources);
    }
    if line.equipment_type.requires_native_land_model() {
        return (i64::MAX, [0; res::N]);
    }
    if line.design_id == 0 && (line.equipment_type.stock_slot().is_some() || line.equipment_type == EquipmentType::Train) {
        let Ok(plan) =
            selected_anonymous_production_model(w, host, aoww_types::CountryId(aoww_types::cast::to_u16(c)), line.equipment_type)
        else {
            return (i64::MAX, [0; res::N]);
        };
        let factor = (1.0
            + equipment_reward_snapshot(w, host, CountryId(aoww_types::cast::to_u16(c)), &plan.equipment, &[], None, true)
                .bonus("build_cost_ic"))
        .max(0.0);
        // Resource rewards are consumed by line_resource_cost exactly once.
        return (aoww_types::cast::f64_to_i64((plan.ic_cost as f64 * factor).round().max(1.0)), plan.resources);
    }
    (
        {
            let model = w.st.equipment.best_enabled_model(line.equipment_type.archetype(), &crate::licenses::enabled_equipment(w, c));
            let factor = (1.0
                + equipment_reward_snapshot(w, host, CountryId(aoww_types::cast::to_u16(c)), model, &[], None, true)
                    .bonus("build_cost_ic"))
            .max(0.0);
            aoww_types::cast::f64_to_i64((line.equipment_type.ic_cost() as f64 * factor).round().max(1.0))
        },
        w.countries.line_costs.get(c).and_then(|costs| costs.get(line.equipment_type as usize)).copied().unwrap_or([0; res::N]),
    )
}

pub fn design_missing_modules(w: &World, _host: &dyn EconomyHost, owner: CountryId, design: &EquipmentDesign) -> Vec<String> {
    if design.allow_without_tech {
        return Vec::new();
    }
    let Some(researched) = w.research.researched.get(owner.index()) else {
        return vec!["invalid owner".into()];
    };
    design
        .plan
        .modules
        .values()
        .filter(|m| m.as_str() != "empty")
        .filter(|m| !w.st.tech.module_unlocked(researched, m))
        .cloned()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

pub fn design_missing_upgrades(w: &World, host: &dyn EconomyHost, owner: CountryId, design: &EquipmentDesign) -> Vec<String> {
    if design.allow_without_tech {
        return Vec::new();
    }
    if w.research.researched.get(owner.index()).is_none() {
        return vec!["invalid owner".into()];
    }
    w.st.equipment
        .design_upgrade_requirements(&design.plan)
        .filter(|(_, _, condition)| host.script_trigger(w, condition, owner) != Some(true))
        .map(|(name, level, condition)| {
            format!("{} level {} requires {}", name, level, condition.get_str("has_tech").unwrap_or("upgrade condition"))
        })
        .collect()
}

/// Player drafts never inherit the script-only technology exemption.
#[cfg(any(test, feature = "test-support"))]
pub fn preview_player_design(
    w: &World,
    host: &dyn EconomyHost,
    owner: CountryId,
    equipment: &str,
    name: &str,
    parent_id: Option<u32>,
    changes: &BTreeMap<String, String>,
) -> Result<(DesignPlan, i32, u32), CommandError> {
    crate::equipment_designs::preview_player_design_with_upgrades(w, host, owner, equipment, name, parent_id, changes, &BTreeMap::new())
}

pub fn set_production_design(
    w: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    line_id: u32,
    design_id: u32,
) -> Result<(), CommandError> {
    if design_id == 0 {
        let kind = w
            .production
            .production_lines
            .get(owner.index())
            .and_then(|lines| lines.iter().find(|line| line.id == line_id))
            .ok_or(CommandError::not_found("production line"))?
            .equipment_type;
        if kind.requires_native_land_model() {
            let frozen = bind_native_land_production(w, host, owner, kind)?;
            return set_production_design(w, host, owner, line_id, frozen);
        }
        if kind.stock_slot().is_some() || kind == EquipmentType::Train {
            crate::equipment_designs::selected_anonymous_production_model(w, host, aoww_types::CountryId(owner.raw()), kind)?;
        }
    }
    let kind = if design_id == 0 {
        if w.production
            .production_lines
            .get(owner.index())
            .and_then(|lines| lines.iter().find(|l| l.id == line_id))
            .is_some_and(|l| l.equipment_type.is_missile())
        {
            return Err(CommandError::forbidden("missile production requires an actual model"));
        }
        None
    } else {
        Some(crate::equipment_designs::design_production_kind(w, host, aoww_types::CountryId(owner.raw()), design_id)?)
    };
    let start_efficiency = crate::factory_capacity::production_start_efficiency(w, owner.index());
    let line = w
        .production
        .production_lines
        .get_mut(owner.index())
        .and_then(|lines| lines.iter_mut().find(|l| l.id == line_id))
        .ok_or(CommandError::not_found("production line"))?;
    let changed = line.design_id != design_id;
    if changed {
        line.efficiency = start_efficiency;
        line.progress = 0;
    }
    if let Some(kind) = kind {
        line.equipment_type = kind;
    }
    line.design_id = design_id;
    if changed {
        remove_equipment_conversion(w, owner, line_id);
    }
    if let Some(flag) = w.production.production_manual.get_mut(owner.index()) {
        *flag = true;
    }
    Ok(())
}

/// Freeze the identity of new train output, without binding its anonymous
/// production line or replaying variant creation. Historical stock is never
/// assigned the country's current researched representative by this hook.
pub fn freeze_produced_train_model(
    w: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    line: &ProductionLine,
) -> Result<Option<u32>, CommandError> {
    let c = owner.index();
    if c >= w.st.n_countries || w.equipment.equipment_designs.get(c).is_none() {
        return Err(CommandError::invalid("invalid train producer"));
    }
    if line.equipment_type != EquipmentType::Train {
        return Err(CommandError::forbidden("production line is not a train line"));
    }
    if line.design_id != 0 {
        let design = crate::equipment_designs::equipment_design(w, aoww_types::CountryId(owner.raw()), line.design_id)
            .ok_or(CommandError::invalid("unknown produced train design"))?;
        if design.kind != Some(EquipmentType::Train)
            || w.st.equipment.kind_of(&design.plan.equipment) != Some(EquipmentType::Train)
            || !design.plan.complete
            || design.plan.ic_cost <= 0
            || !design.ready
        {
            return Err(CommandError::invalid("invalid produced train design"));
        }
        return Ok(Some(design.id));
    }
    let model =
        crate::equipment_designs::selected_anonymous_production_model(w, host, aoww_types::CountryId(owner.raw()), EquipmentType::Train)?
            .equipment;
    let maker = crate::mio::mio_line_index(w).get(&(owner.raw(), line.id)).copied();
    freeze_native_train_snapshot(w, host, owner, &model, maker)
}

/// Script rewards that specify a real native train model retain that exact
/// type, even when the receiver's researched representative is different.
/// A category-only grant remains Unknown; it has no assigned manufacturer.
pub fn freeze_script_train_model(
    w: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    native_model: &str,
) -> Result<Option<u32>, CommandError> {
    let model = if matches!(native_model, "train" | "trains") { EquipmentType::Train.archetype() } else { native_model };
    freeze_native_train_snapshot(w, host, owner, model, None)
}

/// User-selected ordering: add global and branch modifiers, clamp the
/// resulting factor at zero, and round once after the licensed design fee.
/// MIO reassignment remains a separate fee.
pub fn country_equipment_design_xp(w: &World, owner: CountryId, licensed_fee: f64, branch: u8) -> Result<i32, CommandError> {
    let mods = w.countries.country_mods.get(owner.index()).ok_or(CommandError::invalid("design owner out of range"))?;
    let specific = match branch {
        0 => mods.land_equipment_upgrade_xp_cost,
        1 => mods.air_equipment_upgrade_xp_cost,
        2 => mods.naval_equipment_upgrade_xp_cost,
        _ => return Err(CommandError::invalid("invalid design XP branch")),
    };
    if !specific.is_finite() || !mods.equipment_upgrade_xp_cost.is_finite() {
        return Err(CommandError::invalid("invalid country design XP modifier"));
    }
    aoww_economy::equipment_designs::country_design_xp_cost(licensed_fee, mods.equipment_upgrade_xp_cost, specific)
        .map_err(CommandError::invalid)
}

/// A first unlock creates a pending variant once. Revoking that technology
/// cannot uncreate the model, discard physical equipment or retake snapshots.
pub fn design_creation_state_valid(w: &World, owner: CountryId, design: &EquipmentDesign) -> bool {
    design.retired
        || design.ready
        || !(design.allow_without_tech
            || crate::equipment_designs::design_type_unlocked(w, aoww_types::CountryId(owner.raw()), &design.plan.equipment))
}

/// Bind the exact unlocked native model before a new category's first physical output.
/// The resolved model becomes immutable named equipment, rather than anonymous stock
/// whose combat properties could later change with research.
pub fn bind_native_land_production(
    w: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    kind: EquipmentType,
) -> Result<u32, CommandError> {
    let plan = crate::equipment_designs::native_land_production_plan(w, host, aoww_types::CountryId(owner.raw()), kind)
        .ok_or(CommandError::forbidden("no complete unlocked native equipment model"))?;
    let mut name = format!("{} [{}]", plan.equipment, w.equipment.next_design_id);
    while w.equipment.equipment_designs.get(owner.index()).is_some_and(|ds| ds.iter().any(|d| d.name == name)) {
        name.push('*');
    }
    let mut design = EquipmentDesign { name, ..Default::default() };
    design.plan.equipment = plan.equipment;
    grant_equipment_design_inner(w, host, owner, design, &BTreeMap::new(), &BTreeMap::new(), 0, false)
}

pub fn grant_equipment_design(
    w: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    design: EquipmentDesign,
    modules: &BTreeMap<String, String>,
    upgrades: &BTreeMap<String, u32>,
    parent_version: u32,
) -> Result<u32, CommandError> {
    grant_equipment_design_inner(w, host, owner, design, modules, upgrades, parent_version, true)
}

pub fn activate_equipment_designs(w: &mut World, host: &dyn EconomyHost, owner: CountryId) {
    let c = owner.index();
    let activate: Vec<_> = w
        .equipment
        .equipment_designs
        .get(c)
        .map(|ds| {
            ds.iter()
                .filter(|d| {
                    !d.retired
                        && !d.ready
                        && crate::equipment_designs::design_type_unlocked(w, aoww_types::CountryId(owner.raw()), &d.plan.equipment)
                })
                .map(|d| d.id)
                .collect()
        })
        .unwrap_or_default();
    if let Some(ds) = w.equipment.equipment_designs.get_mut(c) {
        for design in ds {
            if activate.contains(&design.id) {
                design.ready = true;
            }
        }
    }
    let obsolete: Vec<_> = w
        .equipment
        .equipment_designs
        .get(c)
        .map(|ds| {
            ds.iter()
                .filter(|d| {
                    crate::equipment_designs::design_technology_ready(w, host, aoww_types::CountryId(owner.raw()), d) && d.mark_older
                })
                .map(|d| (d.plan.equipment.clone(), d.version))
                .collect()
        })
        .unwrap_or_default();
    if let Some(ds) = w.equipment.equipment_designs.get_mut(c) {
        for design in ds {
            if obsolete.iter().any(|(equipment, version)| *equipment == design.plan.equipment && *version > design.version) {
                design.obsolete = true;
            }
        }
    }
}

/// Resource amounts stay fractional until the whole line's daily request is rounded.
/// The immutable design snapshot and the live manufacturer's modifier both apply.
pub fn line_resource_cost(w: &World, host: &dyn EconomyHost, c: usize, line: &ProductionLine, manufacturer_factor: f32) -> [f64; res::N] {
    if let Some(conversion) = equipment_conversion(w, CountryId(aoww_types::cast::to_u16(c)), line.id) {
        return conversion.resources.map(|v| v * (1.0 + manufacturer_factor as f64).max(0.0));
    }
    let resources = (line.design_id != 0)
        .then(|| crate::equipment_designs::equipment_design(w, aoww_types::CountryId(aoww_types::cast::to_u16(c)), line.design_id))
        .flatten()
        .map(|d| d.effective_resources())
        .unwrap_or_else(|| {
            if line.design_id == 0 && (line.equipment_type.stock_slot().is_some() || line.equipment_type == EquipmentType::Train) {
                let Ok(plan) = crate::equipment_designs::selected_anonymous_production_model(
                    w,
                    host,
                    aoww_types::CountryId(aoww_types::cast::to_u16(c)),
                    line.equipment_type,
                ) else {
                    return [0.0; res::N];
                };
                let factor = (1.0
                    + equipment_reward_snapshot(w, host, CountryId(aoww_types::cast::to_u16(c)), &plan.equipment, &[], None, true)
                        .bonus("resources"))
                .max(0.0);
                return plan.resources.map(|v| v as f64 * factor);
            }
            let model = w.st.equipment.best_enabled_model(line.equipment_type.archetype(), &crate::licenses::enabled_equipment(w, c));
            let factor = (1.0
                + equipment_reward_snapshot(w, host, CountryId(aoww_types::cast::to_u16(c)), model, &[], None, true).bonus("resources"))
            .max(0.0);
            crate::equipment_designs::line_profile(w, host, c, line).1.map(|v| v as f64 * factor)
        });
    resources.map(|v| v * (1.0 + manufacturer_factor as f64).max(0.0))
}

pub fn equipment_designs_valid(w: &World, host: &dyn crate::EconomyEquipmentHost) -> bool {
    if w.equipment.equipment_designs.len() != w.st.n_countries
        || w.production.production_lines.len() != w.st.n_countries
        || w.equipment.next_design_id == 0
    {
        return false;
    }
    let mut ids = std::collections::BTreeSet::new();
    for (c, designs) in w.equipment.equipment_designs.iter().enumerate() {
        for d in designs {
            if d.id == 0
                || d.id >= w.equipment.next_design_id
                || !ids.insert(d.id)
                || d.version == 0
                || (d.retired && !d.obsolete)
                || d.name.is_empty()
                || d.plan.ic_cost <= 0
                || d.plan.resources.iter().any(|&r| r < 0)
                || d.plan.stats.values().any(|v| !v.is_finite())
                || d.mio_equipment_bonus.values().any(|v| !v.is_finite())
                || (d.design_team.is_none() && !d.mio_equipment_bonus.is_empty())
                || d.design_team.is_some_and(|org| {
                    w.st.mio.organizations.get(org as usize).is_none()
                        || (!d.retired
                            && !crate::licenses::license_versions::has_licensed_design_origin(
                                w,
                                CountryId(aoww_types::cast::to_u16(c)),
                                d.id,
                            )
                            && w.production
                                .mio
                                .mios
                                .binary_search_by_key(&(aoww_types::cast::to_u16(c), org), |i| (i.country, i.org))
                                .is_err())
                })
                || (crate::licenses::license_versions::has_licensed_design_origin(w, CountryId(aoww_types::cast::to_u16(c)), d.id)
                    && !crate::licenses::license_versions::licensed_design_mio_valid(w, CountryId(aoww_types::cast::to_u16(c)), d))
            {
                return false;
            }
            // A model of the aircraft designer is judged against the aircraft catalog instead.
            if !w
                .st
                .equipment
                .resolve_design(&d.plan.equipment, Some(&d.plan), &Default::default(), &Default::default())
                .is_ok_and(|current| current == d.plan)
            {
                if host.catalog_design_valid(w, CountryId(aoww_types::cast::to_u16(c)), d) {
                    continue;
                }
                return false;
            }
            if !design_creation_state_valid(w, CountryId(aoww_types::cast::to_u16(c)), d) {
                return false;
            }
        }
        for line in w.production.production_lines.get(c).into_iter().flatten() {
            if line.equipment_type.is_missile()
                && (line.design_id == 0 || !aoww_world::shared_reads::missile_model_valid_of(&w.st, &w.equipment, line.design_id))
            {
                return false;
            }
            if line.design_id != 0
                && !designs
                    .iter()
                    .any(|d| d.id == line.design_id && !d.retired && d.ready && d.plan.complete && d.kind == Some(line.equipment_type))
            {
                return false;
            }
        }
    }
    true
}
