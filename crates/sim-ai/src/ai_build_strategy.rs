//! Engine rule (docs/ai.md#ai-inventory): construction follows the country's active
//! `ai_strategy` plans. `building_target` entries raise a kind to at least their count first;
//! otherwise one of the `build_building` entries is chosen by weight, the way the original's
//! weighted selection works, with the engine's own factory rule standing in for the AI's
//! dynamic strategies at their default weight of 1. Entries already queued, or with no place
//! to build, are ignored. Ids the queue cannot raise (e.g. `fuel_silo`) and conversion
//! (`base_cost_conversion`) are not handled.
use crate::country_ai::{free_slots, queueable_levels};
use crate::{AiHost, BuildStrategy};
use aoww_country::ai::{BuildingKind, Project};
use aoww_types::CountryId;
use aoww_world::World;

#[cfg(test)]
#[path = "ai_build_strategy_tests.rs"]
mod tests;

/// Count the published queues once for all planners, including other countries' projects.
/// A planner may additionally inherit one legacy target which is not yet in these queues.
pub(crate) struct ReservedSlots(Vec<usize>);

impl ReservedSlots {
    pub(crate) fn new(state_count: usize, queues: &[Vec<Project>]) -> Self {
        let mut counts = vec![0; state_count];
        for p in queues.iter().flatten() {
            if !p.repair
                && p.kind.takes_slot()
                && let Some(count) = counts.get_mut(p.state as usize)
            {
                *count += 1;
            }
        }
        Self(counts)
    }

    pub(crate) fn used(&self, state: u32, inherited_slot: Option<u32>) -> i32 {
        let published = self.0.get(state as usize).copied().unwrap_or_default();
        aoww_types::cast::to_i32(published + usize::from(inherited_slot == Some(state)))
    }
}

/// Levels of `kind` the country holds in `states` plus what its queue will add.
fn have(w: &World, host: &dyn aoww_ai_api::AiConstructionHost, states: &[u32], queue: &[Project], kind: BuildingKind) -> i64 {
    let built: i64 = states.iter().map(|&s| i64::from(host.catalog_existing_levels(w, s as usize, 0, kind.vanilla_id()))).sum();
    built.saturating_add(i64::try_from(queue.iter().filter(|p| p.kind == kind && !p.repair).count()).unwrap_or(i64::MAX))
}

/// Where `kind` can go now: the named state or province, or the best open state (core
/// first, then higher infrastructure, then the lower state index) with, for provincial
/// kinds, its first open province.
fn place(
    w: &World,
    host: &dyn AiHost,
    c: u16,
    states: &[u32],
    queue: &[Project],
    kind: BuildingKind,
    target: Option<u32>,
) -> Option<Project> {
    let project =
        |state: u32, province: u32| Project { state, province, target_province: 0, rail_level: 0, kind, repair: false, progress: 0 };
    let open = |state: u32, province: u32| {
        // The daily planner edits a copy, while both capacity queries see the published queue.
        let added = |matches: fn(&Project, BuildingKind, u32) -> bool| {
            let count = |rows: &[Project]| rows.iter().filter(|p| !p.repair && p.state == state && matches(p, kind, province)).count();
            aoww_types::cast::to_i32(count(queue).saturating_sub(w.production.build_queue.get(usize::from(c)).map_or(0, |q| count(q))))
        };
        queueable_levels(w, host, c, state, province, kind) > added(|p, k, prov| p.kind == k && (prov == 0 || p.province == prov))
            && (!kind.takes_slot() || free_slots(w, host, c, state, kind) > added(|p, _, _| p.kind.takes_slot()))
    };
    if let Some(id) = target {
        if kind.is_provincial() {
            let province = id;
            let state = u32::try_from(aoww_world::helpers::state_of_province(w, province)?).ok()?;
            return (states.contains(&state) && open(state, province)).then(|| project(state, province));
        }
        let state = u32::try_from(w.st.states.iter().position(|s| s.id == id)?).ok()?;
        return (states.contains(&state) && open(state, 0)).then(|| project(state, 0));
    }
    let mut order: Vec<u32> = states.to_vec();
    order.sort_by_key(|&s| {
        (
            std::cmp::Reverse(aoww_world::helpers::state_has_core(w, CountryId(c), s as usize)),
            std::cmp::Reverse(w.st.states.get(s as usize).map_or(0, |d| d.infra)),
            s,
        )
    });
    for state in order {
        if kind.is_provincial() {
            let provinces = w.st.states.get(state as usize).map_or(&[][..], |d| d.provinces.as_slice());
            if let Some(&province) = provinces.iter().find(|&&p| open(state, p)) {
                return Some(project(state, province));
            }
        } else if open(state, 0) {
            return Some(project(state, 0));
        }
    }
    None
}

/// The next project the country's strategy plans ask for, or `None` to leave it to the
/// engine's factory rule. `salt` varies the weighted choice between calls of one day.
pub fn ai_strategy_project(
    w: &World,
    host: &dyn AiHost,
    c: u16,
    states: &[u32],
    queue: &[Project],
    strategy: &BuildStrategy,
    salt: u64,
) -> Option<Project> {
    select_project(
        c,
        w.day,
        salt,
        queue,
        strategy,
        |kind| have(w, host, states, queue, kind),
        |kind, target| place(w, host, c, states, queue, kind, target),
        |state| w.st.states.get(state as usize).map(|d| d.id),
    )
}

// Keep the decision independent of World construction and the full Core host.
fn select_project(
    c: u16,
    day: u32,
    salt: u64,
    queue: &[Project],
    strategy: &BuildStrategy,
    levels: impl Fn(BuildingKind) -> i64,
    site: impl Fn(BuildingKind, Option<u32>) -> Option<Project>,
    state_id: impl Fn(u32) -> Option<u32>,
) -> Option<Project> {
    for &(kind, wanted) in &strategy.targets {
        if kind.takes_slot()
            && levels(kind) < i64::from(wanted)
            && let Some(p) = site(kind, None)
        {
            return Some(p);
        }
    }
    let mut options: Vec<(Project, u64)> = Vec::new();
    for &(kind, target, value) in &strategy.builds {
        if value <= 0 {
            continue;
        }
        // Already being built at that place (anywhere, when no place is named).
        let queued = queue.iter().any(|p| {
            p.kind == kind
                && !p.repair
                && target.is_none_or(|t| if kind.is_provincial() { p.province == t } else { state_id(p.state) == Some(t) })
        });
        if queued || options.iter().any(|(p, _)| p.kind == kind && target.is_none()) {
            continue;
        }
        if let Some(p) = site(kind, target) {
            options.push((p, u64::try_from(value).ok()?));
        }
    }
    if options.is_empty() {
        return None;
    }
    // The engine's own factory rule counts as one more option, at the dynamic default of 1.
    let total: u64 = options.iter().map(|(_, v)| v).sum::<u64>() + 1;
    let mut pick = aoww_types::rng::below(aoww_types::rng::Stream::AiBuildStrategy, &[u64::from(c), u64::from(day), salt], total);
    for (p, v) in options {
        if pick < v {
            return Some(p);
        }
        pick -= v;
    }
    None
}
