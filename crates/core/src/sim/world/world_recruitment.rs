//! Division recruitment, reinforcement and captured equipment.
use super::{
    BTreeMap, CountryId, Division, DivisionKind, FULL, HashMap, IntoParallelRefIterator, KINDS, MANPOWER_PER_DIVISION, NONE,
    ParallelIterator, ParallelSliceMut, Static, World, armor_allocation, equipment_inventory, equipment_refit, equipment_slot, template_of,
};
use crate::sim::air_navy::reinforce_wings_and_fleets;
use crate::sim::airborne_flight::division_in_airborne_transit;
use crate::sim::armor_allocation::armor_models;
use crate::sim::armor_allocation::mixed_armor_ready;
use crate::sim::bombing_budget::reconcile_bombing_damage;
use crate::sim::border_war::reconcile_border_hour_units;
use crate::sim::direct_state_modifiers::direct_state_capture_share;
use crate::sim::equipment_inventory::named_equipment_kinds;
use crate::sim::equipment_readiness::reinforce_equipment_deficits_with;
use crate::sim::equipment_refit::policy_allowed;

use crate::sim::equipment_refit::upgrade_equipment;
use crate::sim::exile::deployment_capital;
use crate::sim::exile::exile_deployment_training_cap;
use crate::sim::logistics_runtime::equipment_delivery_ratios;
use crate::sim::support_companies::support_of;
use aoww_sim_personnel::recruitment::{best_deploy_provinces, daily_reinforcement, reinforcement_candidates, reinforcement_cost};

/// A new division at full strength and half organisation (as deployed
/// in the game), taking the next id.
pub(super) fn new_division(w: &mut World, owner: CountryId, loc: u32, kind: DivisionKind, template_id: u8) -> Division {
    let cap = crate::sim::exile::exile_host(w, owner.raw()).map(|_| exile_deployment_training_cap(w, owner));
    aoww_sim_personnel::deployment::new_division(w, owner, loc, kind, template_id, cap)
}

