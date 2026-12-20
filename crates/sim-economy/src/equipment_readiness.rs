//! Equipment-only shortages, separate from the division's personnel strength.
use super::{Bin, Division, DivisionTemplate, EquipmentType, FULL, KINDS, REINFORCE_PER_DAY, World, template_of};
#[cfg(any(test, feature = "test-support"))]
use crate::EconomyHost;
use crate::equipment_inventory::named_equipment_kinds;
use crate::equipment_refit::policy_allowed;
use std::collections::BTreeMap;
use std::collections::HashMap;

pub use aoww_logistics::lots::EquipmentDeficit;

pub fn division_equipment_required(w: &World, d: &Division) -> [i64; aoww_logistics::lots::KINDS] {
    division_equipment_required_of(&w.st, &w.training_state.templates, d)
}

/// [`division_equipment_required`] over the static data and the templates.
pub fn division_equipment_required_of(
    st: &aoww_world::Static,
    templates: &[Vec<DivisionTemplate>],
    d: &Division,
) -> [i64; aoww_logistics::lots::KINDS] {
    let t = template_of(templates, d);
    let full = t.map_or_else(|| d.kind.equipment_costs(), |t| t.equipment_costs_from(&st.unit_data));
    let mut need = full.map(|n| aoww_types::cast::to_i64(n as i128 * d.strength.clamp(0, FULL) as i128 / FULL as i128));
    if let Some(t) = t {
        let armor = t.armor_needs(&st.unit_data, d.strength);
        if !armor.is_empty() {
            need[3] = armor.values().sum();
        }
    }
    need
}

pub fn division_equipment_missing(w: &World, d: &Division) -> [i64; aoww_logistics::lots::KINDS] {
    division_equipment_missing_from(&w.equipment, &w.st, &w.training_state.templates, d)
}

/// [`division_equipment_missing`] over the equipment state, the static data and the templates.
pub fn division_equipment_missing_from(
    equipment: &aoww_world::EquipmentState,
    st: &aoww_world::Static,
    templates: &[Vec<DivisionTemplate>],
    d: &Division,
) -> [i64; aoww_logistics::lots::KINDS] {
    if !equipment.equipment_deficits.contains_key(&d.id) {
        return [0; aoww_logistics::lots::KINDS];
    }
    deficit_missing_of(equipment, d, &division_equipment_required_of(st, templates, d))
}

pub fn division_equipment_held(w: &World, d: &Division) -> [i64; aoww_logistics::lots::KINDS] {
    division_equipment_held_of(&w.equipment, &w.st, &w.training_state.templates, d)
}

/// [`division_equipment_held`] over the equipment state, the static data and the templates.
pub fn division_equipment_held_of(
    equipment: &aoww_world::EquipmentState,
    st: &aoww_world::Static,
    templates: &[Vec<DivisionTemplate>],
    d: &Division,
) -> [i64; aoww_logistics::lots::KINDS] {
    let need = division_equipment_required_of(st, templates, d);
    let missing = deficit_missing_of(equipment, d, &need);
    core::array::from_fn(|k| need.get(k).copied().unwrap_or(0) - missing.get(k).copied().unwrap_or(0))
}

/// Called before physical named lots are reconciled. Personnel casualties
/// shrink shortages as well as holdings; personnel recovery never enlarges them.
pub fn reconcile_equipment_deficits(w: &mut World) {
    let (mut econ, read) = crate::world_view::split(w);
    reconcile_equipment_deficits_in(&mut econ, &read);
}

pub fn reconcile_equipment_deficits_in(econ: &mut crate::world_view::EconomyMut<'_>, read: &crate::world_view::EconomyRead<'_>) {
    if econ.equipment.equipment_deficits.is_empty() {
        return;
    }
    let updates: BTreeMap<_, _> = read
        .equipment_live_divisions()
        .filter(|d| econ.equipment.equipment_deficits.contains_key(&d.id))
        .map(|d| (d.id, (d.strength, division_equipment_missing_from(econ.equipment, read.st, read.templates, d))))
        .collect();
    econ.equipment.equipment_deficits.retain(|id, e| {
        let Some(&(strength, missing)) = updates.get(id) else {
            return false;
        };
        e.strength = strength;
        e.missing = missing;
        strength > 0 && missing.iter().any(|&n| n > 0)
    });
}

/// Equipment can reinforce full-personnel divisions. Preserve template
/// priority and unique-ID tie breaking; named/captured policies still apply.
#[cfg(any(test, feature = "test-support"))]
pub fn reinforce_equipment_deficits(w: &mut World, host: &dyn EconomyHost) {
    reconcile_equipment_deficits(w);
    if w.equipment.equipment_deficits.is_empty() {
        return;
    }
    let delivery = crate::logistics_runtime::equipment_delivery_ratios(w, host);
    reinforce_equipment_deficits_with(w, host, &delivery);
}

