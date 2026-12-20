//! Invocation-local speed reuse: exact values and independent old movement oracle.
use aoww_core::map::ProvKind;
use aoww_core::naval_ship_catalog::HullDef;
use aoww_core::naval_ship_catalog::ShipCatalog;
use aoww_core::naval_ship_catalog::ShipClass;
use aoww_core::naval_ship_catalog::ShipRole;
use aoww_core::naval_ship_runtime::ShipDraft;
use aoww_core::naval_ship_runtime::ShipId;
use aoww_core::naval_ship_runtime::ShipStatus;
use aoww_core::sim::CountryId;
use aoww_core::sim::Fleet;
use aoww_core::sim::NavalMission;
use aoww_core::sim::WarMode;
use aoww_core::sim::WeatherCondition;
use aoww_core::sim::World;
use aoww_core::sim::naval_condition::naval_ship_in_chase;
use aoww_core::sim::naval_refit_voyages::NavalRefitVoyage;
use aoww_core::sim::naval_repair_return::NavalRepairReturn;
use aoww_core::sim::naval_ships::apply_naval_weather;
use aoww_core::sim::naval_transfer_voyages::NavalTransferVoyage;
use aoww_core::sim::repair_ship_fuel::naval_ship_fuel_ratio;
use aoww_core::testkit::scenarios::advance_naval_support_wear;
use aoww_core::testkit::scenarios::naval_country_modifiers_with_ratio;
use aoww_core::testkit::scenarios::naval_effective_ship_speed;
use aoww_core::testkit::scenarios::naval_support_active_leg;
use aoww_core::testkit::scenarios::naval_support_crew_ratio;
use aoww_core::testkit::scenarios::prepare_naval_support_wear_interval_with_speed;
use aoww_core::testkit::scenarios::reconcile_naval_support_crews;
use aoww_core::testkit::scenarios::sea_edge_allowed;
use aoww_navy::naval_hold::NavalHoldOrder;
use aoww_navy::naval_navigation::FleetNavigation;
use aoww_sim_naval_air::naval_support::NavalSupportSpeedMemo;
use aoww_world::types::VoyagePhase;
use std::collections::BTreeMap;
use std::sync::Arc;

// Kept independent of the new accessor and memo, so branch/order regressions
// are compared with the complete previous active-leg implementation.
fn legacy_active_leg(w: &World, id: u64, hour: u64) -> bool {
    let Some(ship) = w.naval.runtime.ship(ShipId(id)) else {
        return false;
    };
    let edge = |route: &[u32], leg: u32| {
        route.get(leg as usize).zip(route.get(leg as usize + 1)).is_some_and(|(&from, &to)| {
            sea_edge_allowed(w, CountryId(ship.owner), from, to, true) && naval_effective_ship_speed(w, id, from) > 0.0
        })
    };
    if let Some(v) = w.naval.repair_returns.get(&id) {
        return v.phase != VoyagePhase::Docked
            && edge(&v.route, v.leg)
            && w.naval
                .repair_returns
                .values()
                .filter(|o| o.owner == v.owner && o.group == v.group && o.started_hour == v.started_hour && o.phase == v.phase)
                .all(|o| o.route.get(o.leg as usize).is_some_and(|&p| naval_effective_ship_speed(w, o.ship, p) > 0.0));
    }
    if let Some(v) = w.naval.transfer_voyages.get(&id) {
        return edge(&v.route, v.leg);
    }
    let refit = w.naval.refit_voyages.get(&id);
    if refit.is_some_and(|v| v.phase == VoyagePhase::Docked) {
        return false;
    }
    let fleet = refit.and_then(|v| w.naval.fleets.get(&v.fleet).copied()).or(ship.fleet);
    let Some(fleet) = fleet else {
        return false;
    };
    let Some(nav) = w.naval.navigation_runtime.fleets.iter().find(|v| v.fleet == fleet.0) else {
        return false;
    };
    if !edge(&nav.route, nav.leg) {
        return false;
    }
    let engine = w.naval.fleets.iter().find_map(|(&engine, &runtime)| (runtime == fleet).then_some(engine));
    if let Some(f) = engine.and_then(|engine| w.naval.fleet_registry.fleets.iter().find(|f| f.id == engine)) {
        if aoww_core::testkit::scenarios::naval_fleet_in_combat_hour(w, f, hour) {
            return false;
        }
        if refit.is_none() && f.mission == NavalMission::Hold && w.naval.hold_orders.get(&f.id).is_some_and(|o| o.stay || o.port.is_none())
        {
            return false;
        }
    }
    if refit.is_some() {
        return !naval_ship_in_chase(w, id);
    }
    let mut any = false;
    for s in w.naval.runtime.active_ships().filter(|s| {
        s.fleet == Some(fleet)
            && s.owner == ship.owner
            && s.status == ShipStatus::Available
            && s.hp > 0.0
            && !naval_ship_in_chase(w, s.id.0)
    }) {
        any = true;
        if naval_effective_ship_speed(w, s.id.0, nav.route[nav.leg as usize]) <= 0.0 {
            return false;
        }
    }
    any
}

