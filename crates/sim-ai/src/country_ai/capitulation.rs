use super::{NONE, World, train_spoils_shares};
use crate::AiHost;
use aoww_logistics::lots::{EquipmentLots, KINDS, take_lots};
use aoww_types::CountryId;
use aoww_world::TerritoryOwnerMethods;
use aoww_world::ledger::Asset;

/// For every province held by `c`, the enemy in `enemies` nearest to it
/// over land (`NONE` where none reaches it): a breadth-first spread from
/// the provinces the enemies hold, through the land `c` holds. The queue
/// starts with the enemies in order of how much of `c` they took (`taken`,
/// then tag), and a breadth-first search keeps that order within a
/// distance, so equally near enemies are decided in the larger one's favour.
/// Hands every province `c` controls to the coalition: land of a country on the winning side
/// goes back to it first, then a core holder among the enemies, then the enemy nearest by
/// land, else the primary winner.
pub fn partition_capitulated_control(w: &mut World, host: &dyn AiHost, c: u16, enemies: &[u16], nearest: &[u16], winner: u16) {
    for p in 0..w.controller.len() {
        if w.controller.get(p).copied() == Some(CountryId(c)) {
            let legal = aoww_world::helpers::state_of_province(w, aoww_types::cast::to_u32(p))
                .and_then(|s| w.state_owner.get(s))
                .map(|o| o.raw())
                .filter(|o| enemies.contains(o));
            let core_owner = enemies.iter().copied().find(|&e| aoww_world::helpers::province_has_core(w, CountryId(e), p));
            let nearest_enemy = nearest.get(p).copied().filter(|&n| n != NONE);
            let new_ctrl = CountryId(legal.or(core_owner).or(nearest_enemy).unwrap_or(winner));
            w.controller.set_holder(p, new_ctrl);
        }
    }
    host.reconcile_captured_army_leaders(w);
}

