//! Drawn battle plans, as in the game (wiki "Battle plan"): a front line the
//! assigned divisions hold, offensive lines and spearheads drawn from it that
//! they advance to when the plans are executed, and fallback lines behind it.
//!
//! - A **front** or **fallback** line holds the divisions assigned to it; the
//!   divisions deploy along it once the plans are executed.
//! - An **offensive** line (objective line) or a **spearhead** (a route one
//!   province wide) hangs off a front line; when it is started the front's
//!   divisions advance to it, and once every province of it is ours it becomes
//!   the new front line. Several can be chained; each needs its own execution.
use crate::LandCommandError;
use aoww_types::{CountryId, NONE};
use aoww_world::state::battle_plan::LineKind as WorldLineKind;
pub use aoww_world::state::battle_plan::LineKind;
use aoww_world::types::{BattlePlan, Division, NO_SLOT};
use aoww_world::{NO_HOP, Static, World};
use std::collections::HashMap;

/// The longest line a plan may have, in provinces.
const MAX_PATH: usize = 600;

/// One step of an advance forecast: the day it is expected to be reached and
/// the enemy provinces taken by then.
#[derive(Debug, Clone)]
pub struct ForecastStep {
    pub day: u32,
    pub provinces: Vec<u32>,
}

fn for_divisions(w: &mut World, owner: CountryId, ids: &[u32], mut f: impl FnMut(&mut Division)) {
    for d in &mut w.divisions {
        if d.owner == owner && ids.contains(&d.id) {
            f(d);
        }
    }
}

/// The fewest-hop land route from `from` to `to` (both included).
fn land_route(st: &Static, n: usize, from: u32, to: u32) -> Option<Vec<u32>> {
    if !st.land.get(from as usize).copied().unwrap_or(false) || !st.land.get(to as usize).copied().unwrap_or(false) {
        return None;
    }
    let mut prev = vec![u32::MAX; n];
    let mut queue = std::collections::VecDeque::from([from]);
    if let Some(slot) = prev.get_mut(from as usize) {
        *slot = from;
    }
    while let Some(p) = queue.pop_front() {
        if p == to {
            let mut route = vec![to];
            let mut at = to;
            while at != from {
                at = prev.get(at as usize).copied().unwrap_or(u32::MAX);
                route.push(at);
            }
            route.reverse();
            return Some(route);
        }
        for &q in st.map.neighbors(p as usize) {
            if prev.get(q as usize).copied() == Some(u32::MAX)
                && st.land.get(q as usize).copied().unwrap_or(false)
                && let Some(slot) = prev.get_mut(q as usize)
            {
                *slot = p;
                queue.push_back(q);
            }
        }
    }
    None
}

/// Where a division on a line stands: with the plans executing, the
/// province of the line it holds; an advance sends it to the next province
/// of the objective that is not ours yet.
fn advance_targets(controller: &[CountryId], plan: &BattlePlan) -> Vec<u32> {
    let ours = |q: u32| controller.get(q as usize).map(|c| c.raw()) == Some(plan.owner);
    match plan.kind {
        // A narrow route: everyone marches on the first province of it
        // that is not ours yet.
        LineKind::Spearhead => plan.path.iter().copied().find(|&q| !ours(q)).into_iter().collect(),
        _ => {
            let open: Vec<u32> = plan.path.iter().copied().filter(|&q| !ours(q)).collect();
            if open.is_empty() { plan.path.clone() } else { open }
        }
    }
}

