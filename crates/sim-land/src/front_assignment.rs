use aoww_types::CountryId;
use aoww_world::{NO_HOP, NONE, World};
use std::collections::BTreeMap;
/// Front lines: every division on a front gets a province of its owner's
/// border with the enemy as its order. Border provinces are sorted along the
/// border's longer extent and so are the divisions (by where they are), then
/// dealt out evenly, so the line is covered end to end without crossing paths.
pub fn assign_fronts(w: &mut World) {
    let st = &*w.st;
    let mut groups: Vec<(u16, u16)> =
        w.divisions.iter().filter(|d| d.manual && d.front != NONE).map(|d| (d.owner.raw(), d.front.raw())).collect();
    if groups.is_empty() {
        return;
    }
    groups.sort_unstable();
    groups.dedup();
    let mut owner_active = vec![false; w.alive.len()];
    for &(owner, _) in &groups {
        if let Some(slot) = owner_active.get_mut(owner as usize) {
            *slot = true;
        }
    }
    let mut borders: Vec<Vec<u32>> = vec![Vec::new(); groups.len()];
    let controller = &w.controller;
    for (p, &owner) in controller.iter().enumerate() {
        if !st.land.get(p).copied().unwrap_or(false) {
            continue;
        }
        if !owner_active.get(owner.index()).copied().unwrap_or(false) {
            continue;
        }
        let start = groups.partition_point(|&(o, _)| o < owner.raw());
        let end = start + groups.get(start..).map_or(0, |tail| tail.partition_point(|&(o, _)| o == owner));
        if end - start == 1 {
            if let Some(&(_, enemy)) = groups.get(start)
                && st.map.neighbors(p).iter().any(|&q| {
                    controller.get(q as usize).copied() == Some(aoww_types::CountryId(enemy))
                        && st.land.get(q as usize).copied().unwrap_or(false)
                })
                && let Some(b) = borders.get_mut(start)
            {
                b.push(aoww_types::cast::to_u32(p));
            }
        } else if let Some(group_slice) = groups.get(start..end) {
            for &q in st.map.neighbors(p) {
                let qu = q as usize;
                if !st.land.get(qu).copied().unwrap_or(false) {
                    continue;
                }
                let Some(&enemy) = controller.get(qu) else { continue };
                if enemy == owner {
                    continue;
                }
                if let Ok(rel) = group_slice.binary_search_by_key(&enemy, |&(_, e)| aoww_types::CountryId(e)) {
                    let idx = start + rel;
                    if let Some(b) = borders.get_mut(idx)
                        && b.last().copied() != Some(aoww_types::cast::to_u32(p))
                    {
                        b.push(aoww_types::cast::to_u32(p));
                    }
                }
            }
        }
    }
    let mut members_by_group: Vec<Vec<usize>> = vec![Vec::new(); groups.len()];
    for (i, d) in w.divisions.iter().enumerate() {
        if d.front != NONE
            && let Ok(idx) = groups.binary_search(&(d.owner.raw(), d.front.raw()))
            && let Some(m) = members_by_group.get_mut(idx)
        {
            m.push(i);
        }
    }
    // Engine rule (docs/land.md#front-segments): a front whose border falls apart into stretches that
    // the owner's own land does not connect (an exclave, a pocket) is held stretch by stretch. A
    // division takes a place on the stretch it can reach over its own land, so a front never sends
    // divisions marching through the enemy to the far side of a corridor.
    let mut components: BTreeMap<u16, Vec<u32>> = BTreeMap::new();
    for ((owner, enemy), (border, members)) in groups.into_iter().zip(borders.into_iter().zip(members_by_group)) {
        if border.is_empty() || !w.alive.get(enemy as usize).copied().unwrap_or(false) {
            // No border (yet, or any more): hold where they are.
            for &i in &members {
                if let Some(d) = w.divisions.get_mut(i) {
                    d.order = NO_HOP;
                }
            }
            continue;
        }
        let component = components.entry(owner).or_insert_with(|| own_land_components(st, &w.controller, CountryId(owner)));
        let label = |p: u32| component.get(p as usize).copied().unwrap_or(NO_COMPONENT);
        let mut stretches: BTreeMap<u32, (Vec<u32>, Vec<usize>)> = BTreeMap::new();
        for &p in &border {
            stretches.entry(label(p)).or_default().0.push(p);
        }
        // Divisions standing where no stretch is reachable over their own land (cut off, or on
        // land they do not control) keep the whole line, as before this rule.
        let mut stray = Vec::new();
        for i in members {
            let at = w.divisions.get(i).map_or(NO_COMPONENT, |d| label(d.loc));
            match stretches.get_mut(&at) {
                Some(stretch) if at != NO_COMPONENT => stretch.1.push(i),
                _ => stray.push(i),
            }
        }
        for (_, (mut stretch, mut held_by)) in stretches {
            spread_along(st, &mut w.divisions, &mut stretch, &mut held_by);
        }
        if !stray.is_empty() {
            let mut border = border;
            spread_along(st, &mut w.divisions, &mut border, &mut stray);
        }
    }
}

const NO_COMPONENT: u32 = u32::MAX;

/// Connected stretches of the land `owner` controls: a label per province, `NO_COMPONENT` elsewhere.
fn own_land_components(st: &aoww_world::Static, controller: &[CountryId], owner: CountryId) -> Vec<u32> {
    let mine = |p: usize| st.land.get(p).copied().unwrap_or(false) && controller.get(p).copied() == Some(owner);
    let mut label = vec![NO_COMPONENT; controller.len()];
    let mut next = 0u32;
    let mut queue = Vec::new();
    for start in 0..controller.len() {
        if !mine(start) || label.get(start).copied() != Some(NO_COMPONENT) {
            continue;
        }
        if let Some(slot) = label.get_mut(start) {
            *slot = next;
        }
        queue.push(start);
        while let Some(p) = queue.pop() {
            for &q in st.map.neighbors(p) {
                let q = q as usize;
                if mine(q)
                    && let Some(slot) = label.get_mut(q)
                    && *slot == NO_COMPONENT
                {
                    *slot = next;
                    queue.push(q);
                }
            }
        }
        next += 1;
    }
    label
}

/// Spreads `members` evenly along `border`, both ordered along the border's longer axis.
fn spread_along(st: &aoww_world::Static, divisions: &mut [aoww_world::types::Division], border: &mut [u32], members: &mut [usize]) {
    if border.is_empty() || members.is_empty() {
        return;
    }
    let pos = |p: u32| st.map.centroid.get(p as usize).copied().unwrap_or((0.0, 0.0));
    let (xs, ys): (Vec<f32>, Vec<f32>) = border.iter().map(|&p| pos(p)).unzip();
    let span = |v: &[f32]| v.iter().cloned().fold(f32::MIN, f32::max) - v.iter().cloned().fold(f32::MAX, f32::min);
    let along_x = span(&xs) >= span(&ys);
    let key = |p: u32| {
        let (x, y) = pos(p);
        if along_x { x } else { y }
    };
    border.sort_by(|&a, &b| key(a).total_cmp(&key(b)).then(a.cmp(&b)));
    members.sort_by(|&a, &b| match (divisions.get(a), divisions.get(b)) {
        (Some(da), Some(db)) => key(da.loc).total_cmp(&key(db.loc)).then(da.id.cmp(&db.id)),
        _ => std::cmp::Ordering::Equal,
    });
    let (n, m) = (members.len(), border.len());
    for (k, &i) in members.iter().enumerate() {
        if let Some(&target) = border.get(k * m / n)
            && let Some(d) = divisions.get_mut(i)
        {
            d.order = target;
        }
    }
}