/// Divides a capitulating country's equipment (stockpile and what its army carries, except
/// divisions in `escaped`), trains, fuel and convoys among the coalition in proportion to the
/// provinces each took (evenly if none); rounding leftovers go to the winner. Equipment is
/// foreign kit to the winners, so it lands in their captured pool (see `World::draw_equipment`).
/// The country keeps `keep` (0..1) of each and loses the rest.
pub fn hand_over_capitulation_spoils(
    w: &mut World,
    host: &dyn AiHost,
    c: u16,
    enemies: &[u16],
    taken: &[u32],
    winner: u16,
    keep: f64,
    escaped: &std::collections::BTreeSet<u32>,
    abandoned: [i64; KINDS],
) {
    assert!(host.train_inventory_valid(w), "capitulation train inventory preflight");
    let ci = c as usize;
    let kept = |qty: i64| aoww_types::cast::f64_to_i64((qty as f64 * keep).floor());
    let original_trains = w.equipment.train_stockpiles.get(ci).copied().unwrap_or(0);
    let kept_trains = kept(original_trains).clamp(0, original_trains);
    let lost_trains = original_trains - kept_trains;
    if enemies.is_empty() {
        // Existing no-recipient disposition: discard the lost physical
        // subset, including its model/origin/property records.
        assert_eq!(host.take_train_stock(w, CountryId(c), lost_trains), Ok(lost_trains));
    } else {
        assert!(enemies.contains(&winner), "train spoils winner must be a recipient");
        for (recipient, share) in train_spoils_shares(lost_trains, enemies, taken, winner) {
            let transferred = host.transfer_train_stock(w, CountryId(c), recipient, share);
            assert!(transferred.is_ok(), "capitulation train inventory preflight");
        }
        // Engine overflow policy: a full recipient leaves its unaccepted
        // quota with the source; no other recipient borrows that quota.
        // Do not apply keep again to the source's already debited stock.
        debug_assert!(w.equipment.train_stockpiles.get(ci).copied().unwrap_or(0) >= kept_trains);
    }
    // Debit physical stock and its provenance together, including anonymous
    // donations. Without recipients the surrendered subset is discarded.
    let kinds = w.equipment.equipment_designs.iter().flatten().filter_map(|d| Some((d.id, d.kind?.stock_slot()?))).collect();
    let original = w.equipment.stockpiles.get(ci).copied().unwrap_or([0; KINDS]);
    let stockpile = original.map(|qty| qty - kept(qty));
    let mut surrendered = EquipmentLots::default();
    if let Some(lots) = w.equipment.named_stock_mut(ci) {
        for (kind, (&total, &lost)) in original.iter().zip(&stockpile).enumerate() {
            if lost > 0 {
                surrendered.merge(take_lots(lots, &kinds, kind, total, lost));
            }
        }
    }
    let mut remaining = stockpile;
    if !enemies.is_empty() {
        let distributor = aoww_country::ai::CapitulationSpoilsDistributor::new(enemies, taken, winner);
        let lost = |qty: i64| qty - kept(qty);
        let (fuel, convoys) =
            (lost(w.pools.fuel.get(ci).copied().unwrap_or(0)), lost(w.pools.convoys.get(ci).copied().unwrap_or(0) as i64));
        // What the defeated army still had in the field, and what escaping divisions left behind.
        let mut army_kit = abandoned;
        for d in w.divisions.iter().filter(|d| d.owner == c && !escaped.contains(&d.id)) {
            let held = host.division_equipment_held(w, d);
            for (slot, &h) in army_kit.iter_mut().zip(held.iter()) {
                *slot += h;
            }
        }
        for &e in enemies {
            let ei = e as usize;
            let (cap_row, mut cap_lots) = w.equipment.captured_and_named_mut(ei);
            if let Some(cap) = cap_row {
                for (kind, (((slot, &qty), &ak), left)) in cap.iter_mut().zip(&stockpile).zip(&army_kit).zip(&mut remaining).enumerate() {
                    let share = distributor.split(qty, e);
                    *slot += share + distributor.split(ak, e);
                    if share > 0
                        && let Some(lots) = cap_lots.as_deref_mut()
                    {
                        lots.merge(take_lots(&mut surrendered, &kinds, kind, *left, share));
                    }
                    *left -= share;
                }
            }
            let max_fuel = w.pools.max_fuel.get(ei).copied();
            if let Some(f) = w.pools.fuel_mut(ei) {
                let next = *f + distributor.split(fuel, e);
                *f = next.min(max_fuel.unwrap_or(next));
            }
            if let Some(conv) = w.pools.count_mut(Asset::Convoys, ei) {
                *conv += aoww_types::cast::to_i32(distributor.split(convoys, e));
            }
        }
    }
    if let Some(s) = w.equipment.stock_row_mut(ci) {
        *s = s.map(kept);
    }
    if let Some(f) = w.pools.fuel_mut(ci) {
        *f = kept(*f);
    }
    if let Some(conv) = w.pools.count_mut(Asset::Convoys, ci) {
        *conv = aoww_types::cast::to_i32(kept(*conv as i64));
    }
}

pub fn nearest_enemy_by_land(w: &World, c: u16, enemies: &[u16], taken: &[u32]) -> Vec<u16> {
    let st = &*w.st;
    let n = w.controller.len();
    let mut label = vec![NONE; n];
    let mut ranked: Vec<u16> = enemies.to_vec();
    ranked.sort_by_key(|&e| (std::cmp::Reverse(taken.get(e as usize).copied().unwrap_or(0)), e));
    let mut queue: std::collections::VecDeque<u32> = std::collections::VecDeque::new();
    for &e in &ranked {
        for p in 0..n {
            if w.controller.get(p).copied() == Some(aoww_types::CountryId(e)) && st.is_land(p) {
                if let Some(slot) = label.get_mut(p) {
                    *slot = e;
                }
                queue.push_back(aoww_types::cast::to_u32(p));
            }
        }
    }
    while let Some(p) = queue.pop_front() {
        for &q in st.map.neighbors(p as usize) {
            let q = q as usize;
            if label.get(q).copied() == Some(NONE) && w.controller.get(q).copied() == Some(aoww_types::CountryId(c)) && st.is_land(q) {
                if let Some(lbl) = label.get(p as usize).copied()
                    && let Some(slot) = label.get_mut(q)
                {
                    *slot = lbl;
                }
                queue.push_back(aoww_types::cast::to_u32(q));
            }
        }
    }
    // Only what `c` holds is of interest; what the enemies hold keeps its holder.
    for (p, l) in label.iter_mut().enumerate() {
        if w.controller.get(p).copied() != Some(aoww_types::CountryId(c)) {
            *l = NONE;
        }
    }
    label
}
