//! Post-batch commit and settlement phase for `World::hours_batch`.

use crate::script::captured_army_leaders::settle_army_hq_defeat;
use crate::sim::army_abilities::settle_ability_war_support;
use crate::sim::army_hq::army_hq_defeat_receipt;
use crate::sim::combat_intel::settle_land_combat_intel;
use crate::sim::hub_trucks::materialize_hub_trucks_at;
use crate::sim::hub_trucks::settle_captured_hub_trucks;
use crate::sim::intel_sources::settle_land_retreat_intel;
use crate::sim::land_anti_air::settle_land_aa_losses;
use crate::sim::peace_equipment::settle_land_equipment_credit;
use crate::sim::truck_wear::settle_truck_natural_wear_before_capture_at;
use std::cell::RefCell;

use aoww_types::cast::to_u32;

use super::prep::BatchPrep;
use crate::sim::air_training::award_cas_allocations;
use crate::sim::hourly::LandDayLedger;
use crate::sim::peace::PeaceCombatCredit;
use crate::sim::{Division, FULL, KINDS, NO_HOP, NONE, World, hot_profile};

pub(super) fn commit_hourly_batch(
    world: &mut World,
    start_hour: u32,
    count: u32,
    ledger: &mut LandDayLedger,
    mut prep: BatchPrep,
    batch_profile_details: bool,
) {
    let batch_profile = batch_profile_details.then(|| hot_profile::named("hours batch post commit"));
    let n = world.controller.len();
    let n_div = world.divisions.len();
    let today = world.day;

    world.army_command.land_reserve_battles =
        prep.active_battles.iter().take(n).enumerate().filter(|&(_, active)| *active != 0).map(|(p, _)| to_u32(p)).collect();
    world.combat.front_len = prep.front_len.load(std::sync::atomic::Ordering::Relaxed);
    if !count.is_multiple_of(2) {
        world.controller.copy_from_slice(&world.combat.controller_alt);
    }
    ledger.carry.capture(&world.divisions, &world.combat.dmg_carry);
    if world.logistics.transit.sailings.is_empty() {
        // Nothing sailed: no division can have landed and no route outlives its voyage.
        world.naval.sailing_routes.clear();
    } else {
        let landed: Vec<_> = world
            .divisions
            .iter()
            .zip(&prep.sea_targets)
            .zip(&prep.sea_mask)
            .filter(|&((_, &target), &mask)| target != NO_HOP && !mask)
            .map(|((d, _), _)| d.id)
            .collect();
        world.logistics.transit.sailings.retain(|s| !landed.contains(&s.division));
        world.naval.sailing_routes.retain(|id, _| world.logistics.transit.sailings.iter().any(|s| s.division == *id));
    }
    prep.landings.retain(|l| world.divisions.iter().any(|d| d.id == l.division && d.strength > 0));
    for l in &mut prep.landings {
        if let Ok(i) = prep.landing_modifiers.binary_search_by_key(&l.division, |x| x.0)
            && let Some((_, mods)) = prep.landing_modifiers.get(i)
        {
            l.advance_to(today.saturating_mul(24).saturating_add(start_hour).saturating_add(count), &world.st.defines, mods);
        }
    }
    // Preserve work even while the force is still fighting at sea. Reconstructing
    // its elapsed window each day would erase previous national/general speeds.
    world.logistics.transit.landings = std::mem::take(&mut prep.landings);

    commit_captured_hubs(world, today, start_hour, count, &prep.peace_capture_credit);

    for (total, &damage) in ledger.manpower.iter_mut().zip(&prep.combat_manpower) {
        *total = total.saturating_add(damage);
    }
    let (attrition, mastery, equipment) = (&prep.attrition_hours, &prep.combat_hours, &prep.equipment_hours);
    // Movement writes exposure only in the live, fought-this-hour branch.
    // Preserve roster order for all floating point additions; skip untouched rows.
    let mut exposure = vec![[0.0; KINDS]; world.st.n_countries];
    for (i, (&hours, &wear)) in mastery.iter().zip(attrition).enumerate() {
        if hours == 0 && wear <= 0.0 {
            continue;
        }
        let Some(d) = world.divisions.get(i) else { continue };
        if wear > 0.0 {
            ledger.attrition.push((d.id, wear));
        }
        if hours == 0 {
            continue;
        }
        *ledger.mastery.entry(d.id).or_default() += hours;
        if let (Some(exp_row), Some(row)) = (exposure.get_mut(d.owner.index()), equipment.get(i)) {
            for (n, &h) in exp_row.iter_mut().zip(row) {
                *n += h;
            }
        }
    }
    for (total, row) in ledger.equipment.iter_mut().zip(exposure) {
        for (value, added) in total.iter_mut().zip(row) {
            *value += added;
        }
    }
    ledger.issues.record_exposure(&prep.named_equipment_hours, &mut ledger.named_origin_exposure);
    // The divisions that held the line at the end of the day hold it from the first hour of the next.
    world.army_command.front_line.clear();
    world
        .army_command
        .front_line
        .extend(prep.engaged.iter().take(n_div).zip(&world.divisions).filter(|&(&held, _)| held != 0).map(|(_, d)| d.id));
    world.army_command.front_line.sort_unstable();
    world.army_command.land_reserve_front.clear();
    world.army_command.land_reserve_front.extend(
        prep.previous_front
            .iter()
            .take(n_div)
            .zip(&world.divisions)
            .filter(|&(&p, d)| p != u32::MAX && d.strength > 0)
            .map(|(&p, d)| (d.id, p)),
    );
    crate::sim::land_reserves::reconcile_land_reserves(world);

    let (lost, fought) = (&prep.lost_day, &prep.fought_day);
    let batch_credit = std::mem::take(prep.peace_combat_credit.get_mut());
    let deaths = resolve_hq_deaths(world, std::mem::take(&mut prep.hq_deaths), &batch_credit);
    // Settle actual hourly equipment losses before another raid/nuclear deadline.
    settle_land_equipment_credit(world, &batch_credit, std::mem::take(&mut prep.land_equipment_losses));
    ledger.credit.extend(batch_credit.into_iter().filter_map(|mut credit| {
        credit.victim = world.divisions.get(credit.victim as usize)?.id;
        Some(credit)
    }));
    ledger.captures.extend(std::mem::take(prep.peace_capture_credit.get_mut()));
    settle_land_combat_intel(world, std::mem::take(prep.land_intel_credit.get_mut()));
    settle_land_retreat_intel(world, std::mem::take(prep.land_retreat_credit.get_mut()));
    settle_ability_war_support(world, lost, world.day as u64 * 24 + start_hour as u64);

    for (p, &(hours, factor)) in prep.fort_siege_hours.iter().take(n).enumerate() {
        if hours == 0 {
            continue;
        }
        let row = ledger.fort_siege.entry(to_u32(p)).or_default();
        row.0 += hours;
        row.1 = row.1.max(factor);
    }
    for ((division, &loss), &province) in world.divisions.iter().zip(lost).zip(fought) {
        // Missing entries read back as 0 / u32::MAX, so untouched divisions need no entry.
        if loss != 0 {
            let total = ledger.losses.entry(division.id).or_default();
            *total = total.saturating_add(loss);
        }
        if province != u32::MAX {
            let first = ledger.fought.entry(division.id).or_insert(u32::MAX);
            *first = (*first).min(province);
        }
    }
    for (carry, &returned) in world.countries.trickle_carry.iter_mut().zip(&prep.trickle_rows) {
        *carry = carry.saturating_add(returned);
    }
    for (carry, manpower) in world.countries.trickle_carry.iter_mut().zip(&mut world.pools.manpower) {
        let people = *carry / (FULL as i64 * 1000);
        *manpower = manpower.saturating_add(people);
        *carry -= people * FULL as i64 * 1000;
    }
    world.combat.prov_divs_next.copy_from_slice(&world.combat.prov_divs);
    for &from in prep.adv_written[0].iter() {
        if from != NO_HOP
            && let Some(slot) = world.combat.advance[0].get_mut(from as usize)
        {
            *slot = NO_HOP;
        }
    }
    for &from in prep.adv_written[1].iter() {
        if from != NO_HOP
            && let Some(slot) = world.combat.advance[1].get_mut(from as usize)
        {
            *slot = NO_HOP;
        }
    }
    award_cas_allocations(world, &prep.cas_receipts);
    // GUESS: fire follows this window's accepted attack. Sortie/provenance
    // credit uses the frozen flight, then real aircraft/crew losses settle.
    let aa_exposures = std::mem::take(prep.cas_aa_exposures.get_mut());
    assert!(settle_land_aa_losses(world, &aa_exposures), "CAS ground-AA physical settlement refused");
    // Hooks may change identities; invoke them only after index-based batch
    // receipts have settled, and still before HQ deadline reconciliation.
    for (division, hour, captor) in deaths {
        if let Some(receipt) = captor.and_then(|c| army_hq_defeat_receipt(world, &division, c, hour as u64)) {
            settle_army_hq_defeat(world, receipt);
        }
    }
    super::prep::recycle_batch(prep);
    drop(batch_profile);
}

