//! Explicit preferred models and transactional template conversion.
use super::{
    Division, DivisionTemplate, EquipmentType, FULL, KINDS, Training, World, equipment_designs, equipment_inventory, equipment_readiness,
    equipment_slot,
};
use crate::EconomyHost;
use crate::equipment_inventory::draw_equipment_named;
use crate::equipment_inventory::named_equipment_kinds;
use crate::{CommandError, CountryId};
use aoww_world::DivisionOwnerMethods;
use equipment_inventory::EquipmentLots;
use std::collections::BTreeMap;

fn family_count(lots: &EquipmentLots, models: &BTreeMap<u32, String>, family: &str) -> i64 {
    lots.0.iter().filter(|(id, _)| models.get(id).is_some_and(|a| a == family)).map(|(_, n)| *n).sum()
}

fn family_ratio(
    stock: &EquipmentLots,
    captured: &EquipmentLots,
    models: &BTreeMap<u32, String>,
    needs: &BTreeMap<String, i64>,
    foreign_ok: bool,
) -> f64 {
    needs.iter().filter(|(_, n)| **n > 0).fold(1.0_f64, |ratio, (a, &need)| {
        let available = family_count(stock, models, a).saturating_add(if foreign_ok { family_count(captured, models, a) } else { 0 });
        ratio.min(available as f64 / need as f64)
    })
}

/// Dilute experience only for recruits actually charged to the manpower pool.
/// Equipment replacement and an unfilled personnel requirement do not charge XP.
pub fn dilute_reinforcement_experience(d: &mut Division, old_men: i64, added_men: i64) {
    d.exp = aoww_economy::equipment_designs::dilute_xp_for_added_men(d.exp, old_men, added_men);
}

pub fn refit_requirements(t: &DivisionTemplate, units: &aoww_data::units_data::UnitData, strength: i32) -> [i64; KINDS] {
    let mut need = t.equipment_costs_from(units).map(|n| aoww_types::cast::to_i64(i128::from(n) * i128::from(strength) / i128::from(FULL)));
    let armor = t.armor_needs(units, strength);
    if !armor.is_empty() {
        need[3] = armor.values().sum();
    }
    need
}

pub fn subtract_refit_lots(lots: &mut EquipmentLots, kept: &EquipmentLots) -> Result<(), String> {
    for (&id, &n) in &kept.0 {
        *lots.0.get_mut(&id).ok_or("kept model lot missing from held lots")? -= n;
    }
    for (&key, &n) in &kept.1 {
        *lots.1.get_mut(&key).ok_or("kept origin lot missing from held lots")? -= n;
    }
    for (&key, &n) in &kept.2 {
        *lots.2.get_mut(&key).ok_or("kept batch lot missing from held lots")? -= n;
    }
    lots.2.retain(|_, n| *n > 0);
    lots.1.retain(|_, n| *n > 0);
    lots.0.retain(|_, n| *n > 0);
    Ok(())
}

/// The native defines supply same/changed-battalion penalties. Their executable
/// weighting is unavailable; this engine weights matching sub-units by old manpower.
pub fn refit_experience_retention(
    old: &DivisionTemplate,
    new: &DivisionTemplate,
    units: &aoww_data::units_data::UnitData,
    defines: &aoww_data::defines::Defines,
) -> f64 {
    let new_counts: std::collections::BTreeMap<_, _> = new.sub_units().into_iter().collect();
    aoww_economy::equipment_designs::refit_xp_retention_from_manpower(
        old.sub_units().into_iter().map(|(name, count)| {
            let men = units.get(name).map_or(1000, |u| u.manpower).max(0) as i64;
            (men, count, new_counts.get(&name).copied().unwrap_or(0))
        }),
        defines.division_same_battalion_xp_drop,
        defines.division_changed_battalion_xp_drop,
    )
}

pub use aoww_economy::production::EquipmentPolicy;

/// New strength, retained men, and men returned to the pool. No recruits
/// are obtained merely by changing a template.
pub fn division_refit_personnel(w: &World, d: &Division, old: &DivisionTemplate, new: &DivisionTemplate) -> Option<(i32, i64, i64)> {
    aoww_economy::equipment_designs::division_refit_personnel(
        d.strength,
        old.manpower_cost_from(&w.st.unit_data),
        new.manpower_cost_from(&w.st.unit_data),
        FULL,
    )
}

/// Projected template-change XP retention, before any new recruits arrive.
pub fn division_refit_experience_retention(w: &World, old: &DivisionTemplate, new: &DivisionTemplate) -> f64 {
    refit_experience_retention(old, new, &w.st.unit_data, &w.st.defines)
}

/// Validate a model priority without mutating inventory, policies or the world.
pub fn validate_equipment_priority(
    w: &World,
    owner: CountryId,
    template: u8,
    kind: usize,
    order: &[u32],
    blocked: &[u32],
    strict: bool,
) -> Result<(), CommandError> {
    validate_equipment_priority_of(&w.equipment, &w.st, &w.training_state.templates, owner, template, kind, order, blocked, strict)
}

/// [`validate_equipment_priority`] over the equipment state, the static data and the templates.
#[allow(clippy::too_many_arguments)]
pub fn validate_equipment_priority_of(
    equipment: &aoww_world::EquipmentState,
    st: &aoww_world::Static,
    templates: &[Vec<DivisionTemplate>],
    owner: CountryId,
    template: u8,
    kind: usize,
    order: &[u32],
    blocked: &[u32],
    strict: bool,
) -> Result<(), CommandError> {
    let t = templates.get(owner.index()).and_then(|ts| ts.get(template as usize)).ok_or(CommandError::not_found("template"))?;
    if t.equipment_costs_from(&st.unit_data).get(kind).copied().unwrap_or(0) == 0 {
        return Err(CommandError::invalid("template does not use this equipment category"));
    }
    if kind == 3 && t.mixed_armor() && !(order.is_empty() && blocked.is_empty()) {
        return Err(CommandError::invalid("mixed armor uses per-family allocation; category-wide tank policies are unsupported"));
    }
    let mut seen = std::collections::BTreeSet::new();
    for &id in order.iter().chain(blocked) {
        if !seen.insert(id) {
            return Err(CommandError::invalid(format!("design {id} listed twice")));
        }
        let d = crate::equipment_inventory::equipment_design_any_of(equipment, id)
            .ok_or_else(|| CommandError::not_found(format!("design {id} not found")))?;
        if !model_fits_of(equipment, st, t, id, kind) || !d.plan.complete {
            return Err(CommandError::forbidden(format!("design {id}: incompatible or incomplete land design")));
        }
    }
    for &id in order {
        if crate::equipment_designs::equipment_design_of(equipment, owner, id).is_none() && !t.foreign_equipment {
            return Err(CommandError::forbidden("template disallows foreign equipment"));
        }
    }
    if strict && order.is_empty() {
        return Err(CommandError::invalid("a strict policy needs at least one model"));
    }
    Ok(())
}

/// Sets a template's model priority and blocked models for one category: `order` is issued
/// first, best first (only it when `strict`); `blocked` never. Both empty clears the policy.
#[allow(clippy::too_many_arguments)]
pub fn set_equipment_priority(
    w: &mut World,
    owner: CountryId,
    template: u8,
    kind: usize,
    order: &[u32],
    blocked: &[u32],
    automatic: bool,
    strict: bool,
) -> Result<(), CommandError> {
    let (mut econ, read) = crate::world_view::split(w);
    set_equipment_priority_in(&mut econ, &read, owner, template, kind, order, blocked, automatic, strict)
}