/// Physical owners include divisions travelling off-map with volunteers.
/// Travel is not destruction and does not discard their issued equipment.
pub fn equipment_live_divisions(w: &World) -> impl Iterator<Item = &Division> {
    crate::world_view::read(w).equipment_live_divisions()
}

pub fn settle_volunteer_return_equipment(w: &mut World, d: &Division, ratio: f64) {
    let (mut econ, read) = crate::world_view::split(w);
    settle_volunteer_return_equipment_in(&mut econ, &read, d, ratio);
}

pub fn settle_volunteer_return_equipment_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    d: &Division,
    ratio: f64,
) {
    assert!(ratio.is_finite() && (0.0..=1.0).contains(&ratio), "invalid volunteer return ratio");
    let required = division_equipment_required_of(read.st, read.templates, d);
    let held = division_equipment_held_of(econ.equipment, read.st, read.templates, d);
    let kinds = crate::equipment_inventory::named_equipment_kinds_of(econ.equipment);
    let missing = core::array::from_fn(|k| {
        required.get(k).copied().unwrap_or(0) - aoww_types::cast::f64_to_i64((held.get(k).copied().unwrap_or(0) as f64 * ratio).floor())
    });
    if let Some(issued) = econ.equipment.named_inventory.divisions.get_mut(&d.id) {
        let before = issued.lots.clone();
        for count in issued.lots.0.values_mut() {
            *count = aoww_types::cast::f64_to_i64((*count as f64 * ratio).floor());
        }
        issued.lots.0.retain(|_, n| *n > 0);
        issued.strength = d.strength;
        issued.lots.retain_origin_counts(&before);
        issued.lots.retain_anonymous_counts(
            &before,
            &kinds,
            &held,
            &held.map(|n| aoww_types::cast::f64_to_i64((n as f64 * ratio).floor())),
        );
    }
    econ.equipment.named_inventory.divisions.retain(|_, a| !a.lots.is_empty());
    if missing.iter().any(|&n| n > 0) {
        econ.equipment.equipment_deficits.insert(d.id, EquipmentDeficit { division: d.id, strength: d.strength, missing });
    } else {
        econ.equipment.equipment_deficits.remove(&d.id);
    }
}

/// `division_equipment_missing` given the division's `division_equipment_required`.
pub fn division_equipment_missing_of(
    w: &World,
    d: &Division,
    need: &[i64; aoww_logistics::lots::KINDS],
) -> [i64; aoww_logistics::lots::KINDS] {
    deficit_missing_of(&w.equipment, d, need)
}

/// [`division_equipment_missing_of`] over the equipment state.
pub fn deficit_missing_of(
    equipment: &aoww_world::EquipmentState,
    d: &Division,
    need: &[i64; aoww_logistics::lots::KINDS],
) -> [i64; aoww_logistics::lots::KINDS] {
    let Some(e) = equipment.equipment_deficits.get(&d.id) else {
        return [0; aoww_logistics::lots::KINDS];
    };
    core::array::from_fn(|k| {
        let m = e.missing.get(k).copied().unwrap_or(0);
        let n = need.get(k).copied().unwrap_or(0);
        aoww_types::cast::to_i64((m as i128 * d.strength.clamp(0, e.strength) as i128 / e.strength.max(1) as i128).clamp(0, n as i128))
    })
}

/// Consume existing equipment only. No men, strength, XP or national stock
/// are charged. With no model specified, anonymous pieces are lost first.
#[cfg(any(test, feature = "test-support"))]
pub fn lose_division_equipment(w: &mut World, id: u32, kind: usize, count: i64, model: Option<u32>) -> Result<i64, String> {
    if kind >= KINDS || count < 0 {
        return Err("invalid equipment loss".into());
    }
    crate::equipment_readiness::reconcile_equipment_deficits(w);
    crate::equipment_inventory::reconcile_named_divisions(w);
    lose_division_equipment_reconciled(w, id, kind, count, model)
}

/// `lose_division_equipment` for callers that have already reconciled the
/// shortages and named lots (a batch of losses reconciles once).
pub fn lose_division_equipment_reconciled(w: &mut World, id: u32, kind: usize, count: i64, model: Option<u32>) -> Result<i64, String> {
    let (mut econ, read) = crate::world_view::split(w);
    lose_division_equipment_reconciled_in(&mut econ, &read, id, kind, count, model)
}