/// Resolve a player's drawing before issuing its command; this never assigns divisions.
pub fn preview_battle_plan_path(
    w: &World,
    owner: CountryId,
    kind: LineKind,
    points: &[u32],
    parent: Option<u32>,
) -> Result<Vec<u32>, String> {
    if owner.index() >= w.st.n_countries
        || points.is_empty()
        || points.len() > MAX_PATH
        || points.iter().any(|&p| !w.st.land.get(p as usize).copied().unwrap_or(false))
    {
        return Err("select 1..600 valid land provinces".into());
    }
    let path = if kind == LineKind::AreaDefense {
        let mut area = points.to_vec();
        area.sort_unstable();
        area.dedup();
        area
    } else if points.len() == 1 && kind.is_advance() {
        points.to_vec()
    } else {
        plan_path(w, points).ok_or("drawing has no connected land route or exceeds 600 provinces")?
    };
    if matches!(kind, LineKind::Fallback | LineKind::AreaDefense)
        && path.iter().any(|&p| w.controller.get(p as usize).map(|c| c.raw()) != Some(owner.raw()))
    {
        return Err("fallback and area defense require controlled provinces".into());
    }
    if kind.is_advance() {
        let parent = match parent {
            Some(id) => w
                .army_command
                .battle_plans
                .iter()
                .find(|p| p.id == id && p.owner == owner && matches!(p.kind, LineKind::Front | LineKind::Offensive))
                .map(|p| p.id),
            None => path.first().and_then(|&p0| nearest_line(w, owner, p0)),
        };
        if parent.is_none() {
            return Err("advance requires your front or offensive parent line".into());
        }
    } else if parent.is_some() {
        return Err("only an advance accepts a parent line".into());
    }
    Ok(path)
}

/// The ids of `owner`'s battle plans whose line passes through `province`.
pub fn plans_through(w: &World, owner: CountryId, province: u32) -> Vec<u32> {
    w.army_command.battle_plans.iter().filter(|p| p.owner == owner && p.path.contains(&province)).map(|p| p.id).collect()
}

/// The front or fallback line an advance hangs off, following the chain.
pub fn plan_root(w: &World, plan_id: u32) -> Option<&BattlePlan> {
    let mut plan = w.army_command.battle_plans.iter().find(|p| p.id == plan_id)?;
    for _ in 0..w.army_command.battle_plans.len() {
        match plan.parent.and_then(|id| w.army_command.battle_plans.iter().find(|p| p.id == id)) {
            Some(p) => plan = p,
            None => break,
        }
    }
    Some(plan)
}

/// The line an advance drawn from `origin` should hang off: the owner's
/// front line (or offensive line) nearest to it, within a few provinces.
pub fn nearest_line(w: &World, owner: CountryId, origin: u32) -> Option<u32> {
    const REACH: usize = 3;
    let mut best: Option<(usize, u32)> = None;
    for plan in w.army_command.battle_plans.iter().filter(|p| p.owner == owner && matches!(p.kind, LineKind::Front | LineKind::Offensive)) {
        let mut seen: std::collections::HashSet<u32> = std::collections::HashSet::from([origin]);
        let mut layer = vec![origin];
        for depth in 0..=REACH {
            if layer.iter().any(|q| plan.path.contains(q)) {
                if best.is_none_or(|(d, id)| (depth, plan.id) < (d, id)) {
                    best = Some((depth, plan.id));
                }
                break;
            }
            let mut next = Vec::new();
            for &a in &layer {
                for &q in w.st.map.neighbors(a as usize) {
                    if w.st.land.get(q as usize).copied().unwrap_or(false) && seen.insert(q) {
                        next.push(q);
                    }
                }
            }
            layer = next;
        }
    }
    best.map(|(_, id)| id)
}

