//! Deferred actual-source aggregation, decay, conservation and save fixtures.
use aoww_core::ideas_data::IdeaDef;
use aoww_core::sim::World;
use aoww_core::sim::volunteers::volunteer_belligerent;
use aoww_core::sim::{Agency, AirMission, CountryId, FULL, NO_HOP, NONE, NavalMission, Operative, WarMode};
use aoww_core::testkit::steps::radar_intel_levels;
use aoww_core::testkit::steps::record_air_combat_intel;
use aoww_core::testkit::steps::record_land_combat_intel;
use aoww_core::testkit::steps::record_naval_air_intel;
use aoww_core::testkit::steps::record_naval_combat_intel;
use aoww_core::testkit::steps::send_volunteers;
use aoww_core::testkit::steps::settle_land_retreat_intel;
use aoww_core::testkit::steps::tick_intel_source_pools;
use aoww_core::testkit::steps::tick_volunteers;
use aoww_sim_intel::intel_sources::MICRO;
use aoww_sim_intel::intel_sources::add_source_intel;
use aoww_sim_intel::intel_sources::clear_intel_source_country;
use aoww_sim_intel::intel_sources::source_intel_levels;
use std::sync::Arc;

fn fixture() -> World {
    let data = aoww_core::testkit::grid_data(24, 3, &["AAA", "BBB", "CCC", "DDD"], 2, 4);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 3, 0)), &data, WarMode::None, 1.0);
    for ideas in &mut w.politics.ideas {
        ideas.clear();
    }
    w.people.country_leaders.fill(None);
    w.politics.ideology.fill(aoww_core::country_ai::Ideology::Neutrality);
    w
}
fn modifier(w: &mut World, c: u16, key: &str, value: f32) {
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data)
        .ideas
        .insert("source_fixture".into(), IdeaDef { modifiers: [(key.into(), value)].into_iter().collect(), ..Default::default() });
    w.politics.ideas[c as usize].push("source_fixture".into());
}
fn close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 2e-6, "{actual} != {expected}");
}

#[test]
fn real_retreat_delta_deduplicates_units_and_uses_volunteer_war_proxy() {
    let mut w = fixture();
    w.wars.declare(0, 2);
    let hour = w.day * 24;
    let province = w.capital[2];
    settle_land_retreat_intel(
        &mut w,
        vec![
            (hour, province.raw(), 0, 1, 2, 77),
            (hour, province.raw(), 0, 1, 2, 77),
            (hour, province.raw(), 0, 1, 2, 78),
            (hour, province.raw(), 0, 1, 3, 79),
            (hour + 25, province.raw(), 0, 1, 2, 80),
        ],
    );
    assert_eq!(w.intel.source_pools.len(), 1);
    let row = &w.intel.source_pools[0];
    assert_eq!((row.observer, row.target, row.source), (0, 1, 0));
    let coefficients = &w.st.intel_data.visibility.sources.coefficients;
    close(
        row.pending_micro[1] as f64 / MICRO,
        2.0 * coefficients["LAND_COMBAT_ARMY_INTEL_OVER_OPPONENT_PER_RETREATING_DIVISIONS"] * coefficients["LAND_COMBAT_ARMY_INTEL_FACTOR"],
    );
    assert_eq!([row.pending_micro[0], row.pending_micro[2], row.pending_micro[3]], [0; 3]);
}