/// Variant of [`reinforce_divisions`] reusing precomputed delivery ratios.
pub(super) fn reinforce_divisions_with(w: &mut World, st: &Static, delivery: &HashMap<u32, u16>) {
    if delivery.is_empty() {
        return;
    }
    let by_owner = reinforcement_candidates(w, st, delivery);
    let active_owners: Vec<(usize, &[usize])> =
        by_owner.iter().enumerate().filter(|(_, list)| !list.is_empty()).map(|(owner, list)| (owner, list.as_slice())).collect();
    if active_owners.is_empty() {
        return;
    }
    /// One country's reinforcement: what it has left, and each division's gain.
    struct Reinforced {
        owner: usize,
        manpower: i64,
        stock: [i64; crate::sim::KINDS],
        captured: [i64; crate::sim::KINDS],
        named: equipment_inventory::EquipmentLots,
        foreign: equipment_inventory::EquipmentLots,
        gains: Vec<(usize, i32, equipment_inventory::EquipmentLots)>,
    }
    struct TemplateCache {
        eligible: [std::collections::BTreeSet<u32>; KINDS],
        armor_models: Option<BTreeMap<u32, String>>,
    }
    let world: &World = w;
    let named_kinds = named_equipment_kinds(w);
    let armor_models = armor_models(w);
    let reinforce_owner = |&(owner, list): &(usize, &[usize])| -> Option<Reinforced> {
        let mut manpower = world.pools.manpower.get(owner).copied()?;
        let mut stock = world.equipment.stockpiles.get(owner).copied()?;
        let mut captured = world.equipment.captured.get(owner).copied()?;
        let mut named = world.equipment.named_inventory.stock.get(owner)?.clone();
        let mut foreign = world.equipment.named_inventory.captured.get(owner)?.clone();
        let mut gains = Vec::new();
        // The named models each of the country's templates may draw, worked out only for the
        // templates of divisions that need men or equipment today (most need neither).
        let tmpl_len = world.training_state.templates.get(owner).map_or(0, Vec::len);
        let mut template_cache: Vec<Option<TemplateCache>> = std::iter::repeat_with(|| None).take(tmpl_len).collect();
        let no_models: [std::collections::BTreeSet<u32>; KINDS] = Default::default();
        let empty_armor: BTreeMap<u32, String> = BTreeMap::new();
        let list = aoww_sim_personnel::reinforcement::reinforcement_order(world, list);
        for &i in &list {
            let Some(&d) = world.divisions.get(i) else { continue };
            let missing = FULL - d.strength;
            if missing <= 0 || d.supply_lack >= 1000 {
                continue;
            }
            let ratio = delivery.get(&d.id).copied().unwrap_or(0) as i32;
            let add = daily_reinforcement(missing, ratio);
            if add <= 0 {
                continue;
            }
            let (eq_costs, mp_full, foreign_ok) = match template_of(&world.training_state.templates, &d) {
                Some(t) => (t.equipment_costs_from(&st.unit_data), t.manpower_cost_from(&st.unit_data), t.foreign_equipment),
                None => (d.kind.equipment_costs(), MANPOWER_PER_DIVISION, false),
            };
            let marginal = |cost, gain| reinforcement_cost(d.strength, cost, gain);
            let armor = template_of(&world.training_state.templates, &d).filter(|t| !t.armor_needs(&st.unit_data, FULL).is_empty());
            let (eligible, div_armor_models) = match template_cache.get_mut(d.template_id as usize) {
                Some(slot) => {
                    let entry = slot.get_or_insert_with(|| TemplateCache {
                        eligible: core::array::from_fn(|k| {
                            if named_kinds.is_empty() {
                                Default::default()
                            } else {
                                policy_allowed(world, CountryId(aoww_types::cast::to_u16(owner)), d.template_id, k)
                            }
                        }),
                        armor_models: None,
                    });
                    let armor_map = if armor.is_some() {
                        entry.armor_models.get_or_insert_with(|| {
                            let armor_policy = crate::sim::equipment_refit::preferred_equipment(
                                world,
                                CountryId(aoww_types::cast::to_u16(owner)),
                                d.template_id,
                                3,
                            );
                            armor_models
                                .iter()
                                .filter(|(id, _)| {
                                    entry.eligible[3].contains(id) && armor_policy.is_none_or(|p| !p.strict || p.order().contains(id))
                                })
                                .map(|(&id, family)| (id, family.clone()))
                                .collect()
                        })
                    } else {
                        &empty_armor
                    };
                    (&entry.eligible, armor_map)
                }
                None => (&no_models, &empty_armor),
            };
            let armor_deficit = |gain: i32| {
                armor.map(|t| {
                    let mut needs = t.armor_needs(&st.unit_data, d.strength + gain);
                    let previous = t.armor_needs(&st.unit_data, d.strength);
                    for (family, n) in &mut needs {
                        *n = (*n - previous.get(family).copied().unwrap_or(0)).max(0);
                    }
                    needs
                })
            };
            let available: [i64; KINDS] = core::array::from_fn(|k| {
                equipment_refit::available(
                    &stock,
                    &captured,
                    &named,
                    &foreign,
                    &named_kinds,
                    k,
                    foreign_ok,
                    eligible.get(k).unwrap_or(&no_models[0]),
                    crate::sim::equipment_refit::preferred_equipment(world, CountryId(aoww_types::cast::to_u16(owner)), d.template_id, k),
                )
            });
            let actual_add = aoww_sim_personnel::reinforcement::funded_gain(add, |mid| {
                marginal(mp_full, mid) <= manpower
                    && (0..KINDS).all(|k| {
                        if k == 3 && armor.is_some() {
                            armor_deficit(mid).is_some_and(|need| {
                                armor_allocation::family_ratio(&named, &foreign, div_armor_models, &need, foreign_ok) >= 1.0
                            })
                        } else {
                            marginal(eq_costs.get(k).copied().unwrap_or(0), mid) <= available.get(k).copied().unwrap_or(0)
                        }
                    })
            });
            if actual_add > 0 {
                let actual_mp = marginal(mp_full, actual_add);
                manpower = (manpower - actual_mp).max(0);
                let mut lots = equipment_inventory::EquipmentLots::default();
                for t in 0..crate::sim::KINDS {
                    let actual_eq = marginal(eq_costs.get(t).copied().unwrap_or(0), actual_add);
                    let (_, drawn) = if t == 3
                        && let Some(need) = armor.is_some().then(|| armor_deficit(actual_add)).flatten()
                    {
                        armor_allocation::draw_families_in_order(
                            &mut stock,
                            &mut captured,
                            &mut named,
                            &mut foreign,
                            div_armor_models,
                            &need,
                            foreign_ok,
                            &crate::sim::equipment_refit::preferred_equipment(
                                world,
                                CountryId(aoww_types::cast::to_u16(owner)),
                                d.template_id,
                                t,
                            )
                            .map(|p| p.order())
                            .unwrap_or_default(),
                        )
                    } else {
                        equipment_refit::draw_eligible(
                            &mut stock,
                            &mut captured,
                            &mut named,
                            &mut foreign,
                            &named_kinds,
                            t,
                            actual_eq,
                            foreign_ok,
                            &crate::sim::equipment_refit::preferred_equipment(
                                world,
                                CountryId(aoww_types::cast::to_u16(owner)),
                                d.template_id,
                                t,
                            )
                            .map(|p| p.order())
                            .unwrap_or_default(),
                            crate::sim::equipment_refit::preferred_equipment(
                                world,
                                CountryId(aoww_types::cast::to_u16(owner)),
                                d.template_id,
                                t,
                            )
                            .is_some_and(|p| p.strict),
                            eligible.get(t).unwrap_or(&no_models[0]),
                        )
                    };
                    lots.merge(drawn);
                }
                gains.push((i, actual_add, lots));
            }
        }
        Some(Reinforced { owner, manpower, stock, captured, named, foreign, gains })
    };
    let results: Vec<Reinforced> = if rayon::current_num_threads() > 1 && aoww_types::parallel::RECRUIT_OWNERS.open(active_owners.len()) {
        active_owners.par_iter().filter_map(reinforce_owner).collect()
    } else {
        active_owners.iter().filter_map(reinforce_owner).collect()
    };
    for r in results {
        if let Some(slot) = w.pools.manpower.get_mut(r.owner) {
            *slot = r.manpower;
        }
        if let Some(slot) = w.equipment.stockpiles.get_mut(r.owner) {
            *slot = r.stock;
        }
        if let Some(slot) = w.equipment.captured.get_mut(r.owner) {
            *slot = r.captured;
        }
        if let Some(slot) = w.equipment.named_inventory.stock.get_mut(r.owner) {
            *slot = r.named;
        }
        if let Some(slot) = w.equipment.named_inventory.captured.get_mut(r.owner) {
            *slot = r.foreign;
        }
        for (i, add, lots) in r.gains {
            let Some(div) = w.divisions.get(i) else { continue };
            let mp_full =
                template_of(&w.training_state.templates, div).map_or(MANPOWER_PER_DIVISION, |t| t.manpower_cost_from(&st.unit_data));
            let before = mp_full as i128 * div.strength as i128 / FULL as i128;
            let after = mp_full as i128 * (div.strength + add) as i128 / FULL as i128;
            let (div_id, new_strength) = {
                let Some(div) = w.divisions.get_mut(i) else { continue };
                equipment_refit::dilute_reinforcement_experience(
                    div,
                    aoww_types::cast::to_i64(before),
                    aoww_types::cast::to_i64(after - before),
                );
                div.strength += add;
                (div.id, div.strength)
            };
            crate::sim::equipment_inventory::assign_named_equipment(w, div_id, new_strength, lots);
        }
    }
}

