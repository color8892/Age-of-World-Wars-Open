use super::{BTreeMap, BTreeSet, NavalDesign, NavalEquipmentSnapshot, NavalPortRepairEntry, ResolvedDesign, World};
use crate::naval_construction::naming_history::historical_naval_design;
use crate::naval_construction::work_orders::{naval_mio_assignment, resolve_naval_work_design};
use crate::{NavalAirHost, NavalCommandError};
use aoww_navy::naval_ship_catalog::{DlcEligibility, NavalDesignRecipe, NavalXpRules, NoDlc, Tristate};
use aoww_navy::naval_ship_runtime::ShipInstance;
use aoww_types::CountryId;
use aoww_world::Bin;
use std::collections::HashMap;
use std::sync::Arc;

/// Only valid during one immutable read of the world. Select once for each
/// source, owner, hull and variant. Errors do not survive the read either.
#[derive(Default)]
pub struct ServiceDesignCache {
    index: HashMap<u16, HashMap<String, HashMap<Option<(String, String)>, usize>>>,
    fits: Vec<Result<Arc<ResolvedDesign>, String>>,
}

impl ServiceDesignCache {
    pub(crate) fn get_or_insert_with(
        &mut self,
        ship: &ShipInstance,
        compute: impl FnOnce() -> Result<Arc<ResolvedDesign>, String>,
    ) -> Result<&Arc<ResolvedDesign>, String> {
        let hulls = self.index.entry(ship.owner).or_default();
        let index = hulls.get(&ship.hull).and_then(|variants| variants.get(&ship.variant));
        let i = match index {
            Some(&i) => i,
            None => {
                let i = self.fits.len();
                self.fits.push(compute());
                hulls.entry(ship.hull.clone()).or_default().insert(ship.variant.clone(), i);
                i
            }
        };
        self.fits.get(i).ok_or_else(|| "missing cached service design".to_owned())?.as_ref().map_err(Clone::clone)
    }
}

pub(crate) fn shared_service_design(w: &World, ship: &ShipInstance) -> Result<Arc<ResolvedDesign>, String> {
    shared_service_design_with_host(w, None, ship).map_err(|e| e.to_string())
}

/// Resolve the current recipe, retaining its immutable fit. Only callers that
/// mutate the fit need to copy it. Keep host diagnostics in recipe selection.
pub fn shared_service_design_with_host(
    w: &World,
    host: Option<&dyn NavalAirHost>,
    ship: &ShipInstance,
) -> Result<Arc<ResolvedDesign>, NavalCommandError> {
    let recipe = select_naval_service_recipe(w, host, ship)?;
    w.naval.composed_designs.compose_shared(&w.st.naval_catalog, recipe).map_err(|e| NavalCommandError::invalid(format!("{e:?}")))
}

pub fn resolve_naval_reference(w: &World, source: &str, hull: &str, variant: Option<&str>) -> Result<ResolvedDesign, NavalCommandError> {
    compose_naval_recipe(w, select_naval_reference_recipe(w, None, source, hull, variant)?)
}

pub fn resolve_naval_service_design(w: &World, ship: &ShipInstance) -> Result<ResolvedDesign, NavalCommandError> {
    compose_naval_recipe(w, select_naval_service_recipe(w, None, ship)?)
}

pub fn resolve_naval_service_design_with_host(
    w: &World,
    host: &dyn NavalAirHost,
    ship: &ShipInstance,
) -> Result<ResolvedDesign, NavalCommandError> {
    compose_naval_recipe(w, select_naval_service_recipe(w, Some(host), ship)?)
}

pub fn preview_naval_design(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    hull: &str,
    name: &str,
    source: Option<&str>,
    changes: &BTreeMap<String, String>,
    upgrade_changes: &BTreeMap<String, u32>,
    mio: Option<u32>,
) -> Result<(NavalDesign, ResolvedDesign, i32), NavalCommandError> {
    preview_naval_design_cost(w, host, owner, hull, name, source, changes, upgrade_changes, mio)
        .map(|(design, resolved, xp, _)| (design, resolved, xp))
}