fn fixture() -> (World, u32, [u64; 2], u32, u32) {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = Default::default();
    w.naval.navigation_runtime = Default::default();
    w.naval.support_runtime = Default::default();
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    w.state_grid.weather.fill(WeatherCondition::Clear);
    let port = w.capital[0];
    let (sea, next) =
        w.st.map
            .defs
            .iter()
            .enumerate()
            .filter(|(_, d)| d.kind == ProvKind::Sea)
            .find_map(|(p, _)| {
                w.st.map.neighbors(p).iter().copied().find(|&q| w.st.map.defs[q as usize].kind == ProvKind::Sea).map(|q| (p as u32, q))
            })
            .unwrap();
    let mut catalog = ShipCatalog::default();
    for (name, kind) in [("memo_screen", "screen_ship"), ("memo_support", "support_ship")] {
        catalog.hulls.insert(
            name.into(),
            HullDef {
                name: name.into(),
                ship_kind: Some(kind.into()),
                stats: BTreeMap::from([
                    ("max_strength".into(), 100.0),
                    ("naval_speed".into(), 30.0),
                    ("reliability".into(), 0.8),
                    ("fuel_consumption".into(), 0.0),
                    ("manpower".into(), 10.0),
                    ("naval_general_support".into(), 10.0),
                ]),
                ..Default::default()
            },
        );
        catalog.classes.insert(
            name.into(),
            ShipClass {
                name: name.into(),
                categories: vec![kind.into()],
                is_support_ship: kind == "support_ship",
                hull_need: Some(name.into()),
                max_organisation: 40.0,
                hit_profile_mult: 1.0,
                ..Default::default()
            },
        );
    }
    Arc::make_mut(&mut w.st).naval_catalog = Arc::new(catalog);
    let fleet = 42;
    let runtime = w.naval.runtime.create_fleet(0, "memo fleet", Some(port.raw()));
    let mut ids = Vec::new();
    for name in ["first", "second"] {
        ids.push(
            w.naval
                .runtime
                .register(ShipDraft {
                    owner: 0,
                    class: "memo_screen".into(),
                    role: ShipRole::Screen,
                    hull: "memo_screen".into(),
                    variant: None,
                    name: name.into(),
                    fleet: Some(runtime),
                    home_port: Some(port.raw()),
                    hp: 100.0,
                    hp_max: 100.0,
                    experience: 0.0,
                    pride: false,
                })
                .unwrap()
                .0,
        );
    }
    w.pools.ships[0] = 2;
    w.naval.fleets.insert(fleet, runtime);
    w.naval.fleet_registry.fleets.push(Fleet {
        id: fleet,
        owner: 0,
        base_prov: port.raw(),
        target_zone: None,
        mission: NavalMission::Patrol,
        capitals: 0,
        screens: 2,
        submarines: 0,
        mission_efficiency: 100,
    });
    w.naval.navigation_runtime.fleets.push(FleetNavigation { fleet: runtime.0, owner: 0, route: vec![sea, next], ..Default::default() });
    (w, fleet, [ids[0], ids[1]], sea, next)
}

