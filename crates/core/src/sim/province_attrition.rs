//! Explicit province `attrition` modifiers destroy equipment, never manpower.
//! Hourly movement records each division's actual land exposure; the daily
//! settlement shares the existing reliability and independent shortage model.

use super::{KINDS, World, exercise_attrition, template_of};
use crate::sim::equipment_inventory::named_equipment_kinds;
use crate::sim::equipment_readiness::lose_division_equipment_reconciled;
use crate::sim::exercise_attrition::anonymous_reliability_for;
use crate::sim::licenses::enabled_equipment;
use crate::sim::support_companies::support_of;
use std::collections::{BTreeMap, HashSet};

/// One loss draw has a distinct domain from training, even on the same day.
fn draw(day: u32, division: u32, kind: usize, model: Option<u32>) -> f64 {
    let model = model.map_or(0, |m| u64::from(m) + 1);
    aoww_types::rng::unit(aoww_types::rng::Stream::ProvinceAttrition, &[u64::from(day), u64::from(division), kind as u64, model])
}

/// Loss plan from accumulated hourly attrition levels. Ordered input makes
/// floating additions independent of the worker count. Invalid exposure
/// and divisions at sea are ignored rather than charged as land attrition.
pub(super) fn plan_province_attrition(w: &World, exposure: &[(u32, f64)]) -> Vec<exercise_attrition::PlannedLoss> {
    let chance = w.st.defines.attrition_equipment_loss_chance as f64;
    if !chance.is_finite() || chance <= 0.0 {
        return Vec::new();
    }
    let kinds = named_equipment_kinds(w);
    let mut enabled: BTreeMap<u16, HashSet<&str>> = BTreeMap::new();
    let mut out = Vec::new();
    for &(id, hours) in exposure {
        if !hours.is_finite() || hours <= 0.0 {
            continue;
        }
        let Some(div) = w.divisions.iter().find(|d| d.id == id && d.strength > 0) else { continue };
        if crate::sim::naval_invasion::division_at_sea(w, id) {
            continue;
        }
        let Some(t) = template_of(&w.training_state.templates, div) else { continue };
        let held = crate::sim::equipment_readiness::division_equipment_held(w, div);
        let enabled = enabled.entry(div.owner.raw()).or_insert_with(|| enabled_equipment(w, div.owner.index()));
        let upkeep = support_of(w, div).reliability as f64;
        let anonymous = anonymous_reliability_for(w, Some(div.owner.raw()), t, enabled).map(|r| if r > 0.0 { r + upkeep } else { r });
        let mut named_held = [0i64; KINDS];
        if let Some(assigned) = w.equipment.named_inventory.divisions.get(&id) {
            for (&model, &count) in &assigned.lots.0 {
                let (Some(&kind), Some(design)) = (kinds.get(&model), crate::sim::equipment_inventory::equipment_design_any(w, model))
                else {
                    continue;
                };
                let count = count * div.strength.clamp(0, assigned.strength.max(0)) as i64 / assigned.strength.max(1) as i64;
                if let Some(slot) = named_held.get_mut(kind) {
                    *slot += count;
                }
                let reliability =
                    crate::sim::equipment_bonuses::equipment_model_stat(w, div.owner, design, "reliability").unwrap_or(0.0) + upkeep;
                let expected = exercise_attrition::expected_attrition_loss(hours, chance, 1.0, count as f64, reliability);
                let loss =
                    aoww_types::cast::f64_to_i64((expected + draw(w.day, id, kind, Some(model))).floor().clamp(0.0, count.max(0) as f64));
                if loss > 0 {
                    out.push((id, kind, Some(model), loss));
                }
            }
        }
        for kind in 0..KINDS {
            let count = (held.get(kind).copied().unwrap_or(0) - named_held.get(kind).copied().unwrap_or(0)).max(0);
            let expected =
                exercise_attrition::expected_attrition_loss(hours, chance, 1.0, count as f64, anonymous.get(kind).copied().unwrap_or(0.0));
            let loss = aoww_types::cast::f64_to_i64((expected + draw(w.day, id, kind, None)).floor().clamp(0.0, count as f64));
            if loss > 0 {
                out.push((id, kind, None, loss));
            }
        }
    }
    out
}

/// Settle once after the 24 hourly phases. No national stock, men,
/// experience, division strength or captured pool is charged. Equipment
/// shortages survive saves through the existing v76 state.
pub(super) fn apply_province_attrition(w: &mut World, mut exposure: Vec<(u32, f64)>) {
    exposure.retain(|&(_, h)| h.is_finite() && h > 0.0);
    exposure.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut combined: Vec<(u32, f64)> = Vec::new();
    for (id, h) in exposure {
        if let Some(last) = combined.last_mut().filter(|last| last.0 == id) {
            last.1 += h;
        } else {
            combined.push((id, h));
        }
    }
    if combined.is_empty() {
        return;
    }
    crate::sim::equipment_readiness::reconcile_equipment_deficits(w);
    crate::sim::equipment_inventory::reconcile_named_divisions(w);
    for (id, kind, model, count) in plan_province_attrition(w, &combined) {
        let _ = lose_division_equipment_reconciled(w, id, kind, count, model);
    }
}
