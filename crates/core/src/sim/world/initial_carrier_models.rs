//! Exact historical carrier variants and unnamed physical base snapshots, without a new design purchase.
use super::equipment_designs::EquipmentDesign;
use super::{EquipmentType, World, res};
use crate::history_oob::carriers::OobCarrierAircraft;
use crate::sim::CountryId;
use crate::sim::aircraft_designs::aircraft_design_profile;
use crate::sim::aircraft_designs::aircraft_type_kind;
use crate::sim::equipment_bonuses::equipment_reward_snapshot;
use crate::sim::mio::mio_design_equipment_bonus;
use std::collections::{BTreeMap, BTreeSet};
pub(super) fn initial_carrier_model(
    w: &mut World,
    data: &crate::game_data::GameData,
    row: &OobCarrierAircraft,
) -> Result<(u32, EquipmentType), String> {
    initial_aircraft_model(w, data, row, true)
}

pub(super) fn initial_aircraft_model(
    w: &mut World,
    data: &crate::game_data::GameData,
    row: &OobCarrierAircraft,
    carrier: bool,
) -> Result<(u32, EquipmentType), String> {
    let creator = data.tag(&row.creator).ok_or("unknown aircraft creator")?;
    let mut versions = Vec::<(BTreeMap<String, String>, BTreeMap<String, u32>)>::new();
    let mut chosen = None;
    for script in data.history.get(creator as usize).map_or(&[][..], |h| h.initial_equipment_variants.as_slice()) {
        let b = script.get("create_equipment_variant").and_then(|v| v.as_block()).ok_or("malformed historical aircraft variant")?;
        if b.get_str("type") != Some(row.equipment.as_str()) {
            continue;
        }
        let parent = match b.get("parent_version") {
            None => 0,
            Some(v) => v.as_str().and_then(|v| v.parse::<u32>().ok()).ok_or("invalid native aircraft parent version")?,
        };
        let (mut modules, mut upgrades) = if parent == 0 {
            (BTreeMap::new(), BTreeMap::new())
        } else {
            versions.get(parent as usize - 1).cloned().ok_or("missing native aircraft parent version")?
        };
        if let Some(v) = b.get("modules") {
            let block = v.as_block().ok_or("invalid historical aircraft modules")?;
            let mut seen = BTreeSet::new();
            for item in &block.items {
                let key = item.key.as_ref().ok_or("unnamed aircraft slot")?;
                if !seen.insert(key.clone()) {
                    return Err("duplicate historical aircraft slot".into());
                }
                modules.insert(key.clone(), item.value.as_str().ok_or("invalid aircraft module")?.into());
            }
        }
        if let Some(v) = b.get("upgrades") {
            for item in &v.as_block().ok_or("invalid historical upgrades")?.items {
                let n = item.value.as_str().and_then(|v| v.parse::<u32>().ok()).ok_or("invalid aircraft upgrade")?;
                upgrades.insert(item.key.clone().ok_or("unnamed aircraft upgrade")?, n);
            }
        }
        versions.push((modules.clone(), upgrades.clone()));
        if row.version_name.as_deref() == b.get_str("name") {
            chosen = Some((aoww_types::cast::to_u32(versions.len()), b.clone(), modules, upgrades));
        }
    }
    let (version, source, modules, upgrades) = match &row.version_name {
        Some(_) => chosen.ok_or("exact aircraft history version not found")?,
        None => (0, crate::pdx::Script::default(), BTreeMap::new(), BTreeMap::new()),
    };
    if upgrades.values().any(|&n| n != 0) {
        return Err("historical aircraft upgrade semantics not yet represented by modular profiles".into());
    }
    let catalog = crate::sim::aircraft_designs::aircraft_catalog(w).ok_or("aircraft catalog unavailable")?;
    let frame = catalog.resolve_airframe(&row.equipment).map_err(|e| format!("{e:?}"))?;
    if carrier && frame.stats.get("carrier_capable").map(String::as_str) != Some("yes") {
        return Err("explicit carrier-capable airframe required".into());
    }
    let fit = catalog.validate_fit(&row.equipment, &modules);
    if !fit.errors.is_empty() || !fit.unresolved.is_empty() {
        return Err(format!("historical aircraft structure: {:?}, {:?}", fit.errors, fit.unresolved));
    }
    let semantics = catalog.semantics(
        &row.equipment,
        &modules,
        w.st.defines.aircraft_thrust_weight_agility_factor,
        w.st.defines.aircraft_single_naval_armament_category,
    )?;
    let kind = aircraft_type_kind(&semantics.types).ok_or("unsupported historical carrier aircraft role")?;
    let fitted: BTreeMap<_, _> = semantics.base.fitted.iter().cloned().collect();
    let mut resources = [0; res::N];
    for (name, n) in crate::aircraft_design_validation::resources_for_config(catalog, &row.equipment, &fitted)? {
        let i = res::NAMES.iter().position(|r| *r == name).ok_or("unknown historical aircraft resource")?;
        let val = i32::try_from(n).map_err(|_| "aircraft resource overflow")?;
        if let Some(slot) = resources.get_mut(i) {
            *slot = val;
        }
    }
    let cost = semantics.base.production_cost_ic.ok_or("missing historical aircraft cost")? * 100.0;
    if !cost.is_finite() || cost <= 0.0 || cost.round() > i64::MAX as f64 {
        return Err("invalid historical aircraft cost".into());
    }
    let name = row.version_name.clone().unwrap_or_else(|| format!("{} (historical base)", row.equipment));
    let flag = |key: &str| -> Result<bool, String> {
        match source.get(key) {
            None => Ok(false),
            Some(v) => match v.as_str() {
                Some("yes") => Ok(true),
                Some("no") => Ok(false),
                _ => Err(format!("invalid historical aircraft {key}")),
            },
        }
    };
    let base_only = row.version_name.is_none();
    let allow_without_tech = flag("allow_without_tech")?;
    let mut design = EquipmentDesign {
        version: version.max(1),
        name,
        retired: base_only,
        obsolete: base_only || flag("obsolete")?,
        allow_without_tech,
        kind: Some(kind),
        ready: allow_without_tech || crate::sim::equipment_designs::design_type_unlocked(w, aoww_types::CountryId(creator), &row.equipment),
        ..Default::default()
    };
    design.plan = crate::equipment::DesignPlan {
        equipment: row.equipment.clone(),
        modules: fitted,
        upgrades: BTreeMap::new(),
        stats: semantics.base.totals.clone(),
        resources,
        ic_cost: aoww_types::cast::f64_to_i64(cost.round()),
        complete: true,
    };
    design.name_group = source.get_str("name_group").unwrap_or("").into();
    design.model = source.get_str("model").unwrap_or("").into();
    design.icon = source.get_str("icon").unwrap_or("").into();
    if let Some(team) = source.get_str("design_team") {
        let org = team.strip_prefix("mio:").ok_or("unsupported historical aircraft design team")?;
        let m = crate::sim::mio::mio_of(w, aoww_types::CountryId(creator), org).ok_or("historical aircraft MIO not owned")?;
        design.design_team = Some(w.production.mio.mios.get(m as usize).ok_or("unknown MIO")?.org);
        design.mio_equipment_bonus = mio_design_equipment_bonus(w, m, &row.equipment, kind);
    }
    design.equipment_rewards = equipment_reward_snapshot(w, CountryId(creator), &row.equipment, &semantics.types, None, false);
    if let Some(old) = w
        .equipment
        .equipment_designs
        .get(creator as usize)
        .and_then(|ds| ds.iter().find(|d| d.name == design.name && d.plan.equipment == design.plan.equipment))
    {
        if old.retired != design.retired
            || old.obsolete != design.obsolete
            || old.allow_without_tech != design.allow_without_tech
            || old.ready != design.ready
            || old.version != design.version
            || old.name_group != design.name_group
            || old.model != design.model
            || old.icon != design.icon
            || old.equipment_rewards != design.equipment_rewards
            || old.plan != design.plan
            || old.design_team != design.design_team
            || old.mio_equipment_bonus != design.mio_equipment_bonus
            || aircraft_design_profile(w, old.id).is_none()
        {
            return Err("historical aircraft identity conflicts with an existing model".into());
        }
        return Ok((old.id, kind));
    }
    let id = w.equipment.next_design_id;
    let next = id.checked_add(1).ok_or("historical aircraft model ID overflow")?;
    design.id = id;
    if let Some(slot) = w.equipment.equipment_designs.get_mut(creator as usize) {
        slot.push(design);
    }
    w.air.air_service.aircraft_design_profiles.push(super::aircraft_designs::AircraftDesignProfile {
        design: id,
        parent: 0,
        xp_paid: 0,
        thrust_factor: w.st.defines.aircraft_thrust_weight_agility_factor,
        single_naval: w.st.defines.aircraft_single_naval_armament_category,
        allowed_missions: semantics.allowed_missions,
        types: semantics.types,
        missions: semantics.missions,
    });
    w.equipment.next_design_id = next;
    Ok((id, kind))
}
