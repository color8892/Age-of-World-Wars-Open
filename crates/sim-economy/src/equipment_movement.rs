//! Movement inputs and minimum model speed from physically issued equipment lots.
#[cfg(any(test, feature = "test-support"))]
use super::DivisionTemplate;
use super::{Division, EquipmentType, KINDS, World, equipment_slot, template_of};
use crate::EconomyHost;
#[cfg(any(test, feature = "test-support"))]
use crate::equipment_bonuses::effective_equipment_rewards;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub struct IssuedMovementInput {
    pub design: u32,
    /// Physical recorded count, including any surplus after a template edit.
    pub count: i64,
    pub equipment: Option<String>,
    pub archetype: Option<String>,
    pub slot: Option<usize>,
    pub fits_template: Option<bool>,
    /// Resolved design value before its MIO and equipment-reward layer.
    pub raw_speed: Option<f64>,
    pub mio_speed_bonus: Option<f64>,
    /// Historical grants plus the current holder's instant grants, once each.
    pub reward_speed_bonus: Option<f64>,
    /// Existing equipment_model_stat semantics, not a division speed formula.
    pub effective_speed: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SubUnitMovementInput {
    pub name: String,
    pub count: u32,
    pub definition_present: bool,
    pub is_support: Option<bool>,
    pub affects_speed: Option<bool>,
    pub transport: Option<String>,
    /// Existing unit modifier (missing declarations currently default to zero).
    pub maximum_speed_modifier: Option<f32>,
    pub need: BTreeMap<String, i32>,
    /// Family matches only: this does not assign lots to individual battalions.
    pub matching_designs: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DivisionMovementInputs {
    pub division: u32,
    pub owner: u16,
    pub strength: i32,
    pub required: [i64; KINDS],
    pub missing: [i64; KINDS],
    pub held: [i64; KINDS],
    /// Held minus recorded named pieces, without guessing an anonymous model.
    /// Unknown lot classifications make every slot's remainder unknown.
    pub anonymous: [Option<i64>; KINDS],
    /// Named pieces above the current category holding are kept visible.
    pub named_excess: [i64; KINDS],
    pub template_present: bool,
    pub sub_units: Vec<SubUnitMovementInput>,
    pub issued: Vec<IssuedMovementInput>,
}

/// Minimum known speed among the actual, positive, template-compatible lots.
/// A count-weighted mean is inappropriate: one slow model constrains the unit.
/// Unknown speed is deliberately not converted to zero, and surplus or invalid
/// lots are not evidence for an equipment family the current template uses.
#[cfg(any(test, feature = "test-support"))]
pub fn minimum_issued_model_speed<'a>(lots: impl IntoIterator<Item = &'a IssuedMovementInput>) -> Option<f64> {
    lots.into_iter()
        .filter(|lot| lot.count > 0 && lot.fits_template == Some(true))
        .filter_map(|lot| lot.effective_speed.filter(|v| v.is_finite() && *v > 0.0))
        .reduce(f64::min)
}

/// Inspect only this division's issued identities. No stock, research
/// representative, minimum-speed fallback or shortage multiplier is used.
#[cfg(any(test, feature = "test-support"))]
pub fn division_movement_inputs(w: &World, host: &dyn EconomyHost, id: u32) -> Option<DivisionMovementInputs> {
    let d = w.divisions.iter().find(|d| d.id == id)?;
    let template = template_of(&w.training_state.templates, d);
    let mut named = [0i64; KINDS];
    let mut classified = true;
    let mut issued = Vec::new();
    if let Some(assignment) = w.equipment.named_inventory.divisions.get(&id) {
        for (&id, &count) in &assignment.lots.0 {
            let design = crate::equipment_inventory::equipment_design_any(w, id);
            let slot = design.and_then(|v| v.kind.and_then(EquipmentType::stock_slot));
            if count > 0 {
                if let Some(k) = slot {
                    named[k] = named[k].saturating_add(count);
                } else {
                    classified = false;
                }
            }
            issued.push(IssuedMovementInput {
                design: id,
                count,
                equipment: design.map(|v| v.plan.equipment.clone()),
                archetype: design.and_then(|v| w.st.equipment.archetype_of(&v.plan.equipment)).map(str::to_owned),
                slot,
                fits_template: template.zip(slot).map(|(t, k)| crate::equipment_refit::model_fits(w, t, id, k)),
                raw_speed: design.and_then(|v| v.plan.stats.get("maximum_speed").copied()),
                mio_speed_bonus: design.map(|v| v.mio_equipment_bonus.get("maximum_speed").copied().unwrap_or(0.0)),
                reward_speed_bonus: design.map(|v| effective_equipment_rewards(w, host, d.owner, v).bonus("maximum_speed")),
                effective_speed: design.and_then(|v| crate::equipment_bonuses::equipment_model_stat(w, host, d.owner, v, "maximum_speed")),
            });
        }
    }
    let required = crate::equipment_readiness::division_equipment_required(w, d);
    let missing = crate::equipment_readiness::division_equipment_missing(w, d);
    let held = crate::equipment_readiness::division_equipment_held(w, d);
    let sub_units = template
        .into_iter()
        .flat_map(DivisionTemplate::sub_units)
        .filter(|&(_, n)| n > 0)
        .map(|(name, count)| {
            let unit = w.st.unit_data.get(name);
            SubUnitMovementInput {
                name: name.to_owned(),
                count,
                definition_present: unit.is_some(),
                is_support: unit.map(|u| u.is_support),
                affects_speed: unit.and_then(|u| u.affects_speed),
                transport: unit.and_then(|u| u.transport.clone()),
                maximum_speed_modifier: unit.map(|u| u.maximum_speed),
                need: unit.map(|u| u.need.clone()).unwrap_or_default(),
                matching_designs: issued
                    .iter()
                    .filter(|v| {
                        v.count > 0 && unit.is_some_and(|u| v.archetype.as_ref().is_some_and(|a| u.need.get(a).is_some_and(|&n| n > 0)))
                    })
                    .map(|v| v.design)
                    .collect(),
            }
        })
        .collect();
    Some(DivisionMovementInputs {
        division: d.id,
        owner: d.owner.raw(),
        strength: d.strength,
        required,
        missing,
        held,
        anonymous: core::array::from_fn(|k| classified.then_some(held[k].saturating_sub(named[k]).max(0))),
        named_excess: core::array::from_fn(|k| named[k].saturating_sub(held[k]).max(0)),
        template_present: template.is_some(),
        sub_units,
        issued,
    })
}

/// User-selected aggregation where native files do not disclose the engine
/// order: transport replaces the speed constraint of carried equipment;
/// anonymous holdings retain category speed, without a guessed model or an
/// extra shortage penalty. Unit/technology/support modifiers apply afterward.
pub fn division_issued_speed_factor(w: &World, host: &dyn EconomyHost, d: &Division) -> Option<f32> {
    let t = template_of(&w.training_state.templates, d)?;
    let units: Vec<_> =
        t.sub_units().iter().filter(|&&(_, n)| n > 0).filter_map(|&(name, n)| w.st.unit_data.get(name).map(|u| (u, n))).collect();
    let mods = host.country_sub_unit_modifiers(w, d.owner.raw());
    let held = crate::equipment_readiness::division_equipment_held(w, d);
    let lots = w.equipment.named_inventory.divisions.get(&d.id);
    let category = d.kind.base_speed_m_h() as f64 / 1000.0;
    let mut division_speed = f64::INFINITY;
    for &(unit, _) in &units {
        if unit.affects_speed == Some(false) || (unit.is_support && unit.affects_speed != Some(true) && unit.transport.is_none()) {
            continue;
        }
        let eligible =
            |family: &str| unit.transport.as_ref().map_or_else(|| unit.need.get(family).is_some_and(|&n| n > 0), |a| a == family);
        let mut minimum = f64::INFINITY;
        let mut unknown_speed = false;
        let mut named = [0i64; KINDS];
        if let Some(assignment) = lots {
            for (&id, &count) in &assignment.lots.0 {
                if count <= 0 {
                    continue;
                }
                let Some(design) = crate::equipment_inventory::equipment_design_any(w, id) else { continue };
                let Some(slot) = design.kind.and_then(EquipmentType::stock_slot) else { continue };
                let Some(family) = w.st.equipment.archetype_of(&design.plan.equipment) else { continue };
                if !eligible(family) || !crate::equipment_refit::model_fits(w, t, id, slot) {
                    continue;
                }
                if let Some(slot_named) = named.get_mut(slot) {
                    *slot_named = slot_named.saturating_add(count);
                }
                if let Some(speed) = crate::equipment_bonuses::equipment_model_stat(w, host, d.owner, design, "maximum_speed")
                    .filter(|s| s.is_finite() && *s > 0.0)
                {
                    minimum = minimum.min(speed);
                } else {
                    unknown_speed = true;
                }
            }
        }
        let anonymous = unit
            .need
            .iter()
            .filter(|(family, n)| **n > 0 && eligible(family))
            .filter_map(|(family, _)| equipment_slot(family))
            .any(|k| held.get(k).copied().unwrap_or(0) > named.get(k).copied().unwrap_or(0));
        // The fallback is already the category's complete base speed, so
        // remove the native unit modifier before applying it exactly once.
        let native_base = (1.0 + unit.maximum_speed as f64).max(0.01);
        if anonymous || unknown_speed || !minimum.is_finite() {
            minimum = minimum.min(category / native_base);
        }
        let um = unit.match_modifiers(&mods);
        let (share, flat) = w.st.unit_data.battalion_bonus(unit, &units, &mods);
        let speed =
            minimum * ((native_base + um.maximum_speed as f64) * (1.0 + share.maximum_speed as f64) + flat.maximum_speed as f64).max(0.0);
        division_speed = division_speed.min(speed);
    }
    division_speed.is_finite().then_some(aoww_types::cast::f64_to_f32(division_speed / category.max(0.001)))
}
