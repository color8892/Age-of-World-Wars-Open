use aoww_core::sim::CountryId;
use aoww_core::sim::FULL;
use aoww_core::sim::NO_HOP;
use aoww_core::sim::NONE;
use aoww_core::sim::NavalMission;
use aoww_core::testkit::logistics::create_naval_invasion;
use aoww_core::testkit::logistics::execute_naval_invasion;
use aoww_core::testkit::logistics::naval_engagement_assessment;
use aoww_core::testkit::logistics::naval_engagement_will_at;
use aoww_core::testkit::logistics::record_naval_air_strength_observation;
use aoww_core::testkit::logistics::record_naval_convoy_observation;
use aoww_core::testkit::scenarios::advance_naval_search;
use aoww_core::testkit::scenarios::naval_retreat_hour;
use aoww_core::testkit::scenarios::naval_search_identity;
use aoww_core::testkit::scenarios::naval_ship_fleet;
use aoww_core::testkit::scenarios::reconcile_naval_search;
use aoww_core::testkit::scenarios::set_fleet_aggression;
use aoww_core::testkit::scenarios::sink_convoys;
use aoww_core::{naval_ship_catalog::ShipRole, naval_ship_combat::CombatShip, naval_ship_runtime::ShipId, save::Bin, sim::World};
use aoww_sim_naval_air::naval_assessment::prune_naval_strength_observations;
use aoww_sim_naval_air::naval_assessment::state_naval_strength_observations;
use aoww_sim_naval_air::naval_assessment::validate_naval_strength_observations;
use aoww_sim_naval_air::naval_search_runtime::{ContactQuality, SearchTarget};
use aoww_sim_naval_air::naval_search_runtime::{NavalSearchRuntime, SearchHourInput, search_rules_from_defines};
use aoww_world::state::naval_assessment::NavalStrengthObservation;
use std::collections::BTreeSet;

use std::sync::Arc;

