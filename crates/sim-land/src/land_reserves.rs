//! Persistent previous-hour battle identities for deterministic land reinforcement.
use crate::volunteers::volunteer_belligerent;
use aoww_save::Bin;
use aoww_world::World;
use aoww_world::types::Division;
use std::collections::HashMap;

pub fn fill_land_reserve_previous_front(divisions: &[Division], land_reserve_front: &[(u32, u32)], out: &mut Vec<u32>) {
    out.clear();
    if land_reserve_front.is_empty() {
        out.resize(divisions.len(), u32::MAX);
        return;
    }
    // Walk ordered rosters once. A removal by swap or an imported roster
    // can break the order, so keep the lookup path for that case.
    if divisions.is_sorted_by_key(|d| d.id) {
        let mut rows = land_reserve_front.iter().peekable();
        out.extend(divisions.iter().map(|d| {
            while rows.peek().is_some_and(|r| r.0 < d.id) {
                rows.next();
            }
            rows.peek().filter(|r| r.0 == d.id && d.strength > 0).map_or(u32::MAX, |r| r.1)
        }));
        return;
    }
    out.extend(divisions.iter().map(|d| {
        land_reserve_front
            .binary_search_by_key(&d.id, |r| r.0)
            .ok()
            .filter(|_| d.strength > 0)
            .and_then(|i| land_reserve_front.get(i))
            .map_or(u32::MAX, |r| r.1)
    }));
}

/// The primary path walks two ordered rosters once. After a swap removal
/// build a temporary reverse index only for the ids the battle list needs.
fn visit_living(divisions: &[Division], front: &[(u32, u32)], mut visit: impl FnMut(&Division, u32)) {
    if front.is_empty() {
        return;
    }
    if front.is_sorted_by_key(|r| r.0) && divisions.windows(2).all(|r| matches!(r,[a,b] if a.id<b.id)) {
        let mut units = divisions.iter().peekable();
        for &(id, p) in front {
            while units.peek().is_some_and(|d| d.id < id) {
                units.next();
            }
            if let Some(d) = units.peek().filter(|d| d.id == id && d.strength > 0) {
                visit(d, p);
            }
        }
    } else {
        let mut wanted: HashMap<u32, Option<&Division>> = front.iter().map(|r| (r.0, None)).collect();
        for d in divisions {
            if d.strength > 0
                && let Some(slot) = wanted.get_mut(&d.id)
            {
                *slot = Some(d);
            }
        }
        for &(id, p) in front {
            if let Some(Some(d)) = wanted.get(&id) {
                visit(d, p);
            }
        }
    }
}

/// Previous holders are identified separately from the province they occupied.
pub fn fill_engaged(divisions: &[Division], front: &[u32], out: &mut Vec<u8>) {
    out.clear();
    if front.is_empty() {
        out.resize(divisions.len(), 0);
    } else if divisions.is_sorted_by_key(|d| d.id) {
        let mut ids = front.iter().copied().peekable();
        out.extend(divisions.iter().map(|d| {
            while ids.peek().is_some_and(|&id| id < d.id) {
                ids.next();
            }
            u8::from(ids.peek() == Some(&d.id))
        }));
    } else {
        out.extend(divisions.iter().map(|d| u8::from(front.binary_search(&d.id).is_ok())));
    }
}

/// Remove disappeared/dead divisions, invalid provinces and concluded wars.
/// A participant may stand in the battle province or an adjacent province.
pub fn reconcile_land_reserves(w: &mut World) {
    if w.army_command.land_reserve_front.is_empty() && w.army_command.land_reserve_battles.is_empty() {
        return;
    }
    if !w.army_command.land_reserve_front.is_empty() {
        let mut participants = HashMap::<u32, Vec<u16>>::new();
        let mut living = Vec::with_capacity(w.army_command.land_reserve_front.len());
        visit_living(&w.divisions, &w.army_command.land_reserve_front, |d, p| {
            let country = volunteer_belligerent(w, d);
            let row = participants.entry(p).or_default();
            if !row.contains(&country) {
                row.push(country);
            }
            living.push((d.id, p, d.loc, country));
        });
        w.army_command.land_reserve_front.clear();
        w.army_command.land_reserve_front.extend(living.into_iter().filter_map(|(id, p, loc, country)| {
            let controller = w.controller.get(p as usize)?;
            (w.st.land.get(p as usize) == Some(&true)
                && (loc == p || w.st.map.neighbors(loc as usize).contains(&p))
                && (w.wars.at_war(country, controller.raw())
                    || participants.get(&p).is_some_and(|countries| countries.iter().any(|&other| w.wars.at_war(country, other)))))
            .then_some((id, p))
        }));
        w.army_command.land_reserve_front.sort_unstable();
        w.army_command.land_reserve_front.dedup_by_key(|r| r.0);
    }
    if !w.army_command.land_reserve_battles.is_empty() {
        w.army_command.land_reserve_battles.retain(|&p| w.st.land.get(p as usize) == Some(&true));
        w.army_command.land_reserve_battles.sort_unstable();
        w.army_command.land_reserve_battles.dedup();
    }
}

pub fn land_reserve_previous_front(w: &World) -> Vec<u32> {
    let mut out = Vec::with_capacity(w.divisions.len());
    fill_land_reserve_previous_front(&w.divisions, &w.army_command.land_reserve_front, &mut out);
    out
}

pub fn state_land_reserves(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.army_command.land_reserve_front);
    b.vec(&mut w.army_command.land_reserve_battles);
    let front = &w.army_command.land_reserve_front;
    let mut valid = 0;
    visit_living(&w.divisions, front, |_, p| {
        if (p as usize) < w.controller.len() {
            valid += 1;
        }
    });
    if valid != front.len() || front.windows(2).any(|r| !matches!(r,[a,b] if a.0<b.0)) {
        b.fail("invalid land battle reserve identities");
    }
    if w.army_command.land_reserve_battles.windows(2).any(|r| !matches!(r, [a, b] if a < b))
        || w.army_command.land_reserve_battles.iter().any(|&p| w.st.land.get(p as usize) != Some(&true))
    {
        b.fail("invalid active land reserve battles");
    }
}