pub(crate) fn num_equipment_in_armies_k(w: &World, c: u16, archetype: &str) -> f64 {
    let mut total = 0.0;
    for div in w.divisions.iter().filter(|d| d.owner == c) {
        if let Some(tmpl) = template_of(&w.training_state.templates, div) {
            let eq_per_div = if !w.st.unit_data.sub_units.is_empty() {
                equipment_slot(archetype).and_then(|slot| tmpl.equipment_costs_from(&w.st.unit_data).get(slot).copied()).unwrap_or(0) as f64
            } else {
                match archetype {
                    "infantry_equipment" => {
                        (tmpl.infantry_battalions as f64 * 100.0)
                            + (tmpl.cavalry_battalions as f64 * 100.0)
                            + (tmpl.motorized_battalions as f64 * 100.0)
                            + if tmpl.support_artillery { 10.0 } else { 0.0 }
                            + if tmpl.engineer { 30.0 } else { 0.0 }
                            + if tmpl.recon { 40.0 } else { 0.0 }
                    }
                    "artillery_equipment" => tmpl.artillery_battalions as f64 * 36.0 + if tmpl.support_artillery { 24.0 } else { 0.0 },
                    _ => equipment_slot(archetype)
                        .and_then(|slot| tmpl.equipment_costs_from(&w.st.unit_data).get(slot).copied())
                        .unwrap_or(0) as f64,
                }
            };
            let missing = crate::sim::equipment_readiness::division_equipment_missing(w, div);
            let lost = equipment_slot(archetype).and_then(|slot| missing.get(slot).copied()).unwrap_or(0);
            total += (eq_per_div * (div.strength as f64 / 1000.0) - lost as f64).max(0.0);
        }
    }
    total / 1000.0
}

