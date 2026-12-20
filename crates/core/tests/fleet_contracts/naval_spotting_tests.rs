//! Naval search production gates, actual identities and save continuation witnesses.
use aoww_core::naval_ship_runtime::ShipRole;
use aoww_core::sim::AirWingType;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::NONE;
use aoww_core::sim::NavalMission;
#[cfg(feature = "real-data-tests")]
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::naval_ships::named_counts;
use aoww_core::testkit::scenarios::advance_naval_navigation;
use aoww_core::testkit::scenarios::advance_naval_search;
use aoww_core::testkit::scenarios::apply_naval_organisation_damage;
use aoww_core::testkit::scenarios::begin_combat_repair_return;
use aoww_core::testkit::scenarios::named_naval_combat_hour;
use aoww_core::testkit::scenarios::naval_recon_ship_zone;
use aoww_core::testkit::scenarios::naval_retreat_hour;
use aoww_core::testkit::scenarios::naval_search_air_sources;
use aoww_core::testkit::scenarios::naval_search_identity;
use aoww_core::testkit::scenarios::naval_search_radar;
use aoww_core::testkit::scenarios::naval_search_ship_allowed;
use aoww_core::testkit::scenarios::naval_search_submarine_visible;
use aoww_core::testkit::scenarios::prepare_air_flights_day;
use aoww_core::testkit::scenarios::radar_state_center;
use aoww_core::testkit::scenarios::recon_hostile;
use aoww_core::testkit::scenarios::reconcile_naval_search;
use aoww_core::testkit::scenarios::search_rules_from_defines;
use aoww_core::testkit::scenarios::synchronize_naval_counts;
use aoww_core::testkit::scenarios::tick_naval_search;
use aoww_navy::naval_search::SearchAccess;
use aoww_navy::naval_search::SearchSources;
use aoww_navy::naval_search::SearchTarget;
use aoww_sim_naval_air::air_operations;
use aoww_sim_naval_air::naval_mines::reconcile_naval_mine_runtime;
use aoww_sim_naval_air::naval_spotting::TickReconRelations;
use aoww_sim_naval_air::naval_spotting::naval_search_night_detection;
use aoww_sim_naval_air::naval_spotting::naval_search_source_province;
use aoww_world::types::VoyagePhase;
use std::collections::BTreeSet;
use std::sync::Arc;

fn navy() -> (World, u64, u64) {
    let (mut w, screen, sub) = aoww_core::testkit::observation::navy();
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.naval_search.sub_initial_base = 100.0;
    d.naval_all_activate_hours = 0;
    d.naval_capital_activate_hours = 0;
    d.submarine_revealed_timeout = 0;
    d.naval_gun_cooldowns = [1.0; 3];
    let catalog = Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog);
    let stats = &mut catalog.hulls.get_mut("search_screen").unwrap().stats;
    stats.insert("surface_detection".into(), 100.0);
    stats.insert("sub_detection".into(), 100.0);
    catalog.hulls.get_mut("search_sub").unwrap().stats.insert("sub_visibility".into(), 10.0);
    (w, screen, sub)
}

fn search_progress(w: &World, observer: u16, target: SearchTarget) -> f64 {
    w.naval.search_runtime.contacts.iter().find(|r| r.observer == observer && r.identity.target == target).unwrap().progress_percent
}
fn start_search_retreat(w: &mut World, ship: u64, hour: u32) {
    let instance = w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(ship)).unwrap().clone();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog).classes.insert(
        instance.class.clone(),
        aoww_core::naval_ship_catalog::ShipClass { name: instance.class.clone(), max_organisation: 35.0, ..Default::default() },
    );
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.naval_condition.retreat_chance = 1.0;
    d.naval_condition.escape_base = 0.0;
    apply_naval_organisation_damage(w, &[(ship, 18.0)], hour as u64, false);
    let combat = aoww_core::naval_ship_combat::CombatShip::from_design(
        &instance,
        &w.st.naval_catalog,
        aoww_core::sim::naval_construction::designs::resolve_naval_service_design(w, &instance).unwrap(),
    );
    let empty = BTreeSet::new();
    let sides = [vec![combat], vec![]];
    naval_retreat_hour(w, hour, 0, hour - 8, &sides, [&empty, &empty]);
    assert!(w.naval.condition_runtime.ships.iter().find(|r| r.ship == ship).unwrap().retreat_started.is_some());
}

#[test]
fn naval_spotting_physical_retreat_changes_enemy_search_once_and_preserves_own_search() {
    let (plain, _, target) = navy();
    let mut fleeing = plain.clone();
    start_search_retreat(&mut fleeing, target, 32);
    let mut plain = plain;
    tick_naval_search(&mut plain, 32);
    tick_naval_search(&mut fleeing, 32);
    let target_identity = SearchTarget::Submarine(target);
    let p = search_progress(&plain, 0, target_identity);
    let f = search_progress(&fleeing, 0, target_identity);
    assert!((f - p * fleeing.st.defines.naval_search.fleeing_enemy_spotting).abs() < 1e-9);
    for contact in plain.naval.search_runtime.contacts.iter().filter(|r| r.observer == 1) {
        assert_eq!(
            search_progress(&fleeing, 1, contact.identity.target),
            contact.progress_percent,
            "a fleeing source does not reduce its own search by the enemy multiplier"
        );
    }
    let receipt = fleeing.naval.search_runtime.clone();
    let checksum = aoww_core::sim::world_day::checksum(&fleeing);
    tick_naval_search(&mut fleeing, 32);
    assert_eq!(fleeing.naval.search_runtime, receipt);
    assert_eq!(aoww_core::sim::world_day::checksum(&fleeing), checksum);
    fleeing.day = 2;
    let bytes = aoww_core::testkit::world_bytes(&fleeing);
    let path = aoww_core::testkit::TempSave::new("search-flee");
    aoww_core::sim::save_state::save_to(&fleeing, &path).unwrap();
    let mut loaded = fleeing.clone();
    loaded.naval.search_runtime = Default::default();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), bytes);
    for world in [&mut fleeing, &mut loaded] {
        tick_naval_search(world, 33);
        tick_naval_search(world, 33);
    }
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(&fleeing));
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&fleeing));
}