pub fn create_naval_design(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    hull: &str,
    name: &str,
    source: Option<&str>,
    changes: &BTreeMap<String, String>,
    upgrades: &BTreeMap<String, u32>,
    mio: Option<u32>,
) -> Result<(u32, i32), NavalCommandError> {
    let mut staged = w.clone();
    let result = create_naval_design_committed(&mut staged, host, owner, hull, name, source, changes, upgrades, mio)?;
    *w = staged;
    Ok(result)
}

pub fn set_naval_design_obsolete(w: &mut World, owner: CountryId, id: u32, obsolete: bool) -> Result<(), NavalCommandError> {
    let design = w
        .naval
        .designs
        .get_mut(owner.index())
        .and_then(|d| d.iter_mut().find(|d| d.id == id && !d.retired))
        .ok_or_else(|| NavalCommandError::invalid("unknown owned naval design"))?;
    design.obsolete = obsolete;
    Ok(())
}

fn compose_naval_recipe(w: &World, recipe: NavalDesignRecipe) -> Result<ResolvedDesign, NavalCommandError> {
    w.naval.composed_designs.compose(&w.st.naval_catalog, recipe).map_err(|e| NavalCommandError::invalid(format!("{e:?}")))
}

pub fn validate_naval_production_design(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    hull: &str,
    variant: Option<&str>,
) -> Result<(), NavalCommandError> {
    resolve_naval_work_design(w, host, owner, hull, variant).map(|_| ())
}

/// Original numeric versions are per hull. A player stable id has no
/// proven relationship to that counter, so only its actual name is accepted.
pub fn resolve_naval_license_version(
    w: &World,
    source: u16,
    hull: &str,
    version: Option<u32>,
    name: Option<&str>,
) -> Result<Option<String>, NavalCommandError> {
    let tag = w.st.tags.get(source as usize).ok_or_else(|| NavalCommandError::invalid("unknown naval license source"))?;
    if let Some(name) = name {
        if player_naval_design(w, CountryId(source), hull, name).is_some() {
            if version.is_some() {
                return Err(NavalCommandError::forbidden("numeric original version is unavailable for this player design"));
            }
        } else if let Some(record) = w
            .naval
            .historical_designs
            .get(source as usize)
            .and_then(|v| v.iter().rev().find(|d| !d.pending && d.hull == hull && d.name == name))
        {
            if version.is_some_and(|version| version != record.version) {
                return Err(NavalCommandError::forbidden("naval name and numeric version identify different designs"));
            }
        } else if version.is_some() {
            return Err(NavalCommandError::invalid("numeric historical naval version was not saved"));
        }
        resolve_naval_reference(w, tag, hull, Some(name))?;
        return Ok(Some(name.into()));
    }
    match version {
        None | Some(0) => {
            resolve_naval_reference(w, tag, hull, None)?;
            Ok(None)
        }
        Some(version) => {
            let record = w
                .naval
                .historical_designs
                .get(source as usize)
                .and_then(|v| v.iter().find(|d| !d.pending && d.hull == hull && d.version == version))
                .ok_or_else(|| NavalCommandError::invalid("unknown original naval version"))?;
            if record.name.is_empty() {
                return Err(NavalCommandError::invalid("original unnamed naval version has no known runtime name"));
            }
            // Runtime references are names. Earlier duplicate names cannot
            // select a later fit while claiming an earlier numeric identity.
            if w.naval.historical_designs.get(source as usize).is_none_or(|designs| {
                designs.iter().rev().find(|d| !d.pending && d.hull == hull && d.name == record.name).is_none_or(|d| d.version != version)
            }) {
                return Err(NavalCommandError::forbidden(
                    "numeric naval version is shadowed by a later name; immutable runtime identity is unavailable",
                ));
            }
            Ok(Some(record.name.clone()))
        }
    }
}