/// A coarse forecast of an advance, layer by layer: each layer is the
/// enemy land one hop further from the line towards the plan's objective
/// provinces, and takes 2 days plus 3 more per enemy division for each of
/// the front's divisions. An estimate for planning, not a battle
/// simulation. Empty unless the plan is an advance, at war, with enemy
/// land beside its front line.
pub fn plan_forecast(w: &World, owner: CountryId, plan_id: u32) -> Vec<ForecastStep> {
    const MAX_LAYERS: usize = 16;
    let Some(plan) = w.army_command.battle_plans.iter().find(|p| p.id == plan_id && p.owner == owner && p.kind.is_advance()) else {
        return Vec::new();
    };
    let Some(root) = plan_root(w, plan_id) else { return Vec::new() };
    let st = &*w.st;
    let at_war = |c: u16| c != NONE && c != owner && w.wars.at_war(owner.raw(), c);
    let hostile =
        |q: u32| st.land.get(q as usize).copied().unwrap_or(false) && w.controller.get(q as usize).is_some_and(|c| at_war(c.raw()));
    let mut first: Vec<u32> = Vec::new();
    for &p in &root.path {
        first.extend(st.map.neighbors(p as usize).iter().copied().filter(|&q| hostile(q)));
    }
    first.sort_unstable();
    first.dedup();
    if first.is_empty() {
        return Vec::new();
    }
    // How far each enemy province is from the objective (multi-source).
    let objectives: Vec<u32> = plan.path.iter().copied().filter(|&q| hostile(q)).collect();
    let toward: Option<HashMap<u32, u32>> = (!objectives.is_empty()).then(|| {
        let mut dist: HashMap<u32, u32> = objectives.iter().map(|&t| (t, 0)).collect();
        let mut queue: std::collections::VecDeque<u32> = objectives.iter().copied().collect();
        while let Some(a) = queue.pop_front() {
            let d = dist.get(&a).copied().unwrap_or(0);
            for &q in st.map.neighbors(a as usize) {
                if hostile(q) && !dist.contains_key(&q) {
                    dist.insert(q, d + 1);
                    queue.push_back(q);
                }
            }
        }
        dist
    });
    let attackers = root.divisions.iter().filter(|id| w.divisions.iter().any(|d| d.id == **id && d.strength > 0)).count().max(1) as f32;
    let mut defenders: HashMap<u32, u32> = HashMap::new();
    for d in w.divisions.iter().filter(|d| d.strength > 0 && at_war(d.owner.raw())) {
        *defenders.entry(d.loc).or_default() += 1;
    }
    let closest = |set: &[u32]| toward.as_ref().map_or(0, |t| set.iter().filter_map(|q| t.get(q)).copied().min().unwrap_or(u32::MAX));
    let mut seen: std::collections::HashSet<u32> = first.iter().copied().collect();
    let mut layer = first;
    let mut steps = Vec::new();
    let mut day = w.day;
    let mut best = closest(&layer);
    for _ in 0..MAX_LAYERS {
        let cost = layer.iter().map(|q| 2.0 + 3.0 * *defenders.get(q).unwrap_or(&0) as f32 / attackers).fold(0.0f32, f32::max);
        day += aoww_types::cast::f32_to_u32(cost.ceil().max(1.0));
        steps.push(ForecastStep { day, provinces: layer.clone() });
        if !objectives.is_empty() && objectives.iter().all(|t| seen.contains(t) && steps.iter().any(|s| s.provinces.contains(t))) {
            break;
        }
        let mut next: Vec<u32> = Vec::new();
        for &a in &layer {
            for &q in st.map.neighbors(a as usize) {
                // With objectives, only provinces that bring them nearer keep the corridor.
                let in_corridor = toward.as_ref().is_none_or(|t| t.get(&q).is_some_and(|&d| d <= best));
                if hostile(q) && in_corridor && seen.insert(q) {
                    next.push(q);
                }
            }
        }
        if next.is_empty() {
            break;
        }
        next.sort_unstable();
        best = closest(&next).min(best);
        layer = next;
    }
    steps
}