fn combat(w: &World, id: u64) -> CombatShip {
    let ship = w.naval.runtime.ship(ShipId(id)).unwrap();
    CombatShip::from_design(
        ship,
        &w.st.naval_catalog,
        aoww_core::sim::naval_construction::designs::resolve_naval_service_design(w, ship).unwrap(),
    )
}
fn fixture() -> (World, [Vec<CombatShip>; 2]) {
    let (mut w, own, enemy) = aoww_core::testkit::observation::navy();
    for (name, attack) in [("search_screen", 18.4), ("search_sub", 20.0)] {
        let catalog = Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog);
        catalog.hulls.get_mut(name).unwrap().stats.insert("lg_attack".into(), attack);
        catalog.classes.insert(
            name.into(),
            aoww_core::naval_ship_catalog::ShipClass { name: name.into(), max_organisation: 35.0, ..Default::default() },
        );
    }
    // Neutral ship experience isolates the known 18.4:20 force ratio. The
    // report producer applies real ship experience; bare from_design does not.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).navy_ship_experience.damage = [0.0; 2];
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).navy_ship_experience.defense = [0.0; 2];
    w.day = 1;
    w.event_queue.script_military_hour = Some(24);
    w.session.human_country = Some(0);
    w.naval.search_runtime = NavalSearchRuntime::default();
    let fleet = naval_ship_fleet(&w, ShipId(own)).unwrap().id;
    set_fleet_aggression(&mut w, CountryId(0), fleet, 2).unwrap();
    let sides = [vec![combat(&w, own)], vec![combat(&w, enemy)]];
    (w, sides)
}
fn see(w: &mut World, observer: u16, id: u64, hour: u64, quality: ContactQuality) {
    let ship = w.naval.runtime.ship(ShipId(id)).unwrap();
    let key = if ship.role == ShipRole::Submarine {
        SearchTarget::Submarine(id)
    } else {
        SearchTarget::SurfaceFleet(naval_ship_fleet(w, ShipId(id)).unwrap().id)
    };
    let identity = naval_search_identity(w, key).expect("a real target at its physical position");
    let rules = search_rules_from_defines(&w.st.defines);
    assert_eq!(
        advance_naval_search(
            w,
            hour,
            &rules,
            &[SearchHourInput { observer, identity, hourly_progress_percent: 100.0, observations: [Some(quality), None] }]
        ),
        Ok(true)
    );
}
fn convoy_catalog(w: &mut World) {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let p = std::env::temp_dir().join(format!(
        "naval-assessment-convoy-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&p).unwrap();
    std::fs::write(p.join("convoys.txt"),"equipments={convoy={is_archetype=yes type=convoy build_cost_ic=70 max_strength=60 lg_attack=0.25 armor_value=0 lg_armor_piercing=1} convoy_1={archetype=convoy active=yes}}").unwrap();
    Arc::make_mut(&mut w.st).equipment = Arc::new(aoww_core::equipment::load(&p).unwrap());
    std::fs::remove_file(p.join("convoys.txt")).unwrap();
    std::fs::remove_dir(p).unwrap();
}
fn launch_convoys(w: &mut World, owner: u16) -> u32 {
    w.pools.convoys[owner as usize] = 1000;
    let port = w.naval.runtime.active_ships().find(|s| s.owner == owner).unwrap().home_port.unwrap();
    let target =
        (0..w.controller.len()).find(|&p| p != port as usize && w.controller[p] == owner && w.st.map.defs[p].coastal).unwrap() as u32;
    let id = w.divisions.iter().find(|d| d.owner == owner).unwrap().id;
    let d = w.divisions.iter_mut().find(|d| d.id == id).unwrap();
    d.loc = port;
    d.strength = FULL;
    d.org = FULL;
    d.army = NONE;
    d.next = NO_HOP;
    // Isolate cargo embarkation from the separate sea-control decision tests.
    let old = w.naval.fleet_registry.fleets.iter().filter(|f| f.owner != owner).map(|f| (f.id, f.mission)).collect::<Vec<_>>();
    for f in w.naval.fleet_registry.fleets.iter_mut().filter(|f| f.owner != owner) {
        f.mission = NavalMission::Hold;
    }
    let plan = create_naval_invasion(w, CountryId(owner), target, &[id]).unwrap();
    w.naval.invasions.iter_mut().find(|p| p.id == plan).unwrap().days_left = 0;
    execute_naval_invasion(w, CountryId(owner), plan).unwrap();
    for (id, mission) in old {
        w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == id).unwrap().mission = mission;
    }
    w.logistics.transit.sailings.iter().filter(|s| s.owner == owner).map(|s| s.convoys).sum()
}

#[test]
fn strategy_peace_naval_assessment_unknown_rejects_normal_attack_and_never_reads_actual_enemy_side() {
    let (mut w, mut sides) = fixture();
    assert!(naval_engagement_assessment(&w, &sides[0], 0, 24).enemy.is_none());
    assert_eq!(naval_engagement_will_at(&w, &sides, 0, 24)[0], (false, false));
    let before = naval_engagement_will_at(&w, &sides, 0, 24)[0];
    sides[1][0].stats.lg_attack = 1_000_000.0;
    sides[1][0].hp = 1.0;
    let mut hidden = sides[1][0].clone();
    hidden.id = ShipId(999999);
    sides[1].push(hidden);
    assert_eq!(naval_engagement_will_at(&w, &sides, 0, 24)[0], before);
    let fleet = naval_ship_fleet(&w, sides[0][0].id).unwrap().id;
    set_fleet_aggression(&mut w, CountryId(0), fleet, 4).unwrap();
    assert!(naval_engagement_will_at(&w, &sides, 0, 24)[0].0);
    set_fleet_aggression(&mut w, CountryId(0), fleet, 0).unwrap();
    assert!(!naval_engagement_will_at(&w, &sides, 0, 24)[0].0);
}

#[test]
fn strategy_peace_naval_assessment_low_medium_exact_ranges_change_real_willingness() {
    let (base, sides) = fixture();
    let id = sides[1][0].id.0;
    let mut values = Vec::new();
    for quality in [ContactQuality::Low, ContactQuality::Medium, ContactQuality::Exact] {
        let mut w = base.clone();
        see(&mut w, 0, id, 24, quality);
        let score = naval_engagement_assessment(&w, &sides[0], 0, 24).enemy.unwrap();
        values.push((score, naval_engagement_will_at(&w, &sides, 0, 24)[0].0));
    }
    assert!(values[0].0 > values[1].0 && values[1].0 > values[2].0);
    assert_eq!(values.iter().map(|v| v.1).collect::<Vec<_>>(), vec![false, true, true]);
}

#[test]
fn strategy_peace_naval_assessment_old_reports_do_not_refresh_from_secret_damage_fit_or_death() {
    let (mut w, sides) = fixture();
    let enemy = sides[1][0].id.0;
    see(&mut w, 0, enemy, 24, ContactQuality::Exact);
    let score = naval_engagement_assessment(&w, &sides[0], 0, 24).enemy;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog)
        .hulls
        .get_mut("search_sub")
        .unwrap()
        .stats
        .insert("lg_attack".into(), 2000.0);
    w.naval.runtime.apply_combat_outcomes(&[(ShipId(enemy), 100.0)], w.day).unwrap();
    let identity = naval_search_identity(&w, SearchTarget::Submarine(enemy)).unwrap();
    let rules = search_rules_from_defines(&w.st.defines);
    assert_eq!(
        advance_naval_search(
            &mut w,
            25,
            &rules,
            &[SearchHourInput {
                observer: 0,
                identity,
                hourly_progress_percent: rules.minimum_hourly_progress,
                observations: [None, None]
            }]
        ),
        Ok(true)
    );
    assert_eq!(naval_engagement_assessment(&w, &sides[0], 0, 25).enemy, score);
    w.naval.runtime.apply_combat_outcomes(&[(ShipId(enemy), 0.0)], w.day).unwrap();
    reconcile_naval_search(&mut w);
    prune_naval_strength_observations(&mut w);
    assert_eq!(naval_engagement_assessment(&w, &sides[0], 0, 25).enemy, score, "unobserved death is not free intelligence");
}