#[test]
fn actual_hourly_volunteer_retreat_awards_sender_intel_only_after_real_movement() {
    let mut w = fixture();
    w.wars.declare(0, 2);
    // Isolate the land retreat from independent aircraft/fleet combat sources
    // in the same receiver war; all physical units retain their identities.
    for wing in &mut w.air.wings {
        wing.mission = AirMission::None;
    }
    for fleet in &mut w.naval.fleet_registry.fleets {
        fleet.mission = NavalMission::Hold;
    }
    let rules = Arc::make_mut(&mut Arc::make_mut(&mut w.st).volunteer_rules);
    rules.minimum_armies = 1;
    rules.army_per = 1.0;
    rules.province_per = 1.0;
    rules.transfer_days = 1;
    rules.ideology_allow = [true; 4];
    rules.ideology_tension = [0.0; 4];
    let id = w.divisions.iter().find(|d| d.owner == 1).unwrap().id;
    w.divisions.iter_mut().find(|d| d.id == id).unwrap().strength = FULL;
    send_volunteers(&mut w, CountryId(1), CountryId(2), &[id]).unwrap();
    w.day = 1;
    w.event_queue.script_military_hour = Some(24);
    tick_volunteers(&mut w, 24);
    w.event_queue.script_military_hour = None;
    w.divisions.retain(|d| d.id == id);
    let at = w.capital[0];
    w.controller.fill(aoww_types::CountryId(2));
    w.controller[at.index()] = aoww_types::CountryId(0);
    let d = &mut w.divisions[0];
    d.loc = at.raw();
    d.next = NO_HOP;
    d.strength = FULL;
    d.org = FULL;
    d.front = aoww_types::CountryId(NONE);
    d.order = NO_HOP;
    d.army = NONE;
    d.manual = false;
    let mut ordinary = w.clone();
    ordinary.army_command.volunteer_deployments.clear();
    ordinary.divisions[0].owner = aoww_types::CountryId(2);
    ordinary.divisions[0].loc = w.capital[2].raw();
    assert!(!w.wars.at_war(0, 1));
    assert!(w.intel.source_pools.is_empty());
    aoww_core::testkit::steps::rebuild_front(&mut w);
    aoww_core::testkit::steps::hours(&mut w);
    let d = w.divisions.iter().find(|d| d.id == id).unwrap();
    assert_ne!(d.loc, at);
    assert_eq!(d.owner, 1);
    assert_eq!(volunteer_belligerent(&w, d), 2);
    let row = w.intel.source_pools.iter().find(|r| r.observer == 0 && r.target == 1 && r.source == 0).unwrap();
    let coefficients = &w.st.intel_data.visibility.sources.coefficients;
    close(
        row.pending_micro[1] as f64 / MICRO,
        coefficients["LAND_COMBAT_ARMY_INTEL_OVER_OPPONENT_PER_RETREATING_DIVISIONS"] * coefficients["LAND_COMBAT_ARMY_INTEL_FACTOR"],
    );
    assert!(!w.intel.source_pools.iter().any(|r| r.target == 2), "receiver is a war proxy rather than the source identity");
    aoww_core::testkit::steps::rebuild_front(&mut ordinary);
    aoww_core::testkit::steps::hours(&mut ordinary);
    assert!(ordinary.intel.source_pools.is_empty(), "friendly idle movement is not a retreat receipt");
}

#[test]
fn intel_sources_daily_aggregation_uses_total_yield_once_and_decays_on_idle_days() {
    let mut w = fixture();
    record_air_combat_intel(&mut w, 0, 1, 20);
    record_air_combat_intel(&mut w, 0, 1, 40);
    assert_eq!(source_intel_levels(&w, 0, 1, 2), [0.0; 4], "pending contacts are not a second readable source");
    assert_eq!(w.intel.source_pools[0].pending_micro[3], 400_000);
    tick_intel_source_pools(&mut w);
    let expected = 0.4_f64.ln_1p() + 0.2;
    close(source_intel_levels(&w, 0, 1, 2)[3], expected);
    let first = w.intel.source_pools.clone();
    tick_intel_source_pools(&mut w);
    assert_eq!(w.intel.source_pools, first);
    w.day += 3;
    close(source_intel_levels(&w, 0, 1, 2)[3], expected * 0.985_f64.powi(3));
    tick_intel_source_pools(&mut w);
    close(source_intel_levels(&w, 0, 1, 2)[3], expected * 0.985_f64.powi(3));
}

#[test]
fn intel_sources_combat_coefficients_use_actual_roles_and_observer_modifier() {
    let mut w = fixture();
    modifier(&mut w, 0, "intel_from_combat_factor", 0.5);
    record_land_combat_intel(&mut w, 0, 1, 2, 3, 4, 5, 2.0);
    let army = (1.0 + 2.0 * 0.5 + 3.0 * 0.1 + 4.0 * 0.2) * 0.01 * (1.0 + 2.0 * 0.075) * 1.5;
    let pending = w.intel.source_pools[0].pending_micro;
    assert_eq!(pending[0], 0);
    close(pending[1] as f64 / MICRO, army);
    assert_eq!(pending[2], 0);
    close(pending[3] as f64 / MICRO, 0.0225);
    record_naval_combat_intel(&mut w, 0, 2, 0, 2, 1, 0, 0, 0, 0);
    let naval = w.intel.source_pools.iter().find(|r| r.target == 2).unwrap();
    assert_eq!(naval.pending_micro, [0, 0, 4_500_000, 0]);
    // Aircraft contribution is a delta; no second ship engagement PER_INSTANCE.
    record_naval_air_intel(&mut w, 0, 2, 20, 10);
    let naval = w.intel.source_pools.iter().find(|r| r.target == 2).unwrap();
    assert_eq!(naval.pending_micro[2], 6_000_000);
    assert_eq!(naval.pending_micro[3], 1_650_000);
}