#[allow(clippy::too_many_arguments)]
pub fn set_equipment_priority_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    owner: CountryId,
    template: u8,
    kind: usize,
    order: &[u32],
    blocked: &[u32],
    automatic: bool,
    strict: bool,
) -> Result<(), CommandError> {
    validate_equipment_priority_of(econ.equipment, read.st, read.templates, owner, template, kind, order, blocked, strict)?;
    let Some(id) = read.templates.get(owner.index()).and_then(|ts| ts.get(template as usize)).map(|t| t.id) else {
        return Ok(());
    };
    econ.equipment.equipment_policies.retain(|p| !(p.owner == owner && p.template == id && p.kind as usize == kind));
    if !order.is_empty() || !blocked.is_empty() {
        econ.equipment.equipment_policies.push(EquipmentPolicy {
            owner: owner.raw(),
            template: id,
            kind: aoww_types::cast::to_u8(kind),
            design: order.first().copied().unwrap_or(0),
            automatic: automatic && !order.is_empty(),
            strict,
            more: order.iter().skip(1).copied().collect(),
            blocked: blocked.to_vec(),
        });
    }
    econ.equipment.equipment_policies.sort_by_key(|p| (p.owner, p.template, p.kind));
    Ok(())
}

pub fn model_fits(w: &World, t: &DivisionTemplate, id: u32, kind: usize) -> bool {
    model_fits_of(&w.equipment, &w.st, t, id, kind)
}

/// [`model_fits`] over the equipment state and the static data.
pub fn model_fits_of(equipment: &aoww_world::EquipmentState, st: &aoww_world::Static, t: &DivisionTemplate, id: u32, kind: usize) -> bool {
    let Some(d) = crate::equipment_inventory::equipment_design_any_of(equipment, id) else {
        return false;
    };
    let Some(archetype) = st.equipment.archetype_of(&d.plan.equipment) else {
        return false;
    };
    d.kind.and_then(EquipmentType::stock_slot) == Some(kind)
        && t.sub_units()
            .iter()
            .filter(|(_, count)| *count > 0)
            .filter_map(|(name, _)| st.unit_data.get(name))
            .any(|unit| unit.need.keys().any(|need| need == archetype && equipment_slot(need) == Some(kind)))
}

pub fn set_equipment_policy_mode(
    w: &mut World,
    owner: CountryId,
    template: u8,
    kind: usize,
    design: u32,
    automatic: bool,
    strict: bool,
) -> Result<(), CommandError> {
    let (mut econ, read) = crate::world_view::split(w);
    set_equipment_policy_mode_in(&mut econ, &read, owner, template, kind, design, automatic, strict)
}

#[allow(clippy::too_many_arguments)]
pub fn set_equipment_policy_mode_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    owner: CountryId,
    template: u8,
    kind: usize,
    design: u32,
    automatic: bool,
    strict: bool,
) -> Result<(), CommandError> {
    set_equipment_policy_in(econ, read, owner, template, kind, design, automatic)?;
    let id = read.templates.get(owner.index()).and_then(|ts| ts.get(template as usize)).ok_or(CommandError::not_found("template"))?.id;
    if let Some(p) = econ.equipment.equipment_policies.iter_mut().find(|p| p.owner == owner && p.template == id && p.kind as usize == kind)
    {
        p.strict = strict;
    }
    Ok(())
}

pub fn preferred_equipment(w: &World, owner: CountryId, template: u8, kind: usize) -> Option<&EquipmentPolicy> {
    preferred_equipment_of(&w.equipment, &w.training_state.templates, owner, template, kind)
}

/// [`preferred_equipment`] over the equipment state and the templates.
pub fn preferred_equipment_of<'a>(
    equipment: &'a aoww_world::EquipmentState,
    templates: &[Vec<DivisionTemplate>],
    owner: CountryId,
    template: u8,
    kind: usize,
) -> Option<&'a EquipmentPolicy> {
    let id = templates.get(owner.index())?.get(template as usize)?.id;
    equipment.equipment_policies.iter().find(|p| p.owner == owner && p.template == id && p.kind as usize == kind)
}

pub fn convert_divisions(w: &mut World, host: &dyn EconomyHost, owner: CountryId, template: u8, ids: &[u32]) -> Result<(), CommandError> {
    if ids.iter().any(|&id| {
        aoww_world::shared_reads::raid_unit_busy(
            &w.war.conflicts.active_raids,
            aoww_world::state::raids::RaidUnit { kind: aoww_world::state::raids::RaidUnit::DIVISION, id },
        )
    }) {
        return Err(CommandError::conflict("division assigned to raid"));
    }
    let new = w
        .training_state
        .templates
        .get(owner.index())
        .and_then(|ts| ts.get(template as usize))
        .cloned()
        .ok_or(CommandError::not_found("template"))?;
    let mut unique = ids.to_vec();
    unique.sort_unstable();
    unique.dedup();
    let mut changes = Vec::new();
    for id in &unique {
        let d = w.divisions.iter().find(|d| d.id == *id && d.owner == owner).ok_or(CommandError::not_found("owned division"))?;
        let old = w
            .training_state
            .templates
            .get(owner.index())
            .and_then(|ts| ts.get(d.template_id as usize))
            .cloned()
            .ok_or(CommandError::not_found("source template"))?;
        if d.template_id != template {
            changes.push((*id, old, new.clone()));
        }
    }
    let (mut sf, mut other) = (0i64, 0i64);
    for (_, old, new) in &changes {
        let (o, n) = (old.special_forces_split(&w.st.unit_data), new.special_forces_split(&w.st.unit_data));
        sf += n.0 as i64 - o.0 as i64;
        other += n.1 as i64 - o.1 as i64;
    }
    if !host.special_forces_change_allowed(w, owner, sf, other) {
        return Err(CommandError::forbidden("the change would exceed the special forces limit"));
    }
    retool(w, host, owner, &changes, None)?;
    w.divisions.retemplate_where(|d| d.owner == owner && unique.binary_search(&d.id).is_ok(), template, new.kind);
    Ok(())
}

pub fn set_equipment_policy(
    w: &mut World,
    owner: CountryId,
    template: u8,
    kind: usize,
    design: u32,
    automatic: bool,
) -> Result<(), CommandError> {
    let (mut econ, read) = crate::world_view::split(w);
    set_equipment_policy_in(&mut econ, &read, owner, template, kind, design, automatic)
}