#[test]
fn strategy_peace_naval_assessment_future_and_expired_reports_are_unknown() {
    let (mut w, sides) = fixture();
    see(&mut w, 0, sides[1][0].id.0, 24, ContactQuality::Low);
    assert!(naval_engagement_assessment(&w, &sides[0], 0, 23).enemy.is_none());
    assert!(naval_engagement_assessment(&w, &sides[0], 0, 27).enemy.is_some());
    assert!(naval_engagement_assessment(&w, &sides[0], 0, 28).enemy.is_none());
    assert_eq!(naval_engagement_will_at(&w, &sides, 0, 28)[0], (false, false));
}

#[test]
fn strategy_peace_naval_assessment_only_real_deployed_convoys_add_native_weighted_strength() {
    let (mut w, sides) = fixture();
    convoy_catalog(&mut w);
    see(&mut w, 0, sides[1][0].id.0, 24, ContactQuality::Exact);
    w.pools.convoys[0] = 1000;
    let idle = naval_engagement_assessment(&w, &sides[0], 0, 24);
    assert_eq!(idle.own_convoys, 0);
    let count = launch_convoys(&mut w, 0);
    assert!(count > 0);
    let active = naval_engagement_assessment(&w, &sides[0], 0, 24);
    assert_eq!(active.own_convoys, count);
    assert!(active.own > idle.own);
    assert_eq!(naval_engagement_assessment(&w, &sides[0], 1, 24).own_convoys, 0);
    let mut zero = w.clone();
    Arc::make_mut(&mut Arc::make_mut(&mut zero.st).defines).naval_condition.convoy_strength_factor = 0.0;
    let weighted = active.own - naval_engagement_assessment(&zero, &sides[0], 0, 24).own;
    Arc::make_mut(&mut Arc::make_mut(&mut zero.st).defines).naval_condition.convoy_strength_factor = 1.0;
    let full = naval_engagement_assessment(&zero, &sides[0], 0, 24).own - idle.own;
    assert!((weighted / full - 0.3).abs() < 1e-6);
    sink_convoys(&mut w, CountryId(0), count as i32, Some(0));
    assert_eq!(naval_engagement_assessment(&w, &sides[0], 0, 24).own_convoys, 0);
}