/// A connected chain of the owner's provinces touching `enemy`. A full
/// line walks its entire border component; with `end`, it takes the
/// shortest chain along that component. Both forms stay on the frontier.
pub fn border_plan_path(w: &World, owner: CountryId, enemy: u16, anchor: u32, end: Option<u32>) -> Option<Vec<u32>> {
    if owner == enemy || enemy == NONE {
        return None;
    }
    let map = &w.st.map;
    let frontier: std::collections::HashSet<u32> = (1..aoww_types::cast::to_u32(w.controller.len()))
        .filter(|&p| {
            w.controller.get(p as usize).map(|c| c.raw()) == Some(owner.raw())
                && w.st.is_land(p as usize)
                && map
                    .neighbors(p as usize)
                    .iter()
                    .any(|&q| w.controller.get(q as usize).map(|c| c.raw()) == Some(enemy) && w.st.is_land(q as usize))
        })
        .collect();
    if frontier.is_empty() {
        return None;
    }
    let nearest = |probe: u32| -> Option<u32> {
        let &(x, y) = map.centroid.get(probe as usize)?;
        let width = map.width as f32;
        frontier.iter().copied().min_by(|&a, &b| {
            let dist = |p: u32| {
                let (px, py) = map.centroid.get(p as usize).copied().unwrap_or((0.0, 0.0));
                let dx = (px - x).abs().min(width - (px - x).abs());
                dx * dx + (py - y) * (py - y)
            };
            dist(a).total_cmp(&dist(b)).then(a.cmp(&b))
        })
    };
    let start = nearest(anchor)?;
    if let Some(end) = end {
        let finish = nearest(end)?;
        let mut prior = std::collections::HashMap::from([(start, start)]);
        let mut queue = std::collections::VecDeque::from([start]);
        while let Some(p) = queue.pop_front() {
            if p == finish {
                break;
            }
            let mut next: Vec<u32> = map.neighbors(p as usize).iter().copied().filter(|q| frontier.contains(q)).collect();
            next.sort_unstable();
            for q in next {
                if let std::collections::hash_map::Entry::Vacant(slot) = prior.entry(q) {
                    slot.insert(p);
                    queue.push_back(q);
                }
            }
        }
        if !prior.contains_key(&finish) {
            return None;
        }
        let mut path = vec![finish];
        while *path.last()? != start {
            let p = *prior.get(path.last()?)?;
            path.push(p);
        }
        path.reverse();
        return (path.len() >= 2 && path.len() <= MAX_PATH).then_some(path);
    }
    let mut visited = std::collections::HashSet::from([start]);
    let mut path = vec![start];
    let mut stack = vec![start];
    while let Some(&p) = stack.last() {
        let mut next: Vec<u32> =
            map.neighbors(p as usize).iter().copied().filter(|q| frontier.contains(q) && !visited.contains(q)).collect();
        next.sort_unstable();
        if let Some(q) = next.first().copied() {
            visited.insert(q);
            stack.push(q);
            path.push(q);
        } else {
            stack.pop();
            if let Some(&parent) = stack.last() {
                path.push(parent);
            }
        }
        if path.len() > MAX_PATH {
            return None;
        }
    }
    (visited.len() >= 2).then_some(path)
}

/// The province path through the clicked `points`, each leg the shortest
/// land route; `None` when a leg cannot be walked or the line is too long.
pub fn plan_path(w: &World, points: &[u32]) -> Option<Vec<u32>> {
    let mut path: Vec<u32> = Vec::new();
    for pair in points.windows(2) {
        let (&p0, &p1) = (pair.first()?, pair.get(1)?);
        if p0 == p1 {
            continue;
        }
        let leg = land_route(&w.st, w.controller.len(), p0, p1)?;
        let skip = usize::from(path.last() == leg.first());
        if let Some(rest) = leg.get(skip..) {
            path.extend_from_slice(rest);
        }
    }
    (!path.is_empty() && path.len() <= MAX_PATH).then_some(path)
}

