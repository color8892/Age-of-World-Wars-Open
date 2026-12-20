//! Equipment lost to training attrition while an army exercises in the field (B3c).

use crate::LandHost;
use crate::division_template::equipment_slot;
use crate::support_companies::support_of;
use aoww_economy::equipment_designs::EquipmentDesign;
use aoww_economy::mio::MioEquipmentBonus;
use aoww_logistics::equipment_types::EquipmentType;
use aoww_logistics::lots::{AssignedEquipment, BatchModel};
use aoww_types::CountryId;
use aoww_types::rng::{self, Stream};
use aoww_world::state::division_template::DivisionTemplate;
use aoww_world::types::Division;
use aoww_world::{KINDS, World, template_of};
use std::collections::{BTreeMap, HashSet};

pub type PlannedLoss = (u32, usize, Option<u32>, i64);
type BatchPlannedLoss = (u32, usize, Option<u32>, i32, i64);

pub fn expected_attrition_loss(hours: f64, chance: f64, attrition: f64, pieces: f64, reliability: f64) -> f64 {
    hours * chance * attrition * pieces * (1.0 - reliability.clamp(0.0, 1.0))
}

fn dither(day: u32, division: u32, kind: usize, model: Option<u32>) -> f64 {
    rng::unit(Stream::ExerciseAttrition, &[u64::from(day), u64::from(division), kind as u64, model.map_or(0, |m| u64::from(m) + 1)])
}

pub fn anonymous_reliability_for(
    w: &World,
    host: &dyn LandHost,
    owner: Option<u16>,
    t: &DivisionTemplate,
    enabled: &HashSet<&str>,
) -> [f64; KINDS] {
    anonymous_batch_reliability_for(w, host, owner, t, enabled, None)
}

fn anonymous_batch_reliability_for(
    world: &World,
    host: &dyn LandHost,
    owner: Option<u16>,
    t: &DivisionTemplate,
    enabled: &HashSet<&str>,
    batch: Option<(usize, i32)>,
) -> [f64; KINDS] {
    let mut sum = [0.0f64; KINDS];
    let mut weight = [0.0f64; KINDS];
    for (name, n) in t.sub_units().into_iter().filter(|&(_, n)| n > 0) {
        let Some(u) = world.st.unit_data.get(name) else { continue };
        for (equipment, &amount) in &u.need {
            let Some(k) = equipment_slot(equipment) else { continue };
            let w = n as f64 * amount as f64;
            let r = world.st.equipment.best_enabled_reliability(equipment, enabled) as f64;
            let reward = owner.map_or(0.0, |owner| {
                host.equipment_reward_reliability(world, CountryId(owner), world.st.equipment.best_enabled_model(equipment, enabled))
            });
            let delta = batch.filter(|(slot, _)| *slot == k).map_or(0.0, |(_, delta)| delta as f64 / 1_000_000.0);
            if let (Some(sum_slot), Some(weight_slot)) = (sum.get_mut(k), weight.get_mut(k)) {
                *sum_slot += w * (r * (1.0 + reward).max(0.0) + delta).clamp(0.0, 1.0);
                *weight_slot += w;
            }
        }
    }
    let mut out = [0.0f64; KINDS];
    for ((out_slot, &s), &w) in out.iter_mut().zip(&sum).zip(&weight) {
        if w > 0.0 {
            *out_slot = s / w;
        }
    }
    out
}

pub fn division_reliability_for(
    world: &World,
    host: &dyn LandHost,
    owner: Option<u16>,
    t: &DivisionTemplate,
    enabled: &HashSet<&str>,
    upkeep: f32,
    mio: &[MioEquipmentBonus; KINDS],
) -> f32 {
    let (mut sum, mut weight) = (0.0f64, 0.0f64);
    for (name, n) in t.sub_units().into_iter().filter(|&(_, n)| n > 0) {
        let Some(u) = world.st.unit_data.get(name) else { continue };
        for (equipment, &amount) in &u.need {
            let w = n as f64 * amount as f64;
            let _ = mio;
            let reward = owner.map_or(0.0, |owner| {
                host.equipment_reward_reliability(world, CountryId(owner), world.st.equipment.best_enabled_model(equipment, enabled))
            });
            sum += w * (world.st.equipment.best_enabled_reliability(equipment, enabled) as f64 * (1.0 + reward).max(0.0)).clamp(0.0, 1.0);
            weight += w;
        }
    }
    if weight <= 0.0 {
        return 1.0;
    }
    (aoww_types::cast::f64_to_f32(sum / weight) + upkeep).clamp(0.0, 1.0)
}