pub fn set_equipment_policy_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    owner: CountryId,
    template: u8,
    kind: usize,
    design: u32,
    automatic: bool,
) -> Result<(), CommandError> {
    let t = read.templates.get(owner.index()).and_then(|ts| ts.get(template as usize)).ok_or(CommandError::not_found("template"))?;
    if design != 0 && t.equipment_costs_from(&read.st.unit_data).get(kind).copied().unwrap_or(0) == 0 {
        return Err(CommandError::invalid("template does not use this equipment category"));
    }
    if kind >= KINDS {
        return Err(CommandError::invalid("template does not use this equipment category"));
    }
    let id = t.id;
    if design != 0 && kind == 3 && t.mixed_armor() {
        return Err(CommandError::invalid("mixed armor uses per-family allocation; category-wide tank policies are unsupported"));
    }
    if design != 0 {
        let d = crate::equipment_inventory::equipment_design_any_of(econ.equipment, design).ok_or(CommandError::not_found("design"))?;
        if !crate::equipment_refit::model_fits_of(econ.equipment, read.st, t, design, kind) || !d.plan.complete {
            return Err(CommandError::forbidden("incompatible or incomplete land design"));
        }
        if crate::equipment_designs::equipment_design_of(econ.equipment, aoww_types::CountryId(owner.raw()), design).is_none()
            && !t.foreign_equipment
        {
            return Err(CommandError::forbidden("template disallows foreign equipment"));
        }
    }
    // One preferred model; models it blocked stay blocked unless it is one of them.
    let blocked: Vec<u32> = econ
        .equipment
        .equipment_policies
        .iter()
        .find(|p| p.owner == owner && p.template == id && p.kind as usize == kind)
        .map(|p| p.blocked.iter().copied().filter(|&b| b != design).collect())
        .unwrap_or_default();
    econ.equipment.equipment_policies.retain(|p| !(p.owner == owner && p.template == id && p.kind as usize == kind));
    if design != 0 {
        econ.equipment.equipment_policies.push(EquipmentPolicy {
            owner: owner.raw(),
            template: id,
            kind: aoww_types::cast::to_u8(kind),
            design,
            automatic,
            strict: false,
            more: Vec::new(),
            blocked,
        });
    }
    econ.equipment.equipment_policies.sort_by_key(|p| (p.owner, p.template, p.kind));
    Ok(())
}

pub fn clear_incompatible_equipment_policies(world: &mut World, owner: CountryId, index: u8) {
    let (mut econ, read) = crate::world_view::split(world);
    clear_incompatible_equipment_policies_in(&mut econ, &read, owner, index);
}

pub fn clear_incompatible_equipment_policies_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    owner: CountryId,
    index: u8,
) {
    let Some(t) = read.templates.get(owner.index()).and_then(|ts| ts.get(index as usize)).cloned() else {
        return;
    };
    let id = t.id;
    let usable = |equipment: &aoww_world::EquipmentState, design: u32, kind: usize| {
        crate::equipment_refit::model_fits_of(equipment, read.st, &t, design, kind)
            && (t.foreign_equipment
                || crate::equipment_designs::equipment_design_of(equipment, aoww_types::CountryId(owner.raw()), design).is_some())
    };
    let mut policies = std::mem::take(&mut econ.equipment.equipment_policies);
    {
        let equipment: &aoww_world::EquipmentState = econ.equipment;
        for p in policies.iter_mut().filter(|p| p.owner == owner && p.template == id) {
            let kind = p.kind as usize;
            if kind == 3 && t.mixed_armor() {
                p.design = 0;
                p.more.clear();
                p.blocked.clear();
                continue;
            }
            // The order keeps the models that still fit; the first that does leads it.
            let order: Vec<u32> = p.order().into_iter().filter(|&d| usable(equipment, d, kind)).collect();
            p.design = order.first().copied().unwrap_or(0);
            p.more = order.into_iter().skip(1).collect();
            p.blocked.retain(|&d| crate::equipment_refit::model_fits_of(equipment, read.st, &t, d, kind));
            if p.design == 0 {
                p.strict = false;
            }
        }
    }
    policies.retain(|p| p.owner != owner || p.template != id || p.design != 0 || !p.blocked.is_empty());
    econ.equipment.equipment_policies = policies;
}

/// Models a template may draw of `kind`: the eligible ones less its policy's blocked models.
pub fn policy_allowed(w: &World, owner: CountryId, template: u8, kind: usize) -> std::collections::BTreeSet<u32> {
    let Some(t) = w.training_state.templates.get(owner.index()).and_then(|ts| ts.get(template as usize)) else {
        return Default::default();
    };
    let mut allowed = eligible_models(w, t, kind);
    if let Some(p) = crate::equipment_refit::preferred_equipment(w, owner, template, kind) {
        for id in &p.blocked {
            allowed.remove(id);
        }
    }
    allowed
}

pub fn eligible_models(w: &World, t: &DivisionTemplate, kind: usize) -> std::collections::BTreeSet<u32> {
    w.equipment.equipment_designs.iter().flatten().filter(|d| crate::equipment_refit::model_fits(w, t, d.id, kind)).map(|d| d.id).collect()
}

pub fn template_equipment_available(w: &World, owner: usize, template: u8, kind: usize, foreign_ok: bool) -> i64 {
    if let Some(t) = w.training_state.templates.get(owner).and_then(|ts| ts.get(template as usize)).filter(|t| kind == 3 && t.mixed_armor())
    {
        let needs = t.armor_needs(&w.st.unit_data, FULL);
        let (Some(named_stock), Some(named_cap)) =
            (w.equipment.named_inventory.stock.get(owner), w.equipment.named_inventory.captured.get(owner))
        else {
            return 0;
        };
        let ratio = family_ratio(
            named_stock,
            named_cap,
            &aoww_world::shared_reads::armor_models(&w.st, &w.equipment.equipment_designs),
            &needs,
            foreign_ok,
        );
        return aoww_types::cast::f64_to_i64(needs.values().sum::<i64>() as f64 * ratio);
    }
    let (Some(stock_o), Some(cap_o), Some(named_o), Some(foreign_o)) = (
        w.equipment.stockpiles.get(owner),
        w.equipment.captured.get(owner),
        w.equipment.named_inventory.stock.get(owner),
        w.equipment.named_inventory.captured.get(owner),
    ) else {
        return 0;
    };
    if named_o.0.is_empty()
        && foreign_o.0.is_empty()
        && !crate::equipment_refit::preferred_equipment(w, CountryId(aoww_types::cast::to_u16(owner)), template, kind)
            .is_some_and(|p| p.strict)
    {
        return stock_o.get(kind).copied().unwrap_or(0).saturating_add(if foreign_ok { cap_o.get(kind).copied().unwrap_or(0) } else { 0 });
    }
    let kinds = named_equipment_kinds(w);
    let allowed = policy_allowed(w, CountryId(aoww_types::cast::to_u16(owner)), template, kind);
    available(
        stock_o,
        cap_o,
        named_o,
        foreign_o,
        &kinds,
        kind,
        foreign_ok,
        &allowed,
        crate::equipment_refit::preferred_equipment(w, CountryId(aoww_types::cast::to_u16(owner)), template, kind),
    )
}