fn check(w: &World, ids: &[u64], hour: u64) {
    let mut memo = NavalSupportSpeedMemo::default();
    for &id in ids {
        let expected = legacy_active_leg(w, id, hour);
        let mut read = |ship, province| memo.get(ship, province, || naval_effective_ship_speed(w, ship, province));
        assert_eq!(naval_support_active_leg(w, id, hour, &mut read), expected);
    }
}

#[test]
fn naval_support_speed_memo_preserves_bits_keys_and_lazy_reads() {
    let mut memo = NavalSupportSpeedMemo::default();
    for (n, bits) in [0u64, (-0.0f64).to_bits(), 0x7ff8_1234_5678_9abc, 1, 0x3ff0_0000_0000_0001].into_iter().enumerate() {
        let value = f64::from_bits(bits);
        assert_eq!(memo.get(7, n as u32, || value).to_bits(), bits);
        assert_eq!(memo.get(7, n as u32, || panic!("cached value must not be recomputed")).to_bits(), bits);
    }
    assert_eq!(memo.get(8, 0, || 5.0).to_bits(), 5.0f64.to_bits());
    let mut fresh = NavalSupportSpeedMemo::default();
    assert_eq!(fresh.get(7, 0, || 9.0), 9.0, "a new invocation has no old values");
}

#[test]
fn naval_support_shared_design_matches_uncached_intervals() {
    let (mut w, _, _, _, _) = fixture();
    for hour in 0..2 {
        if hour == 1 {
            Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog)
                .hulls
                .get_mut("memo_screen")
                .unwrap()
                .stats
                .insert("naval_speed".into(), 0.0);
        }
        let mut reference = w.clone();
        prepare_naval_support_wear_interval_with_speed(&mut reference, hour, naval_effective_ship_speed);
        aoww_core::testkit::scenarios::prepare_naval_support_wear_interval(&mut w, hour);
        assert_eq!(w.naval.support_runtime.pending.len(), 2);
        assert_eq!(w.naval.support_runtime.pending, reference.naval.support_runtime.pending);
        advance_naval_support_wear(&mut w, hour + 1);
    }
}

#[test]
fn naval_support_speed_memo_prepare_reuses_each_key_and_refreshes_next_interval() {
    let (mut w, _, ids, sea, _) = fixture();
    let mut calls = BTreeMap::<(u64, u32), usize>::new();
    prepare_naval_support_wear_interval_with_speed(&mut w, 0, |world, id, province| {
        *calls.entry((id, province)).or_default() += 1;
        naval_effective_ship_speed(world, id, province)
    });
    assert_eq!(calls, BTreeMap::from([((ids[0], sea), 1), ((ids[1], sea), 1)]));
    assert_eq!(w.naval.support_runtime.pending.len(), 2);
    let pending = w.naval.support_runtime.pending.clone();
    prepare_naval_support_wear_interval_with_speed(&mut w, 0, |_, _, _| panic!("same pending interval remains untouched"));
    assert_eq!(w.naval.support_runtime.pending, pending);
    advance_naval_support_wear(&mut w, 1);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog)
        .hulls
        .get_mut("memo_screen")
        .unwrap()
        .stats
        .insert("naval_speed".into(), 0.0);
    calls.clear();
    prepare_naval_support_wear_interval_with_speed(&mut w, 1, |world, id, province| {
        *calls.entry((id, province)).or_default() += 1;
        let value = naval_effective_ship_speed(world, id, province);
        assert_eq!(value, 0.0, "same-object catalog edits must be observed next interval");
        value
    });
    assert_eq!(calls, BTreeMap::from([((ids[0], sea), 1), ((ids[1], sea), 1)]));
}

