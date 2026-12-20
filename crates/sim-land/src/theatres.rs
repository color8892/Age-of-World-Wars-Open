//! Travel distances for the army's theatre assignment (`World::assign_theatres`).

use aoww_types::CountryId;
use aoww_world::types::UNREACHED;
use aoww_world::{RAIL_LAND, Static};
use std::collections::VecDeque;

const MARCH_COST: u16 = 6;

pub fn border_distance(st: &Static, controller: &[CountryId], rail: &[u8], owner: CountryId, border: &[u32]) -> Vec<u16> {
    let mut dist = vec![UNREACHED; controller.len()];
    let mut by_rail: VecDeque<(u16, u32)> = VecDeque::new();
    let mut by_march: VecDeque<(u16, u32)> = VecDeque::new();
    for &p in border {
        if let Some(slot) = dist.get_mut(p as usize) {
            *slot = 0;
            by_rail.push_back((0, p));
        }
    }
    loop {
        let next = match (by_rail.front(), by_march.front()) {
            (Some(a), Some(b)) => {
                if a.0 <= b.0 {
                    by_rail.pop_front()
                } else {
                    by_march.pop_front()
                }
            }
            (Some(_), None) => by_rail.pop_front(),
            (None, Some(_)) => by_march.pop_front(),
            (None, None) => break,
        };
        let Some((v, p)) = next else { break };
        let p = p as usize;
        if dist.get(p).copied() != Some(v) {
            continue;
        }
        for &q in st.map.neighbors(p) {
            let qu = q as usize;
            if !st.land.get(qu).copied().unwrap_or(false) || controller.get(qu).copied() != Some(owner) {
                continue;
            }
            let on_rail = rail.get(p).copied() == Some(RAIL_LAND) && rail.get(qu).copied() == Some(RAIL_LAND);
            let step = if on_rail { 1 } else { MARCH_COST };
            let nv = v.saturating_add(step).min(UNREACHED - 1);
            if let Some(slot) = dist.get_mut(qu)
                && nv < *slot
            {
                *slot = nv;
                if on_rail { by_rail.push_back((nv, q)) } else { by_march.push_back((nv, q)) }
            }
        }
    }
    dist
}

pub fn border_distance_heap(st: &Static, controller: &[CountryId], rail: &[u8], owner: CountryId, border: &[u32]) -> Vec<u16> {
    let mut dist = vec![UNREACHED; controller.len()];
    let mut heap = std::collections::BinaryHeap::new();
    for &p in border {
        if let Some(slot) = dist.get_mut(p as usize) {
            *slot = 0;
            heap.push(std::cmp::Reverse((0u16, p)));
        }
    }
    while let Some(std::cmp::Reverse((v, p))) = heap.pop() {
        let p = p as usize;
        if dist.get(p).copied() != Some(v) {
            continue;
        }
        for &q in st.map.neighbors(p) {
            let qu = q as usize;
            if !st.land.get(qu).copied().unwrap_or(false) || controller.get(qu).copied() != Some(owner) {
                continue;
            }
            let step = if rail.get(p).copied() == Some(RAIL_LAND) && rail.get(qu).copied() == Some(RAIL_LAND) { 1 } else { MARCH_COST };
            let nv = v.saturating_add(step).min(UNREACHED - 1);
            if let Some(slot) = dist.get_mut(qu)
                && nv < *slot
            {
                *slot = nv;
                heap.push(std::cmp::Reverse((nv, q)));
            }
        }
    }
    dist
}