pub fn draw_template_equipment(
    w: &mut World,
    host: &dyn crate::EconomyEquipmentHost,
    owner: usize,
    template: u8,
    kind: usize,
    want: i64,
    foreign_ok: bool,
) -> (i64, EquipmentLots) {
    if let Some(t) = w.training_state.templates.get(owner).and_then(|ts| ts.get(template as usize)).filter(|t| kind == 3 && t.mixed_armor())
    {
        let models = aoww_world::shared_reads::armor_models(&w.st, &w.equipment.equipment_designs);
        let mut needs = t.armor_needs(&w.st.unit_data, FULL);
        let total = needs.values().sum::<i64>().max(1);
        for n in needs.values_mut() {
            *n = aoww_types::cast::to_i64(i128::from(*n) * i128::from(want.max(0)) / i128::from(total));
        }
        let (Some(stock_o), Some(cap_o), Some(named_o), Some(foreign_o)) = (
            w.equipment.stockpiles.get_mut(owner),
            w.equipment.captured.get_mut(owner),
            w.equipment.named_inventory.stock.get_mut(owner),
            w.equipment.named_inventory.captured.get_mut(owner),
        ) else {
            return (0, Default::default());
        };
        return host.draw_families_in_order(stock_o, cap_o, named_o, foreign_o, &models, &needs, foreign_ok, &[]);
    }
    let policy = crate::equipment_refit::preferred_equipment(w, CountryId(aoww_types::cast::to_u16(owner)), template, kind).cloned();
    if policy.is_none()
        && w.equipment.named_inventory.stock.get(owner).is_some_and(|s| s.0.is_empty())
        && w.equipment.named_inventory.captured.get(owner).is_some_and(|s| s.0.is_empty())
    {
        return draw_equipment_named(w, owner, kind, want, foreign_ok);
    }
    let kinds = named_equipment_kinds(w);
    let allowed = policy_allowed(w, CountryId(aoww_types::cast::to_u16(owner)), template, kind);
    let preference = policy.as_ref().map(EquipmentPolicy::order).unwrap_or_default();
    let strict = policy.is_some_and(|p| p.strict);
    let (Some(stock_o), Some(cap_o), Some(named_o), Some(foreign_o)) = (
        w.equipment.stockpiles.get_mut(owner),
        w.equipment.captured.get_mut(owner),
        w.equipment.named_inventory.stock.get_mut(owner),
        w.equipment.named_inventory.captured.get_mut(owner),
    ) else {
        return (0, Default::default());
    };
    draw_eligible(stock_o, cap_o, named_o, foreign_o, &kinds, kind, want, foreign_ok, &preference, strict, &allowed)
}

/// Keep only provably compatible physical pieces, including named family caps.
/// Anonymous category lots cannot establish a changed armour family.
fn compatible_refit_holdings(
    w: &World,
    owner: CountryId,
    old: &DivisionTemplate,
    new: &DivisionTemplate,
    strength: i32,
    held: &[i64; KINDS],
    lots: &EquipmentLots,
) -> Result<([i64; KINDS], EquipmentLots), String> {
    let kinds = named_equipment_kinds(w);
    let models = aoww_world::shared_reads::armor_models(&w.st, &w.equipment.equipment_designs);
    let after = refit_requirements(new, &w.st.unit_data, strength);
    let mut family_room = new.armor_needs(&w.st.unit_data, strength);
    let mut kept = EquipmentLots::default();
    let mut kept_count = [0i64; KINDS];
    for k in 0..KINDS {
        let (Some(&held_k), Some(&after_k), Some(kept_k)) = (held.get(k), after.get(k), kept_count.get_mut(k)) else {
            continue;
        };
        let policy = w.equipment.equipment_policies.iter().find(|p| p.owner == owner && p.template == new.id && p.kind as usize == k);
        // A template edit may invalidate a formerly strict preference; the
        // command removes that policy after this transaction succeeds.
        let order: Vec<_> = policy
            .map(|p| p.order().into_iter().filter(|&id| crate::equipment_refit::model_fits(w, new, id, k)).collect())
            .unwrap_or_default();
        let strict = policy.is_some_and(|p| p.strict) && !order.is_empty() && !(k == 3 && new.mixed_armor());
        let named_count: i64 = lots.0.iter().filter(|(id, _)| kinds.get(id) == Some(&k)).map(|(_, n)| *n).sum();
        if named_count > held_k {
            return Err("issued equipment exceeds inferred category holdings".into());
        }
        let mut ids: Vec<_> = lots.0.keys().copied().filter(|id| kinds.get(id) == Some(&k)).collect();
        ids.sort_by_key(|id| (order.iter().position(|m| m == id).unwrap_or(usize::MAX), *id));
        for id in ids {
            if !crate::equipment_refit::model_fits(w, new, id, k)
                || (!new.foreign_equipment
                    && crate::equipment_designs::equipment_design(w, aoww_types::CountryId(owner.raw()), id).is_none())
                || policy.is_some_and(|p| p.blocked.contains(&id))
                || (strict && !order.contains(&id))
            {
                continue;
            }
            let mut keep = lots.count(id).min((after_k - *kept_k).max(0));
            if k == 3 {
                let Some(family) = models.get(&id) else {
                    continue;
                };
                let Some(room) = family_room.get_mut(family) else {
                    continue;
                };
                keep = keep.min(*room);
                *room -= keep;
            }
            if keep > 0 {
                kept.0.insert(id, keep);
                *kept_k += keep;
            }
        }
        let families = |t: &DivisionTemplate| -> std::collections::BTreeSet<String> {
            t.sub_units()
                .iter()
                .filter(|(_, n)| *n > 0)
                .filter_map(|(name, _)| w.st.unit_data.get(name))
                .flat_map(|u| u.need.keys())
                .filter(|n| equipment_slot(n) == Some(k))
                .cloned()
                .collect()
        };
        let anonymous_compatible = !strict
            && families(old) == families(new)
            && (k != 3 || (!old.armor_retool_required(new) && !old.mixed_armor() && !new.mixed_armor()));
        if anonymous_compatible {
            *kept_k += (held_k - named_count).min((after_k - *kept_k).max(0));
        }
    }
    if lots.0.keys().any(|id| !kinds.contains_key(id)) {
        return Err("issued equipment model not found".into());
    }
    let mut origin_source = lots.clone();
    let kept_models = kept.0.clone();
    for (model, count) in kept_models {
        let subset = origin_source.take_model_subset(model, count, lots.count(model));
        kept.1.extend(subset.1);
        kept.2.extend(subset.2);
    }
    kept.retain_anonymous_counts(lots, &kinds, held, &kept_count);
    Ok((kept_count, kept))
}

