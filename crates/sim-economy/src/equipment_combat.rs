//! Derive division battle numbers from equipment already issued, not designs in stock.
use super::{
    Division, DivisionKind, DivisionTemplate, EquipmentType, FULL, HashMap, KINDS, TemplateCombat, TemplateCombatPlan, World,
    equipment_designs, equipment_inventory, equipment_slot, template_combat_with_mods, template_combat_with_plan,
};
use crate::EconomyHost;
use crate::equipment_bonuses::anonymous_equipment_combat;
use crate::equipment_bonuses::equipment_batch_reliability;
use crate::equipment_bonuses::equipment_model_combat;
use crate::equipment_inventory::equipment_design_index;
use crate::equipment_inventory::named_equipment_kinds;
use crate::equipment_movement::division_issued_speed_factor;
use crate::equipment_readiness::division_equipment_missing_of;
use aoww_types::CountryId;
use std::cell::{OnceCell, RefCell};

/// Per-call memo for `named_division_combat`: the world is immutable during one call, so design
/// lookups and per-(owner, design) model values are identical for every division that reuses them.
struct NamedCombatMemo<'a> {
    designs: OnceCell<HashMap<u32, &'a equipment_designs::EquipmentDesign>>,
    combat: RefCell<HashMap<(u16, u32), aoww_data::equipment::Stats>>,
    speed: RefCell<HashMap<(u16, u32), Option<f64>>>,
    fits: RefCell<HashMap<(u16, u8, u32, usize), bool>>,
    reliability: RefCell<HashMap<(u16, u32), f64>>,
}

