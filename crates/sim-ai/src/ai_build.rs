//! Construction beyond factories for the country AI (docs/ai.md#ai-inventory): land forts on the borders
//! it has reason to fear, and infrastructure under its industry. Both are cheap next to a factory
//! (a fort level costs 500 construction points, a factory 10800) and act at once: every fort level
//! takes 15% off an attacker's attack up to 85%, infrastructure carries supply and speeds marches.

use crate::AiHost;
use aoww_country::ai::{BuildingKind, Project};
use aoww_types::{CountryId, NONE};
use aoww_world::World;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Fort levels worth having on a border at war and at an uneasy peace (the penalty tops out at level 6).
pub const FORT_LEVEL_WAR: i32 = 6;
pub const FORT_LEVEL_TENSE: i32 = 3;
/// An infrastructure gap worth a project: levels short of the maximum 5 in the state's worst province.
pub const INFRA_GAP: i32 = 2;

fn fort_candidate_base_level(
    w: &World,
    host: &dyn AiHost,
    c: u16,
    at_war: bool,
    p: usize,
    target: i32,
    queue: &[Project],
    has_queued_forts: bool,
) -> Option<(i32, i32)> {
    let st = &*w.st;
    let hostile = st.map.neighbors(p).iter().any(|&q| {
        let Some(&e) = w.controller.get(q as usize) else { return false };
        st.is_land(q as usize) && e != NONE && e != c && (w.wars.at_war(c, e.raw()) || (!at_war && !host.is_ally(w, CountryId(c), e)))
    });
    if !hostile {
        return None;
    }
    let &state = st.state_for_province.get(p)?;
    if state.is_none() || host.queueable_levels(w, CountryId(c), state.raw(), aoww_types::cast::to_u32(p), BuildingKind::LandFort) <= 0 {
        return None;
    }
    let queued = if has_queued_forts {
        aoww_types::cast::to_i32(
            queue.iter().filter(|x| x.kind == BuildingKind::LandFort && x.province == aoww_types::cast::to_u32(p) && !x.repair).count(),
        )
    } else {
        0
    };
    let level = w.buildings.land_forts.get(p).copied().unwrap_or(0) as i32
        + w.buildings.land_fort_damage.get(p).copied().unwrap_or(0) as i32
        + queued;
    if level >= target {
        return None;
    }
    Some((level, -aoww_world::helpers::vp_of(w, p).clamp(0, 100)))
}

/// The next land fort to build for `c`: a province it holds that borders an enemy (or, under
/// tension, any country that is no ally), with the fewest forts first, then the highest victory
/// points, then the lowest number. `None` when every such border is fortified to the target.
pub fn ai_fort_project(w: &World, host: &dyn AiHost, c: u16, at_war: bool, queue: &[Project]) -> Option<Project> {
    let target = if at_war { FORT_LEVEL_WAR } else { FORT_LEVEL_TENSE };
    let st = &*w.st;
    let has_queued_forts = queue.iter().any(|x| x.kind == BuildingKind::LandFort && !x.repair);
    let mut best: Option<((i32, i32, u32), u32)> = None;
    for (p, &ctrl) in w.controller.iter().enumerate() {
        if ctrl != c || !st.is_land(p) {
            continue;
        }
        let Some((level, neg_vp)) = fort_candidate_base_level(w, host, c, at_war, p, target, queue, has_queued_forts) else {
            continue;
        };
        let p_u32 = aoww_types::cast::to_u32(p);
        let key = (level, neg_vp, p_u32);
        if best.is_none_or(|b| key < b.0) {
            best = Some((key, p_u32));
        }
    }
    best.map(|(_, p)| Project {
        state: st.state_for_province.get(p as usize).copied().unwrap_or(aoww_types::StateId::NONE).raw(),
        province: p,
        target_province: 0,
        rail_level: 0,
        kind: BuildingKind::LandFort,
        repair: false,
        progress: 0,
    })
}