/// Reconcile a queued armour load before drawing: unidentified and
/// incompatible pieces return to their pools, so named delivery cannot
/// double the queue's aggregate holdings. Capacity failure changes nothing.
pub fn replenish_training_armor(w: &mut World, host: &dyn EconomyHost, owner: usize, entry: &mut Training) -> Result<(), String> {
    let t = w
        .training_state
        .templates
        .get(owner)
        .and_then(|ts| ts.get(entry.template_id as usize))
        .ok_or("training template not found")?
        .clone();
    let kinds = named_equipment_kinds(w);
    if entry.named_equipment.0.keys().any(|id| !kinds.contains_key(id)) {
        return Err("training equipment model not found".into());
    }
    let mut tank_lots = entry.named_equipment.clone();
    tank_lots.0.retain(|id, _| kinds.get(id) == Some(&3));
    tank_lots.1.retain(|(id, _), _| kinds.get(id) == Some(&3));
    tank_lots.2.retain(|key, _| match key.model {
        equipment_inventory::BatchModel::Named(id) => kinds.get(&id) == Some(&3),
        equipment_inventory::BatchModel::Anonymous(slot) => slot == 3,
        _ => false,
    });
    let mut held = [0; KINDS];
    held[3] = entry.equipment[3];
    let (_, kept) = compatible_refit_holdings(w, CountryId(aoww_types::cast::to_u16(owner)), &t, &t, FULL, &held, &tank_lots)?;
    let kept_count: i64 = kept.0.values().sum();
    subtract_refit_lots(&mut tank_lots, &kept)?;
    let mut returned = [0; KINDS];
    returned[3] = entry.equipment[3] - kept_count;
    let mut stock = w.equipment.stockpiles.get(owner).copied().ok_or("country not found")?;
    let mut captured = w.equipment.captured.get(owner).copied().ok_or("country not found")?;
    let mut named = w.equipment.named_inventory.stock.get(owner).cloned().ok_or("country not found")?;
    let mut foreign = w.equipment.named_inventory.captured.get(owner).cloned().ok_or("country not found")?;
    let designs = w.equipment.equipment_designs.get(owner).map_or(&[][..], Vec::as_slice);
    refund(&mut stock, &mut captured, &mut named, &mut foreign, &kinds, designs, &mut tank_lots, &returned, &returned)?;
    let all_models = aoww_world::shared_reads::armor_models(&w.st, &w.equipment.equipment_designs);
    let allowed = policy_allowed(w, CountryId(aoww_types::cast::to_u16(owner)), entry.template_id, 3);
    let p = crate::equipment_refit::preferred_equipment(w, CountryId(aoww_types::cast::to_u16(owner)), entry.template_id, 3);
    let order = p.map(EquipmentPolicy::order).unwrap_or_default();
    let strict = p.is_some_and(|p| p.strict);
    let models = all_models
        .iter()
        .filter(|(id, _)| allowed.contains(id) && (!strict || order.contains(id)))
        .map(|(&id, family)| (id, family.clone()))
        .collect();
    let mut needs = t.armor_needs(&w.st.unit_data, FULL);
    for (family, n) in &mut needs {
        *n = (*n - family_count(&kept, &all_models, family)).max(0);
    }
    let (drawn, lots) =
        host.draw_families_in_order(&mut stock, &mut captured, &mut named, &mut foreign, &models, &needs, t.foreign_equipment, &order);
    if let Some(slot) = w.equipment.stockpiles.get_mut(owner) {
        *slot = stock;
    }
    if let Some(slot) = w.equipment.captured.get_mut(owner) {
        *slot = captured;
    }
    if let Some(slot) = w.equipment.named_inventory.stock.get_mut(owner) {
        *slot = named;
    }
    if let Some(slot) = w.equipment.named_inventory.captured.get_mut(owner) {
        *slot = foreign;
    }
    entry.equipment[3] = kept_count + drawn;
    entry.named_equipment.0.retain(|id, _| kinds.get(id) != Some(&3));
    entry.named_equipment.1.retain(|(id, _), _| kinds.get(id) != Some(&3));
    entry.named_equipment.2.retain(|key, _| match key.model {
        equipment_inventory::BatchModel::Named(id) => kinds.get(&id) != Some(&3),
        equipment_inventory::BatchModel::Anonymous(slot) => slot != 3,
        _ => false,
    });
    entry.named_equipment.merge(kept);
    entry.named_equipment.merge(lots);
    Ok(())
}