pub(super) fn cleanup_and_recruit(w: &mut World) {
    reconcile_bombing_damage(w);
    let st = w.st.clone();
    crate::sim::equipment_readiness::reconcile_equipment_deficits(w);
    crate::sim::equipment_inventory::reconcile_named_divisions(w);
    capture_from_fallen(w, &st);
    let delivery = equipment_delivery_ratios(w);
    crate::sim::world_recruitment::reinforce_divisions_with(w, &st, &delivery);
    reinforce_equipment_deficits_with(w, &delivery);
    upgrade_equipment(w);
    reinforce_wings_and_fleets(w);

    let aoww_sim_personnel::recruitment::DailyDeployment { count, mut spare, mut best_deploy } =
        aoww_sim_personnel::recruitment::daily_deployment(w, &st);
    train_queued_divisions_with(w, &st, &mut spare, &mut best_deploy);
    recruit_ai_divisions_with(w, &st, &count, &mut spare, &mut best_deploy);
    // Keep divisions ordered by location. A thread's chunk of divisions then
    // maps to its own run of province slots, so cores stop fighting over the
    // same cache lines in the hourly loop. The key is unique, so the order is
    // deterministic. Divisions move about one province a day, so the input
    // is nearly sorted and the sort is cheap.
    w.divisions.par_sort_unstable_by_key(|d| (d.loc, d.id));
    reconcile_border_hour_units(w);
}