impl<'a> NamedCombatMemo<'a> {
    fn new() -> Self {
        Self {
            designs: OnceCell::new(),
            combat: RefCell::new(HashMap::new()),
            speed: RefCell::new(HashMap::new()),
            fits: RefCell::new(HashMap::new()),
            reliability: RefCell::new(HashMap::new()),
        }
    }
    /// Same result as `World::equipment_design_any` (first design with this id).
    fn design(&self, w: &'a World, id: u32) -> Option<&'a equipment_designs::EquipmentDesign> {
        self.designs.get_or_init(|| equipment_design_index(w)).get(&id).copied()
    }
    fn model_combat(
        &self,
        w: &World,
        host: &dyn EconomyHost,
        owner: CountryId,
        id: u32,
        design: &equipment_designs::EquipmentDesign,
    ) -> aoww_data::equipment::Stats {
        *self.combat.borrow_mut().entry((owner.raw(), id)).or_insert_with(|| equipment_model_combat(w, host, owner, design))
    }
    fn model_speed(
        &self,
        w: &World,
        host: &dyn EconomyHost,
        owner: CountryId,
        id: u32,
        design: &equipment_designs::EquipmentDesign,
    ) -> Option<f64> {
        *self
            .speed
            .borrow_mut()
            .entry((owner.raw(), id))
            .or_insert_with(|| crate::equipment_bonuses::equipment_model_stat(w, host, owner, design, "maximum_speed"))
    }
    fn batch_reliability(
        &self,
        w: &World,
        host: &dyn EconomyHost,
        owner: CountryId,
        id: u32,
        design: &equipment_designs::EquipmentDesign,
    ) -> f64 {
        *self.reliability.borrow_mut().entry((owner.raw(), id)).or_insert_with(|| equipment_batch_reliability(w, host, owner, design, 0))
    }
    fn model_fits(&self, w: &World, t: &DivisionTemplate, owner: CountryId, template: u8, id: u32, kind: usize) -> bool {
        *self
            .fits
            .borrow_mut()
            .entry((owner.raw(), template, id, kind))
            .or_insert_with(|| crate::equipment_refit::model_fits(w, t, id, kind))
    }
}

/// Freeze only named divisions' overrides before the 24 parallel hourly steps.
pub fn named_division_combat(w: &World, host: &dyn EconomyHost) -> HashMap<u32, TemplateCombat> {
    if w.equipment.named_inventory.divisions.is_empty() && w.equipment.equipment_deficits.is_empty() {
        return HashMap::new();
    }
    let rows: Vec<_> = w.divisions.iter().collect();
    named_division_combat_rows(w, host, &rows)
}

/// Each override depends on its own division and the shared equipment and
/// country inputs. The hourly cache can request just the rows that changed.
pub fn named_division_combat_rows(w: &World, host: &dyn EconomyHost, divisions: &[&Division]) -> HashMap<u32, TemplateCombat> {
    if w.st.equipment.is_empty() {
        return divisions
            .iter()
            .copied()
            .filter(|d| w.equipment.named_inventory.divisions.contains_key(&d.id) || w.equipment.equipment_deficits.contains_key(&d.id))
            .filter_map(|d| {
                let tc = w.countries.template_combat.get(d.owner.index())?.get(d.template_id as usize).copied().flatten()?;
                Some((d.id, tc))
            })
            .collect();
    }
    let workers = aoww_types::parallel::EQUIPMENT_COMBAT_DIVISIONS_PER_WORKER.workers(rayon::current_num_threads().min(8), divisions.len());
    if workers < 2 {
        return combat_rows(w, host, divisions);
    }
    // Keep one country's templates together. Each worker owns its memo and
    // visits that country's divisions in input order. Only keyed lookups
    // consume the result, never iteration order or scheduling order.
    use rayon::prelude::*;
    let mut groups = vec![Vec::new(); workers];
    for &d in divisions {
        if let Some(group) = groups.get_mut(d.owner.index() % workers) {
            group.push(d);
        }
    }
    let parts: Vec<_> = groups.par_iter().map(|group| combat_rows(w, host, group)).collect();
    let mut out = HashMap::with_capacity(parts.iter().map(HashMap::len).sum());
    for part in parts {
        out.extend(part);
    }
    out
}

fn combat_rows(w: &World, host: &dyn EconomyHost, divisions: &[&Division]) -> HashMap<u32, TemplateCombat> {
    struct TemplateCombatCache<'a> {
        needs: [i64; KINDS],
        armor_needs: std::collections::BTreeMap<String, i64>,
        full_actual_need: [i64; KINDS],
        mixed_armor: bool,
        anon_reliability: [f64; KINDS],
        anon_speed_factor: [Option<Option<f32>>; 5],
        /// This template's battalions, modifiers and terrain under the owner's sub-unit modifiers.
        plan: TemplateCombatPlan<'a>,
    }
    struct CountryCombatCache<'a> {
        enabled: std::collections::HashSet<&'a str>,
        sub_unit_mods: HashMap<String, crate::units_data::SubUnitModifier>,
        anon_combat: RefCell<HashMap<String, aoww_data::equipment::Stats>>,
        templates: Vec<Option<TemplateCombatCache<'a>>>,
    }
    let base = DivisionTemplate::standard_infantry().stats(&w.st.unit_data, |a| w.st.equipment.best(a, 1936)).unwrap_or_default();
    let mut kinds: Option<std::collections::BTreeMap<u32, usize>> = None;
    let mut countries: Vec<Option<CountryCombatCache<'_>>> = (0..w.st.n_countries).map(|_| None).collect();
    let mut anon_div_cache: HashMap<(u16, u8, u8, [i64; KINDS], [i64; KINDS]), Option<TemplateCombat>> = HashMap::new();
    let memo = NamedCombatMemo::new();
    let mut out = HashMap::new();
    for &d in divisions {
        let issued_opt = w.equipment.named_inventory.divisions.get(&d.id);
        let has_deficit = w.equipment.equipment_deficits.contains_key(&d.id);
        if issued_opt.is_none() && !has_deficit {
            continue;
        }
        let empty = equipment_inventory::AssignedEquipment { strength: d.strength, ..Default::default() };
        let issued = issued_opt.unwrap_or(&empty);
        if issued.strength <= 0 || (!has_deficit && issued.lots.is_empty()) {
            if let Some(tc) =
                w.countries.template_combat.get(d.owner.index()).and_then(|v| v.get(d.template_id as usize)).copied().flatten()
            {
                out.insert(d.id, tc);
            }
            continue;
        }
        let Some(t) = w.training_state.templates.get(d.owner.index()).and_then(|v| v.get(d.template_id as usize)) else {
            continue;
        };
        let Some(country_slot) = countries.get_mut(d.owner.index()) else {
            continue;
        };
        let tpl_len = w.training_state.templates.get(d.owner.index()).map_or(0, Vec::len);
        let country_cache = country_slot.get_or_insert_with(|| CountryCombatCache {
            enabled: crate::licenses::enabled_equipment(w, d.owner.index()),
            sub_unit_mods: host.country_sub_unit_modifiers(w, d.owner.raw()),
            anon_combat: RefCell::new(HashMap::new()),
            templates: (0..tpl_len).map(|_| None).collect(),
        });
        let enabled = &country_cache.enabled;
        let sub_unit_mods = &country_cache.sub_unit_mods;
        let anon_combat = &country_cache.anon_combat;
        let Some(tpl_slot) = country_cache.templates.get_mut(d.template_id as usize) else {
            continue;
        };
        let tpl_cache = tpl_slot.get_or_insert_with(|| {
            let needs = t.equipment_costs_from(&w.st.unit_data);
            let armor_needs = t.armor_needs(&w.st.unit_data, FULL);
            let mut full_actual_need = needs;
            if !armor_needs.is_empty() {
                full_actual_need[3] = armor_needs.values().sum();
            }
            TemplateCombatCache {
                needs,
                armor_needs,
                full_actual_need,
                mixed_armor: t.mixed_armor(),
                anon_reliability: host.anonymous_reliability_for(w, Some(d.owner.raw()), t, enabled),
                anon_speed_factor: [None; 5],
                plan: TemplateCombatPlan::new(t, &w.st.unit_data, sub_unit_mods),
            }
        });
        let actual_need = if d.strength == FULL {
            tpl_cache.full_actual_need
        } else {
            let mut need = tpl_cache.needs.map(|n| aoww_types::cast::to_i64(n as i128 * d.strength.clamp(0, FULL) as i128 / FULL as i128));
            if !tpl_cache.armor_needs.is_empty() {
                need[3] = tpl_cache
                    .armor_needs
                    .values()
                    .map(|&n| aoww_types::cast::to_i64(n as i128 * d.strength.max(0) as i128 / FULL as i128))
                    .sum();
            }
            need
        };
        let missing = if has_deficit { division_equipment_missing_of(w, d, &actual_need) } else { [0; KINDS] };
        let shortage = missing.iter().any(|&n| n > 0);
        if !shortage && issued.lots.is_empty() {
            if let Some(tc) =
                w.countries.template_combat.get(d.owner.index()).and_then(|v| v.get(d.template_id as usize)).copied().flatten()
            {
                out.insert(d.id, tc);
            }
            continue;
        }
        let kind_idx = match d.kind {
            DivisionKind::Infantry => 0,
            DivisionKind::Cavalry => 1,
            DivisionKind::Armor => 2,
            DivisionKind::Motorized => 3,
            DivisionKind::RailwayGun => 4,
        };
        if issued.lots.is_empty()
            && let Some(&cached) =
                anon_div_cache.get(&(d.owner.raw(), d.template_id, aoww_types::cast::to_u8(kind_idx), actual_need, missing))
        {
            if let Some(tc) = cached {
                out.insert(d.id, tc);
            }
            continue;
        }
        let needs = tpl_cache.needs;
        let mixed_armor = tpl_cache.mixed_armor;
        let strength = issued.strength.max(d.strength).max(1) as f64 / FULL as f64;
        let mut weights = [0.0f64; KINDS];
        let mut models = [aoww_data::equipment::Stats::default(); KINDS];
        let readiness: [f32; KINDS] = core::array::from_fn(|k| {
            let need = actual_need.get(k).copied().unwrap_or(0);
            if need > 0 { (need - missing.get(k).copied().unwrap_or(0)) as f32 / need as f32 } else { 1.0 }
        });
        let mut armor: std::collections::BTreeMap<String, (f64, aoww_data::equipment::Stats)> = Default::default();
        for (&id, &count) in &issued.lots.0 {
            let Some(design) = memo.design(w, id) else {
                continue;
            };
            let Some(k) = design.kind.and_then(EquipmentType::stock_slot) else {
                continue;
            };
            if !memo.model_fits(w, t, d.owner, d.template_id, id, k) {
                continue;
            }
            if needs.get(k).copied().unwrap_or(0) <= 0 || count <= 0 {
                continue;
            }
            if k == 3 && mixed_armor {
                let Some(family) = w.st.equipment.archetype_of(&design.plan.equipment) else { continue };
                let Some(&need) = tpl_cache.armor_needs.get(family).filter(|&&n| n > 0) else { continue };
                let weight = count as f64 / (need as f64 * strength);
                let entry = armor.entry(family.to_owned()).or_default();
                entry.0 += weight;
                add_weighted(&mut entry.1, memo.model_combat(w, host, d.owner, id, design), aoww_types::cast::f64_to_f32(weight));
                continue;
            }
            let need_k = needs.get(k).copied().unwrap_or(0);
            let weight = count as f64 / (need_k as f64 * strength);
            if let Some(w_slot) = weights.get_mut(k) {
                *w_slot += weight;
            }
            let source = memo.model_combat(w, host, d.owner, id, design);
            if let Some(m_slot) = models.get_mut(k) {
                add_weighted(m_slot, source, aoww_types::cast::f64_to_f32(weight));
            }
        }
        let equipment = |archetype: &str| {
            let cached = anon_combat.borrow().get(archetype).copied();
            let mut value = match cached {
                Some(value) => value,
                None => {
                    let value = anonymous_equipment_combat(w, host, d.owner, archetype, enabled, None);
                    anon_combat.borrow_mut().insert(archetype.to_owned(), value);
                    value
                }
            };
            if mixed_armor && equipment_slot(archetype) == Some(3) {
                if shortage && missing[3] > 0 {
                    let mut actual = aoww_data::equipment::Stats::default();
                    if let Some(&(weight, model)) = armor.get(archetype).filter(|(weight, _)| *weight > 0.0) {
                        add_weighted(
                            &mut actual,
                            model,
                            aoww_types::cast::f64_to_f32(weight.min(1.0)) / aoww_types::cast::f64_to_f32(weight),
                        );
                    }
                    return actual;
                }
                if let Some(&(weight, model)) = armor.get(archetype).filter(|(weight, _)| *weight > 0.0) {
                    let share = aoww_types::cast::f64_to_f32(weight.min(1.0));
                    let mut mixed = aoww_data::equipment::Stats::default();
                    add_weighted(&mut mixed, value, 1.0 - share);
                    add_weighted(&mut mixed, model, share / aoww_types::cast::f64_to_f32(weight));
                    value = mixed;
                }
            } else if let Some(k) = equipment_slot(archetype) {
                let w_k = weights.get(k).copied().unwrap_or(0.0);
                let r_k = readiness.get(k).copied().unwrap_or(0.0);
                let share = aoww_types::cast::f64_to_f32(w_k.min(r_k as f64));
                let mut mixed = aoww_data::equipment::Stats::default();
                add_weighted(&mut mixed, value, r_k - share);
                if w_k > 0.0
                    && let Some(&m_k) = models.get(k)
                {
                    add_weighted(&mut mixed, m_k, share / aoww_types::cast::f64_to_f32(w_k));
                }
                value = mixed;
            }
            value
        };
        let result = template_combat_with_plan(t, &base, &w.st.unit_data, &tpl_cache.plan, equipment).map(|mut combat| {
            let held: [i64; KINDS] =
                core::array::from_fn(|k| actual_need.get(k).copied().unwrap_or(0) - missing.get(k).copied().unwrap_or(0));
            let speed = if issued.lots.0.is_empty() {
                tpl_cache.anon_speed_factor.get_mut(kind_idx).and_then(|slot| {
                    *slot.get_or_insert_with(|| issued_speed_factor_with_mods(w, host, d, t, &tpl_cache.plan, &held, None, Some(&memo)))
                })
            } else {
                issued_speed_factor_with_mods(w, host, d, t, &tpl_cache.plan, &held, issued_opt, Some(&memo))
            };
            if let Some(speed) = speed {
                combat.speed_factor = speed;
            }
            if issued.lots.2.is_empty() {
                let mut named = [0i64; KINDS];
                let (mut sum, mut weight) = (0.0, 0i64);
                if !issued.lots.0.is_empty() {
                    let kinds = kinds.get_or_insert_with(|| named_equipment_kinds(w));
                    for (&model, &count) in &issued.lots.0 {
                        let (Some(&slot), Some(design)) = (kinds.get(&model), memo.design(w, model)) else {
                            continue;
                        };
                        let (Some(&held_s), Some(named_s)) = (held.get(slot), named.get_mut(slot)) else {
                            continue;
                        };
                        let n = count.min((held_s - *named_s).max(0));
                        *named_s += n;
                        if n > 0 {
                            sum += memo.batch_reliability(w, host, d.owner, model, design).clamp(0.0, 1.0) * n as f64;
                            weight += n;
                        }
                    }
                }
                for ((&h, &nam), &rel) in held.iter().zip(named.iter()).zip(tpl_cache.anon_reliability.iter()) {
                    let n = (h - nam).max(0);
                    sum += rel * n as f64;
                    weight += n;
                }
                combat.reliability = if weight <= 0 {
                    1.0
                } else {
                    (aoww_types::cast::f64_to_f32(sum) / weight as f32 + combat.support.reliability).clamp(0.0, 1.0)
                };
            } else {
                let kinds = kinds.get_or_insert_with(|| named_equipment_kinds(w));
                // `held` is `division_equipment_held(w, d)`; the template cache holds this owner's
                // `anonymous_reliability_for(t)` and the memo resolves designs as `equipment_design_any`.
                combat.reliability = host.division_physical_reliability_from(
                    w,
                    d,
                    combat.support.reliability,
                    enabled,
                    kinds,
                    (&held, &tpl_cache.anon_reliability),
                    &|id| memo.design(w, id),
                );
            }
            combat
        });
        if issued.lots.is_empty() {
            anon_div_cache.insert((d.owner.raw(), d.template_id, aoww_types::cast::to_u8(kind_idx), actual_need, missing), result);
        }
        if let Some(tc) = result {
            out.insert(d.id, tc);
        }
    }
    out
}