pub fn create_battle_plan(
    w: &mut World,
    CountryId(owner): CountryId,
    kind: WorldLineKind,
    points: &[u32],
    divisions: &[u32],
    parent: Option<u32>,
) -> Result<(), LandCommandError> {
    if w.alive.get(owner as usize) != Some(&true) {
        return Err(LandCommandError::InvalidOwner(CountryId(owner)));
    }
    // An advance may be a single objective province.
    let path = match points {
        _ if kind == LineKind::AreaDefense => {
            if points.is_empty()
                || points.len() > MAX_PATH
                || points.iter().any(|&p| {
                    !w.st.land.get(p as usize).copied().unwrap_or(false) || w.controller.get(p as usize).map(|c| c.raw()) != Some(owner)
                })
            {
                return Err(LandCommandError::invalid("invalid area defense provinces"));
            }
            let mut area = points.to_vec();
            area.sort_unstable();
            area.dedup();
            area
        }
        [p] if kind.is_advance() && w.st.land.get(*p as usize).copied().unwrap_or(false) => vec![*p],
        _ => match plan_path(w, points) {
            Some(path) => path,
            None => return Err(LandCommandError::invalid("invalid battle plan path")),
        },
    };
    if kind == LineKind::Fallback && path.iter().any(|&q| w.controller.get(q as usize).map(|c| c.raw()) != Some(owner)) {
        return Err(LandCommandError::forbidden("fallback lines must be in controlled territory"));
    }
    let id = w.army_command.next_plan_id;
    if kind.is_advance() {
        // Hangs off a front or offensive line: the given one, else the nearest to its start.
        let Some(parent) = parent
            .filter(|p| {
                w.army_command
                    .battle_plans
                    .iter()
                    .any(|x| x.id == *p && x.owner == owner && matches!(x.kind, LineKind::Front | LineKind::Offensive))
            })
            .or_else(|| path.first().copied().and_then(|start| nearest_line(w, CountryId(owner), start)))
        else {
            return Err(LandCommandError::not_found("parent battle plan"));
        };
        w.army_command.next_plan_id += 1;
        w.army_command.battle_plans.push(BattlePlan {
            id,
            owner,
            kind,
            path,
            target: None,
            parent: Some(parent),
            divisions: Vec::new(),
            active: false,
        });
        return Ok(());
    }
    let mut ids: Vec<u32> = w.divisions.iter().filter(|d| d.owner == owner && divisions.contains(&d.id)).map(|d| d.id).collect();
    ids.sort_unstable();
    if ids.is_empty() {
        return Err(LandCommandError::invalid("battle plan has no owned divisions"));
    }
    detach_from_plans(w, CountryId(owner), &ids);
    w.army_command.next_plan_id += 1;
    w.army_command.battle_plans.push(BattlePlan {
        id,
        owner,
        kind,
        path,
        target: None,
        parent: None,
        divisions: ids.clone(),
        active: false,
    });
    // Under the player's command from now on; they move when the plans are executed.
    for_divisions(w, CountryId(owner), &ids, |d| {
        d.manual = true;
        d.front = aoww_types::CountryId(NONE);
    });
    Ok(())
}

pub fn execute_battle_plans(w: &mut World, CountryId(owner): CountryId, execute: bool) -> Result<(), LandCommandError> {
    if w.alive.get(owner as usize) != Some(&true) {
        return Err(LandCommandError::InvalidOwner(CountryId(owner)));
    }
    let roots: Vec<u32> = w.army_command.battle_plans.iter().filter(|p| p.owner == owner && !p.kind.is_advance()).map(|p| p.id).collect();
    for root in roots {
        if let Some(p) = w.army_command.battle_plans.iter_mut().find(|p| p.id == root) {
            p.active = execute;
        }
        if execute {
            // Start the first advance of the chain that is not running yet.
            let running = w
                .army_command
                .battle_plans
                .iter()
                .any(|p| p.owner == owner && p.kind.is_advance() && p.active && plan_root(w, p.id).is_some_and(|r| r.id == root));
            if !running {
                let next = w
                    .army_command
                    .battle_plans
                    .iter()
                    .filter(|p| p.owner == owner && p.kind.is_advance() && p.parent == Some(root))
                    .map(|p| p.id)
                    .min();
                if let Some(id) = next
                    && let Some(p) = w.army_command.battle_plans.iter_mut().find(|p| p.id == id)
                {
                    p.active = true;
                }
            }
        } else {
            let ids = w.army_command.battle_plans.iter().find(|p| p.id == root).map(|p| p.divisions.clone()).unwrap_or_default();
            for_divisions(w, CountryId(owner), &ids, |d| {
                d.order = NO_HOP;
                d.order_slot = NO_SLOT;
                d.next = NO_HOP;
                d.progress_m = 0;
            });
            for p in w.army_command.battle_plans.iter_mut().filter(|p| p.owner == owner && p.kind.is_advance()) {
                p.active = false;
            }
        }
    }
    Ok(())
}

