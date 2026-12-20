//! AI orders and theatre assignment.
use super::{
    AI_BUSY_NS, AI_MAX_DEPTH, CORE_PULL, CROWD_CAP, FRONTAGE, FULL, HashMap, IndexedParallelIterator, Instant, IntoParallelIterator,
    IntoParallelRefIterator, IntoParallelRefMutIterator, NO_HOP, NONE, ParallelIterator, RAIL_LAND, RefCell, THEATRE_REACH, THREAT_PULL,
    UNREACHED, World, crowd_penalty, fan_hop, is_front, spill_hop, theatres,
};
use crate::sim::CountryId;
use crate::sim::intel_operation_effects::ai_coordinated_strike_command;
use crate::sim::volunteers::volunteer_belligerent;
use crate::sim::world_army::plan_orders;

/// Theatres: each AI country at war splits its army between its enemies,
/// in proportion to the border with each plus the enemy's army, and marks
/// every division with the enemy it faces (`front`). Divisions stay put in
/// their theatre while it is not over-staffed; the surplus of one goes to
/// the theatre short of troops, nearest first. Without this the flow field
/// keeps an army on the front it happens to be at, however quiet, while a
/// distant new front (the Soviet Union's border with Latvia, with the army
/// in the Far East) is overrun.
///
/// Returns (owner, enemy, hops to the border with the enemy over the
/// owner's land), sorted by (owner, enemy).
pub(super) fn assign_theatres(w: &mut World) -> (Vec<(u16, u16, Vec<u16>)>, Option<std::collections::HashSet<u32>>) {
    let st = w.st.clone();
    let n = w.controller.len();
    let nc = st.n_countries;
    let sailing_ids: Option<std::collections::HashSet<u32>> =
        (!w.logistics.transit.sailings.is_empty()).then(|| w.logistics.transit.sailings.iter().map(|s| s.division).collect());
    let mut army = vec![0u32; nc];
    for d in &w.divisions {
        if d.strength > 0
            && let Some(slot) = army.get_mut(d.owner.index())
        {
            *slot += 1;
        }
    }
    // Border provinces per (owner, enemy), plus per-country hash of owned land provinces and RAIL_LAND flags.
    let mut pairs: Vec<(u16, u16, u32)> = Vec::new();
    let mut land_rail_hash = vec![0xcbf2_9ce4_8422_2325u64; nc];
    for (p, &c) in w.controller.iter().enumerate().take(n) {
        if !st.land.get(p).copied().unwrap_or(false) || c == NONE || !w.wars.any(c.raw()) {
            continue;
        }
        if let Some(slot) = land_rail_hash.get_mut(c.index()) {
            let mut h = *slot;
            h ^= ((p as u64) << 1) | u64::from(w.logistics.rail_connected.get(p).copied() == Some(RAIL_LAND));
            h = h.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            h ^= h >> 30;
            *slot = h;
        }
        for &q in st.map.neighbors(p) {
            if let Some(&e) = w.controller.get(q as usize)
                && st.land.get(q as usize).copied().unwrap_or(false)
                && w.wars.at_war(c.raw(), e.raw())
            {
                pairs.push((c.raw(), e.raw(), aoww_types::cast::to_u32(p)));
            }
        }
    }
    pairs.sort_unstable();
    pairs.dedup();
    let mut groups: Vec<(u16, u16, Vec<u32>)> = Vec::new();
    for (c, e, p) in pairs {
        match groups.last_mut() {
            Some(g) if g.0 == c && g.1 == e => g.2.push(p),
            _ => groups.push((c, e, vec![p])),
        }
    }
    // Travel time to the border: a step along the owner's railway network
    // costs 1, a march `MARCH_COST` (see `RAIL_SPEEDUP`), so armies far
    // away take the train instead of walking across Siberia.
    let mut theatres: Vec<(u16, u16, Vec<u16>)> = Vec::with_capacity(groups.len());
    let mut misses: Vec<usize> = Vec::new();
    for (idx, (c, e, border)) in groups.iter().enumerate() {
        if let Some((h, cached_border, dist)) = w.army_command.theatre_distance_cache.get(&(*c, *e))
            && *h == land_rail_hash.get(*c as usize).copied().unwrap_or(0)
            && cached_border == border
        {
            theatres.push((*c, *e, dist.clone()));
        } else {
            theatres.push((*c, *e, Vec::new()));
            misses.push(idx);
        }
    }
    if !misses.is_empty() {
        let controller = &w.controller;
        let rail = &w.logistics.rail_connected;
        let compute_miss = |&idx: &usize| {
            let (c, _, border) = groups.get(idx)?;
            Some((idx, theatres::border_distance(&st, controller, rail, CountryId(*c), border)))
        };
        let computed: Vec<(usize, Vec<u16>)> =
            if rayon::current_num_threads() > 1 && aoww_types::parallel::AI_BORDER_MISSES.open(misses.len()) {
                misses.par_iter().filter_map(compute_miss).collect()
            } else {
                misses.iter().filter_map(compute_miss).collect()
            };
        for (idx, dist) in computed {
            if let Some((c, e, border)) = groups.get(idx) {
                let hash = land_rail_hash.get(*c as usize).copied().unwrap_or(0);
                w.army_command.theatre_distance_cache.insert((*c, *e), (hash, border.clone(), dist.clone()));
            }
            if let Some(t) = theatres.get_mut(idx) {
                t.2 = dist;
            }
        }
    }
    w.army_command.theatre_distance_cache.retain(|k, _| groups.binary_search_by_key(k, |g| (g.0, g.1)).is_ok());

    // Per country: quotas, then keep, release surplus, fill deficits. A
    // country's assignment reads and changes only its own divisions, so the
    // countries are worked out in parallel on the unchanged divisions and
    // their changes applied afterwards.
    let flight_ids: Option<std::collections::HashSet<u32>> = (!w.air.airborne_runtime.flights.is_empty()).then(|| {
        w.air.airborne_runtime.flights.iter().filter(|f| !f.arrived && f.wings.iter().any(|w| w.phase != 3)).map(|f| f.division).collect()
    });
    let mut by_owner: Vec<Vec<usize>> = vec![Vec::new(); nc];
    for (i, d) in w.divisions.iter().enumerate() {
        if !d.manual
            && d.strength > 0
            && !sailing_ids.as_ref().is_some_and(|s| s.contains(&d.id))
            && !flight_ids.as_ref().is_some_and(|f| f.contains(&d.id))
            && let Some(bucket) = by_owner.get_mut(d.owner.index())
        {
            bucket.push(i);
        }
    }
    // The theatres of each country: (country, start, end) into `theatres`.
    let mut spans: Vec<(u16, usize, usize)> = Vec::new();
    let mut t = 0;
    while let Some(&(c, _, _)) = theatres.get(t) {
        let end = t + theatres.get(t..).map_or(0, |tail| tail.iter().take_while(|x| x.0 == c).count());
        spans.push((c, t, end));
        t = end;
    }
    /// A division's new theatre; `home` set when it is shipped to the capital.
    struct Assignment {
        division: usize,
        front: u16,
        home: Option<u32>,
    }
    let world: &World = w;
    let theatres_ref = &theatres;
    let groups_ref = &groups;
    let army_ref = &army;
    let by_owner_ref = &by_owner;
    let changes: Vec<Assignment> = spans
        .par_iter()
        .flat_map_iter(|&(c, t, end)| {
            let mut out: Vec<Assignment> = Vec::new();
            let mine = by_owner_ref.get(c as usize).map_or(&[][..], Vec::as_slice);
            let local = theatres_ref.get(t..end).unwrap_or(&[]);
            let weight: Vec<u64> = groups_ref
                .get(t..end)
                .unwrap_or(&[])
                .iter()
                .map(|g| g.2.len() as u64 + army_ref.get(g.1 as usize).copied().unwrap_or(0) as u64)
                .collect();
            let total: u64 = weight.iter().sum::<u64>().max(1);
            let quota: Vec<usize> = weight.iter().map(|&w| aoww_types::cast::to_usize(mine.len() as u64 * w / total)).collect();
            let slot = |e: u16| local.iter().position(|x| x.1 == e);
            let mut count = vec![0usize; local.len()];
            let mut free: Vec<usize> = Vec::new();
            for &i in mine {
                // Kept up to a quarter over quota: quotas move with the border
                // every day, and re-sending armies back and forth over each
                // small change left them on the road instead of at either front.
                let Some(div) = world.divisions.get(i) else { continue };
                match slot(div.front.raw()) {
                    Some(k)
                        if count.get(k).copied().unwrap_or(usize::MAX) < quota.get(k).copied().unwrap_or(0) * 5 / 4 + 1
                            && local.get(k).and_then(|x| x.2.get(div.loc as usize)).copied() != Some(UNREACHED) =>
                    {
                        if let Some(slot) = count.get_mut(k) {
                            *slot += 1;
                        }
                    }
                    _ => free.push(i),
                }
            }
            // Deficits, the most short-handed first; each takes the nearest free divisions.
            let mut order: Vec<usize> = (0..local.len()).collect();
            order.sort_by_key(|&k| {
                let cnt = count.get(k).copied().unwrap_or(0);
                let q = quota.get(k).copied().unwrap_or(0).max(1);
                (cnt * 1000 / q, k)
            });
            for k in order {
                let need = quota.get(k).copied().unwrap_or(0).saturating_sub(count.get(k).copied().unwrap_or(0));
                if need == 0 || free.is_empty() {
                    continue;
                }
                let Some(entry) = local.get(k) else { continue };
                let tf = &entry.2;
                free.sort_by_key(|&i| {
                    world.divisions.get(i).map_or((UNREACHED, u32::MAX), |d| (tf.get(d.loc as usize).copied().unwrap_or(UNREACHED), d.id))
                });
                let reachable = free
                    .iter()
                    .take_while(|&&i| world.divisions.get(i).and_then(|d| tf.get(d.loc as usize)).copied() != Some(UNREACHED))
                    .count();
                let take = need.min(reachable);
                for i in free.drain(..take) {
                    out.push(Assignment { division: i, front: entry.1, home: None });
                }
                // Cut off by sea (an army left on a conquered island or
                // peninsula): shipped home to the capital, arriving disorganised.
                let cap = world.capital.get(c as usize).copied().unwrap_or(aoww_types::ProvinceId(u32::MAX));
                if need > take && cap != u32::MAX && tf.get(cap.index()).copied() != Some(UNREACHED) {
                    let ship = (need - take).min(free.len() - (reachable - take));
                    for i in free.drain(reachable - take..reachable - take + ship) {
                        out.push(Assignment { division: i, front: entry.1, home: Some(cap.raw()) });
                    }
                }
            }
            // The rest: the theatre they are closest to.
            for i in free {
                let Some(div) = world.divisions.get(i) else { continue };
                let loc = div.loc as usize;
                let front = local
                    .iter()
                    .min_by_key(|x| (x.2.get(loc).copied().unwrap_or(UNREACHED), x.1))
                    .filter(|x| x.2.get(loc).copied() != Some(UNREACHED))
                    .map_or(NONE, |x| x.1);
                out.push(Assignment { division: i, front, home: None });
            }
            out
        })
        .collect();
    for a in changes {
        let Some(d) = w.divisions.get_mut(a.division) else { continue };
        d.front = aoww_types::CountryId(a.front);
        if let Some(cap) = a.home {
            d.loc = cap;
            d.next = NO_HOP;
            d.progress_m = 0;
            d.org = 0;
        }
    }
    // Countries at peace: nothing to assign.
    for d in w
        .divisions
        .iter_mut()
        .filter(|d| !d.manual && !w.wars.any(d.owner.raw()) && !sailing_ids.as_ref().is_some_and(|s| s.contains(&d.id)))
    {
        d.front = aoww_types::CountryId(NONE);
    }
    (theatres, sailing_ids)
}