#[test]
fn naval_spotting_repair_departure_and_rendezvous_use_visibility_without_fleeing_speed() {
    let (mut returning, _, target) = navy();
    // Faster repair travel is not itself a battle-retreat decision. The old
    // consumer incorrectly subtracted a 0.5 speed delta for this order.
    Arc::make_mut(&mut Arc::make_mut(&mut returning.st).naval_catalog)
        .hulls
        .get_mut("search_sub")
        .unwrap()
        .stats
        .insert("naval_speed".into(), 40.0);
    let template = returning.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(target)).unwrap().clone();
    let before = named_counts(&returning);
    let companion = returning
        .naval
        .runtime
        .register(aoww_core::naval_ship_runtime::ShipDraft {
            owner: template.owner,
            class: template.class,
            role: template.role,
            hull: template.hull,
            variant: template.variant,
            name: "rendezvous companion".into(),
            fleet: template.fleet,
            home_port: None,
            hp: template.hp,
            hp_max: template.hp_max,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    synchronize_naval_counts(&mut returning, &before);
    assert!(begin_combat_repair_return(&mut returning, target, 32));
    returning.naval.repair_return_last_hour = Some(32);
    assert!(begin_combat_repair_return(&mut returning, companion, 32));
    returning.naval.repair_returns.get_mut(&companion).unwrap().phase = VoyagePhase::Returning;
    reconcile_naval_mine_runtime(&mut returning);
    aoww_core::testkit::scenarios::reconcile_unit_fuel_buffers(&mut returning);
    let mut rendezvous = returning.clone();
    rendezvous.naval.repair_returns.get_mut(&target).unwrap().phase = VoyagePhase::Returning;
    tick_naval_search(&mut returning, 32);
    tick_naval_search(&mut rendezvous, 32);
    let repair = search_progress(&returning, 0, SearchTarget::Submarine(target));
    let meeting = search_progress(&rendezvous, 0, SearchTarget::Submarine(target));
    assert_eq!(
        search_progress(&returning, 0, SearchTarget::Submarine(companion)),
        meeting,
        "mixed phase0/phase2 actors retain each ship's own visibility state"
    );
    assert!(
        (repair - meeting * returning.st.defines.naval_search.returning_visibility).abs() < 1e-9,
        "phase0 visibility only, no running-away speed reduction"
    );
    assert!(repair > returning.st.defines.naval_search.minimum);
    let mut both = returning.clone();
    both.naval.search_runtime = Default::default();
    start_search_retreat(&mut both, target, 32);
    tick_naval_search(&mut both, 32);
    let expected = (repair * both.st.defines.naval_search.fleeing_enemy_spotting - 10.0 * both.st.defines.naval_search.fleeing_speed)
        .max(both.st.defines.naval_search.minimum);
    assert!(
        (search_progress(&both, 0, SearchTarget::Submarine(target)) - expected).abs() < 1e-9,
        "repair and retreat are independent, each coefficient appears once"
    );
    for world in [&mut returning, &mut rendezvous] {
        world.day = 2;
        let path = aoww_core::testkit::TempSave::new("search-repair");
        let bytes = aoww_core::testkit::world_bytes(world);
        aoww_core::sim::save_state::save_to(world, &path).unwrap();
        let mut loaded = world.clone();
        loaded.naval.search_runtime = Default::default();
        aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
        assert_eq!(aoww_core::testkit::world_bytes(&loaded), bytes);
        tick_naval_search(world, 33);
        tick_naval_search(&mut loaded, 33);
        assert_eq!(aoww_core::testkit::world_bytes(&loaded), aoww_core::testkit::world_bytes(world));
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native independent repair/fleeing search coefficients")]
fn native_naval_spotting_repair_and_actual_retreat_consume_distinct_coefficients() {
    let dir = aoww_core::testkit::game_dir().expect("installed native defines required");
    let native = aoww_core::defines::load(&dir.join("common/defines")).unwrap();
    assert_eq!(
        (native.naval_search.returning_visibility, native.naval_search.fleeing_enemy_spotting, native.naval_search.fleeing_speed),
        (0.9, 0.8, 0.5)
    );
    let (mut normal, _, target) = navy();
    Arc::make_mut(&mut Arc::make_mut(&mut normal.st).defines).naval_search = native.naval_search;
    let mut retreat = normal.clone();
    start_search_retreat(&mut retreat, target, 32);
    tick_naval_search(&mut normal, 32);
    tick_naval_search(&mut retreat, 32);
    assert!(
        (search_progress(&retreat, 0, SearchTarget::Submarine(target))
            - search_progress(&normal, 0, SearchTarget::Submarine(target)) * 0.8)
            .abs()
            < 1e-9
    );
    let mut repair = normal.clone();
    repair.naval.search_runtime = Default::default();
    assert!(begin_combat_repair_return(&mut repair, target, 32));
    repair.naval.repair_return_last_hour = Some(32);
    tick_naval_search(&mut repair, 32);
    assert!(
        (search_progress(&repair, 0, SearchTarget::Submarine(target)) - search_progress(&normal, 0, SearchTarget::Submarine(target)) * 0.9)
            .abs()
            < 1e-9
    );
}

#[test]
fn naval_spotting_actual_sources_gate_new_battle_and_distinct_sea_strike_thresholds() {
    let (mut w, _, sub) = navy();
    let rules = search_rules_from_defines(&w.st.defines);
    tick_naval_search(&mut w, 24);
    let fleet = w.naval.fleet_registry.fleets.iter().find(|f| f.owner == 1).unwrap().id;
    let record =
        w.naval.search_runtime.contacts.iter().find(|r| r.observer == 0 && r.identity.target == SearchTarget::SurfaceFleet(fleet)).unwrap();
    assert!(record.progress_percent > 10.0 && record.progress_percent < 100.0);
    assert!(naval_search_ship_allowed(&w, 0, sub, 24, SearchAccess::SeaAirStrike));
    assert!(!naval_search_ship_allowed(&w, 0, sub, 24, SearchAccess::NewNavalBattle));
    let before = w.naval.search_runtime.clone();
    tick_naval_search(&mut w, 24);
    assert_eq!(w.naval.search_runtime, before);
    named_naval_combat_hour(&mut w, 24);
    assert!(w.naval.battles.is_empty());
    for hour in 25..34 {
        tick_naval_search(&mut w, hour);
    }
    assert!(naval_search_ship_allowed(&w, 0, sub, 33, SearchAccess::NewNavalBattle));
    assert!(naval_search_submarine_visible(&w, 0, sub, 33, &rules));
    named_naval_combat_hour(&mut w, 33);
    assert!(!w.naval.battles.is_empty());
}

#[test]
fn naval_spotting_zero_real_detection_keeps_base_but_never_discovers_sub_identity() {
    let (mut w, _, sub) = navy();
    let catalog = Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog);
    let stats = &mut catalog.hulls.get_mut("search_screen").unwrap().stats;
    stats.insert("surface_detection".into(), 0.0);
    stats.insert("sub_detection".into(), 0.0);
    tick_naval_search(&mut w, 24);
    let record =
        w.naval.search_runtime.contacts.iter().find(|r| r.observer == 0 && r.identity.target == SearchTarget::Submarine(sub)).unwrap();
    assert_eq!(record.progress_percent, 1.0);
    assert_eq!(record.observations, [None; 2]);
    for hour in 25..124 {
        w.day = (hour / 24) as u32;
        tick_naval_search(&mut w, hour);
    }
    assert!(!naval_search_ship_allowed(&w, 0, sub, 123, SearchAccess::NewNavalBattle));
    assert!(!naval_search_ship_allowed(&w, 0, sub, 123, SearchAccess::SeaAirStrike));
}

#[test]
fn naval_spotting_real_move_regroup_and_owner_change_invalidate_without_copying_sub_identity() {
    let (mut w, screen, sub) = navy();
    tick_naval_search(&mut w, 24);
    let fleet = w.naval.fleet_registry.fleets.iter().find(|f| f.owner == 1).unwrap().id;
    let record = w
        .naval
        .search_runtime
        .contacts
        .iter()
        .find(|r| r.observer == 0 && r.identity.target == SearchTarget::Submarine(sub))
        .unwrap()
        .clone();
    assert!(naval_search_ship_allowed(&w, 0, sub, 24, SearchAccess::SeaAirStrike));
    // Detaching at sea invalidates the fleet contact, while this same actual
    // submarine remains observable on its independent physical return voyage.
    aoww_core::sim::naval_ships::transfer_named_ships(&mut w, CountryId(1), &[sub], None).unwrap();
    assert!(!w.naval.search_runtime.contacts.iter().any(|r| r.identity.target == SearchTarget::SurfaceFleet(fleet)));
    assert!(w.naval.transfer_voyages.contains_key(&sub));
    assert_eq!(w.naval.runtime.ship(aoww_core::naval_ship_runtime::ShipId(sub)).unwrap().fleet, None);
    assert_eq!(naval_search_identity(&w, SearchTarget::Submarine(sub)), Some(record.identity.clone()));
    reconcile_naval_search(&mut w);
    assert!(w.naval.search_runtime.contacts.contains(&record));
    assert!(naval_search_ship_allowed(&w, 0, sub, 24, SearchAccess::SeaAirStrike));
    let arrival = aoww_core::testkit::observation::return_observation_ship_to_port(&mut w, sub);
    assert!(arrival > 24);
    assert!(naval_search_identity(&w, SearchTarget::Submarine(sub)).is_none());
    assert!(!w.naval.search_runtime.contacts.contains(&record));
    assert!(!naval_search_ship_allowed(&w, 0, sub, arrival, SearchAccess::SeaAirStrike));
    let own = w.naval.fleet_registry.fleets.iter().find(|f| f.owner == 0).unwrap().id;
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetMission {
            owner: CountryId(0),
            fleet_id: own,
            mission: NavalMission::Hold,
            target_zone: None,
        }),
    );
    assert!(naval_search_identity(&w, SearchTarget::SurfaceShip(screen)).is_none());
}