#[test]
fn strategy_peace_naval_assessment_enemy_cargo_is_unknown_until_an_actual_convoy_contact() {
    let (mut w, sides) = fixture();
    convoy_catalog(&mut w);
    see(&mut w, 0, sides[1][0].id.0, 24, ContactQuality::Exact);
    let before = naval_engagement_assessment(&w, &sides[0], 0, 24);
    let count = launch_convoys(&mut w, 1);
    assert!(count > 0);
    assert_eq!(naval_engagement_assessment(&w, &sides[0], 0, 24).enemy_convoys, 0, "a spotted escort does not reveal every cargo voyage");
    record_naval_convoy_observation(&mut w, 0, 1, 0, 24);
    let after = naval_engagement_assessment(&w, &sides[0], 0, 24);
    assert_eq!(after.enemy_convoys, count);
    assert!(after.enemy > before.enemy);
    assert_eq!(naval_engagement_assessment(&w, &sides[0], 1, 24).enemy_convoys, 0);
}

#[test]
fn strategy_peace_naval_assessment_checkpoint_restores_decisions_and_thread_order_exactly() {
    let (mut w, sides) = fixture();
    see(&mut w, 0, sides[1][0].id.0, 24, ContactQuality::Medium);
    let bytes = aoww_core::testkit::world_bytes(&w);
    let path = aoww_core::testkit::TempSave::new("naval-assessment");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&w), bytes);
    let mut loaded = w.clone();
    loaded.naval.strength_observations.clear();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(loaded.naval.strength_observations, w.naval.strength_observations);
    let run = |world: &World, n| {
        rayon::ThreadPoolBuilder::new().num_threads(n).build().unwrap().install(|| naval_engagement_will_at(world, &sides, 0, 26))
    };
    assert_eq!(run(&w, 1), run(&loaded, 24));
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), bytes);
}

#[test]
fn strategy_peace_naval_assessment_surface_contact_never_reveals_unseen_submarines() {
    let (mut w, sides) = fixture();
    let fleet = naval_ship_fleet(&w, sides[1][0].id).unwrap().id;
    let identity = naval_search_identity(&w, SearchTarget::SurfaceFleet(fleet)).unwrap();
    let rules = search_rules_from_defines(&w.st.defines);
    advance_naval_search(
        &mut w,
        24,
        &rules,
        &[SearchHourInput { observer: 0, identity, hourly_progress_percent: 100.0, observations: [Some(ContactQuality::Exact), None] }],
    )
    .unwrap();
    assert!(naval_engagement_assessment(&w, &sides[0], 0, 24).enemy.is_none());
    see(&mut w, 0, sides[1][0].id.0, 25, ContactQuality::Low);
    assert!(naval_engagement_assessment(&w, &sides[0], 0, 25).enemy.is_some());
}

#[test]
fn strategy_peace_naval_assessment_real_air_observation_freezes_once_and_same_hour_replay_is_inert() {
    let (mut w, sides) = fixture();
    let id = sides[1][0].id.0;
    record_naval_air_strength_observation(&mut w, 0, id, 0, 24);
    assert!(w.naval.strength_observations.is_empty());
    w.naval.air_recon_spots.push(aoww_core::sim::naval_air_recon::NavalReconSpot {
        observer: 0,
        target: 1,
        ship: id,
        zone: 0,
        fleet: naval_ship_fleet(&w, ShipId(id)).unwrap().id,
        observed_hour: 24,
        quality_micro: 1_000_000,
    });
    record_naval_air_strength_observation(&mut w, 0, id, 0, 24);
    let before = w.naval.strength_observations.clone();
    w.naval.runtime.apply_combat_outcomes(&[(ShipId(id), 50.0)], w.day).unwrap();
    record_naval_air_strength_observation(&mut w, 0, id, 0, 24);
    assert_eq!(w.naval.strength_observations, before);
    record_naval_air_strength_observation(&mut w, 0, id, 0, 25);
    assert_eq!(w.naval.strength_observations, before, "an old valid aviation contact never refreshes hidden damage");
    w.naval.air_recon_spots[0].observed_hour = 25;
    record_naval_air_strength_observation(&mut w, 0, id, 0, 25);
    assert_ne!(w.naval.strength_observations, before);
}