pub fn preview_import_licensed_naval_design(
    w: &World,
    host: &dyn crate::NavalAirDesignHost,
    buyer: CountryId,
    name: &str,
    design: &ResolvedDesign,
    snapshot: &NavalEquipmentSnapshot,
) -> Result<NavalDesign, NavalCommandError> {
    let c = buyer.index();
    if w.alive.get(c) != Some(&true) || name.trim().is_empty() {
        return Err(NavalCommandError::invalid("invalid naval license buyer or name"));
    }
    let name = name.trim();
    let tag = w.st.tags.get(c).ok_or_else(|| NavalCommandError::invalid("invalid naval license buyer"))?;
    if w.naval.designs.get(c).is_some_and(|ds| ds.iter().any(|d| d.hull == design.hull && d.name == name))
        || w.st.naval_catalog.variants.contains_key(&(tag.clone(), design.hull.clone(), name.into()))
        || w.naval.historical_designs.get(c).is_some_and(|ds| ds.iter().any(|d| d.hull == design.hull && d.name == name))
    {
        return Err(NavalCommandError::forbidden("naval license name is reserved"));
    }
    if w.st.naval_catalog.hulls.get(&design.hull).is_none_or(|h| h.is_archetype) {
        return Err(NavalCommandError::forbidden("naval license requires a concrete hull"));
    }
    let mut fitted =
        w.st.naval_catalog
            .compose_design(&design.hull, &design.modules, &design.upgrades, true)
            .map_err(|e| NavalCommandError::invalid(format!("invalid licensed naval fit: {e:?}")))?;
    if snapshot.design_org.is_some_and(|org| org as usize >= w.st.mio.organizations.len())
        || snapshot.equipment_bonus.values().any(|v| !v.is_finite())
    {
        return Err(NavalCommandError::invalid("invalid licensed naval snapshot"));
    }
    let mut snapshot = snapshot.clone();
    snapshot.rewards = host.equipment_reward_snapshot(
        w,
        buyer,
        &design.hull,
        &crate::naval_construction::work_orders::naval_mio_categories(w, design),
        Some(&snapshot.rewards),
        false,
    );
    fitted.stats.apply_equipment_bonus(&snapshot.combined_bonus());
    if !fitted.stats.build_cost_ic.is_finite()
        || fitted.stats.build_cost_ic <= 0.0
        || !fitted.stats.max_strength.is_finite()
        || fitted.stats.max_strength <= 0.0
    {
        return Err(NavalCommandError::invalid("invalid licensed naval physical stats"));
    }
    let id = w
        .naval
        .designs
        .get(c)
        .map_or(0, |ds| ds.iter().map(|d| d.id).max().unwrap_or(0))
        .checked_add(1)
        .ok_or_else(|| NavalCommandError::invalid("naval design id overflow"))?;
    Ok(NavalDesign {
        id,
        hull: design.hull.clone(),
        name: name.into(),
        name_group: design.name_group.clone(),
        modules: design.modules.clone(),
        upgrades: design.upgrades.clone(),
        snapshot,
        ..Default::default()
    })
}

pub fn import_licensed_naval_design(
    w: &mut World,
    host: &dyn NavalAirHost,
    buyer: CountryId,
    name: &str,
    design: &ResolvedDesign,
    snapshot: &NavalEquipmentSnapshot,
) -> Result<u32, NavalCommandError> {
    let record = preview_import_licensed_naval_design(w, host, buyer, name, design, snapshot)?;
    let id = record.id;
    if let Some(ds) = w.naval.designs.get_mut(buyer.index()) {
        ds.push(record);
    }
    Ok(id)
}