/// Legal preflight and refunds remain atomic; unavailable replacements are
/// committed as equipment shortages and filled by the daily reinforcement loop.
pub fn retool(
    w: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    changes: &[(u32, DivisionTemplate, DivisionTemplate)],
    training: Option<(u8, &DivisionTemplate, &DivisionTemplate)>,
) -> Result<(), CommandError> {
    let c = owner.index();
    if c >= w.training_state.templates.len() {
        return Err(CommandError::not_found("country"));
    }
    let mut seen = std::collections::BTreeSet::new();
    if changes.iter().any(|(id, _, _)| !seen.insert(*id)) {
        return Err(CommandError::invalid("division listed twice"));
    }
    if changes.iter().any(|(id, _, _)| aoww_world::shared_reads::division_at_sea(&w.logistics.transit.sailings, *id)) {
        return Err(CommandError::forbidden("cannot refit a division sailing at sea"));
    }
    if changes.iter().any(|(id, _, _)| aoww_world::shared_reads::division_in_airborne_transit(&w.air.airborne_runtime.flights, *id)) {
        return Err(CommandError::forbidden("cannot refit a division in an airborne flight"));
    }
    let mut stock = w.equipment.stockpiles.get(c).copied().ok_or(CommandError::not_found("country"))?;
    let mut captured = w.equipment.captured.get(c).copied().ok_or(CommandError::not_found("country"))?;
    let mut named = w.equipment.named_inventory.stock.get(c).cloned().ok_or(CommandError::not_found("country"))?;
    let mut foreign = w.equipment.named_inventory.captured.get(c).cloned().ok_or(CommandError::not_found("country"))?;
    let mut manpower = w.pools.manpower.clone();
    let mut veteran_manpower = w.people.exile.veteran_manpower.clone();
    let kinds = named_equipment_kinds(w);
    let models = aoww_world::shared_reads::armor_models(&w.st, &w.equipment.equipment_designs);
    let mut assignments = w.equipment.named_inventory.divisions.clone();
    let mut queue = w.training_state.training.get(c).cloned().ok_or(CommandError::not_found("country"))?;
    let designs = w.equipment.equipment_designs.get(c).map_or(&[][..], Vec::as_slice);
    let mut plans = Vec::new();
    for (id, old, new) in changes {
        let d = w.divisions.iter().find(|d| d.id == *id && d.owner == owner).ok_or(CommandError::not_found("owned division"))?;
        // Strength is a personnel fraction. The integer representation's
        // residual is returned to the pool rather than inventing recruits.
        let (strength, _, returned_men) = crate::equipment_refit::division_refit_personnel(w, d, old, new)
            .ok_or(CommandError::insufficient("too few personnel to represent the new division"))?;
        let mp_c = manpower.get_mut(c).ok_or(CommandError::not_found("country"))?;
        *mp_c = mp_c.checked_add(returned_men).ok_or(CommandError::forbidden("manpower capacity exceeded"))?;
        let before = crate::equipment_readiness::division_equipment_held(w, d);
        let mut lots = assignments
            .get(id)
            .map(|a| {
                let mut lots = a.lots.clone();
                if d.strength < a.strength {
                    let previous = lots.clone();
                    let mut baseline = *d;
                    baseline.strength = a.strength;
                    let old_held = crate::equipment_readiness::division_equipment_held(w, &baseline);
                    for n in lots.0.values_mut() {
                        *n = aoww_types::cast::to_i64(i128::from(*n) * i128::from(d.strength) / i128::from(a.strength.max(1)));
                    }
                    lots.0.retain(|_, n| *n > 0);
                    lots.retain_origin_counts(&previous);
                    lots.retain_anonymous_counts(&previous, &kinds, &old_held, &before);
                }
                lots
            })
            .unwrap_or_default();
        let (kept, kept_lots) = compatible_refit_holdings(w, owner, old, new, strength, &before, &lots).map_err(CommandError::invalid)?;
        subtract_refit_lots(&mut lots, &kept_lots).map_err(CommandError::invalid)?;
        let returned: [i64; KINDS] = core::array::from_fn(|k| before.get(k).copied().unwrap_or(0) - kept.get(k).copied().unwrap_or(0));
        refund(&mut stock, &mut captured, &mut named, &mut foreign, &kinds, designs, &mut lots, &returned, &returned)
            .map_err(CommandError::invalid)?;
        assignments.remove(id);
        if !kept_lots.is_empty() {
            assignments.insert(*id, equipment_inventory::AssignedEquipment { division: *id, strength, lots: kept_lots });
        }
        let after = refit_requirements(new, &w.st.unit_data, strength);
        let missing: [i64; KINDS] = core::array::from_fn(|k| after.get(k).copied().unwrap_or(0) - kept.get(k).copied().unwrap_or(0));
        let exp = aoww_types::cast::f64_to_u16(
            (f64::from(d.exp) * refit_experience_retention(old, new, &w.st.unit_data, &w.st.defines)).floor().max(0.0),
        );
        plans.push((*id, new.clone(), strength, exp, missing));
    }
    if let Some((index, old, new)) = training {
        for t in queue.iter_mut().filter(|t| t.template_id == index) {
            let (kept, kept_lots) =
                compatible_refit_holdings(w, owner, old, new, FULL, &t.equipment, &t.named_equipment).map_err(CommandError::invalid)?;
            let mut returned_lots = t.named_equipment.clone();
            subtract_refit_lots(&mut returned_lots, &kept_lots).map_err(CommandError::invalid)?;
            let returned: [i64; KINDS] =
                core::array::from_fn(|k| t.equipment.get(k).copied().unwrap_or(0) - kept.get(k).copied().unwrap_or(0));
            refund(&mut stock, &mut captured, &mut named, &mut foreign, &kinds, designs, &mut returned_lots, &returned, &returned)
                .map_err(CommandError::invalid)?;
            t.equipment = kept;
            t.named_equipment = kept_lots;
            if t.started && old.manpower_cost_from(&w.st.unit_data) != new.manpower_cost_from(&w.st.unit_data) {
                let old_mp = old.manpower_cost_from(&w.st.unit_data);
                let subject = t.subject_manpower;
                if subject < 0 || subject > old_mp {
                    return Err(CommandError::invalid("invalid training manpower reservation"));
                }
                if t.veteran_manpower {
                    if subject != 0 || t.colonial_from.is_some() {
                        return Err(CommandError::forbidden("exile veteran training cannot use colonial manpower"));
                    }
                    let vmp_c = veteran_manpower.get_mut(c).ok_or(CommandError::not_found("country"))?;
                    *vmp_c = vmp_c.checked_add(old_mp).ok_or(CommandError::forbidden("exile veteran manpower capacity exceeded"))?;
                } else {
                    let mp_c = manpower.get_mut(c).ok_or(CommandError::not_found("country"))?;
                    *mp_c = mp_c.checked_add(old_mp - subject).ok_or(CommandError::forbidden("manpower capacity exceeded"))?;
                }
                if subject > 0 {
                    let from = t
                        .colonial_from
                        .map(usize::from)
                        .filter(|&i| i < manpower.len())
                        .ok_or(CommandError::not_found("training manpower source"))?;
                    let mp_from = manpower.get_mut(from).ok_or(CommandError::not_found("training manpower source"))?;
                    *mp_from = mp_from.checked_add(subject).ok_or(CommandError::forbidden("manpower capacity exceeded"))?;
                }
                t.started = false;
                t.subject_manpower = 0;
            }
            if old.sub_units() != new.sub_units() || old.equipment_costs_from(&w.st.unit_data) != new.equipment_costs_from(&w.st.unit_data)
            {
                t.days_left = t.days_left.max(host.country_training_days(w, c, new));
            }
        }
    }
    // Every return is available before any division in the batch draws.
    for (id, new, strength, _, missing) in &mut plans {
        let mut lots = assignments.get(id).map(|a| a.lots.clone()).unwrap_or_default();
        for k in 0..KINDS {
            let Some(missing_k) = missing.get_mut(k) else { continue };
            if *missing_k == 0 {
                continue;
            }
            let policy = w.equipment.equipment_policies.iter().find(|p| p.owner == owner && p.template == new.id && p.kind as usize == k);
            let mut allowed = eligible_models(w, new, k);
            for id in policy.map(|p| p.blocked.as_slice()).unwrap_or_default() {
                allowed.remove(id);
            }
            let order: Vec<_> = policy
                .map(|p| p.order().into_iter().filter(|&id| crate::equipment_refit::model_fits(w, new, id, k)).collect())
                .unwrap_or_default();
            let strict = policy.is_some_and(|p| p.strict) && !order.is_empty() && !(k == 3 && new.mixed_armor());
            let (taken, got) = if k == 3 {
                let mut needs = new.armor_needs(&w.st.unit_data, *strength);
                let mut left = *missing_k;
                for (family, n) in &mut needs {
                    *n = (*n - family_count(&lots, &models, family)).max(0).min(left);
                    left -= *n;
                }
                let valid_models = models
                    .iter()
                    .filter(|(id, _)| allowed.contains(id) && (!strict || order.contains(id)))
                    .map(|(&id, a)| (id, a.clone()))
                    .collect();
                host.draw_families_in_order(
                    &mut stock,
                    &mut captured,
                    &mut named,
                    &mut foreign,
                    &valid_models,
                    &needs,
                    new.foreign_equipment,
                    &order,
                )
            } else {
                draw_eligible(
                    &mut stock,
                    &mut captured,
                    &mut named,
                    &mut foreign,
                    &kinds,
                    k,
                    *missing_k,
                    new.foreign_equipment,
                    &order,
                    strict,
                    &allowed,
                )
            };
            *missing_k -= taken;
            lots.merge(got);
        }
        if !lots.is_empty() {
            assignments.insert(*id, equipment_inventory::AssignedEquipment { division: *id, strength: *strength, lots });
        }
    }
    if let Some(slot) = w.equipment.stockpiles.get_mut(c) {
        *slot = stock;
    }
    if let Some(slot) = w.equipment.captured.get_mut(c) {
        *slot = captured;
    }
    if let Some(slot) = w.equipment.named_inventory.stock.get_mut(c) {
        *slot = named;
    }
    if let Some(slot) = w.equipment.named_inventory.captured.get_mut(c) {
        *slot = foreign;
    }
    w.equipment.named_inventory.divisions = assignments;
    w.training_state.replace_training_queue(c, queue);
    w.pools.manpower = manpower;
    w.people.exile.veteran_manpower = veteran_manpower;
    for (id, _, strength, exp, missing) in plans {
        if !w.divisions.set_strength_and_exp_of(id, strength, exp) {
            continue;
        }
        w.equipment.equipment_deficits.remove(&id);
        if missing.iter().any(|&n| n > 0) {
            w.equipment.equipment_deficits.insert(id, equipment_readiness::EquipmentDeficit { division: id, strength, missing });
        }
    }
    Ok(())
}

pub fn upgrade_equipment(w: &mut World) {
    let (mut econ, read) = crate::world_view::split(w);
    upgrade_equipment_in(&mut econ, &read)
}