/// Fresh derived stats; no cache is saved and queries reflect current allocations.
pub fn division_combat(w: &World, host: &dyn EconomyHost, d: &Division) -> Option<TemplateCombat> {
    let fallback = || w.countries.template_combat.get(d.owner.index())?.get(d.template_id as usize).copied().flatten();
    let empty = equipment_inventory::AssignedEquipment { strength: d.strength, ..Default::default() };
    let issued = w.equipment.named_inventory.divisions.get(&d.id).unwrap_or(&empty);
    if issued.strength <= 0 || w.st.equipment.is_empty() {
        return fallback();
    }
    let has_deficit = w.equipment.equipment_deficits.contains_key(&d.id);
    if !has_deficit && issued.lots.is_empty() {
        return fallback();
    }
    let t = w.training_state.templates.get(d.owner.index())?.get(d.template_id as usize)?;
    let needs = t.equipment_costs_from(&w.st.unit_data);
    let armor_needs = t.armor_needs(&w.st.unit_data, FULL);
    let mut actual_need = needs.map(|n| aoww_types::cast::to_i64(n as i128 * d.strength.clamp(0, FULL) as i128 / FULL as i128));
    if !armor_needs.is_empty() {
        actual_need[3] =
            armor_needs.values().map(|&n| aoww_types::cast::to_i64(n as i128 * d.strength.max(0) as i128 / FULL as i128)).sum();
    }
    let missing = if has_deficit { division_equipment_missing_of(w, d, &actual_need) } else { [0; KINDS] };
    let shortage = missing.iter().any(|&n| n > 0);
    if !shortage && issued.lots.is_empty() {
        return fallback();
    }
    // During the hourly battle losses are proportional to strength. Keep
    // composition stable until inventory reconciliation, without applying
    // the division's strength penalty a second time to its equipment stats.
    let strength = issued.strength.max(d.strength).max(1) as f64 / FULL as f64;
    let mut weights = [0.0f64; KINDS];
    let mut models = [aoww_data::equipment::Stats::default(); KINDS];
    let readiness: [f32; KINDS] = core::array::from_fn(|k| {
        let need = actual_need.get(k).copied().unwrap_or(0);
        if need > 0 { (need - missing.get(k).copied().unwrap_or(0)) as f32 / need as f32 } else { 1.0 }
    });
    let mut armor: std::collections::BTreeMap<String, (f64, aoww_data::equipment::Stats)> = Default::default();
    // Lots are in stable design-ID order: float sums cannot depend on scheduling.
    for (&id, &count) in &issued.lots.0 {
        let Some(design) = crate::equipment_inventory::equipment_design_any(w, id) else {
            continue;
        };
        let Some(k) = design.kind.and_then(EquipmentType::stock_slot) else {
            continue;
        };
        if !crate::equipment_refit::model_fits(w, t, id, k) {
            continue;
        }
        if needs.get(k).copied().unwrap_or(0) <= 0 || count <= 0 {
            continue;
        }
        if k == 3 && t.mixed_armor() {
            let Some(family) = w.st.equipment.archetype_of(&design.plan.equipment) else { continue };
            let Some(&need) = armor_needs.get(family).filter(|&&n| n > 0) else { continue };
            let weight = count as f64 / (need as f64 * strength);
            let entry = armor.entry(family.to_owned()).or_default();
            entry.0 += weight;
            add_weighted(&mut entry.1, equipment_model_combat(w, host, d.owner, design), aoww_types::cast::f64_to_f32(weight));
            continue;
        }
        let need_k = needs.get(k).copied().unwrap_or(0);
        let weight = count as f64 / (need_k as f64 * strength);
        if let Some(w_slot) = weights.get_mut(k) {
            *w_slot += weight;
        }
        let source = equipment_model_combat(w, host, d.owner, design);
        if let Some(m_slot) = models.get_mut(k) {
            add_weighted(m_slot, source, aoww_types::cast::f64_to_f32(weight));
        }
    }
    let enabled = crate::licenses::enabled_equipment(w, d.owner.index());
    let equipment = |archetype: &str| {
        let mut value = anonymous_equipment_combat(w, host, d.owner, archetype, &enabled, None);
        if t.mixed_armor() && equipment_slot(archetype) == Some(3) {
            if shortage && missing[3] > 0 {
                // Mixed armour is entirely named: missing family pieces
                // cannot be silently replaced by representative equipment.
                let mut actual = aoww_data::equipment::Stats::default();
                if let Some(&(weight, model)) = armor.get(archetype).filter(|(weight, _)| *weight > 0.0) {
                    add_weighted(&mut actual, model, aoww_types::cast::f64_to_f32(weight.min(1.0)) / aoww_types::cast::f64_to_f32(weight));
                }
                return actual;
            }
            if let Some(&(weight, model)) = armor.get(archetype).filter(|(weight, _)| *weight > 0.0) {
                let share = aoww_types::cast::f64_to_f32(weight.min(1.0));
                let mut mixed = aoww_data::equipment::Stats::default();
                add_weighted(&mut mixed, value, 1.0 - share);
                add_weighted(&mut mixed, model, share / aoww_types::cast::f64_to_f32(weight));
                value = mixed;
            }
        } else if let Some(k) = equipment_slot(archetype) {
            let w_k = weights.get(k).copied().unwrap_or(0.0);
            let r_k = readiness.get(k).copied().unwrap_or(0.0);
            let share = aoww_types::cast::f64_to_f32(w_k.min(r_k as f64));
            let mut mixed = aoww_data::equipment::Stats::default();
            add_weighted(&mut mixed, value, r_k - share);
            // A template edit can leave more issued pieces than now needed.
            // Normalize those pieces instead of multiplying combat strength.
            if w_k > 0.0
                && let Some(&m_k) = models.get(k)
            {
                add_weighted(&mut mixed, m_k, share / aoww_types::cast::f64_to_f32(w_k));
            }
            value = mixed;
        }
        value
    };
    let base = DivisionTemplate::standard_infantry().stats(&w.st.unit_data, |a| w.st.equipment.best(a, 1936)).unwrap_or_default();
    let mut combat = template_combat_with_mods(t, &base, &w.st.unit_data, equipment, &host.country_sub_unit_modifiers(w, d.owner.raw()))?;
    if let Some(speed) = division_issued_speed_factor(w, host, d) {
        combat.speed_factor = speed;
    }
    combat.reliability = host.division_physical_reliability(w, d, combat.support.reliability);
    Some(combat)
}

