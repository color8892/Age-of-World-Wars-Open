use aoww_core::map::{MapData, ProvKind};
use aoww_core::sea_route::{SeaRoute, find, find_each_with, find_navigation, find_with, valid, valid_navigation};
use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap};
/// The search as written before the destination mask: reference for the mask version.
fn find_with_btree(map: &MapData, from: &[u32], to: &[u32], allow: impl Fn(u32, u32) -> bool) -> Option<SeaRoute> {
    let coastal = |p: u32| map.defs.get(p as usize).is_some_and(|d| d.kind == ProvKind::Land && d.coastal);
    let destinations: BTreeSet<_> = to.iter().copied().filter(|&p| coastal(p)).collect();
    if destinations.is_empty() {
        return None;
    }
    let mut distance = vec![u64::MAX; map.defs.len()];
    let mut previous = vec![u32::MAX; map.defs.len()];
    let mut queue = BinaryHeap::new();
    for start in from.iter().copied().filter(|&p| coastal(p) && !destinations.contains(&p)) {
        distance[start as usize] = 0;
        queue.push(Reverse((0u64, start)));
    }
    while let Some(Reverse((cost, p))) = queue.pop() {
        if cost != distance[p as usize] {
            continue;
        }
        if destinations.contains(&p) {
            let mut provinces = vec![p];
            let mut at = p;
            while previous[at as usize] != u32::MAX {
                at = previous[at as usize];
                provinces.push(at);
            }
            provinces.reverse();
            return Some(SeaRoute { provinces, distance_m: cost });
        }
        let start = map.adj_start[p as usize] as usize;
        for (offset, &next) in map.neighbors(p as usize).iter().enumerate() {
            if !allow(p, next) {
                continue;
            }
            let Some(def) = map.defs.get(next as usize) else {
                continue;
            };
            if def.kind != ProvKind::Sea && !destinations.contains(&next) {
                continue;
            }
            if destinations.contains(&next) && map.defs[p as usize].kind != ProvKind::Sea {
                continue;
            }
            let step = map.adj_len_m[start + offset].max(1) as u64;
            let Some(candidate) = cost.checked_add(step) else {
                continue;
            };
            if candidate < distance[next as usize] {
                distance[next as usize] = candidate;
                previous[next as usize] = p;
                queue.push(Reverse((candidate, next)));
            }
        }
    }
    None
}
/// Timing only (`cargo sim-contracts sea_route_timing -- --ignored --nocapture`).
#[test]
#[ignore = "timing only"]
fn sea_route_timing() {
    let map = aoww_core::testkit::grid_map(120, 80, 40);
    let coast: Vec<u32> = (1..map.defs.len() as u32).filter(|&p| map.defs[p as usize].coastal).collect();
    let to: Vec<u32> = coast.iter().copied().step_by(9).collect();
    let time = |f: &dyn Fn() -> usize| {
        let t = std::time::Instant::now();
        let mut n = 0;
        for _ in 0..200 {
            n += f();
        }
        (t.elapsed().as_secs_f64() * 1000.0 / 200.0, n)
    };
    for _ in 0..2 {
        let old = time(&|| find_with_btree(&map, &coast[1..2], &to, |_, _| true).map_or(0, |r| r.provinces.len()));
        let new = time(&|| find_with(&map, &coast[1..2], &to, |_, _| true).map_or(0, |r| r.provinces.len()));
        println!("find_with ms/call btree {:.3} mask {:.3} (checksum {} {})", old.0, new.0, old.1, new.1);
    }
}
#[test]
fn destination_mask_search_equals_the_btreeset_search() {
    let mut map = aoww_core::testkit::grid_map(24, 14, 6);
    for (i, p) in (1 + 9 * 24..1 + 11 * 24).enumerate() {
        if i % 5 == 2 {
            map.defs[p].kind = ProvKind::Lake;
        }
    }
    let coast: Vec<u32> = (1..map.defs.len() as u32).filter(|&p| map.defs[p as usize].coastal).collect();
    let mut state = 12345u64;
    let mut next = || {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (state >> 33) as u32
    };
    let mut checked = 0;
    for round in 0..300 {
        let from: Vec<u32> = (0..1 + next() % 3).map(|_| coast[next() as usize % coast.len()]).collect();
        let mut to: Vec<u32> = (0..1 + next() % 4).map(|_| coast[next() as usize % coast.len()]).collect();
        if round % 7 == 0 {
            to.push(u32::MAX);
            to.push(0);
        }
        let blocked = (next() % 5 == 0).then(|| next() % map.defs.len() as u32);
        let allow = |a: u32, b: u32| blocked != Some(a) && blocked != Some(b);
        assert_eq!(find_with(&map, &from, &to, allow), find_with_btree(&map, &from, &to, allow), "round {round}");
        let each = find_each_with(&map, &from, &to, allow);
        for (t, got) in to.iter().zip(&each) {
            assert_eq!(got, &find_with_btree(&map, &from, &[*t], allow), "round {round} target {t}");
        }
        checked += 1;
    }
    assert_eq!(checked, 300);
}
#[test]
fn ship_navigation_sea_port_stationary_and_strict_legacy_endpoints() {
    let map = aoww_core::testkit::grid_map(12, 7, 1);
    let sea = map.defs.iter().position(|d| d.kind == ProvKind::Sea).unwrap() as u32;
    let port = *map
        .neighbors(sea as usize)
        .iter()
        .find(|&&p| map.defs[p as usize].kind == ProvKind::Land && map.defs[p as usize].coastal)
        .unwrap();
    let route = find_navigation(&map, sea, &[port], |_, _| true).unwrap();
    assert_eq!(route.provinces, vec![sea, port]);
    assert!(valid_navigation(&map, &route.provinces));
    assert_eq!(find_navigation(&map, port, &[port], |_, _| true).unwrap().distance_m, 0);
    assert!(valid_navigation(&map, &[port]));
    assert!(find(&map, &[sea], &[port]).is_none(), "convoy helper retains coastal-port origin semantics");
    assert!(find_navigation(&map, sea, &[port], |_, _| false).is_none());
    assert!(!valid_navigation(&map, &[port, port]));
}
#[test]
fn ship_navigation_cannot_escape_closed_sea_edge_over_coastal_land() {
    let map = aoww_core::testkit::grid_map(12, 7, 1);
    let seas: Vec<_> = map.defs.iter().enumerate().filter(|(_, d)| d.kind == ProvKind::Sea).map(|(p, _)| p as u32).collect();
    let start = seas[0];
    let end = *seas.last().unwrap();
    let route = find_navigation(&map, start, &[end], |_, _| true).unwrap();
    assert!(valid_navigation(&map, &route.provinces));
    let edge = (seas[4].min(seas[5]), seas[4].max(seas[5]));
    assert!(
        find_navigation(&map, start, &[end], |a, b| (a.min(b), a.max(b)) != edge).is_none(),
        "coastal land never bridges a closed strait"
    );
}
#[test]
fn detours_around_land_and_never_uses_lakes_or_land_shortcuts() {
    let mut map = aoww_core::testkit::grid_map(12, 6, 2);
    let from = 1 + 3 * 12 + 2;
    let to = 1 + 3 * 12 + 9;
    map.defs[1 + 4 * 12 + 5].kind = ProvKind::Lake;
    let route = find(&map, &[from], &[to]).unwrap();
    assert!(valid(&map, &route));
    assert!(route.provinces.iter().skip(1).take(route.provinces.len() - 2).all(|&p| map.defs[p as usize].kind == ProvKind::Sea));
    assert!(route.provinces.iter().any(|&p| p as usize > 5 * 12));
    assert_eq!(route, find(&map, &[from], &[to]).unwrap());
}
#[test]
fn disconnected_water_is_refused_even_when_the_coasts_touch_by_land() {
    let mut map = aoww_core::testkit::grid_map(12, 6, 2);
    for row in [4, 5] {
        map.defs[1 + row * 12 + 5].kind = ProvKind::Land;
    }
    assert!(find(&map, &[39], &[46]).is_none());
    assert!(find(&map, &[u32::MAX], &[46]).is_none());
    assert!(find(&map, &[1], &[46]).is_none());
}
#[test]
fn shortest_port_selection_and_payload_validation_are_deterministic() {
    let map = aoww_core::testkit::grid_map(12, 6, 2);
    let a = find(&map, &[37, 40], &[48]).unwrap();
    let b = find(&map, &[40, 37], &[48]).unwrap();
    assert_eq!(a, b);
    assert_eq!(a.provinces[0], 40);
    let mut damaged = a.clone();
    damaged.distance_m += 1;
    assert!(!valid(&map, &damaged));
    damaged = a.clone();
    damaged.provinces[1] = 1;
    assert!(!valid(&map, &damaged));
}