/// Min-heap of all fort-eligible border provinces in `land_provinces` for `c`, keyed by
/// `Reverse(((base_level, -vp.clamp(0, 100), p), rem))` where `rem = target - base_level > 0`.
/// `LandFort` is purely provincial (does not affect state slots or other provinces'
/// `queueable_levels`), so popping and re-pushing `(level + 1, neg_vp, p)` with `rem - 1`
/// produces the exact same sequence as repeated `ai_fort_project` calls.
pub fn ai_fort_heap(
    w: &World,
    host: &dyn AiHost,
    c: u16,
    at_war: bool,
    queue: &[Project],
    land_provinces: &[u32],
) -> BinaryHeap<Reverse<((i32, i32, u32), i32)>> {
    let target = if at_war { FORT_LEVEL_WAR } else { FORT_LEVEL_TENSE };
    let has_queued_forts = queue.iter().any(|x| x.kind == BuildingKind::LandFort && !x.repair);
    let mut heap = BinaryHeap::new();
    for &p in land_provinces {
        let Some((base_level, neg_vp)) = fort_candidate_base_level(w, host, c, at_war, p as usize, target, queue, has_queued_forts) else {
            continue;
        };
        let rem = target - base_level;
        heap.push(Reverse(((base_level, neg_vp, p), rem)));
    }
    heap
}

/// The core state with the most industry and a worthwhile infrastructure gap, if any.
pub fn ai_infrastructure_project(w: &World, host: &dyn AiHost, c: u16, queue: &[Project]) -> Option<Project> {
    pick_infrastructure_project(w, host, c, 0..w.st.states.len(), queue)
}

/// Same as `ai_infrastructure_project`, restricted to `states` (pre-grouped by `state_holder(s) == c`
/// in ascending state ID order).
pub fn ai_infrastructure_project_in(w: &World, host: &dyn AiHost, c: u16, states: &[u32], queue: &[Project]) -> Option<Project> {
    pick_infrastructure_project(w, host, c, states.iter().map(|&s| s as usize), queue)
}

fn pick_infrastructure_project(
    w: &World,
    host: &dyn aoww_ai_api::AiConstructionHost,
    c: u16,
    states: impl Iterator<Item = usize>,
    queue: &[Project],
) -> Option<Project> {
    let st = &*w.st;
    let mut best: Option<(i32, u32)> = None;
    for s in states {
        let Some(state) = st.states.get(s) else {
            continue;
        };
        if w.state_owner.get(s).map(|o| o.raw()) != Some(c)
            || aoww_types::CountryId(aoww_world::state_holder(w, s)) != c
            || !aoww_world::helpers::state_has_core(w, CountryId(c), s)
        {
            continue;
        }
        let industry = w.buildings.state_civ.get(s).copied().unwrap_or(0) + w.buildings.state_mil.get(s).copied().unwrap_or(0);
        let gap = state
            .provinces
            .iter()
            .filter_map(|&p| {
                let p = p as usize;
                st.infra
                    .get(p)
                    .zip(w.buildings.infra_bonus.get(p))
                    .map(|(&base, &bonus)| 5 - base - bonus as i32 + w.buildings.infra_damage.get(p).copied().unwrap_or(0) as i32)
            })
            .max()
            .unwrap_or(0);
        if industry <= 0
            || gap < INFRA_GAP
            || host.queueable_levels(w, CountryId(c), aoww_types::cast::to_u32(s), 0, BuildingKind::Infrastructure) <= 0
            || queue.iter().any(|x| x.state == aoww_types::cast::to_u32(s) && x.kind == BuildingKind::Infrastructure)
        {
            continue;
        }
        let score = industry * gap;
        if best.is_none_or(|b| (-score, aoww_types::cast::to_u32(s)) < (-b.0, b.1)) {
            best = Some((score, aoww_types::cast::to_u32(s)));
        }
    }
    best.map(|(_, s)| Project {
        state: s,
        province: 0,
        target_province: 0,
        rail_level: 0,
        kind: BuildingKind::Infrastructure,
        repair: false,
        progress: 0,
    })
}