/// [`upgrade_equipment`] over the economy's state and the Core state it reads.
pub fn upgrade_equipment_in(econ: &mut crate::world_view::EconomyMut<'_>, read: &crate::world_view::EconomyRead<'_>) {
    if econ.equipment.equipment_policies.is_empty() {
        return;
    }
    let mut order: Vec<_> = read
        .divisions
        .iter()
        .filter(|d| {
            !aoww_world::shared_reads::division_at_sea(&econ.logistics.transit.sailings, d.id)
                && !aoww_world::shared_reads::division_in_airborne_transit(read.airborne_flights, d.id)
                && econ.equipment.equipment_policies.iter().any(|p| {
                    p.automatic
                        && p.owner == d.owner
                        && read
                            .templates
                            .get(d.owner.index())
                            .and_then(|ts| ts.get(d.template_id as usize))
                            .is_some_and(|t| t.id == p.template)
                })
        })
        .map(|d| (d.id, d.owner, d.template_id))
        .collect();
    order.sort_by_key(|&(id, owner, template)| {
        let prio = read.templates.get(owner.index()).and_then(|ts| ts.get(template as usize)).map_or(0, |t| t.priority);
        (std::cmp::Reverse(prio), id)
    });
    for (id, owner, index) in order {
        let Some(&d) = read.divisions.iter().find(|d| d.id == id) else {
            continue;
        };
        if d.strength <= 50
            || econ.supply.get(d.loc as usize).copied().unwrap_or(0) <= 0
            || read.controller.get(d.loc as usize).copied() != Some(owner)
        {
            continue;
        }
        let Some(t) = read.templates.get(owner.index()).and_then(|ts| ts.get(index as usize)).cloned() else {
            continue;
        };
        let need = crate::equipment_readiness::division_equipment_held_of(econ.equipment, read.st, read.templates, &d);
        for k in 0..aoww_logistics::lots::KINDS {
            if k == 3 && t.mixed_armor() {
                continue;
            }
            let Some(p) = preferred_equipment_of(econ.equipment, read.templates, owner, index, k).filter(|p| p.automatic).cloned() else {
                continue;
            };
            let order: Vec<u32> = p.order().into_iter().filter(|&m| model_fits_of(econ.equipment, read.st, &t, m, k)).collect();
            if order.is_empty() {
                continue;
            }
            let mut lots = econ.equipment.named_inventory.divisions.get(&id).map(|a| a.lots.clone()).unwrap_or_default();
            let listed: i64 = order.iter().map(|&m| lots.count(m)).sum();
            let need_k = need.get(k).copied().unwrap_or(0);
            let want = (need_k - listed).max(0).min(read.st.defines.equipment_upgrade_chunk as i64);
            let c = owner.index();
            // Refund preflight prevents a full pool from discarding equipment.
            let stock_ck = econ.equipment.stockpiles.get(c).and_then(|r| r.get(k).copied()).unwrap_or(0);
            let cap_ck = econ.equipment.captured.get(c).and_then(|r| r.get(k).copied()).unwrap_or(0);
            if stock_ck > i64::MAX - want || cap_ck > i64::MAX - want {
                continue;
            }
            let kinds = aoww_world::shared_reads::named_equipment_kinds_of(econ.equipment);
            let (Some(stock_c), Some(cap_c), Some(named_c), Some(foreign_c)) = (
                econ.equipment.stockpiles.get_mut(c),
                econ.equipment.captured.get_mut(c),
                econ.equipment.named_inventory.stock.get_mut(c),
                econ.equipment.named_inventory.captured.get_mut(c),
            ) else {
                continue;
            };
            let (n, got) = draw_in_order(stock_c, cap_c, named_c, foreign_c, k, want, t.foreign_equipment, &order);
            if n == 0 {
                continue;
            }
            let mut excess = [0; aoww_logistics::lots::KINDS];
            if let Some(slot) = excess.get_mut(k) {
                *slot = n;
            }
            // Listed models stay out of the refund until the old equipment is returned.
            let pinned: Vec<(u32, i64)> = order.iter().filter_map(|m| lots.0.remove(m).map(|n| (*m, n))).collect();
            let mut replaceable = need;
            if let Some(slot) = replaceable.get_mut(k) {
                *slot -= pinned.iter().map(|&(_, n)| n).sum::<i64>();
            }
            let designs = econ.equipment.equipment_designs.get(c).map_or(&[][..], Vec::as_slice);
            let _ = refund(stock_c, cap_c, named_c, foreign_c, &kinds, designs, &mut lots, &replaceable, &excess);
            for (m, n) in pinned {
                lots.0.insert(m, n);
            }
            lots.merge(got);
            econ.equipment.named_inventory.divisions.remove(&id);
            crate::equipment_inventory::assign_named_equipment_in(econ, id, d.strength, lots);
        }
    }
}

pub fn upgrade_training_equipment(w: &mut World, owner: usize, t: &mut Training) {
    let (mut econ, read) = crate::world_view::split(w);
    upgrade_training_equipment_in(&mut econ, &read, owner, t);
}

pub fn upgrade_training_equipment_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    owner: usize,
    t: &mut Training,
) {
    let Some(tmpl) = read.templates.get(owner).and_then(|ts| ts.get(t.template_id as usize)) else {
        return;
    };
    for k in 0..aoww_logistics::lots::KINDS {
        if k == 3 && tmpl.mixed_armor() {
            continue;
        }
        let Some(p) = crate::equipment_refit::preferred_equipment_of(
            econ.equipment,
            read.templates,
            CountryId(aoww_types::cast::to_u16(owner)),
            t.template_id,
            k,
        )
        .filter(|p| p.strict || p.automatic)
        .cloned() else {
            continue;
        };
        let order: Vec<u32> =
            p.order().into_iter().filter(|&m| crate::equipment_refit::model_fits_of(econ.equipment, read.st, tmpl, m, k)).collect();
        if order.is_empty() {
            continue;
        }
        let listed: i64 = order.iter().map(|&m| t.named_equipment.count(m)).sum();
        let equip_k = t.equipment.get(k).copied().unwrap_or(0);
        let want = (equip_k - listed).max(0).min(read.st.defines.equipment_upgrade_chunk as i64);
        let stock_ok = econ.equipment.stockpiles.get(owner).and_then(|r| r.get(k).copied()).unwrap_or(0);
        let cap_ok = econ.equipment.captured.get(owner).and_then(|r| r.get(k).copied()).unwrap_or(0);
        if stock_ok > i64::MAX - want || cap_ok > i64::MAX - want {
            continue;
        }
        let kinds = crate::equipment_inventory::named_equipment_kinds_of(econ.equipment);
        let (Some(stock_o), Some(cap_o), Some(named_o), Some(foreign_o)) = (
            econ.equipment.stockpiles.get_mut(owner),
            econ.equipment.captured.get_mut(owner),
            econ.equipment.named_inventory.stock.get_mut(owner),
            econ.equipment.named_inventory.captured.get_mut(owner),
        ) else {
            continue;
        };
        let (n, got) = draw_in_order(stock_o, cap_o, named_o, foreign_o, k, want, tmpl.foreign_equipment, &order);
        if n == 0 {
            continue;
        }
        let pinned: Vec<(u32, i64)> = order.iter().filter_map(|m| t.named_equipment.0.remove(m).map(|n| (*m, n))).collect();
        let mut held = t.equipment;
        if let Some(slot) = held.get_mut(k) {
            *slot -= pinned.iter().map(|&(_, n)| n).sum::<i64>();
        }
        let mut excess = [0; aoww_logistics::lots::KINDS];
        if let Some(slot) = excess.get_mut(k) {
            *slot = n;
        }
        let designs = econ.equipment.equipment_designs.get(owner).map_or(&[][..], Vec::as_slice);
        let _ = refund(stock_o, cap_o, named_o, foreign_o, &kinds, designs, &mut t.named_equipment, &held, &excess);
        for (m, n) in pinned {
            t.named_equipment.0.insert(m, n);
        }
        t.named_equipment.merge(got);
    }
}

pub fn draw_preferred(
    stock: &mut [i64; aoww_logistics::lots::KINDS],
    captured: &mut [i64; aoww_logistics::lots::KINDS],
    named: &mut EquipmentLots,
    foreign: &mut EquipmentLots,
    kinds: &std::collections::BTreeMap<u32, usize>,
    kind: usize,
    want: i64,
    foreign_ok: bool,
    preference: &[u32],
) -> (i64, EquipmentLots) {
    let (first, mut lots) = draw_in_order(stock, captured, named, foreign, kind, want, foreign_ok, preference);
    let (rest, more) = equipment_inventory::draw_tracked(stock, captured, named, foreign, kinds, kind, want - first, foreign_ok);
    lots.merge(more);
    (first + rest, lots)
}