/// Divisions destroyed since the last pass leave the field: the
/// controller of their province takes a share of their equipment (the
/// rest is destroyed). This is where the captured-equipment pool comes from.
pub(super) fn capture_from_fallen(w: &mut World, st: &Static) {
    // A division beaten to 50 strength or less is a wreck (docs/land.md, equipment capture):
    // it leaves the field and its captor takes a share of what it still holds.
    let fallen: Vec<Division> = w.divisions.iter().filter(|d| d.strength <= 50).copied().collect();
    // Maintenance companies of the divisions holding the province add to what the captor takes:
    // `equipment_capture_factor` (per mille), averaged over the captor's divisions there.
    let mut holders: std::collections::BTreeMap<(u32, u16), (i64, i64)> = std::collections::BTreeMap::new();
    if !fallen.is_empty() {
        for d in w.divisions.iter().filter(|d| d.strength > 50) {
            if crate::sim::naval_invasion::division_at_sea(w, d.id) || division_in_airborne_transit(w, d.id) {
                continue;
            }
            let e = holders.entry((d.loc, d.owner.raw())).or_default();
            e.0 += aoww_types::cast::f32_to_i64((support_of(w, d).equipment_capture * 1000.0).round());
            e.1 += 1;
        }
    }
    for d in &fallen {
        if crate::sim::naval_invasion::division_at_sea(w, d.id) || division_in_airborne_transit(w, d.id) {
            continue;
        }
        let Some(captor) =
            w.controller.get(d.loc as usize).copied().filter(|&c| c != NONE && c != d.owner && w.wars.at_war(d.owner.raw(), c.raw()))
        else {
            continue;
        };
        let share = holders.get(&(d.loc, captor.raw())).map_or(0, |&(sum, n)| sum / n.max(1));
        let base = aoww_types::cast::f32_to_i64((st.defines.base_capture_equipment_ratio * 1000.0).round());
        let country = aoww_types::cast::f32_to_i64(
            (w.countries.country_mods.get(captor.index()).map_or(0.0, |m| m.equipment_capture) * 1000.0).round(),
        );
        let share = aoww_types::cast::f64_to_i64(
            (direct_state_capture_share(w, d.loc, captor.raw(), (base + country + share) as f64 / 1000.0) * 1000.0).round(),
        );
        let full = match template_of(&w.training_state.templates, d) {
            Some(t) => t.equipment_costs_from(&st.unit_data),
            None => d.kind.equipment_costs(),
        };
        let held = crate::sim::equipment_readiness::division_equipment_held(w, d);
        let missing_arr = crate::sim::equipment_readiness::division_equipment_missing(w, d);
        for k in 0..crate::sim::KINDS {
            // Multiply before dividing: the share alone truncates to zero.
            let missing = missing_arr.get(k).copied().unwrap_or(0);
            let full_k = full.get(k).copied().unwrap_or(0);
            let taken = (full_k * d.strength.max(0) as i64 * share / (FULL as i64 * 1000) - missing * share / 1000).max(0);
            if let Some(slot) = w.equipment.captured.get_mut(captor.index()).and_then(|c| c.get_mut(k)) {
                *slot += taken.max(0);
            }
            if let Some(a) = w.equipment.named_inventory.divisions.get(&d.id) {
                let kinds = named_equipment_kinds(w);
                let mut left = taken.max(0);
                for (&id, &count) in &a.lots.0 {
                    if kinds.get(&id) != Some(&k) {
                        continue;
                    }
                    let named = aoww_types::cast::to_i64((count as i128 * share as i128) / 1000);
                    let named = named.min(left);
                    left -= named;
                    if named > 0
                        && let Some(cap_lots) = w.equipment.named_inventory.captured.get_mut(captor.index())
                    {
                        *cap_lots.0.entry(id).or_default() += named;
                        let subset = a.lots.clone().take_model_subset(id, named, count);
                        for (key, n) in subset.1 {
                            *cap_lots.1.entry(key).or_default() += n;
                        }
                        for (key, n) in subset.2 {
                            *cap_lots.2.entry(key).or_default() += n;
                        }
                    }
                }
                let named_held = a.lots.0.iter().filter(|(id, _)| kinds.get(id) == Some(&k)).map(|(_, n)| *n).sum::<i64>();
                let anonymous_held = held.get(k).copied().unwrap_or(0).saturating_sub(named_held).max(0);
                let subset = a.lots.clone().take_anonymous_properties(k, left.min(anonymous_held), anonymous_held);
                if let Some(cap_lots) = w.equipment.named_inventory.captured.get_mut(captor.index()) {
                    for (key, n) in subset.2 {
                        *cap_lots.2.entry(key).or_default() += n;
                    }
                }
            }
        }
    }
    w.divisions.retain(|d| d.strength > 50);
    // Hourly combat admits positive-strength participants, but daily
    // cleanup also removes wrecks at 1..=50. Retire their saved battle
    // identities at that same lifecycle boundary, before a save or retry.
    super::land_reserves::reconcile_land_reserves(w);
    crate::sim::equipment_readiness::reconcile_equipment_deficits(w);
    crate::sim::equipment_inventory::reconcile_named_divisions(w);
}

