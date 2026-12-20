use aoww_core::raids::RaidType;
use aoww_core::sim::WarMode;
use aoww_core::sim::raid_routes::advance_raid_route;
use aoww_core::sim::raid_routes::freeze_raid_route;
use aoww_core::sim::raid_routes::raid_land_route;
use aoww_core::sim::raid_routes::raid_path;
use aoww_core::sim::raid_routes::raid_route_hours;
use aoww_core::sim::raids::{RaidTravel, RaidUnit};
use aoww_core::sim::{World, raid_routes::RaidRoute};
use std::sync::Arc;

fn three_country_land_world() -> World {
    let data = aoww_core::testkit::grid_data(18, 6, &["AAA", "BBB", "CCC"], 0, 0);
    aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 6, 0)), &data, WarMode::None, 1.0)
}

#[test]
fn raid_route_province_returns_current_leg_or_none() {
    let mut route = RaidRoute { provinces: vec![10, 11, 12], leg: 1, ..Default::default() };
    assert_eq!(route.province(), Some(11));
    route.leg = 3;
    assert_eq!(route.province(), None);
}

#[test]
fn raid_path_rejects_invalid_endpoints_and_ballistic_without_launcher_and_returns_none_for_air() {
    let (w, _) = aoww_core::testkit::world(WarMode::None);
    let land_def = RaidType { arrow: "land".into(), ..Default::default() };
    let unit = RaidUnit { kind: RaidUnit::DIVISION, id: 1 };
    assert!(raid_path(&w, 0, &land_def, 9999, 0, unit, &[]).is_err());

    let ballistic_def = RaidType { arrow: "ballistic".into(), ..Default::default() };
    assert!(raid_path(&w, 0, &ballistic_def, 0, 6, unit, &[]).is_err());

    let air_def = RaidType { arrow: "air".into(), ..Default::default() };
    assert_eq!(raid_path(&w, 0, &air_def, 0, 6, unit, &[]).unwrap(), None);
    let wing = RaidUnit { kind: RaidUnit::WING, id: 1 };
    assert_eq!(raid_path(&w, 0, &land_def, 0, 6, wing, &[]).unwrap(), None);
}

#[test]
fn raid_land_route_respects_same_endpoint_neutral_barrier_access_and_war() {
    let mut w = three_country_land_world();
    // 18x6 grid: cols 0..6 = AAA (0), cols 6..12 = BBB (1), cols 12..18 = CCC (2).
    assert_eq!(raid_land_route(&w, 0, 2, 1, 1).unwrap(), None);
    assert!(raid_land_route(&w, 0, 2, 9999, 13).is_err());

    // Neutral BBB blocks AAA -> CCC.
    assert!(raid_land_route(&w, 0, 2, 1, 13).is_err());

    // Military access from BBB to AAA opens the land route.
    w.diplomacy.military_access.push((1, 0));
    let route = raid_land_route(&w, 0, 2, 1, 13).unwrap().expect("access should open land route");
    assert_eq!(route.mode, RaidRoute::LAND);
    assert_eq!(route.provinces.first(), Some(&1));
    assert_eq!(route.provinces.last(), Some(&13));
    assert!(route.distance_m > 0);

    // Removing access closes it again; war with BBB reopens it.
    w.diplomacy.military_access.retain(|&p| p != (1, 0));
    assert!(raid_land_route(&w, 0, 2, 1, 13).is_err());
    aoww_core::testkit::declare_fixture_war(&mut w, 0, 1);
    assert!(raid_land_route(&w, 0, 2, 1, 13).unwrap().is_some());
}