pub fn state_naval_designs(w: &mut World, b: &mut Bin) {
    b.vec_len(&mut w.naval.designs, w.st.n_countries);
    b.item(&mut w.naval.mastery_last_hour);
    let mut policies: Vec<_> = if b.writing() {
        w.naval.port_repair_policies.iter().map(|(&port, policy)| NavalPortRepairEntry { port, policy: policy.clone() }).collect()
    } else {
        Vec::new()
    };
    b.vec(&mut policies);
    if b.is_err() {
        return;
    }
    // A daily naval phase may already have settled every hour of `day`.
    // Later clocks would suppress natural gain until an unreachable hour.
    if w.naval.mastery_last_hour.is_some_and(|hour| hour as u64 >= (w.day as u64 + 1) * 24) {
        b.fail("future naval mastery hour");
        return;
    }
    if policies.windows(2).any(|p| matches!(p, [a, b] if a.port >= b.port))
        || policies.iter().any(|p| {
            p.policy.owner as usize >= w.st.n_countries
                || p.policy.priority > 2
                || aoww_world::helpers::built_naval_base_level(w, p.port) == 0
        })
    {
        b.fail("invalid naval port repair policy");
        return;
    }
    if !b.writing() {
        w.naval.port_repair_policies = policies.into_iter().map(|p| (p.port, p.policy)).collect();
    }
    for (country, designs) in w.naval.designs.iter().enumerate() {
        let mut ids = BTreeSet::new();
        let mut names = BTreeSet::new();
        if designs.windows(2).any(|p| matches!(p, [a, b] if a.id >= b.id)) {
            b.fail("unordered naval design ids");
            return;
        }
        for design in designs {
            if design.id == 0
                || !ids.insert(design.id)
                || !names.insert((&design.hull, &design.name))
                || design.name.trim().is_empty()
                || design.name != design.name.trim()
                || w.st
                    .tags
                    .get(country)
                    .is_some_and(|tag| w.st.naval_catalog.variants.contains_key(&(tag.clone(), design.hull.clone(), design.name.clone())))
                || design.snapshot.design_org.is_some_and(|org| org as usize >= w.st.mio.organizations.len())
                || w.st.naval_catalog.compose_design(&design.hull, &design.modules, &design.upgrades, true).is_err()
            {
                b.fail("invalid immutable player naval design");
                return;
            }
        }
    }
}

pub fn player_naval_design<'a>(w: &'a World, owner: CountryId, hull: &str, name: &str) -> Option<&'a NavalDesign> {
    w.naval.designs.get(owner.index())?.iter().find(|d| d.hull == hull && d.name == name)
}

pub fn select_naval_reference_recipe(
    w: &World,
    host: Option<&dyn NavalAirHost>,
    source: &str,
    hull: &str,
    variant: Option<&str>,
) -> Result<NavalDesignRecipe, NavalCommandError> {
    if variant.is_some_and(str::is_empty) {
        return Err(NavalCommandError::invalid("naval variant runtime name is empty; original generated name is unavailable"));
    }
    if let (Some(owner), Some(name)) = (w.st.tag_lookup.get(source).copied(), variant)
        && let Some(design) = player_naval_design(w, CountryId(owner), hull, name)
    {
        return Ok(aoww_navy::naval_ship_catalog::NavalDesignRecipe {
            hull: hull.into(),
            modules: design.modules.clone(),
            upgrades: design.upgrades.clone(),
            strict: true,
            variant: Some((source.into(), name.into())),
            name_group: design.name_group.clone(),
            dangling_variant: None,
        });
    }
    if w.naval.history_start_day.is_some()
        && let Some(name) = variant
    {
        if let Some(owner) = w.st.tag_lookup.get(source).copied()
            && let Some(saved) = historical_naval_design(w, owner, hull, name)
        {
            return Ok(aoww_navy::naval_ship_catalog::NavalDesignRecipe {
                hull: hull.into(),
                modules: saved.modules.clone(),
                upgrades: saved.upgrades.clone(),
                strict: false,
                variant: Some((source.into(), name.into())),
                name_group: saved.name_group.clone(),
                dangling_variant: None,
            });
        }
        if !hull.starts_with("ship_hull_") {
            let mut resolved =
                w.st.naval_catalog
                    .select_recipe(source, hull, None, &aoww_navy::naval_ship_catalog::NoDlc)
                    .map_err(|e| NavalCommandError::invalid(format!("{e:?}")))?;
            resolved.dangling_variant = Some(name.into());
            return Ok(resolved);
        }
        return Err(NavalCommandError::forbidden("naval variant is outside the executed initial history"));
    }
    // select_recipe(None) resolves only the already-loaded defaults;
    // it never asks DlcEligibility. Keep this precondition source-tested.
    if variant.is_none() {
        return w.st.naval_catalog.select_recipe(source, hull, None, &NoDlc).map_err(|e| NavalCommandError::invalid(format!("{e:?}")));
    }
    if let Some(host) = host {
        host.record_dlc_naval_recipe_constructed();
    }
    struct InstalledDlcs<'a>(&'a std::collections::HashSet<String>);
    impl DlcEligibility for InstalledDlcs<'_> {
        fn has_dlc(&self, name: &str) -> Tristate {
            if self.0.contains(name) { Tristate::True } else { Tristate::False }
        }
    }
    let dlc = InstalledDlcs(&w.st.installed_dlcs);
    w.st.naval_catalog.select_recipe(source, hull, variant, &dlc).map_err(|e| NavalCommandError::invalid(format!("{e:?}")))
}

