//! Phase 1 (front-province combat), CAS settlement, and fort/front updates for `World::hours_batch`.

use rayon::prelude::*;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering::Relaxed};

use aoww_types::CountryId;
use aoww_types::cast::to_u32;

use crate::combat::{
    self, BattleView, CasDamage, CasRequest, CasSource, LandCombatIntelReceipt, View, battle_one_with_tactics, grow_front, index_divisions,
    index_divisions_with_sea, passage_allows,
};
use crate::land_anti_air::CasAaExposure;
use crate::land_tactics::TacticEnvironment;
use aoww_tactics::land_tactics_runtime::BattleTacticState;
use aoww_world::state::peace::PeaceCombatCredit;
use aoww_world::{NO_HOP, Static, Wars, types::Division};

pub fn rebuild_division_index_if_moved(
    transport_empty: bool,
    divs_moved: &AtomicBool,
    divisions: &[Division],
    at_sea: &[bool],
    div_start: &mut [u32],
    div_list: &mut [u32],
    div_fill: &mut [u32],
) {
    if divs_moved.swap(false, Relaxed) {
        if transport_empty {
            index_divisions(divisions, div_start, div_list, div_fill);
        } else {
            index_divisions_with_sea(divisions, at_sea, div_start, div_list, div_fill);
        }
    }
}

#[derive(Default)]
pub struct CombatReceipts {
    pub peace: RefCell<Vec<PeaceCombatCredit>>,
    pub intel: RefCell<Vec<LandCombatIntelReceipt>>,
    pub cas: RefCell<Vec<CasRequest>>,
    pub landings: Vec<(usize, bool)>,
}

pub struct FrontBattle {
    province: usize,
    pressure: i32,
    // A missing slot disables tactics. An existing empty slot starts a battle.
    tactics: Option<Option<BattleTacticState>>,
    result: combat::CombatOut,
}

pub struct CombatPhaseOut<'a> {
    pub peace: &'a RefCell<Vec<PeaceCombatCredit>>,
    pub intel: &'a RefCell<Vec<LandCombatIntelReceipt>>,
    pub cas: &'a RefCell<Vec<CasRequest>>,
    pub tactic_states: &'a mut [Option<BattleTacticState>],
    pub next_active_battles: &'a mut [u8],
    pub landing_permitted: &'a mut [bool],
    pub nxt: &'a mut [CountryId],
    pub pressure: &'a mut [i32],
    pub incoming: &'a mut [i32],
    pub fort_siege: &'a mut [(u32, f32)],
    pub peace_capture_credit: &'a RefCell<Vec<(u32, u16, u16, u32)>>,
    pub captured: &'a mut Vec<(u32, u32)>,
    pub adv_cur: &'a mut [u32],
}

/// Each front province occurs once. The only shared writes while resolving
/// battles are integer damage additions and the minimum fought province.
/// Neither is read until after the join. The three ordered ledgers are local.
pub fn resolve_front(
    host: &dyn crate::LandHost,
    view: &View<'_>,
    bt: &BattleView<'_>,
    jobs: &mut [FrontBattle],
    sea_arrivals: &[(usize, u32)],
    at_sea: &[bool],
    sea_passage: &[bool],
    tactic_env: Option<&TacticEnvironment<'_>>,
    landings: &mut Vec<(usize, bool)>,
) {
    let wars = view.wars;
    let n_countries = view.st.n_countries;
    for job in jobs {
        let p = job.province;
        let o = battle_one_with_tactics(view, bt, host, p, job.pressure, sea_arrivals, at_sea, tactic_env.zip(job.tactics.as_mut()));
        job.result = o;
        if sea_arrivals.is_empty() {
            continue;
        }
        let prev_controller = view.controller.get(p).copied().unwrap_or_default();
        // Each front target occurs once: it exclusively writes the
        // permission slots of voyages assigned to that target. All
        // other divisions are read only in this combat phase.
        for &(i, target) in sea_arrivals {
            if target as usize != p {
                continue;
            }
            let Some(div) = bt.divisions.get(i) else {
                continue;
            };
            let owner = div.owner;
            let allowed = passage_allows(sea_passage, n_countries, owner, CountryId(o.controller))
                && (o.controller != prev_controller
                    || !bt
                        .in_province(p)
                        .any(|j| bt.divisions.get(j).is_some_and(|d| d.strength > 0 && wars.at_war(owner.raw(), bt.belligerent(d)))));
            landings.push((i, allowed));
        }
    }
}