#[test]
fn raid_route_blocked_checks_air_ballistic_and_live_land_control() {
    let mut w = three_country_land_world();
    w.diplomacy.military_access.push((1, 0));
    let mut route = raid_land_route(&w, 0, 2, 1, 13).unwrap().unwrap();
    assert!(!aoww_core::sim::raid_routes::raid_route_blocked(&w, &route, 0, 2));

    // Advance leg to the border into BBB's province.
    let border_leg = route.provinces.iter().position(|&p| w.controller[p as usize].raw() == 1).unwrap() - 1;
    route.leg = border_leg as u32;
    assert!(!aoww_core::sim::raid_routes::raid_route_blocked(&w, &route, 0, 2));

    w.diplomacy.military_access.retain(|&p| p != (1, 0));
    assert!(aoww_core::sim::raid_routes::raid_route_blocked(&w, &route, 0, 2));

    route.mode = RaidRoute::AIR;
    assert!(!aoww_core::sim::raid_routes::raid_route_blocked(&w, &route, 0, 2));
    route.mode = RaidRoute::BALLISTIC;
    assert!(!aoww_core::sim::raid_routes::raid_route_blocked(&w, &route, 0, 2));
}

#[test]
fn freeze_raid_route_rejects_invalid_speed_and_computes_ceiling_hours() {
    let (w, _) = aoww_core::testkit::world(WarMode::None);
    let route = raid_land_route(&w, 0, 1, 1, 7).unwrap().unwrap();

    let mut bad_travel = RaidTravel { speed_kmh: 0.0, ..Default::default() };
    assert!(freeze_raid_route(&w, route.clone(), &mut bad_travel).is_err());

    let mut nan_travel = RaidTravel { speed_kmh: f64::NAN, ..Default::default() };
    assert!(freeze_raid_route(&w, route.clone(), &mut nan_travel).is_err());

    let mut travel = RaidTravel { speed_kmh: 10.0, ..Default::default() };
    let frozen = freeze_raid_route(&w, route, &mut travel).unwrap();
    assert_eq!(frozen.speed_mm_per_hour, 10_000_000);
    let expected_hours = ((frozen.distance_m as u128 * 1000).div_ceil(10_000_000) as u32).max(1);
    assert_eq!(travel.hours, expected_hours);
    assert_eq!(raid_route_hours(&w, &frozen), Some(expected_hours));
    let rem_km = aoww_core::sim::raid_routes::raid_route_remaining_km(&w, &frozen).unwrap();
    assert!((rem_km - frozen.distance_m as f64 / 1000.0).abs() < 1e-9);
}

#[test]
fn advance_raid_route_progresses_to_target_and_halts_when_blocked() {
    let mut w = three_country_land_world();
    w.diplomacy.military_access.push((1, 0));
    let route = raid_land_route(&w, 0, 2, 1, 13).unwrap().unwrap();
    let mut travel = RaidTravel { speed_kmh: 100.0, ..Default::default() };
    let mut frozen = freeze_raid_route(&w, route, &mut travel).unwrap();

    // Advance by 1 hour: remaining hours decreases.
    let rem_after_1 = advance_raid_route(&w, &mut frozen, 0, 2, 1);
    assert!(rem_after_1 < travel.hours);

    // Block the route at the BBB border and verify advancing does not move leg/progress.
    let border_leg = frozen.provinces.iter().position(|&p| w.controller[p as usize].raw() == 1).unwrap() - 1;
    frozen.leg = border_leg as u32;
    frozen.progress_mm = 0;
    w.diplomacy.military_access.retain(|&p| p != (1, 0));
    let _ = advance_raid_route(&w, &mut frozen, 0, 2, 50);
    assert_eq!(frozen.leg, border_leg as u32);
    assert_eq!(frozen.progress_mm, 0);

    // Reopen access and advance enough hours to reach the target.
    w.diplomacy.military_access.push((1, 0));
    let rem_end = advance_raid_route(&w, &mut frozen, 0, 2, 1000);
    assert_eq!(rem_end, 0);
    assert_eq!(frozen.leg as usize, frozen.provinces.len() - 1);
    assert_eq!(frozen.progress_mm, 0);
}