#[test]
fn naval_spotting_actual_hour_driver_and_thread_counts_save_identical_contact_bytes() {
    let (w, _, _) = navy();
    let mut one = w.clone();
    let mut eight = w;
    for (world, threads) in [(&mut one, 1), (&mut eight, 8)] {
        world.divisions.clear();
        aoww_core::testkit::steps::rebuild_front(world);
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| aoww_core::testkit::steps::hours(world));
        assert_eq!(world.naval.search_runtime.last_hour, Some(47));
        assert!(!world.naval.search_runtime.contacts.is_empty());
    }
    assert_eq!(aoww_core::testkit::world_bytes(&one), aoww_core::testkit::world_bytes(&eight));
    assert_eq!(aoww_core::sim::world_day::checksum(&one), aoww_core::sim::world_day::checksum(&eight));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed native naval search data")]
fn naval_spotting_native_inputs_retain_namespaces_thresholds_and_two_quality_clocks() {
    let dir = aoww_core::testkit::game_dir().expect("requires installed native naval search data");
    let d = aoww_core::defines::load(&dir.join("common/defines")).unwrap();
    let r = search_rules_from_defines(&d);
    assert_eq!((r.base, r.radar_base, r.navy_base, r.air_base, r.decryption_base), (1.0, 5.0, 10.0, 20.0, 10.0));
    assert_eq!((r.low_threshold, r.medium_threshold, r.drop_hours), (10.0, 70.0, [4, 12]));
    assert_eq!((d.naval_search.crypto_min, d.naval_search.crypto_max), (5.0, 40.0));
    assert_eq!((d.naval_search.catching_speed, d.naval_search.fleeing_speed), (0.2, 0.5));
}

#[test]
fn naval_search_tick_relations_preserve_directed_edges_and_ascending_observers() {
    let mut calls = 0;
    let index = TickReconRelations::build(5, [4, 2, 3, 2, 4], |observer, target| {
        calls += 1;
        matches!((observer, target), (0, 2) | (4, 1))
    });
    assert_eq!(calls, 2 * 5 * 3, "each unique owner has exactly one bounded directed scan");
    assert_eq!(index.observers(CountryId(2)), &[0]);
    assert!(index.relevant(CountryId(2)), "incoming-only target hulls must remain available");
    assert!(index.relevant(CountryId(4)), "outgoing-only source hulls must remain available");
    assert!(!index.relevant(CountryId(3)), "only a fully disconnected owner may skip stats");
    assert!(index.observers(CountryId(4)).is_empty());
    // Country 0 has no entry in owners but remains an observing country. This
    // is how radar/air/crypto observers without hulls retain all target inputs.
    let all = TickReconRelations::build(5, [2], |observer, target| target == 2 && observer != 2);
    assert_eq!(all.observers(CountryId(2)), &[0, 1, 3, 4]);
}

#[test]
fn naval_search_tick_relations_match_live_recon_contract_and_do_not_assume_alliances() {
    let (mut w, _, _) = navy();
    let owners = [0, 1];
    let assert_oracle = |w: &World| {
        let index = TickReconRelations::build(w.st.n_countries as u16, owners, |a, b| recon_hostile(w, a, b));
        for owner in owners {
            let expected: Vec<_> = (0..w.st.n_countries as u16).filter(|&observer| recon_hostile(w, observer, owner)).collect();
            let outgoing = (0..w.st.n_countries as u16).any(|target| recon_hostile(w, owner, target));
            assert_eq!(index.observers(CountryId(owner)), expected.as_slice());
            assert_eq!(index.relevant(CountryId(owner)), outgoing || !expected.is_empty());
        }
    };
    assert!(recon_hostile(&w, 0, 1));
    assert_oracle(&w);
    // Current recon_hostile is alive + actual war, not a faction/permission
    // approximation. Preserve that contract even in a deliberate edge fixture.
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[1] = Some(0);
    assert!(recon_hostile(&w, 0, 1));
    assert_oracle(&w);
    w.wars.end(0, 1);
    assert!(!recon_hostile(&w, 0, 1));
    assert_oracle(&w);
    w.wars.declare(0, 1);
    w.alive[1] = false;
    assert!(!recon_hostile(&w, 0, 1));
    assert!(!recon_hostile(&w, 1, 0));
    assert_oracle(&w);
}

#[test]
fn naval_search_empty_tick_reconciles_like_runtime_and_relations_refresh_next_hour() {
    let (mut w, _, _) = navy();
    tick_naval_search(&mut w, 24);
    assert!(!w.naval.search_runtime.contacts.is_empty());
    let old_hour = w.naval.search_runtime.last_hour;
    w.wars.end(0, 1);
    // advance_hour intentionally reconciles then returns false without moving
    // last_hour on an empty input batch. Preserve that existing clock rule.
    let mut expected = w.clone();
    let rules = search_rules_from_defines(&w.st.defines);
    assert_eq!(advance_naval_search(&mut expected, 25, &rules, &[]), Ok(false));
    tick_naval_search(&mut w, 25);
    assert_eq!(w.naval.search_runtime, expected.naval.search_runtime);
    assert!(w.naval.search_runtime.contacts.is_empty());
    assert_eq!(w.naval.search_runtime.last_hour, old_hour);
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&expected));
    w.wars.declare(0, 1);
    tick_naval_search(&mut w, 26);
    assert_eq!(w.naval.search_runtime.last_hour, Some(26));
    assert!(!w.naval.search_runtime.contacts.is_empty(), "a new hour sees new diplomacy; no cross-hour cache");
    let bytes = aoww_core::testkit::world_bytes(&w);
    tick_naval_search(&mut w, 26);
    assert_eq!(aoww_core::testkit::world_bytes(&w), bytes, "duplicate-hour guard remains authoritative");
    w.alive[1] = false;
    let mut dead_expected = w.clone();
    assert_eq!(advance_naval_search(&mut dead_expected, 27, &rules, &[]), Ok(false));
    tick_naval_search(&mut w, 27);
    assert_eq!(w.naval.search_runtime, dead_expected.naval.search_runtime);
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&dead_expected));
}

