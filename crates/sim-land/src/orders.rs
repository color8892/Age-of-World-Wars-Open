use crate::combat::{next_hop_passage, next_hop_passage_rail, passage_allows};
use aoww_types::CountryId;
use aoww_world::{
    NO_HOP, RAIL_LAND, World,
    types::{DivisionKind, NO_SLOT, UNREACHED},
};
use rayon::prelude::{IndexedParallelIterator, IntoParallelRefIterator, IntoParallelRefMutIterator, ParallelIterator};
use std::collections::BTreeMap;

pub fn route_orders(w: &mut World, receivers: &BTreeMap<u32, u16>, passage: &[bool]) {
    let st = &*w.st;
    let mut keys: Vec<(u32, u16, bool)> = w
        .divisions
        .iter()
        .filter(|d| d.manual && d.order != NO_HOP && d.order != d.loc)
        .map(|d| (d.order, receivers.get(&d.id).copied().unwrap_or(d.owner.raw()), d.kind == DivisionKind::RailwayGun))
        .collect();
    keys.sort_unstable();
    keys.dedup();
    let mut fields = std::mem::take(&mut w.combat.order_fields);
    fields.resize_with(keys.len(), Vec::new);

    let (controller, wars, rail) = (&w.controller, &w.wars, &w.logistics.rail_connected);
    thread_local! {
        static ORDER_QUEUE_SCRATCH: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    let build_field = |dist: &mut Vec<u16>, &(target, owner, rail_only): &(u32, u16, bool)| {
        dist.clear();
        dist.resize(controller.len(), UNREACHED);
        let passable = |q: usize| {
            st.land.get(q).copied().unwrap_or(false)
                && (!rail_only || rail.get(q).copied() == Some(RAIL_LAND))
                && controller
                    .get(q)
                    .is_some_and(|&c| passage_allows(passage, st.n_countries, CountryId(owner), c) || wars.at_war(owner, c.raw()))
        };
        ORDER_QUEUE_SCRATCH.with(|cell| {
            let mut queue = cell.borrow_mut();
            queue.clear();
            if (!rail_only || rail.get(target as usize).copied() == Some(RAIL_LAND))
                && let Some(slot) = dist.get_mut(target as usize)
            {
                queue.push(target);
                *slot = 0;
            }
            let mut head = 0;
            while let Some(&p_u32) = queue.get(head) {
                let p = p_u32 as usize;
                head += 1;
                let next_dist = dist.get(p).copied().unwrap_or(UNREACHED).saturating_add(1).min(UNREACHED - 1);
                for &q in st.map.neighbors(p) {
                    if dist.get(q as usize).copied() == Some(UNREACHED)
                        && passable(q as usize)
                        && let Some(slot) = dist.get_mut(q as usize)
                    {
                        *slot = next_dist;
                        queue.push(q);
                    }
                }
            }
        });
    };
    if rayon::current_num_threads() > 1 && aoww_types::parallel::ORDER_FIELDS.open(keys.len()) {
        fields.par_iter_mut().zip(keys.par_iter()).for_each(|(dist, key)| build_field(dist, key));
    } else {
        fields.iter_mut().zip(keys.iter()).for_each(|(dist, key)| build_field(dist, key));
    }
    w.combat.order_fields = fields;
    for d in &mut w.divisions {
        d.order_slot = NO_SLOT;
        if !d.manual || d.order == NO_HOP {
            continue;
        }
        let receiver = receivers.get(&d.id).copied().unwrap_or(d.owner.raw());
        let slot = keys.binary_search(&(d.order, receiver, d.kind == DivisionKind::RailwayGun)).ok();
        match slot {
            Some(i) if w.combat.order_fields.get(i).and_then(|f| f.get(d.loc as usize)).is_some_and(|&dist| dist != UNREACHED) => {
                d.order_slot = aoww_types::cast::to_u16(i)
            }
            // Arrived, or no way there: hold position.
            _ => d.order = NO_HOP,
        }
    }
    // Route: the next hop down the order's field, or stay put.
    let (controller, fields, rail) = (&w.controller, &w.combat.order_fields, &w.logistics.rail_connected);
    for d in w.divisions.iter_mut().filter(|d| d.manual) {
        let receiver = receivers.get(&d.id).copied().unwrap_or(d.owner.raw());
        let next = match d.order_slot {
            NO_SLOT => NO_HOP,
            slot if d.kind == DivisionKind::RailwayGun => fields
                .get(slot as usize)
                .map_or(NO_HOP, |f| next_hop_passage_rail(st, f, controller, rail, d.loc, CountryId(receiver), passage)),
            slot => fields.get(slot as usize).map_or(NO_HOP, |f| next_hop_passage(st, f, controller, d.loc, CountryId(receiver), passage)),
        };
        if next != d.next {
            d.next = next;
            d.progress_m = 0;
        }
    }
}