/// Flow-field AI. For every country at war, one multi-source shortest-path
/// search over its own land starts from all its front provinces, each seeded
/// with a crowding penalty (3 hops per division already there). The field
/// then holds, for every friendly province, `hops + 3 * crowding` to the best
/// front: the same score a per-division search would minimise, computed once
/// per country instead of once per division. Divisions step to the
/// neighbour with the lowest value.
///
/// Countries run in parallel; each writes only its own provinces' entries,
/// and each search is sequential, so results do not depend on the threads.
pub(super) fn ai(w: &mut World) {
    for owner in 0..aoww_types::cast::to_u16(w.st.n_countries) {
        if w.session.human_country != Some(owner)
            && let Some(command) = ai_coordinated_strike_command(w, CountryId(owner))
        {
            // AI opportunities are best-effort; another order may invalidate them.
            let _ = crate::sim::world_commands::apply_commands(w, &[command]);
        }
    }
    plan_orders(w);
    let (theatres, sailing_ids) = crate::sim::world_ai::assign_theatres(w);
    let has_volunteers = w.army_command.volunteer_deployments.iter().any(|r| r.phase == 1);
    let receivers: Option<HashMap<u32, u16>> = has_volunteers.then(|| {
        w.divisions
            .iter()
            .filter_map(|d| {
                let b = volunteer_belligerent(w, d);
                (b != d.owner).then_some((d.id, b))
            })
            .collect()
    });
    thread_local! {
        static BUCKETS: RefCell<Vec<Vec<u32>>> = const { RefCell::new(Vec::new()) };
        static LOCAL_FIELD: RefCell<Vec<u16>> = const { RefCell::new(Vec::new()) };
    }
    let st = &*w.st;
    let n = w.controller.len();
    let controller = w.controller.as_slice();
    let crowd = w.combat.prov_divs.as_slice();
    let wars = &w.wars;
    // Divisions marching into each province count towards its crowding
    // too; otherwise a whole army heads for an empty front province, finds
    // it crowded on arrival, falls back, and repeats forever.
    let mut heading = vec![0u32; n];
    for d in &w.divisions {
        if d.strength > 0
            && d.next != NO_HOP
            && let Some(slot) = heading.get_mut(d.next as usize)
        {
            *slot += 1;
        }
    }

    // Land provinces of each country at war, grouped by country (CSR).
    let nc = st.n_countries;
    let mut start = vec![0u32; nc + 1];
    for (p, &c) in controller.iter().enumerate().take(n) {
        if st.land.get(p).copied().unwrap_or(false)
            && c != NONE
            && wars.any(c.raw())
            && let Some(slot) = start.get_mut(c.index() + 1)
        {
            *slot += 1;
        }
    }
    let mut acc = 0u32;
    for s in &mut start {
        acc += *s;
        *s = acc;
    }
    let mut fill = start.clone();
    let mut provinces = vec![0u32; start.get(nc).copied().unwrap_or(0) as usize];
    for (p, &c) in controller.iter().enumerate().take(n) {
        if st.land.get(p).copied().unwrap_or(false)
            && c != NONE
            && wars.any(c.raw())
            && let Some(f) = fill.get_mut(c.index())
            && let Some(slot) = provinces.get_mut(*f as usize)
        {
            *slot = aoww_types::cast::to_u32(p);
            *f += 1;
        }
    }

    let t = Instant::now();
    w.combat.field.fill(UNREACHED);
    // Country `c` reads and writes only the entries of its own provinces, so each task works on a
    // thread-local scratch field and returns just its own values; they are merged after the join.
    let country_fields: Vec<Vec<(u32, u16)>> = (0..nc)
        .into_par_iter()
        .filter_map(|c| {
            let s0 = start.get(c).copied()? as usize;
            let s1 = start.get(c + 1).copied()? as usize;
            (s1 > s0).then_some((c, s0, s1))
        })
        .map(|(c, s0, s1)| {
            BUCKETS.with(|b| {
                LOCAL_FIELD.with(|scratch| {
                    let buckets = &mut *b.borrow_mut();
                    let scratch = &mut *scratch.borrow_mut();
                    if scratch.len() != n {
                        scratch.clear();
                        scratch.resize(n, UNREACHED);
                    }
                    let owned = provinces.get(s0..s1).unwrap_or(&[]);
                    let max = AI_MAX_DEPTH as usize + crowd_penalty(CROWD_CAP) as usize + THREAT_PULL as usize + CORE_PULL as usize;
                    if buckets.len() <= max {
                        buckets.resize_with(max + 1, Vec::new);
                    }
                    for &p in owned {
                        let p = p as usize;
                        if is_front(st, wars, controller, p) {
                            // Crowded fronts repel. Fronts facing enemy stacks attract
                            // (defend where the enemy concentrates), and so do fronts
                            // facing undefended enemy provinces (attack where it is weak).
                            let c_raw = controller.get(p).map_or(NONE, |c| c.raw());
                            let enemies = st
                                .map
                                .neighbors(p)
                                .iter()
                                .filter(|&&q| controller.get(q as usize).is_some_and(|&qc| wars.at_war(c_raw, qc.raw())));
                            let threat: u32 = enemies.clone().map(|&q| crowd.get(q as usize).copied().unwrap_or(0)).sum();
                            let opening = enemies.clone().any(|&q| crowd.get(q as usize).copied().unwrap_or(0) == 0);
                            let pull = (2 * threat).min(THREAT_PULL).max(if opening { THREAT_PULL / 2 } else { 0 });
                            // The homeland under threat comes first: otherwise two
                            // armies march past each other into undefended land and
                            // each takes the other's capital.
                            let core = if threat > 0 && st.orig_owner.get(p).is_some_and(|o| o.index() == c) { CORE_PULL } else { 0 };
                            let cp = crowd.get(p).copied().unwrap_or(0);
                            let hp = heading.get(p).copied().unwrap_or(0);
                            let v = (crowd_penalty(cp + hp) + THREAT_PULL + CORE_PULL - pull - core) as usize;
                            if let Some(slot) = scratch.get_mut(p) {
                                *slot = aoww_types::cast::to_u16(v);
                            }
                            if let Some(bucket) = buckets.get_mut(v) {
                                bucket.push(aoww_types::cast::to_u32(p));
                            }
                        }
                    }
                    // Dial's algorithm: unit edge weights, small integer keys.
                    for v in 0..=max {
                        while let Some(p) = buckets.get_mut(v).and_then(Vec::pop) {
                            let p = p as usize;
                            if scratch.get(p).copied().unwrap_or(UNREACHED) as usize != v || v >= max {
                                continue;
                            }
                            for &q in st.map.neighbors(p) {
                                let q = q as usize;
                                if controller.get(q).is_some_and(|qc| qc.index() == c)
                                    && st.land.get(q).copied().unwrap_or(false)
                                    && scratch.get(q).copied().unwrap_or(0) as usize > v + 1
                                {
                                    if let Some(slot) = scratch.get_mut(q) {
                                        *slot = aoww_types::cast::to_u16(v + 1);
                                    }
                                    if let Some(bucket) = buckets.get_mut(v + 1) {
                                        bucket.push(aoww_types::cast::to_u32(q));
                                    }
                                }
                            }
                        }
                    }
                    // Hand back this country's values and leave the scratch field clean for the next task.
                    owned
                        .iter()
                        .filter_map(|&p| {
                            let slot = scratch.get_mut(p as usize)?;
                            let v = std::mem::replace(slot, UNREACHED);
                            (v != UNREACHED).then_some((p, v))
                        })
                        .collect()
                })
            })
        })
        .collect();
    for (p, v) in country_fields.into_iter().flatten() {
        if let Some(slot) = w.combat.field.get_mut(p as usize) {
            *slot = v;
        }
    }

    let field = w.combat.field.as_slice();
    // Rank of each division within its province (divisions are sorted by
    // location). A flow field moves a whole stack as one: it steps to the
    // lowest neighbour, which then is the crowded one, and back the next
    // day. So divisions beyond the combat width of a crowded front spill
    // over to the best neighbour instead, and spread along the line.
    let width = aoww_types::cast::to_u32(FRONTAGE / FULL as i64);
    let mut rank = vec![0u32; w.divisions.len()];
    let mut prev: Option<(u32, aoww_types::CountryId)> = None;
    let mut cur_rank = 0u32;
    for (d, r) in w.divisions.iter().zip(rank.iter_mut()) {
        if prev == Some((d.loc, d.owner)) {
            cur_rank += 1;
        } else {
            cur_rank = 0;
            prev = Some((d.loc, d.owner));
        }
        *r = cur_rank;
    }
    let in_front = &w.combat.in_front;
    let theatres = &theatres;
    w.divisions.par_iter_mut().zip(rank.par_iter()).with_min_len(1024).for_each(|(d, &rank)| {
        if sailing_ids.as_ref().is_some_and(|s| s.contains(&d.id)) {
            return;
        }
        let belligerent = receivers.as_ref().and_then(|m| m.get(&d.id).copied()).unwrap_or(d.owner.raw());
        let theatre = (d.front != NONE)
            .then(|| theatres.binary_search_by_key(&(belligerent, d.front), |t| (t.0, aoww_types::CountryId(t.1))).ok())
            .flatten()
            .and_then(|i| theatres.get(i).map(|t| t.2.as_slice()));
        if d.manual {
            // Player-commanded: routed by `plan_orders`.
        } else if let Some(tf) = theatre.filter(|tf| tf.get(d.loc as usize).is_some_and(|&v| v > THEATRE_REACH)) {
            // Sent to another theatre: march there by its distance field.
            let committed = d.next != NO_HOP
                && d.progress_m > 0
                && controller.get(d.next as usize).copied() == Some(aoww_types::CountryId(belligerent));
            if !committed {
                let next = fan_hop(st, tf, controller, d.loc, CountryId(belligerent), rank);
                if next != d.next {
                    d.next = next;
                    d.progress_m = 0;
                }
            }
        } else if d.strength > 0 && wars.any(belligerent) {
            // A march already under way continues while it still leads downhill;
            // re-routing every day would throw away progress on large provinces.
            // Once under way it finishes the step as long as the target is still
            // reachable: crowding moves the field values up and down daily, and
            // a march restarted every day never crosses a large province.
            let next_field = field.get(d.next as usize).copied().unwrap_or(UNREACHED);
            let loc_field = field.get(d.loc as usize).copied().unwrap_or(UNREACHED);
            let committed = d.next != NO_HOP
                && controller.get(d.next as usize).copied() == Some(aoww_types::CountryId(belligerent))
                && next_field != UNREACHED
                && (d.progress_m > 0 || next_field < loc_field);
            if !committed {
                let mut next = if rank >= width && in_front.get(d.loc as usize).copied().unwrap_or(false) {
                    spill_hop(st, field, controller, d.loc, CountryId(belligerent), rank)
                } else {
                    fan_hop(st, field, controller, d.loc, CountryId(belligerent), rank)
                };
                // Within its theatre, it stays there.
                if let Some(tf) = theatre
                    && next != NO_HOP
                    && tf.get(next as usize).is_some_and(|&v| v > THEATRE_REACH)
                {
                    next = NO_HOP;
                }
                if next != d.next {
                    d.next = next;
                    d.progress_m = 0;
                }
            }
        }
    });
    AI_BUSY_NS.fetch_add(
        u64::try_from(t.elapsed().as_nanos()).unwrap_or(u64::MAX) * rayon::current_num_threads() as u64,
        std::sync::atomic::Ordering::Relaxed,
    );
}