#[test]
fn intel_sources_invalid_or_zero_contacts_do_not_create_pools() {
    let mut w = fixture();
    record_air_combat_intel(&mut w, 0, 1, 0);
    record_air_combat_intel(&mut w, 0, 0, 10);
    record_land_combat_intel(&mut w, 0, 1, 0, 0, 0, 0, 0.0);
    record_land_combat_intel(&mut w, 0, 1, 1, 0, 0, 0, f64::NAN);
    add_source_intel(&mut w, 0, 1, 4, [1.0; 4]);
    add_source_intel(&mut w, 0, 1, 0, [f64::NAN; 4]);
    add_source_intel(&mut w, 0, 1, 0, [-1.0; 4]);
    w.alive[1] = false;
    record_air_combat_intel(&mut w, 0, 1, 20);
    assert!(w.intel.source_pools.is_empty());
}

#[test]
fn intel_sources_caps_preserve_pool_reserve_but_limit_readable_contribution() {
    let mut w = fixture();
    add_source_intel(&mut w, 0, 1, 2, [0.0, 0.0, 0.0, 100_000.0]);
    tick_intel_source_pools(&mut w);
    assert_eq!(w.intel.source_pools[0].pool_micro[3], 30_000_000);
    assert_eq!(source_intel_levels(&w, 0, 1, 2), [0.0, 0.0, 0.0, 25.0]);
    w.day += 1;
    close(w.intel.source_pools[0].pool_micro[3] as f64 / MICRO, 30.0);
    assert_eq!(source_intel_levels(&w, 0, 1, 2)[3], 25.0, "excess pool delays decline below contribution cap");
}

#[test]
fn intel_sources_captured_operative_only_rewards_captor_and_stops_after_release() {
    let mut w = fixture();
    w.people.agency[0] = Some(Agency {
        created: true,
        operatives: vec![Operative { slot: 0, days_left: 10, captured: Some(1), ..Default::default() }],
        ..Default::default()
    });
    tick_intel_source_pools(&mut w);
    let first = source_intel_levels(&w, 1, 0, 3);
    assert!(first.iter().all(|&n| n > 0.0));
    assert_eq!(source_intel_levels(&w, 0, 1, 3), [0.0; 4]);
    let rows = w.intel.source_pools.clone();
    tick_intel_source_pools(&mut w);
    assert_eq!(w.intel.source_pools, rows);
    w.people.agency[0].as_mut().unwrap().operatives[0].captured = None;
    w.day += 1;
    tick_intel_source_pools(&mut w);
    for (now, previous) in source_intel_levels(&w, 1, 0, 3).into_iter().zip(first) {
        close(now, previous * 0.95);
    }
}

#[test]
fn intel_sources_sharing_is_nonrecursive_and_clearing_country_removes_both_directions() {
    let mut w = fixture();
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[1] = Some(0);
    w.diplomacy.factions.leader[2] = Some(0);
    record_air_combat_intel(&mut w, 1, 3, 10);
    tick_intel_source_pools(&mut w);
    let own = aoww_core::sim::intel_visibility::country_intel(&w, 1, 3).direct[3];
    let observer = aoww_core::sim::intel_visibility::country_intel(&w, 0, 3);
    close(observer.alliance[3], (own - 10.0) * 0.3);
    record_air_combat_intel(&mut w, 3, 0, 10); // Day already settled only for the prior pair.
    clear_intel_source_country(&mut w, CountryId(0));
    assert!(w.intel.source_pools.iter().all(|r| r.observer != 0 && r.target != 0));
    assert!(w.intel.source_pools.iter().any(|r| r.observer == 1 && r.target == 3));
}

#[test]
fn intel_sources_radar_uses_only_live_held_stations_and_no_guessed_navy_contacts() {
    let mut w = fixture();
    let own = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 0).unwrap();
    assert_eq!(radar_intel_levels(&w, 0, 1), [0.0; 4]);
    w.buildings.state_radar[own] = 6;
    let covered = radar_intel_levels(&w, 0, 1);
    assert!(covered[0] > 0.0 && covered[1] > 0.0 && covered[3] > 0.0);
    assert_eq!(covered[2], 0.0);
    let capital = w.st.states[own].capital;
    w.controller[capital as usize] = aoww_types::CountryId(2);
    assert_eq!(radar_intel_levels(&w, 0, 1), [0.0; 4], "a captured station no longer belongs to its old operator");
}