pub fn delete_battle_plan(w: &mut World, CountryId(owner): CountryId, plan_id: u32) -> Result<(), LandCommandError> {
    if w.alive.get(owner as usize) != Some(&true) {
        return Err(LandCommandError::InvalidOwner(CountryId(owner)));
    }
    if !w.army_command.battle_plans.iter().any(|p| p.id == plan_id && p.owner == owner) {
        return Err(LandCommandError::not_found("battle plan"));
    }
    // Its advances go with it; the chain behind an advance hangs off its parent.
    let mut gone = vec![plan_id];
    let deleting_root = w.army_command.battle_plans.iter().any(|p| p.id == plan_id && !p.kind.is_advance());
    if deleting_root {
        loop {
            let more: Vec<u32> = w
                .army_command
                .battle_plans
                .iter()
                .filter(|p| p.parent.is_some_and(|q| gone.contains(&q)) && !gone.contains(&p.id))
                .map(|p| p.id)
                .collect();
            if more.is_empty() {
                break;
            }
            gone.extend(more);
        }
    }
    let parent_of_deleted = w.army_command.battle_plans.iter().find(|p| p.id == plan_id).and_then(|p| p.parent);
    for p in w.army_command.battle_plans.iter_mut().filter(|p| p.parent == Some(plan_id) && p.kind.is_advance()) {
        p.parent = parent_of_deleted;
    }
    let released: Vec<u32> =
        w.army_command.battle_plans.iter().filter(|p| gone.contains(&p.id)).flat_map(|p| p.divisions.clone()).collect();
    w.army_command.battle_plans.retain(|p| !gone.contains(&p.id));
    // They stay where they are.
    for_divisions(w, CountryId(owner), &released, |d| {
        d.order = NO_HOP;
        d.order_slot = NO_SLOT;
        d.next = NO_HOP;
        d.progress_m = 0;
    });
    Ok(())
}

/// Takes divisions out of every plan (a new order of their own replaces it).
pub fn detach_from_plans(w: &mut World, owner: CountryId, ids: &[u32]) {
    for plan in w.army_command.battle_plans.iter_mut().filter(|p| p.owner == owner) {
        plan.divisions.retain(|id| !ids.contains(id));
    }
    // A front line with no divisions is gone, and so are its advances.
    let empty: Vec<u32> =
        w.army_command.battle_plans.iter().filter(|p| !p.kind.is_advance() && p.divisions.is_empty()).map(|p| p.id).collect();
    let dead: Vec<u32> = w
        .army_command
        .battle_plans
        .iter()
        .filter(|p| empty.contains(&p.id) || plan_root(w, p.id).is_some_and(|r| empty.contains(&r.id)))
        .map(|p| p.id)
        .collect();
    w.army_command.battle_plans.retain(|p| !dead.contains(&p.id));
}