#[test]
fn naval_support_speed_memo_active_stationary_paused_and_uncrewed_match_old_oracle() {
    let (mut w, fleet, ids, sea, next) = fixture();
    assert!(legacy_active_leg(&w, ids[0], 0));
    check(&w, &ids, 0);
    w.naval.navigation_runtime.fleets[0].route = vec![sea];
    let mut calls = 0;
    assert!(!naval_support_active_leg(&w, ids[0], 0, &mut |_, _| {
        calls += 1;
        1.0
    }));
    assert_eq!(calls, 0, "stationary route must not request a speed");
    check(&w, &ids, 0);
    w.naval.navigation_runtime.fleets[0].route = vec![sea, next];
    w.naval.fleet_registry.fleets[0].mission = NavalMission::Hold;
    w.naval.hold_orders.insert(fleet, NavalHoldOrder { owner: 0, stay: true, port: Some(sea) });
    assert!(!legacy_active_leg(&w, ids[0], 0));
    check(&w, &ids, 0);
    w.naval.hold_orders.clear();
    w.naval.fleet_registry.fleets[0].mission = NavalMission::Patrol;
    let runtime = w.naval.fleets[&fleet];
    let support = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "memo_support".into(),
            role: ShipRole::Other,
            hull: "memo_support".into(),
            variant: None,
            name: "uncrewed".into(),
            fleet: Some(runtime),
            home_port: None,
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.manpower[0] = 0;
    reconcile_naval_support_crews(&mut w);
    assert_eq!(naval_support_crew_ratio(&w, support), 0.0);
    assert!(!legacy_active_leg(&w, ids[0], 0));
    check(&w, &[ids[0], ids[1], support], 0);
}

#[test]
fn naval_support_speed_memo_repair_transfer_refit_and_province_keys_match_old_oracle() {
    let (mut w, fleet, ids, sea, next) = fixture();
    for &id in &ids {
        w.naval
            .repair_returns
            .insert(id, NavalRepairReturn { ship: id, owner: 0, group: 7, started_hour: 0, route: vec![sea, next], ..Default::default() });
    }
    check(&w, &ids, 0);
    w.naval.repair_returns.get_mut(&ids[0]).unwrap().phase = VoyagePhase::Docked;
    assert!(!naval_support_active_leg(&w, ids[0], 0, &mut |_, _| panic!("port waiting must not query speed")));
    check(&w, &ids, 0);
    w.naval.repair_returns.clear();
    for (&id, route) in ids.iter().zip([vec![sea, next], vec![next, sea]]) {
        w.naval.transfer_voyages.insert(id, NavalTransferVoyage { ship: id, owner: 0, route, ..Default::default() });
    }
    check(&w, &ids, 0);
    let mut calls = Vec::new();
    prepare_naval_support_wear_interval_with_speed(&mut w, 0, |_, id, province| {
        calls.push((id, province));
        1.0
    });
    assert!(calls.contains(&(ids[0], sea)) && calls.contains(&(ids[1], next)));
    w.naval.transfer_voyages.clear();
    w.naval.support_runtime.pending.clear();
    w.naval.support_runtime.pending_start = None;
    w.naval
        .refit_voyages
        .insert(ids[0], NavalRefitVoyage { ship: ids[0], owner: 0, fleet, phase: VoyagePhase::Docked, ..Default::default() });
    assert!(!naval_support_active_leg(&w, ids[0], 0, &mut |_, _| panic!("docked refit must not query speed")));
    check(&w, &ids, 0);
    w.naval.refit_voyages.get_mut(&ids[0]).unwrap().phase = VoyagePhase::Outbound;
    check(&w, &ids, 0);
    // Same ship at different provinces must not reuse a weather-sensitive speed.
    let mut memo = NavalSupportSpeedMemo::default();
    assert_eq!(memo.get(ids[0], sea, || 1.0), 1.0);
    assert_eq!(memo.get(ids[0], next, || 0.0), 0.0);
}

// The complete pre-slice assembly: every live stat writer runs before `naval_speed` is read.
fn full_assembly_speed(w: &World, id: u64, province: u32) -> f64 {
    let Some(ship) = w.naval.runtime.ship(ShipId(id)) else {
        return 0.0;
    };
    let Ok(design) = aoww_core::sim::naval_construction::designs::resolve_naval_service_design(w, ship) else {
        return 0.0;
    };
    let mut combat = aoww_core::naval_ship_combat::CombatShip::from_design(ship, &w.st.naval_catalog, design);
    if let Some(snapshot) = w.naval.equipment_snapshots.get(&id) {
        combat.stats.apply_equipment_bonus(&snapshot.combined_bonus());
    }
    naval_country_modifiers_with_ratio(w, &mut combat, |id| naval_ship_fuel_ratio(w, id));
    let weather = match w.state_grid.weather.get(province as usize).copied().unwrap_or_default() {
        WeatherCondition::MonsoonRain => w.st.defines.naval_rain_weather,
        WeatherCondition::DeepSnow => w.st.defines.naval_blizzard_weather,
        _ => Default::default(),
    };
    apply_naval_weather(&mut combat, weather);
    let speed = combat.stats.naval_speed as f64 * naval_support_crew_ratio(w, id);
    if speed.is_finite() { speed.max(0.0) } else { 0.0 }
}

