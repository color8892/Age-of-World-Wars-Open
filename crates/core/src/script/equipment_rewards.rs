use super::{BTreeMap, EffectCtx, Scope, Script, World, audit_unsupported};
use crate::script::country_script_number;
use crate::script::script_mio_ref;
use crate::script::special_projects::sp_project_ref;
use crate::script::tag_index;
use crate::sim::CountryId;
use crate::sim::equipment_bonuses::grant_equipment_rewards;
use crate::sim::equipment_designs::EquipmentDesign;
use crate::sim::equipment_designs::grant_equipment_design;

fn integer(block: &Script, key: &str, default: u32) -> Option<u32> {
    let Some(value) = block.get(key) else {
        return Some(default);
    };
    let value = value.as_f64()?;
    (value.is_finite() && value.fract() == 0.0 && (0.0..=u32::MAX as f64).contains(&value)).then(|| aoww_types::cast::f64_to_u32(value))
}
fn boolean(block: &Script, key: &str) -> Option<bool> {
    match block.get(key) {
        None => Some(false),
        Some(v) => match v.as_str()? {
            "yes" => Some(true),
            "no" => Some(false),
            _ => None,
        },
    }
}
fn text(block: &Script, key: &str) -> Option<String> {
    match block.get(key) {
        None => Some(String::new()),
        Some(v) => v.as_str().map(str::to_owned),
    }
}

pub(super) fn effect_equipment_rewards(w: &mut World, ctx: &EffectCtx) {
    let result = match ctx.lk {
        "create_equipment_variant" => script_equipment_design(w, ctx),
        "add_equipment_production" => script_equipment_production(w, ctx),
        "add_equipment_bonus" => script_equipment_bonus(w, ctx),
        _ => None,
    };
    if result.is_none() {
        audit_unsupported("effect", ctx.key);
    }
}

fn script_equipment_bonus(w: &mut World, ctx: &EffectCtx) -> Option<()> {
    let Scope::Country(owner) = ctx.scope else {
        return None;
    };
    let block = ctx.v.as_block()?;
    if block.items.iter().any(|item| !matches!(item.key.as_deref(), Some("project" | "name" | "prefix" | "bonus"))) {
        return None;
    }
    let project = match block.get("project") {
        Some(v) => Some(sp_project_ref(w, v)?),
        None => None,
    };
    let name = text(block, "name")?;
    let prefix = text(block, "prefix")?;
    let mut rewards = Vec::new();
    for item in &block.get("bonus")?.as_block()?.items {
        let selector = item.key.as_ref()?.clone();
        let values = item.value.as_block()?;
        let instant = boolean(values, "instant")?;
        let mut bonus = BTreeMap::new();
        for stat in &values.items {
            let key = stat.key.as_ref()?;
            if key == "instant" {
                continue;
            }
            let value = country_script_number(w, &stat.value, CountryId(owner))?;
            if !value.is_finite() || bonus.insert(key.clone(), value).is_some() {
                return None;
            }
        }
        rewards.push(crate::sim::equipment_bonuses::EquipmentReward {
            selector,
            instant,
            bonus,
            name: name.clone(),
            prefix: prefix.clone(),
            project,
            ..Default::default()
        });
    }
    grant_equipment_rewards(w, CountryId(owner), rewards).ok()
}

fn script_equipment_design(w: &mut World, ctx: &EffectCtx) -> Option<()> {
    let Scope::Country(owner) = ctx.scope else {
        return None;
    };
    let block = ctx.v.as_block()?;
    let equipment = block.get_str("type")?;
    let mut modules = BTreeMap::new();
    let mut upgrades = BTreeMap::new();
    if let Some(value) = block.get("modules") {
        for item in &value.as_block()?.items {
            if modules.insert(item.key.clone()?, item.value.as_str()?.to_owned()).is_some() {
                return None;
            }
        }
    }
    if let Some(value) = block.get("upgrades") {
        for item in &value.as_block()?.items {
            let level = item.value.as_f64()?;
            if !level.is_finite() || level.fract() != 0.0 || !(0.0..=u32::MAX as f64).contains(&level) {
                return None;
            }
            if upgrades.insert(item.key.clone()?, aoww_types::cast::f64_to_u32(level)).is_some() {
                return None;
            }
        }
    }
    let mut design = EquipmentDesign {
        name: text(block, "name")?,
        name_group: text(block, "name_group")?,
        model: text(block, "model")?,
        icon: text(block, "icon")?,
        allow_without_tech: boolean(block, "allow_without_tech")?,
        obsolete: boolean(block, "obsolete")?,
        mark_older: boolean(block, "mark_older_equipment_obsolete")?,
        ..Default::default()
    };
    design.plan.equipment = equipment.to_owned();
    if let Some(value) = block.get("design_team") {
        let token = value.as_str()?;
        let m = script_mio_ref(w, token, ctx.root, ctx.scope)?;
        if crate::sim::mio::mio_country(w, m) != owner {
            return None;
        }
        design.design_team = Some(w.production.mio.mios.get(m as usize)?.org);
    }
    grant_equipment_design(w, CountryId(owner), design, &modules, &upgrades, integer(block, "parent_version", 0)?).ok()?;
    Some(())
}

fn script_equipment_production(w: &mut World, ctx: &EffectCtx) -> Option<()> {
    let Scope::Country(owner) = ctx.scope else {
        return None;
    };
    let block = ctx.v.as_block()?;
    let equipment = block.get("equipment")?.as_block()?;
    if let Some(value) = equipment.get("creator")
        && tag_index(w, value.as_str()?, ctx.root, ctx.scope)? != owner
    {
        return None;
    }
    let equipment_type = equipment.get_str("type")?;
    let name = equipment.get_str("version_name")?;
    let design = w
        .equipment
        .equipment_designs
        .get(owner as usize)?
        .iter()
        .find(|d| !d.retired && d.name == name && d.plan.equipment == equipment_type)?
        .id;
    let progress = match block.get("progress") {
        None => 0.0,
        Some(p) => p.as_f64()?,
    };
    if !progress.is_finite() || !(0.0..=1.0).contains(&progress) {
        return None;
    }
    let amount = if block.get("amount").is_some() { Some(integer(block, "amount", 0)?) } else { None };
    crate::sim::equipment_designs::add_design_production(
        w,
        CountryId(owner),
        design,
        integer(block, "requested_factories", 1)?,
        progress,
        amount,
        false,
    )
    .ok()?;
    Some(())
}