#[test]
fn naval_search_empty_radar_and_air_candidates_keep_exact_zero_without_mutation() {
    let (mut w, _, _) = navy();
    w.buildings.state_radar.fill(0);
    assert!(w.air.wings.is_empty());
    let before = aoww_core::testkit::world_bytes(&w);
    for zone in [0, NONE] {
        assert_eq!(naval_search_radar(&w, 0, zone).to_bits(), 0.0f64.to_bits());
        assert!(naval_search_air_sources(&w, 0, zone, false, 24).is_empty());
        assert!(naval_search_air_sources(&w, 0, zone, true, 24).is_empty());
    }
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "empty read-only source queries do not change saved state");
    // Keep a real station positive path: empty fast-return must not swallow it.
    let state = (0..w.st.states.len())
        .find(|&state| aoww_core::sim::world_map_state::state_holder(&w, state) == 0 && radar_state_center(&w, state).is_some())
        .unwrap();
    w.buildings.state_radar[state] = 1;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).radar_range_base = 1_000_000.0;
    assert_eq!(naval_search_radar(&w, 0, 0), 1.0, "the actual station covers this bounded sea map");
    assert_eq!(
        naval_search_radar(&w, 0, NONE).to_bits(),
        0.0f64.to_bits(),
        "station present but no sea geometry preserves total-zero path"
    );
}

#[test]
fn naval_search_air_prefilter_uses_only_existing_owner_and_zone_predicate() {
    let (mut w, _, _) = navy();
    Arc::make_mut(&mut w.st).sea_zone_air_zone = vec![0];
    let foreign_base = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 1).unwrap() as u16;
    let own_base = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 0).unwrap() as u16;
    let mut foreign = aoww_core::testkit::new_fixture_wing(&mut w, 1, foreign_base, AirWingType::Fighter, 0);
    foreign.target_zone = Some(0);
    let mut wrong_zone = aoww_core::testkit::new_fixture_wing(&mut w, 0, own_base, AirWingType::Fighter, 0);
    wrong_zone.target_zone = Some(1);
    w.air.wings.extend([wrong_zone, foreign]);
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(naval_search_air_sources(&w, 0, 0, false, 24).is_empty());
    assert!(naval_search_air_sources(&w, 0, 0, true, 24).is_empty());
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    // No assertion about a matching zero-count wing: matching candidates keep
    // the original mission/assessment/paid-flight chain, even for unusual data.
}

#[test]
fn naval_night_search_source_boundary_zero_and_modifier_source() {
    let (mut w, screen, _) = navy();
    let p = naval_search_source_province(&w, screen).expect("physical observer cursor");
    let day = (0..24).find(|&h| !air_operations::is_night(&w.st.map, p, h)).unwrap();
    let night = (0..24).find(|&h| air_operations::is_night(&w.st.map, p, h)).unwrap();
    let offset = ((w.st.map.centroid[p].0 as f64 / w.st.map.width.max(1) as f64 * 24.0).floor() as u32) % 24;
    let at = |local: u32| (local + 24 - offset) % 24;
    assert!(!air_operations::is_night(&w.st.map, p, at(6)));
    assert!(air_operations::is_night(&w.st.map, p, at(18)));
    assert_eq!(naval_search_night_detection(&w, screen, night as u64, -0.0, 0.0).to_bits(), (-0.0f64).to_bits());
    assert_eq!(naval_search_night_detection(&w, screen, day as u64, 10.0, 0.1), 10.0);
    assert_eq!(naval_search_night_detection(&w, screen, night as u64, 10.0, -1.0), 0.0);
    assert_eq!(naval_search_night_detection(&w, u64::MAX, night as u64, 10.0, 0.1), 10.0);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data).ideas.insert(
        "night_search_test".into(),
        aoww_core::ideas_data::IdeaDef {
            modifiers: std::collections::BTreeMap::from([("night_spotting_chance".into(), 0.1)]),
            ..Default::default()
        },
    );
    let script = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse("add_ideas=night_search_test").0, &Default::default());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script, 0);
    assert_eq!(w.countries.country_mods[0].night_spotting_chance, 0.1);
    assert!(naval_search_night_detection(&w, screen, night as u64, 10.0, w.countries.country_mods[0].night_spotting_chance) > 10.0);
    let script = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse("remove_ideas=night_search_test").0, &Default::default());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script, 0);
    assert_eq!(w.countries.country_mods[0].night_spotting_chance, 0.0);
}

#[test]
fn naval_night_search_contact_full_header_reload_and_threads() {
    let (mut seed, screen, target) = navy();
    Arc::make_mut(&mut Arc::make_mut(&mut seed.st).idea_data).ideas.insert(
        "night_search_test".into(),
        aoww_core::ideas_data::IdeaDef {
            modifiers: std::collections::BTreeMap::from([("night_spotting_chance".into(), 0.1)]),
            ..Default::default()
        },
    );
    let script = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse("add_ideas=night_search_test").0, &Default::default());
    aoww_core::script::effect_dispatch::run_effects(&mut seed, &script, 0);
    let p = naval_search_source_province(&seed, screen).unwrap();
    let hour = (24..48).find(|&h| air_operations::is_night(&seed.st.map, p, h % 24)).unwrap() as u64;
    seed.day = (hour / 24) as u32;
    let path = aoww_core::testkit::TempSave::new("night-search");
    aoww_core::sim::save_state::save_to(&seed, &path).unwrap();
    let bytes = aoww_core::save::read(&path).unwrap();
    let mut loaded = seed.clone();
    aoww_core::testkit::load_complete(&mut loaded, bytes).expect("complete Header and validated world");
    assert_eq!(aoww_core::sim::world_day::checksum(&seed), aoww_core::sim::world_day::checksum(&loaded));
    assert_eq!(loaded.countries.country_mods[0].night_spotting_chance, 0.1);
    let mut one = seed.clone();
    let mut eight = loaded;
    let pool1 = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let pool8 = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    pool1.install(|| tick_naval_search(&mut one, hour));
    pool8.install(|| tick_naval_search(&mut eight, hour));
    assert_eq!(one.naval.search_runtime, eight.naval.search_runtime);
    assert!(one.naval.search_runtime.contacts.iter().any(|c| c.observer == 0 && c.identity.target == SearchTarget::Submarine(target)));
    aoww_core::sim::save_state::save_to(&one, &path).unwrap();
    let bytes = aoww_core::save::read(&path).unwrap();
    let mut reload = one.clone();
    aoww_core::testkit::load_complete(&mut reload, bytes).unwrap();
    pool1.install(|| tick_naval_search(&mut one, hour + 1));
    pool8.install(|| tick_naval_search(&mut reload, hour + 1));
    assert_eq!(one.naval.search_runtime, reload.naval.search_runtime);
    assert_eq!(aoww_core::sim::world_day::checksum(&one), aoww_core::sim::world_day::checksum(&reload));
    assert_eq!(aoww_core::testkit::world_bytes(&one), aoww_core::testkit::world_bytes(&reload));
}