/// Daily: drops dead divisions and emptied lines, finishes advances whose
/// objective is taken (the objective line becomes the new front line), and,
/// for the lines being executed, spreads their divisions along the front or
/// on to the running advance's objective, in the order they stand.
pub fn assign_battle_plans(w: &mut World) {
    if w.army_command.battle_plans.is_empty() {
        return;
    }
    let index: HashMap<u32, usize> = w.divisions.iter().enumerate().map(|(i, d)| (d.id, i)).collect();
    for plan in w.army_command.battle_plans.iter_mut().filter(|p| !p.kind.is_advance()) {
        let owner = plan.owner;
        plan.divisions.retain(|id| index.get(id).and_then(|&i| w.divisions.get(i)).is_some_and(|d| d.owner == owner && d.strength > 0));
    }
    let empty: Vec<u32> =
        w.army_command.battle_plans.iter().filter(|p| !p.kind.is_advance() && p.divisions.is_empty()).map(|p| p.id).collect();
    if !empty.is_empty() {
        let dead: Vec<u32> = w
            .army_command
            .battle_plans
            .iter()
            .filter(|p| empty.contains(&p.id) || plan_root(w, p.id).is_some_and(|r| empty.contains(&r.id)))
            .map(|p| p.id)
            .collect();
        w.army_command.battle_plans.retain(|p| !dead.contains(&p.id));
    }
    // A running advance whose objective is ours ends: its line is the new front.
    let finished: Vec<u32> = w
        .army_command
        .battle_plans
        .iter()
        .filter(|p| {
            p.kind.is_advance() && p.active && p.path.iter().all(|&q| w.controller.get(q as usize).map(|c| c.raw()) == Some(p.owner))
        })
        .map(|p| p.id)
        .collect();
    for id in finished {
        let Some(pos) = w.army_command.battle_plans.iter().position(|p| p.id == id) else { continue };
        let done = w.army_command.battle_plans.remove(pos);
        let Some(parent) = done.parent else { continue };
        // The chain behind it hangs off what it hung off.
        for p in w.army_command.battle_plans.iter_mut().filter(|p| p.parent == Some(id)) {
            p.parent = Some(parent);
        }
        if done.kind == LineKind::Offensive
            && let Some(root) = w.army_command.battle_plans.iter_mut().find(|p| p.id == parent && !p.kind.is_advance())
        {
            root.path = done.path;
        }
    }
    let roots: Vec<usize> =
        w.army_command.battle_plans.iter().enumerate().filter(|(_, p)| !p.kind.is_advance() && p.active).map(|(i, _)| i).collect();
    for r in roots {
        let Some(root_plan) = w.army_command.battle_plans.get(r) else { continue };
        let root_id = root_plan.id;
        let root_kind = root_plan.kind;
        let root_owner = root_plan.owner;
        let ids = root_plan.divisions.clone();
        let root_path = root_plan.path.clone();
        let running = w
            .army_command
            .battle_plans
            .iter()
            .find(|p| p.kind.is_advance() && p.active && plan_root(w, p.id).is_some_and(|x| x.id == root_id));
        let mut targets = match running {
            Some(adv) => advance_targets(&w.controller, adv),
            None => root_path,
        };
        if root_kind == LineKind::AreaDefense {
            // Area assignments defend our territory; losing a province must
            // not turn the garrison order into an automatic invasion.
            targets.retain(|&q| w.controller.get(q as usize).map(|c| c.raw()) == Some(root_owner));
            if targets.is_empty() {
                for_divisions(w, CountryId(root_owner), &ids, |d| {
                    d.order = NO_HOP;
                    d.next = NO_HOP;
                    d.progress_m = 0;
                });
            }
        }
        if targets.is_empty() {
            continue;
        }
        let centroid = |p: u32| w.st.map.centroid.get(p as usize).copied().unwrap_or((0.0, 0.0));
        let (xs, ys): (Vec<f32>, Vec<f32>) = targets.iter().map(|&p| centroid(p)).unzip();
        let span = |v: &[f32]| v.iter().cloned().fold(f32::MIN, f32::max) - v.iter().cloned().fold(f32::MAX, f32::min);
        let along_x = span(&xs) >= span(&ys);
        let key = |p: u32| {
            let (x, y) = centroid(p);
            if along_x { x } else { y }
        };
        targets.sort_by(|&a, &b| key(a).total_cmp(&key(b)).then(a.cmp(&b)));
        targets.dedup();
        let mut members: Vec<usize> = ids.iter().filter_map(|id| index.get(id).copied()).collect();
        members.sort_by(|&a, &b| {
            let da = w.divisions.get(a);
            let db = w.divisions.get(b);
            let ka = da.map_or(0.0, |d| key(d.loc));
            let kb = db.map_or(0.0, |d| key(d.loc));
            ka.total_cmp(&kb).then(da.map_or(0, |d| d.id).cmp(&db.map_or(0, |d| d.id)))
        });
        let (n, m) = (members.len(), targets.len());
        for (k, &i) in members.iter().enumerate() {
            if let Some(&target) = targets.get(k * m / n)
                && let Some(d) = w.divisions.get_mut(i)
            {
                d.manual = true;
                d.front = aoww_types::CountryId(NONE);
                d.order = target;
                d.order_slot = NO_SLOT;
            }
        }
    }
}