pub fn division_physical_reliability(w: &World, host: &dyn LandHost, d: &Division, upkeep: f32) -> f32 {
    if template_of(&w.training_state.templates, d).is_none() {
        return 1.0;
    }
    let enabled = host.enabled_equipment(w, d.owner.index());
    let kinds = host.named_equipment_kinds(w);
    division_physical_reliability_with(w, host, d, upkeep, &enabled, &kinds)
}

pub fn division_physical_reliability_with(
    w: &World,
    host: &dyn LandHost,
    d: &Division,
    upkeep: f32,
    enabled: &HashSet<&str>,
    kinds: &BTreeMap<u32, usize>,
) -> f32 {
    let Some(t) = template_of(&w.training_state.templates, d) else {
        return 1.0;
    };
    let held = host.division_equipment_held(w, d);
    let anonymous = anonymous_reliability_for(w, host, Some(d.owner.raw()), t, enabled);
    division_physical_reliability_from(w, host, d, upkeep, enabled, kinds, (&held, &anonymous), |model| host.equipment_design_any(w, model))
}

pub fn division_physical_reliability_from<'w>(
    w: &'w World,
    host: &dyn LandHost,
    d: &Division,
    upkeep: f32,
    enabled: &HashSet<&str>,
    kinds: &BTreeMap<u32, usize>,
    (held, anonymous): (&[i64; KINDS], &[f64; KINDS]),
    design_of: impl Fn(u32) -> Option<&'w EquipmentDesign>,
) -> f32 {
    let Some(t) = template_of(&w.training_state.templates, d) else {
        return 1.0;
    };
    let mut named = [0i64; KINDS];
    let (mut sum, mut weight) = (0.0, 0i64);
    let lots = w.equipment.named_inventory.divisions.get(&d.id).map(|a| &a.lots);
    if let Some(lots) = lots {
        for (&model, &count) in &lots.0 {
            let (Some(&slot), Some(design)) = (kinds.get(&model), design_of(model)) else {
                continue;
            };
            let (Some(&held_slot), Some(named_slot)) = (held.get(slot), named.get_mut(slot)) else {
                continue;
            };
            let n = count.min((held_slot - *named_slot).max(0));
            *named_slot += n;
            for (delta, pieces) in lots.reliability_batches(BatchModel::Named(model), n) {
                sum += host.equipment_batch_reliability(w, d.owner, design, delta).clamp(0.0, 1.0) * pieces as f64;
                weight += pieces;
            }
        }
    }
    for (slot, ((&held_slot, &named_slot), &anon_slot)) in held.iter().zip(&named).zip(anonymous).enumerate() {
        let n = (held_slot - named_slot).max(0);
        let batches =
            lots.map(|l| l.reliability_batches(BatchModel::Anonymous(aoww_types::cast::to_u8(slot)), n)).unwrap_or_else(|| vec![(0, n)]);
        for (delta, pieces) in batches {
            let r = if delta == 0 {
                anon_slot
            } else {
                anonymous_batch_reliability_for(w, host, Some(d.owner.raw()), t, enabled, Some((slot, delta)))
                    .get(slot)
                    .copied()
                    .unwrap_or(0.0)
            };
            sum += r * pieces as f64;
            weight += pieces;
        }
    }
    if weight <= 0 { 1.0 } else { (aoww_types::cast::f64_to_f32(sum) / weight as f32 + upkeep).clamp(0.0, 1.0) }
}

pub fn plan_exercise_attrition(w: &World, host: &dyn LandHost, eligible: &[u32]) -> Vec<PlannedLoss> {
    let mut rows = BTreeMap::<(u32, usize, Option<u32>), i64>::new();
    for (id, kind, model, _, count) in plan_batch_exercise_attrition(w, host, eligible) {
        *rows.entry((id, kind, model)).or_default() += count;
    }
    rows.into_iter().map(|((id, kind, model), count)| (id, kind, model, count)).collect()
}