#[test]
fn naval_speed_slice_matches_full_combat_assembly() {
    let (mut w, _, ids, sea, next) = fixture();
    let defines = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    defines.naval_rain_weather.speed = -0.12;
    defines.naval_blizzard_weather.speed = -0.3;
    let snapshot = w.naval.equipment_snapshots.entry(ids[1]).or_default();
    snapshot.equipment_bonus = BTreeMap::from([("naval_speed".into(), 2.75), ("naval_weather_penalty_factor".into(), -0.2)]);
    snapshot.rewards.grants.insert(1, BTreeMap::from([("naval_speed".into(), -0.25), ("naval_weather_penalty_factor".into(), 0.1)]));
    snapshot.rewards.grants.insert(2, BTreeMap::from([("naval_speed".into(), 1.0), ("naval_range".into(), 5.0)]));
    // Apply the +350% bonus to the second ship's base speed of 30.
    w.state_grid.weather.fill(WeatherCondition::Clear);
    assert_eq!(naval_effective_ship_speed(&w, ids[1], sea), 135.0);
    let mut moving = 0;
    let mut distinct = false;
    for (factor, penalty) in [(0.0f32, 0.0f32), (0.15, -0.4), (-0.25, 0.5), (-2.0, 0.0)] {
        w.countries.country_mods[0].naval_speed_factor = factor;
        w.countries.country_mods[0].naval_weather_penalty_factor = penalty;
        for weather in [WeatherCondition::Clear, WeatherCondition::MonsoonRain, WeatherCondition::DeepSnow] {
            w.state_grid.weather.fill(weather);
            distinct |= naval_effective_ship_speed(&w, ids[0], sea) != naval_effective_ship_speed(&w, ids[1], sea);
            for &id in &ids {
                for province in [sea, next] {
                    let slice = naval_effective_ship_speed(&w, id, province);
                    assert_eq!(slice.to_bits(), full_assembly_speed(&w, id, province).to_bits(), "ship {id} at {province}");
                    moving += usize::from(slice > 0.0);
                }
            }
        }
    }
    assert!(moving > 0, "the fixture must reach a positive speed");
    assert!(distinct, "the second ship must use its equipment gains");
}

#[test]
fn parallel_wear_keeps_the_sequential_exposures_in_ship_order() {
    let (mut w, fleet, ids, _, _) = fixture();
    let ship = w.naval.runtime.ship(ShipId(ids[0])).unwrap().clone();
    for index in 2..393 {
        w.naval
            .runtime
            .register(ShipDraft {
                owner: ship.owner,
                class: ship.class.clone(),
                role: ship.role,
                hull: ship.hull.clone(),
                variant: None,
                name: format!("escort {index}"),
                fleet: ship.fleet,
                home_port: ship.home_port,
                hp: ship.hp,
                hp_max: ship.hp_max,
                experience: (index % 11) as f32 / 11.0,
                pride: false,
            })
            .unwrap();
    }
    w.pools.ships[0] = 393;
    w.naval.fleet_registry.fleets.iter_mut().find(|row| row.id == fleet).unwrap().screens = 393;
    let mut reference = w.clone();
    prepare_naval_support_wear_interval_with_speed(&mut reference, 7, naval_effective_ship_speed);
    assert_eq!(reference.naval.support_runtime.pending.len(), 393);
    for workers in [1, 8] {
        let mut trial = w.clone();
        let pool = rayon::ThreadPoolBuilder::new().num_threads(workers).build().unwrap();
        pool.install(|| aoww_core::testkit::scenarios::prepare_naval_support_wear_interval(&mut trial, 7));
        assert_eq!(trial.naval.support_runtime.pending_start, Some(7));
        assert_eq!(trial.naval.support_runtime.pending, reference.naval.support_runtime.pending);
    }
}