fn commit_captured_hubs(
    world: &mut World,
    today: u32,
    start_hour: u32,
    count: u32,
    peace_capture_credit: &RefCell<Vec<(u32, u16, u16, u32)>>,
) {
    // Motorization is an investment made by the current controller. A
    // captured hub loses that allocation; do not refund the former
    // controller, and do not let it reactivate if the hub is recaptured.
    let mut captured_hubs = Vec::new();
    // Reuse the controller-change receipts collected during the hourly loop.
    for &(_, _, _, province) in peace_capture_credit.borrow_mut().iter() {
        let p = province as usize;
        if crate::sim::logistics_runtime::built_supply_hub_level(world, province) > 0 {
            materialize_hub_trucks_at(world, province);
            if let Some(slot) = world.logistics.hub_motorization.get_mut(p) {
                *slot = 0;
            }
            if let Some(slot) = world.logistics.hub_motorization_owner.get_mut(p) {
                *slot = NONE;
            }
            captured_hubs.push(province);
        }
    }
    captured_hubs.sort_unstable();
    captured_hubs.dedup();
    if !captured_hubs.is_empty() {
        settle_truck_natural_wear_before_capture_at(world, today as u64 * 24 + start_hour as u64 + count as u64, &captured_hubs);
    }
    settle_captured_hub_trucks(world, &captured_hubs);
}

fn resolve_hq_deaths(
    world: &World,
    mut hq_deaths: Vec<(u32, u32, u32, u16)>,
    batch_credit: &[PeaceCombatCredit],
) -> Vec<(Division, u32, Option<u16>)> {
    // Resolve actual deaths before deadline reconciliation can retire the HQ.
    // A lost province supplies its captor; otherwise use the greatest actual
    // same-hour damage receipt, with country ID as the deterministic tie break.
    hq_deaths.sort_unstable_by_key(|&(i, hour, _, _)| (hour, world.divisions.get(i as usize).map_or(0, |d| d.id)));
    hq_deaths
        .into_iter()
        .filter_map(|(index, hour, _, controller)| {
            let division = *world.divisions.get(index as usize)?;
            let captor = if controller != NONE && world.wars.at_war(division.owner.raw(), controller) {
                Some(controller)
            } else {
                batch_credit
                    .iter()
                    .filter(|r| r.victim == index && r.hour == hour && r.hp > 0.0)
                    .max_by(|a, b| a.hp.total_cmp(&b.hp).then_with(|| b.attacker.cmp(&a.attacker)))
                    .map(|r| r.attacker)
            };
            Some((division, hour, captor))
        })
        .collect()
}