#[test]
fn naval_night_search_tick_zero_day_and_opponent_isolation() {
    let (seed, screen, target) = navy();
    let p = naval_search_source_province(&seed, screen).unwrap();
    let day = (24..48).find(|&h| !air_operations::is_night(&seed.st.map, p, h % 24)).unwrap() as u64;
    let night = (24..48).find(|&h| air_operations::is_night(&seed.st.map, p, h % 24)).unwrap() as u64;
    let mut baseline = seed.clone();
    let mut daylight = seed.clone();
    daylight.countries.country_mods[0].night_spotting_chance = 0.5;
    tick_naval_search(&mut baseline, day);
    tick_naval_search(&mut daylight, day);
    assert_eq!(
        search_progress(&baseline, 0, SearchTarget::Submarine(target)).to_bits(),
        search_progress(&daylight, 0, SearchTarget::Submarine(target)).to_bits()
    );
    let mut plain = seed.clone();
    let mut own = seed.clone();
    let mut enemy = seed.clone();
    own.countries.country_mods[0].night_spotting_chance = 0.5;
    enemy.countries.country_mods[1].night_spotting_chance = 0.5;
    tick_naval_search(&mut plain, night);
    tick_naval_search(&mut own, night);
    tick_naval_search(&mut enemy, night);
    let a = search_progress(&plain, 0, SearchTarget::Submarine(target));
    assert!(search_progress(&own, 0, SearchTarget::Submarine(target)) > a);
    assert_eq!(search_progress(&enemy, 0, SearchTarget::Submarine(target)).to_bits(), a.to_bits());
}

use aoww_core::testkit::spotting::{source_rows, traced_tick};
fn complete_bytes(w: &World, _label: &str) -> Vec<u8> {
    let p = aoww_core::testkit::TempSave::new("night-r2");
    aoww_core::sim::save_state::save_to(w, &p).expect("full save including Header");
    aoww_core::save::read(&p).unwrap()
}
fn validated(w: &World, label: &str) -> World {
    let bytes = complete_bytes(w, label);
    let mut out = w.clone();
    aoww_core::testkit::load_complete(&mut out, bytes.clone()).expect("complete reader before comparison");
    assert_eq!(complete_bytes(&out, label), bytes);
    assert_eq!(aoww_core::sim::world_day::checksum(&out), aoww_core::sim::world_day::checksum(w));
    out
}
#[test]
fn night_zero_original_source_bits_complete_reader_and_continuation() {
    let (seed, _, sub) = navy();
    let seed = validated(&seed, "zero-initial");
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let mut old = seed.clone();
    let mut new = seed.clone();
    let a = one.install(|| traced_tick(&mut old, 24, false));
    let b = eight.install(|| traced_tick(&mut new, 24, true));
    assert!(!a.is_empty());
    assert_eq!(a, b);
    assert!(b.iter().all(|r| r.4 == r.5));
    assert!(new.naval.search_runtime.contacts.iter().any(|c| c.observer == 0 && c.identity.target == SearchTarget::Submarine(sub)));
    assert_eq!(old.naval.search_runtime, new.naval.search_runtime);
    assert_eq!(complete_bytes(&old, "zero-old"), complete_bytes(&new, "zero-new"));
    let mut reloaded = validated(&new, "zero-after");
    one.install(|| traced_tick(&mut old, 25, false));
    eight.install(|| traced_tick(&mut reloaded, 25, true));
    assert_eq!(old.naval.search_runtime, reloaded.naval.search_runtime);
    assert_eq!(complete_bytes(&old, "zero-old-next"), complete_bytes(&reloaded, "zero-reload-next"));
}

#[test]
fn naval_search_parallel_threshold_matches_traced_serial_ticks() {
    let (mut seed, _, sub) = navy();
    seed.countries.country_mods[1].navy_visibility = 0.15;
    seed.countries.country_mods[1].spotting_chance_against = -0.1;
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    // The two physical fleets also supply a separate submarine target.
    assert_eq!(seed.naval.fleet_registry.fleets.len(), 2);
    for fleet in &seed.naval.fleet_registry.fleets {
        assert!(naval_search_identity(&seed, SearchTarget::SurfaceFleet(fleet.id)).is_some());
    }
    assert!(naval_search_identity(&seed, SearchTarget::Submarine(sub)).is_some());
    let mut extra = seed.naval.fleet_registry.fleets.iter().find(|f| f.owner == 1).unwrap().clone();
    extra.screens = 1;
    extra.submarines = 0;
    extra.capitals = 0;
    // Initialize the script policy before testing the untraced grouped path.
    let script = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse("set_variable = { sight = 1 }").0, &Default::default());
    aoww_core::script::effect_dispatch::run_effects(&mut seed, &script, 0);
    for targets in [47, 48, 49, 127, 128, 129] {
        while seed.naval.fleet_registry.fleets.len() + 1 < targets {
            extra.id = seed.naval.fleet_registry.next_fleet_id;
            seed.naval.fleet_registry.next_fleet_id += 1;
            seed.naval.fleet_registry.fleets.push(extra.clone());
        }
        let mut serial = seed.clone();
        let mut a = seed.clone();
        let mut b = seed.clone();
        for hour in [24, 25] {
            // Tracing forces the scalar implementation regardless of target count.
            let rows = source_rows(&mut serial, hour, true);
            assert_eq!(rows.len(), targets);
            one.install(|| tick_naval_search(&mut a, hour));
            eight.install(|| tick_naval_search(&mut b, hour));
            assert_eq!(a.naval.search_runtime, serial.naval.search_runtime, "{targets} targets, hour {hour}, one worker");
            assert_eq!(b.naval.search_runtime, serial.naval.search_runtime, "{targets} targets, hour {hour}, eight workers");
        }
    }
}

#[test]
fn night_search_original_non_navy_components_and_actual_access() {
    let (mut seed, screen, sub) = navy();
    let p = naval_search_source_province(&seed, screen).unwrap();
    let hour = (24..48).find(|&h| air_operations::is_night(&seed.st.map, p, h % 24)).unwrap() as u64;
    seed.countries.country_mods[0].night_spotting_chance = 0.5;
    // Radar is an actual owned station; all other source fields are captured
    // from the production path, including an empty air/crypto source.
    if let Some(s) = (0..seed.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&seed, s) == 0) {
        seed.buildings.state_radar[s] = 1;
    }
    let mut old = seed.clone();
    let mut new = seed;
    let a = source_rows(&mut old, hour, false);
    let b = source_rows(&mut new, hour, true);
    let target = SearchTarget::Submarine(sub);
    let x = &a.iter().find(|r| r.0 == 0 && r.1 == target).unwrap().2;
    let y = &b.iter().find(|r| r.0 == 0 && r.1 == target).unwrap().2;
    assert_eq!(x.radar_fraction.to_bits(), y.radar_fraction.to_bits());
    assert_eq!(x.decryption_fraction.to_bits(), y.decryption_fraction.to_bits());
    assert_eq!(x.plane_detection, y.plane_detection);
    assert!(x.navy_detection.iter().zip(&y.navy_detection).any(|(x, y)| y > x));
    assert!(new.naval.search_runtime.contacts.iter().any(|r| r.observer == 0 && r.identity.target == target));
    assert!(naval_search_ship_allowed(&new, 0, sub, hour, SearchAccess::SeaAirStrike));
    let enemy_fleet = new.naval.fleet_registry.fleets.iter().find(|f| f.owner == 1).unwrap().id;
    assert!(
        new.naval.search_runtime.contacts.iter().any(|r| r.observer == 0 && r.identity.target == SearchTarget::SurfaceFleet(enemy_fleet))
    );
    for h in hour + 1..hour + 10 {
        tick_naval_search(&mut new, h);
    }
    assert!(naval_search_ship_allowed(&new, 0, sub, hour + 9, SearchAccess::NewNavalBattle));
}