pub fn run_combat_phase(
    view: &View<'_>,
    front: &[u32],
    offsets: &[u32],
    batch_hour: u32,
    out: CombatPhaseOut<'_>,
    resolve: &(dyn Fn(&mut [FrontBattle], &mut CombatReceipts) + Sync),
) {
    let mut jobs: Vec<_> = front
        .iter()
        .map(|&id| {
            let province = id as usize;
            FrontBattle {
                province,
                pressure: out.pressure.get(province).copied().unwrap_or(0),
                tactics: out.tactic_states.get_mut(province).map(Option::take),
                result: Default::default(),
            }
        })
        .collect();
    let run = |chunk: &mut [FrontBattle]| {
        let mut receipts = CombatReceipts::default();
        resolve(chunk, &mut receipts);
        receipts
    };
    let merge = |receipts: CombatReceipts| {
        out.peace.borrow_mut().extend(receipts.peace.into_inner());
        out.intel.borrow_mut().extend(receipts.intel.into_inner());
        out.cas.borrow_mut().extend(receipts.cas.into_inner());
        for (i, allowed) in receipts.landings {
            if let Some(slot) = out.landing_permitted.get_mut(i) {
                *slot = allowed;
            }
        }
    };
    // Indexed chunks preserve front order, including the order of floating
    // point credits and air-support requests. Captures and advances commit below.
    let workers = rayon::current_num_threads().min(8);
    if workers > 1
        && aoww_types::parallel::COMBAT_WEIGHTED_JOBS.open(jobs.len())
        && aoww_types::parallel::COMBAT_WEIGHTED_STACKS.open(aoww_types::cast::to_usize(offsets.last().copied().unwrap_or(0)))
    {
        // The resolver scans hostile adjacent stacks even when the target
        // has no defenders. Count those visits once when planning the split.
        let count = |p: usize| {
            offsets.get(p..=p + 1).map_or(0, |pair| match pair {
                [start, end] => end.saturating_sub(*start) as usize,
                _ => 0,
            })
        };
        let estimate = |job: &FrontBattle| {
            let p = job.province;
            let Some(&owner) = view.controller.get(p).filter(|c| !c.is_none()) else { return 1 };
            let attackers = view
                .st
                .map
                .neighbors(p)
                .iter()
                .copied()
                .map(|q| q as usize)
                .filter_map(|q| {
                    let units = count(q);
                    (units != 0 && view.controller.get(q).is_some_and(|c| view.wars.at_war(owner.raw(), c.raw()))).then_some(units)
                })
                .sum::<usize>();
            1 + count(p) + attackers
        };
        // Indexed estimates keep the same boundaries regardless of scheduling.
        let weights: Vec<_> = if aoww_types::parallel::COMBAT_ESTIMATE_JOBS.open(jobs.len()) {
            jobs.par_iter().with_min_len(64).map(estimate).collect()
        } else {
            jobs.iter().map(estimate).collect()
        };
        let target = weights.iter().sum::<usize>().div_ceil(workers * 4).max(8);
        let mut costs = weights.as_slice();
        let mut batches = Vec::with_capacity(workers * 4);
        let mut remaining = jobs.as_mut_slice();
        while !remaining.is_empty() {
            let mut cost = 0;
            let mut count = 0;
            for &weight in costs {
                if count > 0 && cost + weight > target {
                    break;
                }
                cost += weight;
                count += 1;
            }
            costs = costs.split_at(count).1;
            let (batch, rest) = remaining.split_at_mut(count);
            batches.push(batch);
            remaining = rest;
        }
        let results: Vec<_> = batches.into_par_iter().map(run).collect();
        results.into_iter().for_each(merge);
    } else if workers > 1 && aoww_types::parallel::COMBAT_CHUNKED_JOBS.open(jobs.len()) {
        let chunk = jobs.len().div_ceil(workers * 4).max(48);
        let results: Vec<_> = jobs.par_chunks_mut(chunk).map(run).collect();
        results.into_iter().for_each(merge);
    } else {
        let mut merge = merge;
        merge(run(&mut jobs));
    }
    for job in jobs {
        let p = job.province;
        let o = job.result;
        let prev_controller = view.controller.get(p).copied().unwrap_or_default();
        if let Some(tactics) = job.tactics
            && let Some(slot) = out.tactic_states.get_mut(p)
        {
            *slot = tactics;
        }
        if let Some(slot) = out.next_active_battles.get_mut(p) {
            *slot = u8::from(o.reserve_battle_active);
        }
        if let Some(slot) = out.nxt.get_mut(p) {
            *slot = CountryId(o.controller);
        }
        if let Some(slot) = out.pressure.get_mut(p) {
            *slot = o.pressure;
        }
        if let Some(slot) = out.incoming.get_mut(p) {
            *slot = o.incoming;
        }
        if o.fort_siege > 0.0
            && let Some(siege) = out.fort_siege.get_mut(p)
        {
            siege.0 += 1;
            siege.1 = siege.1.max(o.fort_siege);
        }
        if o.controller != prev_controller {
            out.peace_capture_credit.borrow_mut().push((batch_hour, o.controller, prev_controller.raw(), to_u32(p)));
            out.captured.push((to_u32(p), o.from));
            // Lowest captured province wins if one stack took two.
            if o.from != NO_HOP
                && let Some(slot) = out.adv_cur.get_mut(o.from as usize)
            {
                *slot = (*slot).min(to_u32(p));
            }
        }
    }
}