/// Reinforcement: divisions in supply get back men and equipment, paid
/// from the country's stockpile at the price of new divisions. Templates
/// with a higher reinforcement priority draw first; ties go by division
/// id, so the order — and with it the result — is reproducible.
///
/// A country's divisions draw only on its own manpower and stockpiles, so
/// the countries are worked out in parallel, each sorting and reinforcing
/// its own divisions, and the results applied afterwards.
#[cfg(feature = "test-support")]
pub(super) fn reinforce_divisions(w: &mut World, st: &Static) {
    let delivery = equipment_delivery_ratios(w);
    crate::sim::world_recruitment::reinforce_divisions_with(w, st, &delivery);
}

/// The player's training queue: one day of training for each entry, and
/// the deployment of the finished divisions. Manpower and equipment go to
/// the higher-priority templates first (ties in queue order, so the
/// result is reproducible). `spare` is each province's supply to spare,
/// which the deployed divisions use up.
#[cfg(feature = "test-support")]
pub(super) fn train_queued_divisions(w: &mut World, st: &Static, spare: &mut [i32]) {
    if w.training_state.training.iter().all(|q| q.is_empty()) {
        return;
    }
    let mut best_deploy = best_deploy_provinces(w, st, spare);
    train_queued_divisions_with(w, st, spare, &mut best_deploy);
}

fn train_queued_divisions_with(w: &mut World, st: &Static, spare: &mut [i32], best_deploy: &mut [Option<Option<u32>>]) {
    let hooks = aoww_sim_personnel::training::TrainingHooks {
        views: aoww_sim_personnel::world_view::split,
        capital: |world, owner| deployment_capital(world, owner.raw()),
        advance: |world, st, owner, entry| {
            aoww_sim_economy::recruitment::advance_training(world, crate::sim::economy_rules(), st, owner, entry, mixed_armor_ready)
        },
        deploy: |world, owner, loc, kind, entry| {
            let division = new_division(world, owner, loc, kind, entry.template_id);
            aoww_sim_economy::recruitment::deploy(world, division, entry.named_equipment);
        },
    };
    aoww_sim_personnel::training::train_queued_divisions(w, st, spare, best_deploy, &hooks);
}

/// The AI's recruitment: a country raises one division a day when it has
/// the manpower and the equipment for it. `count` is each country's
/// divisions before the day's recruits.
#[allow(dead_code)]
pub(super) fn recruit_ai_divisions(w: &mut World, st: &Static, count: &[u32], spare: &mut [i32]) {
    let mut best_deploy = best_deploy_provinces(w, st, spare);
    recruit_ai_divisions_with(w, st, count, spare, &mut best_deploy);
}

fn recruit_ai_divisions_with(w: &mut World, st: &Static, count: &[u32], spare: &mut [i32], best_deploy: &mut [Option<Option<u32>>]) {
    let role_counts = aoww_sim_personnel::recruitment::division_role_counts(w, st);
    for (c, counts) in role_counts.iter().enumerate() {
        let Some(cap) =
            deployment_capital(w, aoww_types::cast::to_u16(c)).filter(|_| !w.training_state.recruit_manual.get(c).copied().unwrap_or(true))
        else {
            continue;
        };
        let Some((kind, template_id)) =
            aoww_sim_personnel::recruitment::daily_recruitment_choice(w, st, c, count.get(c).copied().unwrap_or(0), counts, |script| {
                crate::script::conditions::trigger(w, script, aoww_types::cast::to_u16(c)) == Some(true)
            })
        else {
            continue;
        };
        let host = crate::sim::economy_rules();
        let Some(order) = aoww_sim_economy::recruitment::quote(w, st, c, kind, template_id) else { continue };
        let owner = CountryId(aoww_types::cast::to_u16(c));
        let veteran = crate::sim::exile::exile_host(w, owner.raw()).is_some();
        let request = aoww_sim_personnel::deployment::Deployment {
            owner,
            template_id: order.template_id,
            manpower: order.manpower,
            veteran,
            capital: cap,
        };
        let Some(loc) = aoww_sim_personnel::deployment::reserve_deployment(w, st, request, spare, best_deploy) else {
            continue;
        };
        let (kind, template_id) = (order.kind, order.template_id);
        let lots = order.draw(w, host, c);
        let div = new_division(w, owner, loc, kind, template_id);
        aoww_sim_economy::recruitment::deploy(w, div, lots);
    }
}