#[test]
fn night_search_two_physical_fleets_same_zone_distinct_longitude() {
    use aoww_core::naval_ship_runtime::ShipDraft;
    use aoww_core::naval_ship_runtime::ShipId;
    let (mut w, first, target) = navy();
    // Add a second real source at a different actual owned coastal port.
    let first_port = w.naval.runtime.ship(ShipId(first)).unwrap().home_port.unwrap();
    let port = (0..w.st.map.defs.len())
        .filter(|&p| w.st.map.defs[p].coastal && w.controller[p] == 0 && p as u32 != first_port)
        .max_by_key(|&p| w.st.map.centroid[p].0 as u32)
        .expect("second owned coastal province") as u32;
    let st = Arc::make_mut(&mut w.st);
    st.naval_bases[port as usize] = 1;
    if !st.naval_base_provinces.contains(&port) {
        st.naval_base_provinces.push(port);
        st.naval_base_provinces.sort_unstable();
    }
    let ship = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "search_screen".into(),
            role: ShipRole::Screen,
            hull: "search_screen".into(),
            variant: None,
            name: "second observer".into(),
            fleet: None,
            home_port: Some(port),
            hp: 1000.0,
            hp_max: 1000.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.ships[0] += 1;
    let fleet = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[ship]).unwrap();
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::AirNavy(aoww_core::sim::AirNavyCommand::SetFleetMission {
            owner: CountryId(0),
            fleet_id: fleet,
            mission: NavalMission::Patrol,
            target_zone: Some(0),
        }),
    );
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap().mission_efficiency = 100;
    for hour in 25..=48 {
        w.day = (hour / 24) as u32;
        aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, hour);
        advance_naval_navigation(&mut w, hour);
    }
    assert_eq!(naval_recon_ship_zone(&w, first), Some(0));
    assert_eq!(naval_recon_ship_zone(&w, ship), Some(0));
    assert_eq!(w.naval.runtime.ship(ShipId(ship)).unwrap().owner, 0);
    assert_eq!(w.naval.runtime.ship(ShipId(ship)).unwrap().hull, "search_screen");
    w = validated(&w, "two-physical-fleets");
    let a = naval_search_source_province(&w, first).unwrap();
    let b = naval_search_source_province(&w, ship).unwrap();
    assert_ne!(a, b, "formal navigation must reach distinct physical vertices");
    let hour = (48..72)
        .find(|&h| air_operations::is_night(&w.st.map, a, h % 24) != air_operations::is_night(&w.st.map, b, h % 24))
        .expect("physical sources cross a local light boundary") as u64;
    w.day = (hour / 24) as u32;
    w.countries.country_mods[0].night_spotting_chance = 0.5;
    let rows = traced_tick(&mut w, hour, true);
    let x = rows.iter().find(|r| r.0 == 0 && r.2 && r.3 == first).expect("first source");
    let y = rows.iter().find(|r| r.0 == 0 && r.2 && r.3 == ship).expect("second source");
    assert_eq!(x.4 != x.5, air_operations::is_night(&w.st.map, a, (hour % 24) as u32));
    assert_eq!(y.4 != y.5, air_operations::is_night(&w.st.map, b, (hour % 24) as u32));
    assert!(w.naval.search_runtime.contacts.iter().any(|c| c.observer == 0 && c.identity.target == SearchTarget::Submarine(target)));
}

fn paid_patrol_world() -> (World, u64, u64) {
    let (mut w, screen, target) = navy();
    let p = naval_search_source_province(&w, screen).unwrap();
    let hour = (24..48).find(|&h| air_operations::is_night(&w.st.map, p, h % 24)).unwrap() as u64;
    w.day = (hour / 24) as u32;
    Arc::make_mut(&mut w.st).sea_zone_air_zone = vec![0];
    let (wing, _) = aoww_core::testkit::observation::memo_scout(&mut w);
    assert_eq!(w.air.wings.iter().find(|a| a.id == wing).unwrap().wing_type, AirWingType::Scout);
    aoww_core::testkit::deck::settle(&mut w, wing);
    w = validated(&w, "paid-patrol-initial");
    aoww_core::testkit::fuel_fixture_airports(&mut w);
    prepare_air_flights_day(&mut w);
    assert!(w.air.wing_flights.iter().any(|r| r.wing == wing && r.sorties > 0));
    (w, target, hour)
}

#[test]
fn naval_search_parallel_models_match_serial_before_and_after_flight_removal() {
    let (mut serial, _, hour) = paid_patrol_world();
    let mut extra = serial.naval.fleet_registry.fleets.iter().find(|f| f.owner == 1).unwrap().clone();
    extra.screens = 1;
    extra.submarines = 0;
    extra.capitals = 0;
    while serial.naval.fleet_registry.fleets.len() < 128 {
        extra.id = serial.naval.fleet_registry.next_fleet_id;
        serial.naval.fleet_registry.next_fleet_id += 1;
        serial.naval.fleet_registry.fleets.push(extra.clone());
    }
    let pool = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let mut parallel = serial.clone();
    for h in [hour, hour + 1] {
        let rows = source_rows(&mut serial, h, true);
        assert!(rows.len() >= 128);
        assert_eq!(rows.iter().any(|r| !r.2.plane_detection.is_empty()), h == hour);
        pool.install(|| tick_naval_search(&mut parallel, h));
        assert_eq!(parallel.naval.search_runtime, serial.naval.search_runtime);
        serial.air.wing_flights.clear();
        parallel.air.wing_flights.clear();
    }
}

#[test]
fn night_search_nonzero_paid_patrol_radar_crypto_are_not_scaled() {
    let (mut w, target, hour) = paid_patrol_world();
    let station = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 0).unwrap();
    w.buildings.state_radar[station] = 6;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data).ideas.insert(
        "night_open".into(),
        aoww_core::ideas_data::IdeaDef {
            modifiers: std::collections::BTreeMap::from([("navy_intel_to_others".into(), 80.0)]),
            ..Default::default()
        },
    );
    let script = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse("add_ideas=night_open").0, &Default::default());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script, 1);
    w.countries.country_mods[0].night_spotting_chance = 0.5;
    let mut before = w.clone();
    let mut after = w;
    let old = source_rows(&mut before, hour, false);
    let new = source_rows(&mut after, hour, true);
    let find = |rows: &Vec<(u16, SearchTarget, SearchSources)>| {
        rows.iter().find(|r| r.0 == 0 && r.1 == SearchTarget::Submarine(target)).unwrap().2.clone()
    };
    let a = find(&old);
    let b = find(&new);
    assert!(a.radar_fraction > 0.0);
    assert!(!a.plane_detection.is_empty());
    assert_ne!(a.decryption_fraction, 0.0);
    assert_eq!(a.radar_fraction.to_bits(), b.radar_fraction.to_bits());
    assert_eq!(a.plane_detection, b.plane_detection);
    assert_eq!(a.decryption_fraction.to_bits(), b.decryption_fraction.to_bits());
    assert!(a.navy_detection.iter().zip(&b.navy_detection).any(|(x, y)| y > x));
    assert!(naval_search_ship_allowed(&after, 0, target, hour, SearchAccess::SeaAirStrike));
}