pub fn available(
    stock: &[i64; aoww_logistics::lots::KINDS],
    captured: &[i64; aoww_logistics::lots::KINDS],
    named: &EquipmentLots,
    foreign: &EquipmentLots,
    kinds: &std::collections::BTreeMap<u32, usize>,
    kind: usize,
    foreign_ok: bool,
    allowed: &std::collections::BTreeSet<u32>,
    policy: Option<&EquipmentPolicy>,
) -> i64 {
    let from = |total: i64, lots: &EquipmentLots| {
        if let Some(p) = policy.filter(|p| p.strict) {
            let listed: i64 = p.order().into_iter().filter(|id| allowed.contains(id)).map(|id| lots.count(id)).sum();
            return listed.min(total);
        }
        let excluded: i64 = lots.0.iter().filter(|(id, _)| kinds.get(id) == Some(&kind) && !allowed.contains(id)).map(|(_, n)| *n).sum();
        (total - excluded).max(0)
    };
    let stock_k = stock.get(kind).copied().unwrap_or(0);
    let cap_k = captured.get(kind).copied().unwrap_or(0);
    from(stock_k, named).saturating_add(if foreign_ok { from(cap_k, foreign) } else { 0 })
}

pub fn draw_eligible(
    stock: &mut [i64; aoww_logistics::lots::KINDS],
    captured: &mut [i64; aoww_logistics::lots::KINDS],
    named: &mut EquipmentLots,
    foreign: &mut EquipmentLots,
    kinds: &std::collections::BTreeMap<u32, usize>,
    kind: usize,
    want: i64,
    foreign_ok: bool,
    preference: &[u32],
    strict: bool,
    allowed: &std::collections::BTreeSet<u32>,
) -> (i64, EquipmentLots) {
    let hide = |totals: &mut [i64; aoww_logistics::lots::KINDS], lots: &mut EquipmentLots| {
        let excluded: Vec<_> =
            lots.0.iter().filter(|(id, _)| kinds.get(id) == Some(&kind) && !allowed.contains(id)).map(|(&id, &n)| (id, n)).collect();
        for &(id, n) in &excluded {
            lots.0.remove(&id);
            if let Some(slot) = totals.get_mut(kind) {
                *slot -= n;
            }
        }
        excluded
    };
    let local = hide(stock, named);
    let captured_hidden = hide(captured, foreign);
    let preference: Vec<u32> = preference.iter().copied().filter(|id| allowed.contains(id)).collect();
    let result = if strict {
        draw_in_order(stock, captured, named, foreign, kind, want, foreign_ok, &preference)
    } else {
        draw_preferred(stock, captured, named, foreign, kinds, kind, want, foreign_ok, &preference)
    };
    for (totals, lots, hidden) in [(stock, named, local), (captured, foreign, captured_hidden)] {
        for (id, n) in hidden {
            if let Some(slot) = totals.get_mut(kind) {
                *slot += n;
            }
            lots.0.insert(id, n);
        }
    }
    result
}
/// `draw_model` for each listed model in turn until `want` is met.
#[allow(clippy::too_many_arguments)]
pub fn draw_in_order(
    stock: &mut [i64; aoww_logistics::lots::KINDS],
    captured: &mut [i64; aoww_logistics::lots::KINDS],
    named: &mut EquipmentLots,
    foreign: &mut EquipmentLots,
    kind: usize,
    want: i64,
    foreign_ok: bool,
    order: &[u32],
) -> (i64, EquipmentLots) {
    let mut lots = EquipmentLots::default();
    let mut got = 0;
    for &id in order {
        if got >= want {
            break;
        }
        let (n, l) = draw_model(stock, captured, named, foreign, kind, want - got, foreign_ok, id);
        got += n;
        lots.merge(l);
    }
    (got, lots)
}

pub fn draw_model(
    stock: &mut [i64; aoww_logistics::lots::KINDS],
    captured: &mut [i64; aoww_logistics::lots::KINDS],
    named: &mut EquipmentLots,
    foreign: &mut EquipmentLots,
    kind: usize,
    want: i64,
    foreign_ok: bool,
    id: u32,
) -> (i64, EquipmentLots) {
    let mut lots = EquipmentLots::default();
    let mut count = 0;
    for (pool, totals, allowed) in [(named, stock, true), (foreign, captured, foreign_ok)] {
        if !allowed {
            continue;
        }
        let Some(total_k) = totals.get_mut(kind) else {
            continue;
        };
        let n = pool.count(id).min((want - count).max(0)).min(*total_k);
        if n <= 0 {
            continue;
        }
        *total_k -= n;
        let subset = pool.take_model_subset(id, n, pool.count(id));
        let left = pool.count(id) - n;
        if left == 0 {
            pool.0.remove(&id);
        } else {
            pool.0.insert(id, left);
        }
        lots.merge(subset);
        count += n;
    }
    (count, lots)
}
pub fn refund(
    stock: &mut [i64; aoww_logistics::lots::KINDS],
    captured: &mut [i64; aoww_logistics::lots::KINDS],
    named: &mut EquipmentLots,
    foreign: &mut EquipmentLots,
    kinds: &std::collections::BTreeMap<u32, usize>,
    own: &[equipment_designs::EquipmentDesign],
    lots: &mut EquipmentLots,
    held: &[i64; aoww_logistics::lots::KINDS],
    excess: &[i64; aoww_logistics::lots::KINDS],
) -> Result<(), String> {
    for k in 0..aoww_logistics::lots::KINDS {
        let named_count: i64 = lots.0.iter().filter(|(id, _)| kinds.get(id) == Some(&k)).map(|(_, n)| *n).sum();
        let excess_k = excess.get(k).copied().unwrap_or(0);
        let held_k = held.get(k).copied().unwrap_or(0);
        let anonymous = excess_k.min((held_k - named_count).max(0));
        if let Some(stock_k) = stock.get_mut(k) {
            *stock_k = stock_k.checked_add(anonymous).ok_or("stock capacity exceeded")?;
        }
        named.merge(lots.take_anonymous_properties(k, anonymous, (held_k - named_count).max(0)));
        let mut left = excess_k - anonymous;
        let ids: Vec<_> = lots.0.keys().copied().filter(|id| kinds.get(id) == Some(&k)).collect();
        for id in ids {
            let n = left.min(lots.count(id));
            if n == 0 {
                continue;
            }
            let domestic = own.iter().any(|d| d.id == id);
            let (totals, pool) = if domestic { (&mut *stock, &mut *named) } else { (&mut *captured, &mut *foreign) };
            if let Some(total_k) = totals.get_mut(k) {
                *total_k = total_k.checked_add(n).ok_or("stock capacity exceeded")?;
            }
            let subset = lots.take_model_subset(id, n, lots.count(id));
            pool.merge(subset);
            let remaining = lots.count(id) - n;
            if remaining == 0 {
                lots.0.remove(&id);
            } else {
                lots.0.insert(id, remaining);
            }
            left -= n;
        }
        if left != 0 {
            return Err("issued equipment exceeds inferred category holdings".into());
        }
    }
    Ok(())
}