#[test]
fn strategy_peace_naval_assessment_invalid_saved_report_shape_is_rejected_without_enemy_lookup() {
    let (mut original, sides) = fixture();
    see(&mut original, 0, sides[1][0].id.0, 24, ContactQuality::Low);
    for fault in 0..4 {
        let mut w = original.clone();
        match fault {
            0 => w.naval.strength_observations.push(w.naval.strength_observations[0].clone()),
            1 => w.naval.strength_observations[0].ships[0].hp = f64::NAN,
            2 => w.naval.strength_observations[0].observed_hour = 1000,
            _ => w.naval.strength_observations[0].observer = 1,
        }
        let mut b = Bin::writer();
        state_naval_strength_observations(&mut w, &mut b);
        assert!(b.is_err(), "report fault {fault}");
    }
}

#[test]
fn strategy_peace_naval_assessment_fresh_uncertainty_reaches_the_actual_retreat_clock() {
    let (mut base, mut sides) = fixture();
    sides[0][0].stats.lg_attack = 22.4;
    let rules = &mut Arc::make_mut(&mut Arc::make_mut(&mut base.st).defines).naval_condition;
    rules.retreat_chance = 1.0;
    rules.escape_base = 0.0;
    rules.escape_speed = 0.0;
    rules.escape_per_day = 0.0;
    let mut low = base.clone();
    let mut exact = base;
    see(&mut low, 0, sides[1][0].id.0, 31, ContactQuality::Low);
    see(&mut exact, 0, sides[1][0].id.0, 31, ContactQuality::Exact);
    assert!(naval_engagement_will_at(&low, &sides, 0, 32)[0].1);
    assert!(!naval_engagement_will_at(&exact, &sides, 0, 32)[0].1);
    let empty = BTreeSet::new();
    naval_retreat_hour(&mut low, 31, 0, 24, &sides, [&empty, &empty]);
    assert!(!low.naval.condition_runtime.ships.iter().any(|r| r.ship == sides[0][0].id.0 && r.retreat_started.is_some()));
    naval_retreat_hour(&mut low, 32, 0, 24, &sides, [&empty, &empty]);
    naval_retreat_hour(&mut exact, 32, 0, 24, &sides, [&empty, &empty]);
    assert!(low.naval.condition_runtime.ships.iter().any(|r| r.ship == sides[0][0].id.0 && r.retreat_started == Some(32)));
    assert!(!exact.naval.condition_runtime.ships.iter().any(|r| r.ship == sides[0][0].id.0 && r.retreat_started.is_some()));
    see(&mut low, 0, sides[1][0].id.0, 33, ContactQuality::Exact);
    naval_retreat_hour(&mut low, 33, 0, 24, &sides, [&empty, &empty]);
    assert!(
        low.naval.condition_runtime.ships.iter().any(|r| r.ship == sides[0][0].id.0 && r.retreat_started == Some(32)),
        "accepted retreats keep their clock instead of replaying the decision"
    );
}

#[test]
fn strategy_peace_naval_assessment_completed_today_cursor_retains_reports_before_day_rollover() {
    let (mut w, sides) = fixture();
    see(&mut w, 0, sides[1][0].id.0, 47, ContactQuality::Low);
    w.event_queue.script_military_hour = None;
    assert_eq!(w.day, 1);
    prune_naval_strength_observations(&mut w);
    assert_eq!(w.naval.strength_observations[0].observed_hour, 47);
    assert!(validate_naval_strength_observations(&w));
    assert!(naval_engagement_assessment(&w, &sides[0], 0, 47).enemy.is_some());
    assert!(naval_engagement_assessment(&w, &sides[0], 0, 46).enemy.is_none());
    w.day = 3;
    prune_naval_strength_observations(&mut w);
    assert!(w.naval.strength_observations.is_empty());
}