pub fn select_naval_service_recipe(
    w: &World,
    host: Option<&dyn NavalAirHost>,
    ship: &ShipInstance,
) -> Result<NavalDesignRecipe, NavalCommandError> {
    let source = ship
        .variant
        .as_ref()
        .map(|v| v.0.as_str())
        .or_else(|| w.st.tags.get(ship.owner as usize).map(String::as_str))
        .ok_or_else(|| NavalCommandError::invalid("unknown ship design source"))?;
    select_naval_reference_recipe(w, host, source, &ship.hull, ship.variant.as_ref().map(|v| v.1.as_str()))
}

pub fn preview_naval_design_cost(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    hull: &str,
    name: &str,
    source: Option<&str>,
    changes: &BTreeMap<String, String>,
    upgrade_changes: &BTreeMap<String, u32>,
    mio: Option<u32>,
) -> Result<(NavalDesign, ResolvedDesign, i32, Option<u64>), NavalCommandError> {
    let c = owner.index();
    if !w.alive.get(c).copied().unwrap_or(false) {
        return Err(NavalCommandError::invalid("invalid or inactive design owner"));
    }
    let name = name.trim();
    if name.is_empty() {
        return Err(NavalCommandError::invalid("naval design name required"));
    }
    let tag = w.st.tags.get(c).ok_or_else(|| NavalCommandError::invalid("unknown country"))?.clone();
    if w.naval.designs.get(c).is_some_and(|ds| ds.iter().any(|d| d.hull == hull && d.name == name))
        || w.st.naval_catalog.variants.contains_key(&(tag.clone(), hull.into(), name.into()))
        || w.naval.historical_designs.get(c).is_some_and(|ds| ds.iter().any(|d| d.hull == hull && d.name == name))
    {
        return Err(NavalCommandError::conflict("naval design name is already reserved on this hull"));
    }
    let definition = w.st.naval_catalog.hulls.get(hull).ok_or_else(|| NavalCommandError::invalid("unknown hull"))?;
    if definition.is_archetype {
        return Err(NavalCommandError::forbidden("cannot design a hull archetype"));
    }
    if source.is_some_and(|name| {
        player_naval_design(w, owner, hull, name).is_some_and(|d| d.retired)
            || historical_naval_design(w, owner.raw(), hull, name).is_some_and(|d| d.retired)
    }) {
        return Err(NavalCommandError::forbidden("retired design is outside the current design namespace"));
    }
    let old = resolve_naval_reference(w, &tag, hull, source)?;
    let licensed_parent = source
        .and_then(|name| player_naval_design(w, owner, hull, name))
        .map(|d| d.id)
        .filter(|&id| host.has_licensed_naval_origin(w, owner, id));
    if old.dangling_variant.is_some() {
        return Err(NavalCommandError::forbidden("undefined historical variant cannot be an editor source"));
    }
    let mut modules = old.modules.clone();
    modules.extend(changes.clone());
    let mut upgrades = old.upgrades.clone();
    for (name, &level) in upgrade_changes {
        if level == 0 {
            upgrades.remove(name);
        } else {
            upgrades.insert(name.clone(), level);
        }
    }
    // History may explicitly reset an upgrade to zero. Immutable records
    // store only installed positive levels, as their save format requires.
    upgrades.retain(|_, level| *level > 0);
    let mtg = w.st.installed_dlcs.contains("Man the Guns");
    if !mtg && changes.iter().any(|(slot, module)| old.modules.get(slot).map(String::as_str).unwrap_or("empty") != module) {
        return Err(NavalCommandError::forbidden("module editing is not enabled in this data set"));
    }
    if mtg && !upgrade_changes.is_empty() {
        return Err(NavalCommandError::forbidden("modular designs change modules, not hull upgrades"));
    }
    let mut resolved =
        w.st.naval_catalog
            .compose_design(hull, &modules, &upgrades, true)
            .map_err(|e| NavalCommandError::invalid(format!("invalid naval design: {e:?}")))?;
    if licensed_parent.is_none()
        && !host.design_type_unlocked(w, owner, hull)
        && (!w.st.equipment.is_empty() || w.st.tech.techs.iter().any(|t| t.enables.iter().any(|e| e == hull)))
    {
        return Err(NavalCommandError::forbidden("hull technology not researched"));
    }
    if mtg
        && w.research.researched.get(c).is_some_and(|r| {
            resolved.modules.iter().any(|(slot, module)| {
                !w.st.tech.module_unlocked(r, module) && (licensed_parent.is_none() || old.modules.get(slot) != Some(module))
            })
        })
    {
        return Err(NavalCommandError::forbidden("module technology not researched"));
    }
    for (name, &level) in &resolved.upgrades {
        if let Some(upgrade) = w.st.naval_catalog.upgrades.get(name) {
            for (_, condition) in upgrade.level_requirements.range(..=level) {
                if host.script_trigger(w, condition, owner) != Some(true) {
                    return Err(NavalCommandError::forbidden(format!("upgrade `{name}` awaits its level requirement")));
                }
            }
        }
    }
    if !matches!(resolved.ship_kind.as_deref(), Some("capital_ship" | "carrier" | "screen_ship" | "submarine" | "support_ship")) {
        return Err(NavalCommandError::forbidden("unsupported naval design class"));
    }
    let mut snapshot = if let Some(parent) = licensed_parent
        && mio.is_none()
    {
        host.licensed_naval_mio_snapshot(w, owner, parent)
            .cloned()
            .ok_or_else(|| NavalCommandError::invalid("licensed naval parent snapshot missing"))?
    } else {
        naval_mio_assignment(w, host, owner, &resolved, mio, None)?.0
    };
    let inherited = source
        .and_then(|name| {
            crate::naval_construction::naming_history::frozen_naval_design_snapshot(w, host, owner.raw(), hull, Some(name)).ok()
        })
        .map(|(_, s)| s.rewards);
    snapshot.rewards = host.equipment_reward_snapshot(
        w,
        owner,
        hull,
        &crate::naval_construction::work_orders::naval_mio_categories(w, &resolved),
        inherited.as_ref(),
        false,
    );
    let rules = NavalXpRules {
        add: w.st.defines.module_add_xp,
        replace: w.st.defines.module_replace_xp,
        convert: w.st.defines.module_convert_xp,
        remove: w.st.defines.module_remove_xp,
        upgrade_base: w.st.defines.naval_upgrade_base_xp,
        upgrade_ramp: w.st.defines.naval_upgrade_ramp_xp,
    };
    let module_xp = w.st.naval_catalog.design_xp(Some(&old), &resolved, rules).map_err(NavalCommandError::invalid)?;
    let multiplier = licensed_parent.map_or(1.0, |parent| host.licensed_upgrade_xp_factor(w, owner, parent, true));
    let module_xp = host.country_equipment_design_xp(w, owner, module_xp as f64 * multiplier, 2).map_err(NavalCommandError::invalid)?;
    let (module_xp, bonus_id) = host
        .design_template_bonus_preview(
            w,
            owner,
            hull,
            &crate::naval_construction::work_orders::naval_mio_categories(w, &resolved),
            module_xp,
        )
        .map_err(NavalCommandError::invalid)?;
    let old_org = source
        .and_then(|name| {
            crate::naval_construction::naming_history::frozen_naval_design_snapshot(w, host, owner.raw(), hull, Some(name)).ok()
        })
        .and_then(|(_, snapshot)| snapshot.design_org);
    let mio_xp = if let Some(parent) = licensed_parent {
        host.licensed_mio_change_xp(w, owner, parent, true, mio)
    } else if old_org != snapshot.design_org {
        mio.map_or(0, |m| host.mio_design_change_xp(w, m))
    } else {
        0
    };
    let xp = module_xp.checked_add(mio_xp).ok_or_else(|| NavalCommandError::invalid("naval design XP overflow"))?;
    resolved.variant = Some((tag, name.into()));
    resolved.name_group = old.name_group.clone();
    resolved.stats.apply_equipment_bonus(&snapshot.combined_bonus());
    if !resolved.stats.build_cost_ic.is_finite()
        || resolved.stats.build_cost_ic <= 0.0
        || !resolved.stats.max_strength.is_finite()
        || resolved.stats.max_strength <= 0.0
    {
        return Err(NavalCommandError::invalid("invalid final naval design stats"));
    }
    let id = w
        .naval
        .designs
        .get(c)
        .map_or(0, |ds| ds.iter().map(|d| d.id).max().unwrap_or(0))
        .checked_add(1)
        .ok_or_else(|| NavalCommandError::invalid("naval design id overflow"))?;
    let design = NavalDesign {
        id,
        hull: hull.into(),
        name: name.into(),
        name_group: old.name_group,
        modules: resolved.modules.clone(),
        upgrades: resolved.upgrades.clone(),
        snapshot,
        ..Default::default()
    };
    Ok((design, resolved, xp, bonus_id))
}

