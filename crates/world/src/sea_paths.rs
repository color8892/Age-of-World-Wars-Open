//! Shortest physical sea routes on the province adjacency graph.
//! Inland provinces and lakes never bridge disconnected seas. The map loader
//! has already removed fixed impassable edges. `find_with` additionally checks
//! live political canal/strait access on every edge.
//! Moved here unchanged from Core so domain crates can search routes without a host call.
use aoww_data::map::{MapData, ProvKind};
use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap};

pub use aoww_logistics::shipments::SeaRoute;

pub use crate::state::sea_route::TradeRouteCache;

#[derive(Default)]
struct SearchScratch {
    distance: Vec<u64>,
    previous: Vec<u32>,
    destinations: Vec<bool>,
    reached: Vec<u32>,
    queue: BinaryHeap<Reverse<(u64, u32)>>,
}

thread_local! {
    static SEARCH: std::cell::Cell<SearchScratch> = std::cell::Cell::default();
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Endpoints {
    Ports,
    Navigation,
}

impl SearchScratch {
    fn record(&mut self, p: u32, cost: u64, previous: u32) {
        let Some(d) = self.distance.get_mut(p as usize) else { return };
        if *d == u64::MAX {
            self.reached.push(p);
        }
        *d = cost;
        if let Some(prev) = self.previous.get_mut(p as usize) {
            *prev = previous;
        }
        self.queue.push(Reverse((cost, p)));
    }

    fn reset(&mut self, targets: &[u32]) {
        // Include the unpopped frontier when the first destination wins.
        // Every predecessor is overwritten on discovery, including the source.
        self.queue.clear();
        for p in self.reached.drain(..) {
            if let Some(d) = self.distance.get_mut(p as usize) {
                *d = u64::MAX;
            }
        }
        for &p in targets {
            if let Some(slot) = self.destinations.get_mut(p as usize) {
                *slot = false;
            }
        }
    }

    #[inline]
    fn target(&self, p: u32) -> bool {
        self.destinations.get(p as usize).copied().unwrap_or(false)
    }
}

/// The first arrival stops a nearest search. For a batch, every port is
/// an unexpanded leaf so the other ports cannot alter its predecessor chain.
fn search(
    map: &MapData,
    from: &[u32],
    to: &[u32],
    kind: Endpoints,
    mut allow: impl FnMut(u32, u32) -> bool,
    mut arrived: impl FnMut(u32, SeaRoute) -> bool,
) {
    let endpoint = |p: u32| {
        map.defs
            .get(p as usize)
            .is_some_and(|d| d.kind == ProvKind::Land && d.coastal || kind == Endpoints::Navigation && d.kind == ProvKind::Sea)
    };
    // Take the buffers out so passage scripts may themselves ask for a route.
    // No geography, distances or access decisions are reused between calls.
    let mut work = SEARCH.take();
    let n = map.defs.len();
    work.distance.resize(n, u64::MAX);
    work.previous.resize(n, u32::MAX);
    work.destinations.resize(n, false);
    let mut left = 0;
    for &p in to {
        if endpoint(p)
            && let Some(slot) = work.destinations.get_mut(p as usize)
        {
            left += usize::from(!*slot);
            *slot = true;
        }
    }
    if left > 0 {
        for &start in from {
            if endpoint(start) && (kind == Endpoints::Navigation || !work.target(start)) && work.distance.get(start as usize) != Some(&0) {
                work.record(start, 0, u32::MAX);
            }
        }
    }
    while let Some(Reverse((cost, p))) = work.queue.pop() {
        if work.distance.get(p as usize).copied() != Some(cost) {
            continue;
        }
        if work.target(p) {
            let mut provinces = vec![p];
            let mut at = p;
            while let Some(&prev) = work.previous.get(at as usize).filter(|&&v| v != u32::MAX) {
                at = prev;
                provinces.push(at);
            }
            provinces.reverse();
            left -= 1;
            if !arrived(p, SeaRoute { provinces, distance_m: cost }) || left == 0 {
                break;
            }
            continue;
        }
        let Some(&start_raw) = map.adj_start.get(p as usize) else { continue };
        let at_sea = map.defs.get(p as usize).is_some_and(|d| d.kind == ProvKind::Sea);
        for (offset, &next) in map.neighbors(p as usize).iter().enumerate() {
            let Some(&old) = work.distance.get(next as usize) else { continue };
            if old <= cost {
                continue;
            }
            // The only non-sea neighbor allowed is a coastal destination
            // entered from the sea. Never cross land to reach another port.
            if map.defs.get(next as usize).is_none_or(|d| d.kind != ProvKind::Sea) && !(at_sea && work.target(next)) {
                continue;
            }
            let step = map.adj_len_m.get(start_raw as usize + offset).copied().unwrap_or(0).max(1) as u64;
            if let Some(candidate) = cost.checked_add(step)
                && candidate < old
                && allow(p, next)
            {
                work.record(next, candidate, p);
            }
        }
    }
    work.reset(to);
    SEARCH.set(work);
}

fn nearest(map: &MapData, from: &[u32], to: &[u32], kind: Endpoints, allow: impl FnMut(u32, u32) -> bool) -> Option<SeaRoute> {
    let mut route = None;
    search(map, from, to, kind, allow, |_, found| {
        route = Some(found);
        false
    });
    route
}

pub fn find(map: &MapData, from: &[u32], to: &[u32]) -> Option<SeaRoute> {
    find_with(map, from, to, |_, _| true)
}

pub fn find_with(map: &MapData, from: &[u32], to: &[u32], allow: impl FnMut(u32, u32) -> bool) -> Option<SeaRoute> {
    nearest(map, from, to, Endpoints::Ports, allow)
}

/// `find_with(map, from, &[t], allow)` for every target in the original order.
pub fn find_each_with(map: &MapData, from: &[u32], targets: &[u32], allow: impl Fn(u32, u32) -> bool) -> Vec<Option<SeaRoute>> {
    // A start that is also a target is excluded only from its own single search.
    if from.iter().any(|p| targets.contains(p)) {
        return targets.iter().map(|&t| find_with(map, from, &[t], &allow)).collect();
    }
    let mut found = std::collections::BTreeMap::new();
    search(map, from, targets, Endpoints::Ports, allow, |p, route| {
        found.insert(p, route);
        true
    });
    targets.iter().map(|t| found.get(t).cloned()).collect()
}

pub fn valid(map: &MapData, route: &SeaRoute) -> bool {
    if route.provinces.len() < 3 || route.provinces.len() > map.defs.len() {
        return false;
    }
    let mut seen = crate::id_hash::IdSet::with_capacity_and_hasher(route.provinces.len(), Default::default());
    let mut total = 0u64;
    for (i, &p) in route.provinces.iter().enumerate() {
        let Some(def) = map.defs.get(p as usize) else {
            return false;
        };
        if !seen.insert(p) {
            return false;
        }
        if i == 0 || i + 1 == route.provinces.len() {
            if def.kind != ProvKind::Land || !def.coastal {
                return false;
            }
        } else if def.kind != ProvKind::Sea {
            return false;
        }
        if let Some(&next) = route.provinces.get(i + 1) {
            let Some(offset) = map.neighbors(p as usize).iter().position(|&n| n == next) else {
                return false;
            };
            let Some(&start_raw) = map.adj_start.get(p as usize) else {
                return false;
            };
            let start = start_raw as usize;
            total += map.adj_len_m.get(start + offset).copied().unwrap_or(0).max(1) as u64;
        }
    }
    total == route.distance_m
}

/// Physical ship navigation also starts or ends in a sea province. Land is
/// permitted only as a coastal endpoint; no inland or coastal land shortcuts.
pub fn find_navigation(map: &MapData, from: u32, to: &[u32], allow: impl Fn(u32, u32) -> bool) -> Option<SeaRoute> {
    nearest(map, &[from], to, Endpoints::Navigation, allow)
}

/// Includes a stationary one-province route at a port or sea rendezvous.
pub fn valid_navigation(map: &MapData, provinces: &[u32]) -> bool {
    if provinces.is_empty() || provinces.len() > map.defs.len() {
        return false;
    }
    let mut seen = BTreeSet::new();
    for (index, &p) in provinces.iter().enumerate() {
        let Some(def) = map.defs.get(p as usize) else {
            return false;
        };
        if !seen.insert(p)
            || !(def.kind == ProvKind::Sea || def.kind == ProvKind::Land && def.coastal && (index == 0 || index + 1 == provinces.len()))
        {
            return false;
        }
        if let Some(&next) = provinces.get(index + 1) {
            if !map.neighbors(p as usize).contains(&next) {
                return false;
            }
            if def.kind != ProvKind::Sea && map.defs.get(next as usize).is_none_or(|d| d.kind != ProvKind::Sea) {
                return false;
            }
        }
    }
    true
}