pub fn lose_division_equipment_reconciled_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    id: u32,
    kind: usize,
    count: i64,
    model: Option<u32>,
) -> Result<i64, String> {
    if kind >= KINDS || count < 0 {
        return Err("invalid equipment loss".into());
    }
    let d = *read.divisions.iter().find(|d| d.id == id).ok_or("division not found")?;
    if let Some(model) = model {
        let k = crate::equipment_inventory::equipment_design_any_of(econ.equipment, model)
            .and_then(|m| m.kind)
            .and_then(EquipmentType::stock_slot);
        if k != Some(kind) {
            return Err("equipment loss model does not match category".into());
        }
    }
    let held = division_equipment_held_of(econ.equipment, read.st, read.templates, &d).get(kind).copied().unwrap_or(0);
    let mut lost = count.min(held);
    if let Some(model) = model {
        lost = lost.min(econ.equipment.named_inventory.divisions.get(&id).map_or(0, |a| a.lots.count(model)));
    }
    if lost == 0 {
        return Ok(0);
    }
    let kinds = if model.is_none() && econ.equipment.named_inventory.divisions.contains_key(&id) {
        crate::equipment_inventory::named_equipment_kinds_of(econ.equipment)
    } else {
        Default::default()
    };
    if let Some(a) = econ.equipment.named_inventory.divisions.get_mut(&id) {
        let before = a.lots.clone();
        if let Some(model) = model {
            let entry = a.lots.0.get_mut(&model).ok_or("division missing model lot")?;
            *entry -= lost;
        } else {
            let named: i64 = a.lots.0.iter().filter(|(id, _)| kinds.get(id) == Some(&kind)).map(|(_, n)| *n).sum();
            let mut left = (lost - (held - named).max(0)).max(0);
            a.lots.take_anonymous_properties(kind, lost.min((held - named).max(0)), (held - named).max(0));
            for (&model, n) in &mut a.lots.0 {
                if kinds.get(&model) != Some(&kind) {
                    continue;
                }
                let take = left.min(*n);
                *n -= take;
                left -= take;
            }
        }
        a.lots.0.retain(|_, n| *n > 0);
        a.lots.retain_origin_counts(&before);
    }
    econ.equipment.named_inventory.divisions.retain(|_, a| !a.lots.is_empty());
    let e = econ.equipment.equipment_deficits.entry(id).or_insert(EquipmentDeficit {
        division: id,
        strength: d.strength,
        missing: [0; aoww_logistics::lots::KINDS],
    });
    if let Some(m) = e.missing.get_mut(kind) {
        *m += lost;
    }
    Ok(lost)
}

/// Variant of [`Self::reinforce_equipment_deficits`] reusing precomputed delivery ratios.
pub fn reinforce_equipment_deficits_with(w: &mut World, host: &dyn crate::EconomyEquipmentHost, delivery: &HashMap<u32, u16>) {
    crate::equipment_readiness::reconcile_equipment_deficits(w);
    if w.equipment.equipment_deficits.is_empty() || delivery.is_empty() {
        return;
    }
    let mut order: Vec<_> = w
        .divisions
        .iter()
        .filter(|d| {
            w.equipment.equipment_deficits.contains_key(&d.id)
                && !aoww_world::shared_reads::division_at_sea(&w.logistics.transit.sailings, d.id)
                && !aoww_world::shared_reads::division_in_airborne_transit(&w.air.airborne_runtime.flights, d.id)
        })
        .copied()
        .collect();
    order.sort_by_key(|d| {
        (std::cmp::Reverse(template_of(&w.training_state.templates, d).map_or(DivisionTemplate::PRIORITY_NORMAL, |t| t.priority)), d.id)
    });
    let kinds = named_equipment_kinds(w);
    let models = aoww_world::shared_reads::armor_models(&w.st, &w.equipment.equipment_designs);
    for d in order {
        let ratio = delivery.get(&d.id).copied().unwrap_or(0) as i64;
        if d.strength <= 0 || d.supply_lack >= 1000 || ratio == 0 {
            continue;
        }
        let Some(t) = template_of(&w.training_state.templates, &d).cloned() else {
            continue;
        };
        let missing = crate::equipment_readiness::division_equipment_missing(w, &d);
        let full = t.equipment_costs_from(&w.st.unit_data);
        let c = d.owner.index();
        for k in 0..aoww_logistics::lots::KINDS {
            let want = missing
                .get(k)
                .copied()
                .unwrap_or(0)
                .min((full.get(k).copied().unwrap_or(0) * REINFORCE_PER_DAY as i64 * ratio / (FULL as i64 * 1000)).max(1));
            if want == 0 {
                continue;
            }
            let (taken, lots) = if k == 3 {
                let mut needs = t.armor_needs(&w.st.unit_data, d.strength);
                let held = w.equipment.named_inventory.divisions.get(&d.id).map(|a| &a.lots);
                let mut left = want;
                for (family, n) in &mut needs {
                    let family_held = held.map_or(0, |lots| {
                        lots.0.iter().filter(|(id, _)| models.get(id).is_some_and(|a| a == family)).map(|(_, n)| *n).sum()
                    });
                    *n = (*n - family_held).max(0).min(left);
                    left -= *n;
                }
                let allowed = policy_allowed(w, d.owner, d.template_id, k);
                let p = crate::equipment_refit::preferred_equipment(w, d.owner, d.template_id, k);
                let order = p.map(crate::equipment_refit::EquipmentPolicy::order).unwrap_or_default();
                let strict = p.is_some_and(|p| p.strict);
                let valid_models = models
                    .iter()
                    .filter(|(id, _)| allowed.contains(id) && (!strict || order.contains(id)))
                    .map(|(&id, a)| (id, a.clone()))
                    .collect();
                let (Some(stock_c), Some(cap_c), Some(named_stock_c), Some(named_cap_c)) = (
                    w.equipment.stockpiles.get_mut(c),
                    w.equipment.captured.get_mut(c),
                    w.equipment.named_inventory.stock.get_mut(c),
                    w.equipment.named_inventory.captured.get_mut(c),
                ) else {
                    continue;
                };
                host.draw_families_in_order(stock_c, cap_c, named_stock_c, named_cap_c, &valid_models, &needs, t.foreign_equipment, &order)
            } else {
                let allowed = policy_allowed(w, d.owner, d.template_id, k);
                let p = crate::equipment_refit::preferred_equipment(w, d.owner, d.template_id, k).cloned();
                let order = p.as_ref().map(crate::equipment_refit::EquipmentPolicy::order).unwrap_or_default();
                let (Some(stock_c), Some(cap_c), Some(named_stock_c), Some(named_cap_c)) = (
                    w.equipment.stockpiles.get_mut(c),
                    w.equipment.captured.get_mut(c),
                    w.equipment.named_inventory.stock.get_mut(c),
                    w.equipment.named_inventory.captured.get_mut(c),
                ) else {
                    continue;
                };
                crate::equipment_refit::draw_eligible(
                    stock_c,
                    cap_c,
                    named_stock_c,
                    named_cap_c,
                    &kinds,
                    k,
                    want,
                    t.foreign_equipment,
                    &order,
                    p.as_ref().is_some_and(|p| p.strict),
                    &allowed,
                )
            };
            if let Some(def) = w.equipment.equipment_deficits.get_mut(&d.id)
                && let Some(m) = def.missing.get_mut(k)
            {
                *m -= taken;
            }
            crate::equipment_inventory::assign_named_equipment(w, d.id, d.strength, lots);
        }
    }
    w.equipment.equipment_deficits.retain(|_, e| e.missing.iter().any(|&n| n > 0));
}