#[test]
fn night_search_anonymous_presence_never_creates_a_hull_source() {
    let (seed, _, target) = navy();
    let mut w = validated(&seed, "anonymous-before");
    // Query-only anonymous projection; it is never presented as a loadable save.
    let original = w.naval.fleet_registry.fleets.iter().find(|f| f.owner == 0).unwrap().clone();
    w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == original.id).unwrap().mission = NavalMission::Hold;
    let mut anonymous = original;
    anonymous.id = w.naval.fleet_registry.next_fleet_id;
    w.naval.fleet_registry.next_fleet_id += 1;
    anonymous.screens = 1;
    anonymous.capitals = 0;
    anonymous.submarines = 0;
    anonymous.mission = NavalMission::Patrol;
    anonymous.target_zone = Some(0);
    anonymous.mission_efficiency = 100;
    assert!(!w.naval.fleets.contains_key(&anonymous.id));
    w.naval.fleet_registry.fleets.push(anonymous);
    w.countries.country_mods[0].night_spotting_chance = 0.5;
    let rows = source_rows(&mut w, 24, true);
    let source = &rows.iter().find(|r| r.0 == 0 && r.1 == SearchTarget::Submarine(target)).unwrap().2;
    assert!(source.navy_detection.is_empty());
    assert!(w.naval.search_runtime.contacts.iter().any(|c| c.observer == 0 && c.identity.target == SearchTarget::Submarine(target)));
}

#[test]
fn night_search_map_seam_uses_observer_route_vertex() {
    let (seed, source, target) = navy();
    let p = naval_search_source_province(&seed, source).unwrap();
    let mut west = seed.clone();
    let mut east = seed;
    // These are component map definitions, with the same real fleet cursor.
    let width = west.st.map.width as f32;
    Arc::make_mut(&mut Arc::make_mut(&mut west.st).map).centroid[p].0 = 0.0;
    Arc::make_mut(&mut Arc::make_mut(&mut east.st).map).centroid[p].0 = width - 1.0;
    west.countries.country_mods[0].night_spotting_chance = 0.5;
    east.countries.country_mods[0].night_spotting_chance = 0.5;
    let a = traced_tick(&mut west, 30, true);
    let b = traced_tick(&mut east, 30, true);
    let x = a.iter().find(|r| r.0 == 0 && r.2 && r.3 == source).unwrap();
    let y = b.iter().find(|r| r.0 == 0 && r.2 && r.3 == source).unwrap();
    assert_eq!(x.4, x.5);
    assert_ne!(y.4, y.5);
    assert!(west.naval.search_runtime.contacts.iter().any(|c| c.observer == 0 && c.identity.target == SearchTarget::Submarine(target)));
    assert!(east.naval.search_runtime.contacts.iter().any(|c| c.observer == 0 && c.identity.target == SearchTarget::Submarine(target)));
}

#[test]
fn night_search_partial_leg_uses_departure_then_arrival_vertex() {
    // Reuse the real paid long-edge navigation fixture, with defined map
    // longitudes making the two route vertices fall on opposite light sides.
    let (mut w, fleet, ship, port, sea, _) = aoww_core::testkit::fleet_fuel::fixture();
    let width = w.st.map.width as f32;
    let map = Arc::make_mut(&mut Arc::make_mut(&mut w.st).map);
    map.centroid[port as usize].0 = 0.0;
    map.centroid[sea as usize].0 = width / 2.0;
    let id = w.naval.fleets[&fleet].0;
    aoww_core::testkit::fleet_fuel::preflight(&mut w, 1);
    advance_naval_navigation(&mut w, 1);
    let row = w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == id).unwrap();
    assert_eq!(row.leg, 0);
    assert!(row.progress_mm > 0);
    assert_eq!(row.route[0], port);
    assert_eq!(row.route[1], sea);
    assert_eq!(naval_search_source_province(&w, ship), Some(port as usize));
    assert_eq!(naval_search_night_detection(&w, ship, 0, 10.0, 0.5), 15.0);
    let mut hour = 1;
    while naval_search_source_province(&w, ship) == Some(port as usize) && hour < 24 {
        hour += 1;
        aoww_core::testkit::fleet_fuel::preflight(&mut w, hour);
        advance_naval_navigation(&mut w, hour);
    }
    let row = w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == id).unwrap();
    assert!(row.leg > 0);
    assert_eq!(naval_search_source_province(&w, ship), Some(sea as usize));
    assert_eq!(naval_search_night_detection(&w, ship, 0, 10.0, 0.5), 10.0);
    // Component witness, not a fabricated complete mid-hour save. The rule
    // intentionally uses discrete vertices, not interpolated longitude.
}

#[cfg(feature = "real-data-tests")]
#[test]
fn native_night_spirit_player_command_reaches_night_detection_consumer() {
    let (mut w, screen, _) = navy();
    let (native, _) = aoww_core::testkit::real_world(WarMode::None).expect("native data required");
    let st = Arc::make_mut(&mut w.st);
    st.idea_data = Arc::clone(&native.st.idea_data);
    st.doctrine_data = Arc::clone(&native.st.doctrine_data);
    w.politics.ideas[0].clear();
    w.research.doctrines.grand_doctrines[0].clear();
    w.experience.navy_experience[0] = 50000;
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Country(aoww_core::sim::CountryCommand::SetGrandDoctrine { owner: CountryId(0), doctrine: "new_base_strike".into() }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::SetGrandDoctrine { owner: CountryId(0), doctrine: "new_base_strike".into() })],
    );
    assert!(w.research.doctrines.grand_doctrines[0].iter().any(|id| id == "new_base_strike"));
    let province = naval_search_source_province(&w, screen).expect("real fleet source province");
    let night = (0..24).find(|&h| air_operations::is_night(&w.st.map, province, h)).expect("source has a night hour");
    let before = w.countries.country_mods[0].night_spotting_chance;
    let detection_before = naval_search_night_detection(&w, screen, night as u64, 10.0, before);
    let cost = aoww_core::sim::military_spirits::military_spirit_check(&w, CountryId(0), "night_fighting_spirit")
        .expect("native night spirit eligible");
    let xp = w.experience.navy_experience[0];
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Operations(aoww_core::sim::OperationsCommand::SetMilitarySpirit {
            owner: CountryId(0),
            idea: "night_fighting_spirit".into(),
        }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Operations(aoww_core::sim::OperationsCommand::SetMilitarySpirit {
            owner: CountryId(0),
            idea: "night_fighting_spirit".into(),
        })],
    );
    assert_eq!(w.experience.navy_experience[0], xp - cost);
    let after = w.countries.country_mods[0].night_spotting_chance;
    assert!((after - before - 0.1).abs() < 1e-6, "actual native idea changed observer modifier");
    let detection_after = naval_search_night_detection(&w, screen, night as u64, 10.0, after);
    assert!(detection_after > detection_before, "actual physical source nighttime detection consumer changed");
}