fn issued_speed_factor_with_mods<'a>(
    w: &'a World,
    host: &dyn EconomyHost,
    d: &Division,
    t: &DivisionTemplate,
    plan: &TemplateCombatPlan<'_>,
    held: &[i64; KINDS],
    lots: Option<&equipment_inventory::AssignedEquipment>,
    memo: Option<&NamedCombatMemo<'a>>,
) -> Option<f32> {
    let category = d.kind.base_speed_m_h() as f64 / 1000.0;
    let mut division_speed = f64::INFINITY;
    // `plan` resolved the template's battalions, their modifiers and `battalion_mult` bonuses once.
    for r in plan.resolved() {
        let unit = r.unit;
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
                let Some(design) = memo.map_or_else(|| crate::equipment_inventory::equipment_design_any(w, id), |m| m.design(w, id)) else {
                    continue;
                };
                let Some(slot) = design.kind.and_then(EquipmentType::stock_slot) else { continue };
                let Some(family) = w.st.equipment.archetype_of(&design.plan.equipment) else { continue };
                if !eligible(family)
                    || !memo.map_or_else(
                        || crate::equipment_refit::model_fits(w, t, id, slot),
                        |m| m.model_fits(w, t, d.owner, d.template_id, id, slot),
                    )
                {
                    continue;
                }
                if let Some(slot_mut) = named.get_mut(slot) {
                    *slot_mut = slot_mut.saturating_add(count);
                }
                let model_speed = match memo {
                    Some(m) => m.model_speed(w, host, d.owner, id, design),
                    None => crate::equipment_bonuses::equipment_model_stat(w, host, d.owner, design, "maximum_speed"),
                };
                if let Some(speed) = model_speed.filter(|s| s.is_finite() && *s > 0.0) {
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
        let native_base = (1.0 + unit.maximum_speed as f64).max(0.01);
        if anonymous || unknown_speed || !minimum.is_finite() {
            minimum = minimum.min(category / native_base);
        }
        let (um, share, flat) = (r.modifier, r.share, r.flat);
        let speed =
            minimum * ((native_base + um.maximum_speed as f64) * (1.0 + share.maximum_speed as f64) + flat.maximum_speed as f64).max(0.0);
        division_speed = division_speed.min(speed);
    }
    division_speed.is_finite().then_some(aoww_types::cast::f64_to_f32(division_speed / category.max(0.001)))
}

fn add_weighted(to: &mut aoww_data::equipment::Stats, from: aoww_data::equipment::Stats, weight: f32) {
    to.soft_attack += from.soft_attack * weight;
    to.air_attack += from.air_attack * weight;
    to.hard_attack += from.hard_attack * weight;
    to.defense += from.defense * weight;
    to.breakthrough += from.breakthrough * weight;
    to.ap_attack += from.ap_attack * weight;
    to.armor += from.armor * weight;
    to.hardness += from.hardness * weight;
}