#[test]
fn route_scratch_is_clean_after_early_arrival_nested_search_and_map_resize() {
    for width in [25, 8, 25] {
        let map = aoww_core::testkit::grid_map(width, 7, 1);
        let seas: Vec<_> = map.defs.iter().enumerate().filter(|(_, d)| d.kind == ProvKind::Sea).map(|(p, _)| p as u32).collect();
        let origin = seas[0];
        let near = seas[1];
        let far = *seas.last().unwrap();
        let nearest = find_navigation(&map, origin, &[near, near, far, u32::MAX], |_, _| true).unwrap();
        assert_eq!(nearest.provinces, [origin, near]);
        assert!(find_navigation(&map, origin, &[far], |_, _| false).is_none());
        let nested = find_navigation(&map, far, &[origin], |_, _| {
            assert_eq!(find_navigation(&map, origin, &[near], |_, _| true).as_ref(), Some(&nearest));
            true
        })
        .unwrap();
        assert_eq!(nested.provinces, seas.iter().rev().copied().collect::<Vec<_>>());
        let closed = (seas[2], seas[3]);
        assert!(find_navigation(&map, origin, &[far], |a, b| (a, b) != closed).is_none());
        assert_eq!(find_navigation(&map, origin, &[far], |_, _| true).unwrap().provinces, seas);
        assert!(find_navigation(&map, far, &[], |_, _| true).is_none());
    }
}