#[test]
fn naval_search_tick_fuel_memo_shares_fleet_ratios_and_refreshes_next_tick() {
    use aoww_core::naval_ship_runtime::ShipDraft;
    use aoww_core::naval_ship_runtime::ShipId;
    use aoww_sim_naval_air::repair_ship_fuel::NavalFuelRatioMemo;
    fn fund_fixture_stores(w: &mut World, hour: u64) {
        // These search-only snapshots are already at sea, where normal port
        // refill correctly refuses delivery. Fund the fixture explicitly,
        // debiting national oil and recording the matching transfer receipt.
        // This sets up a conserved store, not an underway delivery rule.
        for b in &mut w.logistics.unit_fuel_buffers {
            if b.branch != 1 {
                continue;
            }
            let owner = b.owner as usize;
            let amount = aoww_logistics::fuel::debit_national(
                &mut w.pools.fuel[owner],
                &mut w.air.fuel_carry[owner],
                b.capacity_micro - b.stored_micro,
            );
            b.stored_micro += amount;
            b.transferred_micro += amount;
            b.last_refill_hour = Some(hour);
        }
        assert!(w.logistics.unit_fuel_buffers.iter().any(|b| b.branch == 1 && b.stored_micro > 0));
        assert!(aoww_core::testkit::scenarios::unit_fuel_valid(w));
    }
    let (mut seed, screen, _) = navy();
    let template = seed.naval.runtime.ship(ShipId(screen)).unwrap().clone();
    let before = named_counts(&seed);
    let companion = seed
        .naval
        .runtime
        .register(ShipDraft {
            owner: template.owner,
            class: template.class,
            role: template.role,
            hull: template.hull,
            variant: template.variant,
            name: "fuel memo companion".into(),
            fleet: template.fleet,
            home_port: template.home_port,
            hp: template.hp,
            hp_max: template.hp_max,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    synchronize_naval_counts(&mut seed, &before);
    assert_eq!(naval_recon_ship_zone(&seed, companion), Some(0));
    let mut memo = validated(&seed, "fuel-memo-seed");
    for hour in 24..29 {
        {
            let w = &mut memo;
            match hour {
                24 => {
                    let catalog = Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog);
                    for hull in catalog.hulls.values_mut() {
                        hull.stats.insert("fuel_consumption".into(), 2.0);
                    }
                    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(w, hour);
                    fund_fixture_stores(w, hour);
                }
                25 => {
                    let stores: Vec<_> =
                        w.logistics.unit_fuel_buffers.iter().filter(|b| b.branch == 1).map(|b| (b.owner, b.id, b.stored_micro)).collect();
                    for (owner, fleet, stored) in stores {
                        // Exercise the real consumption receipt and conservation
                        // update; the demand exceeds the store so it ends empty.
                        aoww_sim_land::unit_fuel::activity::pay_naval_fuel_activity(
                            w,
                            0,
                            CountryId(owner),
                            fleet as u64,
                            Some(fleet),
                            hour,
                            stored as f64 / 1_000_000.0 + 1.0,
                            1.0,
                        );
                    }
                    assert!(w.logistics.unit_fuel_buffers.iter().filter(|b| b.branch == 1).all(|b| b.stored_micro == 0));
                }
                26 => {
                    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog)
                        .hulls
                        .get_mut("search_screen")
                        .unwrap()
                        .stats
                        .insert("fuel_consumption".into(), 0.0);
                }
                27 => {
                    Arc::make_mut(&mut Arc::make_mut(&mut w.st).naval_catalog)
                        .hulls
                        .get_mut("search_screen")
                        .unwrap()
                        .stats
                        .insert("fuel_consumption".into(), 3.0);
                    w.naval.equipment_snapshots.entry(screen).or_default().equipment_bonus.insert("fuel_consumption".into(), -1.0);
                }
                _ => {
                    w.naval.equipment_snapshots.clear();
                    fund_fixture_stores(w, hour);
                }
            }
            assert!(aoww_core::testkit::scenarios::unit_fuel_valid(w), "fixture fuel ledger must be valid before serialization");
        }
        NavalFuelRatioMemo::take_test_counts();
        tick_naval_search(&mut memo, hour);
        let (lookups, evaluations) = NavalFuelRatioMemo::take_test_counts();
        let unique: BTreeSet<_> = memo
            .naval
            .runtime
            .active_ships()
            .filter(|s| aoww_core::testkit::scenarios::naval_ship_base_fuel_hour(&memo, s) > 0.0)
            .filter_map(|s| s.fleet.map(|f| f.0))
            .collect();
        // Equality of each memoized ratio with the uncached query is covered in
        // naval_fuel_ratio_memo_tests; here the real tick must evaluate each fleet once.
        assert_eq!(evaluations, unique.len() as u64, "one evaluation per queried fleet");
        if matches!(hour, 24 | 25 | 28) {
            assert!(evaluations < lookups, "actual tick must share repeated fleet ratios");
        }
        let reloaded = validated(&memo, "fuel-memo-reload");
        assert_eq!(reloaded.naval.search_runtime, memo.naval.search_runtime);
    }
    assert!(!memo.naval.search_runtime.contacts.is_empty(), "exercise actual search inputs");
}

#[test]
fn parallel_hull_templates_preserve_warm_layers_order_and_equipment_changes() {
    use aoww_core::naval_ship_runtime::{ShipDraft, ShipId};
    let (mut seed, screen, _) = navy();
    let ship = seed.naval.runtime.ship(ShipId(screen)).unwrap().clone();
    let before = named_counts(&seed);
    let mut changed = screen;
    for i in 0..391 {
        let id = seed
            .naval
            .runtime
            .register(ShipDraft {
                owner: ship.owner,
                class: ship.class.clone(),
                role: ship.role,
                hull: ship.hull.clone(),
                variant: ship.variant.clone(),
                name: format!("search {i}"),
                fleet: ship.fleet,
                home_port: ship.home_port,
                hp: ship.hp,
                hp_max: ship.hp_max,
                experience: (i % 10) as f32 / 10.0,
                pride: false,
            })
            .unwrap();
        if i == 257 {
            changed = id.0;
        }
    }
    synchronize_naval_counts(&mut seed, &before);
    let run = |workers| {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(workers).build().unwrap();
        let mut w = seed.clone();
        let mut observations = Vec::new();
        for hour in 24..29 {
            if hour == 26 {
                w.naval.equipment_snapshots.entry(changed).or_default().equipment_bonus.insert("naval_speed".into(), 0.15);
            } else if hour == 27 {
                // Visibility is applied to targets, outside the country template.
                w.countries.country_mods[0].navy_visibility = 0.1;
            } else if hour == 28 {
                w.countries.country_mods[0].naval_damage_factor += 0.1;
            }
            pool.install(|| tick_naval_search(&mut w, hour));
            let cache = &w.naval.naval_search_stats_cache;
            let counts = &cache.counts;
            assert!(cache.len() >= 392);
            let mut keys: Vec<_> = cache
                .entries
                .iter()
                .map(|(&id, entry)| {
                    (
                        id,
                        entry.key.equipment.clone(),
                        entry.country.as_ref().unwrap().key.clone(),
                        entry.final_layer.as_ref().unwrap().key.clone(),
                    )
                })
                .collect();
            // Entries are an ID lookup table with a fresh hash seed in each
            // clone. Compare the keys by ID and the actual contacts in order.
            keys.sort_unstable_by_key(|k| k.0);
            observations.push((
                w.naval.search_runtime.clone(),
                keys,
                [counts.lookups, counts.base_misses, counts.country_misses, counts.final_misses],
            ));
        }
        observations
    };
    let serial = run(1);
    assert_eq!(serial[0].2[1], serial[1].2[1]);
    assert_eq!(serial[2].2[1], serial[1].2[1] + 1);
    assert_eq!(serial[3].2[2], serial[2].2[2]);
    assert!(serial[4].2[2] > serial[3].2[2]);
    assert_eq!(serial, run(8));
}

#[test]
fn paid_patrol_source_ignores_unrelated_flights_and_expires_at_the_day_boundary() {
    let (mut w, _, hour) = paid_patrol_world();
    let sources = |w: &World| naval_search_air_sources(w, 0, 0, false, hour);
    let before = sources(&w);
    assert!(!before.is_empty());
    let mut unrelated = w.air.wing_flights[0].clone();
    unrelated.wing = u32::MAX;
    w.air.wing_flights.push(unrelated);
    w.air.wings.reverse();
    assert_eq!(sources(&w), before);
    w.day += 1;
    assert!(sources(&w).is_empty());
}