#[test]
fn strategy_peace_naval_assessment_convoy_without_resolved_profile_never_invents_combat_stats() {
    let (mut w, sides) = fixture();
    let before = naval_engagement_assessment(&w, &sides[0], 0, 24).own;
    let count = launch_convoys(&mut w, 0);
    assert!(count > 0);
    let after = naval_engagement_assessment(&w, &sides[0], 0, 24);
    assert_eq!(after.own_convoys, count);
    assert_eq!(after.own, before);
}

#[test]
fn strategy_peace_naval_assessment_unresolved_enemy_convoy_profile_stays_unknown() {
    let (mut w, sides) = fixture();
    see(&mut w, 0, sides[1][0].id.0, 24, ContactQuality::Exact);
    let count = launch_convoys(&mut w, 1);
    assert!(count > 0);
    record_naval_convoy_observation(&mut w, 0, 1, 0, 24);
    let view = naval_engagement_assessment(&w, &sides[0], 0, 24);
    assert_eq!(view.enemy_convoys, count);
    assert!(view.enemy.is_none());
    assert!(
        !naval_engagement_will_at(&w, &sides, 0, 24)[0].0,
        "known cargo identities with unknown capability are never zero enemy strength"
    );
}

#[test]
fn strategy_peace_naval_assessment_real_ship_zero_is_valid_and_survives_complete_checkpoint() {
    let (mut w, sides) = fixture();
    assert_eq!(sides[0][0].id, ShipId(0));
    see(&mut w, 1, 0, 24, ContactQuality::Exact);
    assert!(w.naval.strength_observations.iter().flat_map(|r| &r.ships).any(|s| s.ship == 0));
    assert!(validate_naval_strength_observations(&w));
    let path = aoww_core::testkit::TempSave::new("naval-assessment-zero");
    let bytes = aoww_core::testkit::world_bytes(&w);
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    loaded.naval.strength_observations.clear();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(loaded.naval.strength_observations, w.naval.strength_observations);
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), bytes);
}

#[test]
fn strategy_peace_naval_assessment_convoy_sentinel_round_trip_and_invalid_shapes() {
    let (mut w, _) = fixture();
    w.naval.strength_observations = vec![NavalStrengthObservation {
        observer: 0,
        target: 1,
        zone: 0,
        source: 3,
        key: SearchTarget::Invalid,
        observed_hour: 24,
        quality: ContactQuality::Exact,
        ships: Vec::new(),
        convoys: 7,
    }];
    assert!(validate_naval_strength_observations(&w));
    let expected = w.naval.strength_observations.clone();
    let mut writer = Bin::writer();
    state_naval_strength_observations(&mut w, &mut writer);
    let bytes = writer.written().unwrap();
    w.naval.strength_observations.clear();
    let mut reader = Bin::reader(bytes.clone());
    state_naval_strength_observations(&mut w, &mut reader);
    reader.done().unwrap();
    assert_eq!(w.naval.strength_observations, expected);

    // Source 3 may use the sentinel only in the complete convoy shape.
    for fault in 0..3 {
        let mut invalid = w.clone();
        match fault {
            0 => invalid.naval.strength_observations[0].key = SearchTarget::SurfaceFleet(1),
            1 => invalid.naval.strength_observations[0].convoys = 0,
            _ => invalid.naval.strength_observations[0].source = 0,
        }
        let mut writer = Bin::writer();
        state_naval_strength_observations(&mut invalid, &mut writer);
        assert!(writer.written().is_err(), "invalid shape {fault}");
    }
    // A non-convoy source carrying an encoded sentinel must also fail on read.
    let mut invalid_bytes = bytes;
    invalid_bytes[4 + 6] = 0;
    let mut reader = Bin::reader(invalid_bytes);
    state_naval_strength_observations(&mut w, &mut reader);
    assert!(reader.done().is_err());
}