fn plan_batch_exercise_attrition(w: &World, host: &dyn LandHost, eligible: &[u32]) -> Vec<BatchPlannedLoss> {
    let d = &w.st.defines;
    let (chance, attrition) = (d.attrition_equipment_loss_chance as f64, d.training_attrition as f64);
    let mut out = Vec::new();
    if chance <= 0.0 || attrition <= 0.0 {
        return out;
    }
    let kinds = host.named_equipment_kinds(w);
    let mut enabled: BTreeMap<u16, HashSet<&str>> = BTreeMap::new();
    for &id in eligible {
        let Some(div) = w.divisions.iter().find(|x| x.id == id) else { continue };
        let Some(t) = template_of(&w.training_state.templates, div) else { continue };
        let held = host.division_equipment_held(w, div);
        let enabled = enabled.entry(div.owner.raw()).or_insert_with(|| host.enabled_equipment(w, div.owner.index()));
        let upkeep = support_of(w, div).reliability as f64;
        let anonymous = anonymous_reliability_for(w, host, Some(div.owner.raw()), t, enabled);
        let mut named_held = [0i64; KINDS];
        if let Some(a) = w.equipment.named_inventory.divisions.get(&id) {
            for (&model, &count) in &a.lots.0 {
                let (Some(&k), Some(design)) = (kinds.get(&model), host.equipment_design_any(w, model)) else {
                    continue;
                };
                let n = count * div.strength.clamp(0, a.strength.max(0)) as i64 / a.strength.max(1) as i64;
                if let Some(slot) = named_held.get_mut(k) {
                    *slot += n;
                }
                for (delta, pieces) in a.lots.reliability_batches(BatchModel::Named(model), n) {
                    let reliability = host.equipment_batch_reliability(w, div.owner, design, delta) + upkeep;
                    let expected = expected_attrition_loss(24.0, chance, attrition, pieces as f64, reliability);
                    let lost = aoww_types::cast::f64_to_i64((expected + dither(w.day ^ delta.cast_unsigned(), id, k, Some(model))).floor());
                    if lost > 0 {
                        out.push((id, k, Some(model), delta, lost.min(pieces)));
                    }
                }
            }
        }
        for (k, ((&held_k, &named_k), &anon_k)) in held.iter().zip(&named_held).zip(&anonymous).enumerate() {
            let n = (held_k - named_k).max(0);
            let batches = w
                .equipment
                .named_inventory
                .divisions
                .get(&id)
                .map(|a| a.lots.reliability_batches(BatchModel::Anonymous(aoww_types::cast::to_u8(k)), n))
                .unwrap_or_else(|| vec![(0, n)]);
            for (delta, pieces) in batches {
                let raw = if delta == 0 {
                    anon_k
                } else {
                    anonymous_batch_reliability_for(w, host, Some(div.owner.raw()), t, enabled, Some((k, delta)))
                        .get(k)
                        .copied()
                        .unwrap_or(0.0)
                };
                let reliability = if raw > 0.0 { raw + upkeep } else { 0.0 };
                let expected = expected_attrition_loss(24.0, chance, attrition, pieces as f64, reliability);
                let lost = aoww_types::cast::f64_to_i64((expected + dither(w.day ^ delta.cast_unsigned(), id, k, None)).floor());
                if lost > 0 {
                    out.push((id, k, None, delta, lost.min(pieces)));
                }
            }
        }
    }
    out
}

pub fn apply_exercise_attrition(w: &mut World, host: &dyn LandHost, mut eligible: Vec<u32>) {
    eligible.sort_unstable();
    eligible.dedup();
    if eligible.is_empty() {
        return;
    }
    host.reconcile_equipment_deficits(w);
    host.reconcile_named_divisions(w);
    for (id, kind, model, delta, count) in plan_batch_exercise_attrition(w, host, &eligible) {
        let Some(d) = w.divisions.iter().find(|d| d.id == id) else {
            continue;
        };
        let strength = d.strength;
        let held = host.division_equipment_held(w, d).get(kind).copied().unwrap_or(0);
        let before = w.equipment.named_inventory.divisions.get(&id).map(|a| a.lots.clone());
        let total = if let Some(model) = model {
            before.as_ref().map_or(0, |lots| lots.count(model))
        } else {
            held - before.as_ref().map_or(0, |lots| {
                lots.0
                    .iter()
                    .filter(|(id, _)| {
                        host.equipment_design_any(w, **id).and_then(|d| d.kind).and_then(EquipmentType::stock_slot) == Some(kind)
                    })
                    .map(|(_, n)| *n)
                    .sum()
            })
        };
        if let Ok(lost) = host.lose_division_equipment_reconciled(w, id, kind, count, model)
            && let Some(mut lots) = before
        {
            lots.discard_reliability_batch(
                model.map_or(BatchModel::Anonymous(aoww_types::cast::to_u8(kind)), BatchModel::Named),
                delta,
                lost,
                total,
            );
            if lots.is_empty() {
                w.equipment.take_division_equipment(id);
            } else {
                w.equipment.assign_division_equipment(id, AssignedEquipment { division: id, strength, lots });
            }
        }
    }
}