pub fn state_equipment_deficits(w: &mut World, b: &mut Bin) {
    let mut entries: Vec<_> = w.equipment.equipment_deficits.values().cloned().collect();
    b.vec(&mut entries);
    if !b.writing() {
        let n = entries.len();
        w.equipment.equipment_deficits = entries.into_iter().map(|e| (e.division, e)).collect();
        if n != w.equipment.equipment_deficits.len() {
            b.fail("duplicate equipment shortage");
        }
    }
    if w.equipment.equipment_deficits.iter().any(|(&id, e)| {
        e.division != id || !(1..=FULL).contains(&e.strength) || !e.missing.iter().any(|&n| n > 0) || e.missing.iter().any(|&n| n < 0)
    }) {
        b.fail("invalid equipment shortage values");
    }
    // Cargo divisions are decoded later. Full template/entity checks
    // remain mandatory in the complete-world validator.
    if b.writing() && !equipment_deficits_valid(w) {
        b.fail("invalid equipment shortages");
    }
}

pub fn equipment_deficits_valid(w: &World) -> bool {
    let kinds = named_equipment_kinds(w);
    w.equipment.equipment_deficits.iter().all(|(&id, e)| {
        let Some(d) = equipment_live_divisions(w).find(|d| d.id == id) else {
            return false;
        };
        if e.division != id || !(1..=FULL).contains(&e.strength) || !e.missing.iter().any(|&n| n > 0) {
            return false;
        }
        let mut baseline = *d;
        baseline.strength = e.strength;
        let need = crate::equipment_readiness::division_equipment_required(w, &baseline);
        if !e.missing.iter().zip(need).all(|(&n, cap)| n >= 0 && n <= cap) {
            return false;
        }
        let held = crate::equipment_readiness::division_equipment_held(w, d);
        let mut named = [0i128; KINDS];
        if let Some(a) = w.equipment.named_inventory.divisions.get(&id) {
            for (&model, &n) in &a.lots.0 {
                let Some(&k) = kinds.get(&model) else {
                    return false;
                };
                if let Some(slot) = named.get_mut(k) {
                    *slot += n as i128 * d.strength.clamp(0, a.strength.max(0)) as i128 / a.strength.max(1) as i128;
                }
            }
        }
        named.iter().zip(held).all(|(&n, cap)| n >= 0 && n <= cap as i128)
    })
}