pub fn create_naval_design_committed(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    hull: &str,
    name: &str,
    source: Option<&str>,
    changes: &BTreeMap<String, String>,
    upgrades: &BTreeMap<String, u32>,
    mio: Option<u32>,
) -> Result<(u32, i32), NavalCommandError> {
    let (design, _, xp, bonus_id) = preview_naval_design_cost(w, host, owner, hull, name, source, changes, upgrades, mio)?;
    if w.experience.navy_experience.get(owner.index()).copied().unwrap_or(0) < xp {
        return Err(NavalCommandError::insufficient(format!("insufficient navy experience: need {:.2}", xp as f64 / 100.0)));
    }
    let id = design.id;
    let org = design.snapshot.design_org;
    let parent = source.and_then(|name| player_naval_design(w, owner, hull, name)).map(|d| d.id);
    if parent.is_some_and(|parent| {
        host.has_licensed_naval_origin(w, owner, parent) && (id <= parent || host.has_licensed_naval_origin(w, owner, id))
    }) {
        return Err(NavalCommandError::invalid("invalid licensed derivative identity"));
    }
    let licensed = parent.is_some_and(|parent| host.has_licensed_naval_origin(w, owner, parent));
    let buyer_mio_bound = mio.is_some() || parent.is_some_and(|parent| host.licensed_mio_is_buyer_bound(w, owner, parent, true));
    if let Some(ds) = w.naval.designs.get_mut(owner.index()) {
        ds.push(design);
    }
    w.experience.spend_navy_experience(owner.index(), xp);
    if let Some(parent) = parent {
        let _ = host.record_licensed_derivative_with_mio(w, owner, id, parent, true, buyer_mio_bound);
    }
    host.consume_design_template_bonus(w, owner, bonus_id).map_err(NavalCommandError::invalid)?;
    // A foreign frozen team's catalog id is not an implicit assignment to
    // a similarly numbered buyer instance. Only a real buyer-bound team
    // receives its new-design funds/callback.
    if let Some(org) = org
        && (!licensed || buyer_mio_bound)
    {
        host.assigned_variant_mio(w, owner, org);
    }
    Ok((id, xp))
}