pub fn settle_cas_phase(
    st: &Static,
    absolute_hour: u32,
    cas_sources: &[CasSource],
    cas_requests: &RefCell<Vec<CasRequest>>,
    cas_aa_exposures: &RefCell<Vec<CasAaExposure>>,
    land_intel_credit: &RefCell<Vec<LandCombatIntelReceipt>>,
    peace_combat_credit: &RefCell<Vec<PeaceCombatCredit>>,
    divisions: &[Division],
    volunteer_belligerents: &[(u32, u16)],
    dmg_str: &[AtomicI32],
    dmg_org: &[AtomicI32],
    cas_receipts: &mut Vec<CasDamage>,
) {
    let mut requests = cas_requests.borrow_mut();
    if requests.is_empty() {
        return;
    }
    let (damage, aa_exposures) = combat::settle_cas_requests_with_aa(cas_sources, &mut requests, &st.defines.bombing, absolute_hour);
    cas_aa_exposures.borrow_mut().extend(aa_exposures);
    let mut intel = land_intel_credit.borrow_mut();
    let mut credit = peace_combat_credit.borrow_mut();
    for hit in damage {
        if let Some(slot) = dmg_str.get(hit.target_index) {
            slot.fetch_add(hit.str_micro, Relaxed);
        }
        if let Some(slot) = dmg_org.get(hit.target_index) {
            slot.fetch_add(hit.org_micro, Relaxed);
        }
        let Some(victim) = divisions.get(hit.target_index) else {
            continue;
        };
        let defender = volunteer_belligerents
            .binary_search_by_key(&victim.id, |r| r.0)
            .ok()
            .and_then(|i| volunteer_belligerents.get(i))
            .map_or(victim.owner.raw(), |r| r.1);
        credit.push(PeaceCombatCredit {
            hour: absolute_hour,
            attacker: hit.owner,
            defender,
            victim: to_u32(hit.target_index),
            hp: hit.hp,
            strength_fraction: hit.strength_fraction,
        });
        for receipt in intel.iter_mut().filter(|r| r.hour == absolute_hour && r.province == hit.province && r.target == hit.owner) {
            receipt.planes = receipt.planes.saturating_add(aoww_types::cast::f32_to_u32(hit.planes.max(0.0).floor().min(u32::MAX as f32)));
        }
        cas_receipts.push(hit);
    }
    requests.clear();
}

pub fn update_forts_and_front(
    st: &Static,
    wars: &Wars,
    hour: usize,
    fl: usize,
    nxt: &[CountryId],
    adv_old: &mut [u32],
    adv_written: &mut [Vec<u32>; 2],
    land_forts_buf: &mut [u8],
    fort_damage_buf: &mut [u8],
    captured: &mut Vec<(u32, u32)>,
    in_front: &mut [bool],
    front: &mut [u32],
    front_len: &AtomicUsize,
) {
    let old_buf = (hour + 1) % 2;
    if let Some(old_w) = adv_written.get_mut(old_buf) {
        for &from in old_w.iter() {
            if from != NO_HOP
                && let Some(slot) = adv_old.get_mut(from as usize)
            {
                *slot = NO_HOP;
            }
        }
        old_w.clear();
    }

    let cur_buf = hour % 2;
    if let Some(cur_w) = adv_written.get_mut(cur_buf) {
        for &(p, from) in captured.iter() {
            let province = p as usize;
            if let Some(fort) = land_forts_buf.get_mut(province)
                && *fort > 0
            {
                *fort -= 1;
                if let Some(dmg) = fort_damage_buf.get_mut(province) {
                    *dmg = dmg.saturating_add(1);
                }
            }
            if from != NO_HOP {
                cur_w.push(from);
            }
        }
    }
    let len = grow_front(st, wars, nxt, in_front, front, fl, std::slice::from_mut(captured));
    front_len.store(len, Relaxed);
}
