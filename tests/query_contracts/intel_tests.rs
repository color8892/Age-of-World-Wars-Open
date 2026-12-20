use std::sync::Arc;

use aoww_core::country_ai::Ideology;
use aoww_core::focus::FocusTree;
use aoww_core::ideas_data::IdeaDef;
use aoww_core::intel_visibility::IntelCount;
use aoww_core::sim::{AirWing, CountryId, Division, Fleet, WarMode, World};
use aoww_core::tech::Technology;
use aoww_core::testkit::{grid_data, grid_map, world};
use aoww_world::types::{AirMission, NavalMission};

fn intel_fixture() -> World {
    let (mut w, _) = world(WarMode::None);
    for ideas in &mut w.politics.ideas {
        ideas.clear();
    }
    w.people.country_leaders.fill(None);
    w.politics.ideology.fill(Ideology::Neutrality);
    w
}

fn idea(w: &mut World, owner: u16, id: &str, modifiers: &[(&str, f32)]) {
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data)
        .ideas
        .insert(id.into(), IdeaDef { modifiers: modifiers.iter().map(|&(k, v)| (k.into(), v)).collect(), ..Default::default() });
    w.politics.ideas[owner as usize].push(id.into());
}

#[test]
fn intel_visibility_foreign_research_projection_has_independent_category_gates() {
    let mut w = intel_fixture();
    let folders = ["industry_folder", "infantry_folder", "naval_folder", "air_techs_folder"];
    let st = Arc::make_mut(&mut w.st);
    Arc::make_mut(&mut st.tech).techs = folders
        .into_iter()
        .cycle()
        .take(8)
        .enumerate()
        .map(|(i, folder)| Technology { id: format!("t{i}"), folder: folder.into(), ..Default::default() })
        .collect();
    w.research.researched = vec![vec![true; 8]; w.st.n_countries];

    let blind = crate::query::client::foreign_research_intel(&aoww::query::RULES, &w, 0, 1).unwrap();
    assert_eq!(blind.completed_counts, [None; 4]);

    idea(&mut w, 1, "civ_open", &[("civilian_intel_to_others", 60.0)]);
    let civ_only = crate::query::client::foreign_research_intel(&aoww::query::RULES, &w, 0, 1).unwrap();
    assert_eq!(civ_only.completed_counts[0], Some(2));
    assert_eq!(civ_only.completed_counts[1], None);

    Arc::make_mut(&mut Arc::make_mut(&mut w.st).tech).techs[0].folder = "unmapped_mod_folder".into();
    assert!(
        crate::query::client::foreign_research_intel(&aoww::query::RULES, &w, 0, 1).is_none(),
        "unclassified technology cannot produce an understated count"
    );
    w.alive[1] = false;
    assert!(crate::query::client::foreign_research_intel(&aoww::query::RULES, &w, 0, 1).is_none());
}

#[test]
fn intel_visibility_low_guarded_country_and_diplomacy_counts_do_not_contain_the_true_value() {
    let mut w = intel_fixture();
    idea(&mut w, 1, "closed", &[("civilian_intel_to_others", -20.0), ("army_intel_to_others", -10.0), ("navy_intel_to_others", -20.0)]);
    let row = crate::query::client::country_intel_inspection(&aoww::query::RULES, &w, 0, 1).unwrap();
    assert_eq!(row.factories, [IntelCount::Unknown, IntelCount::Unknown, IntelCount::Unknown]);
    assert_eq!(row.fuel, IntelCount::Unknown);
    assert_eq!(row.manpower, IntelCount::Unknown);
    assert_eq!(row.divisions, IntelCount::Unknown);
    assert_eq!(row.ships, IntelCount::Unknown);
    let snap = crate::query::take_snapshot_for(&aoww::query::RULES, &w, Some(0));
    assert_eq!(crate::query::government::diplomacy_panel(&aoww::query::RULES, &w, &snap, 0, 1).divisions, IntelCount::Unknown);
    assert!(crate::query::government::intelligence_panel(&aoww::query::RULES, &w, &snap, 0, Some(1)).country_intel.is_some());
}

#[test]
fn intel_visibility_state_uses_holder_and_own_projection_remains_exact() {
    let data = grid_data(24, 6, &["GER", "FRA", "ENG"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    for ideas in &mut w.politics.ideas {
        ideas.clear();
    }
    w.people.country_leaders.fill(None);
    w.politics.ideology.fill(Ideology::Neutrality);
    idea(&mut w, 2, "closed", &[("civilian_intel_to_others", -20.0)]);
    let own_state = (0..w.st.states.len()).find(|&s| aoww_world::state_holder(&w, s) == 0).unwrap();
    let enemy_state = (0..w.st.states.len()).rfind(|&s| aoww_world::state_holder(&w, s) == 2).unwrap();
    let enemy_prov = *w.st.states[enemy_state].provinces.last().unwrap();
    w.divisions.push(Division { id: 500, owner: CountryId(2), loc: enemy_prov, ..Default::default() });
    let own_view = crate::query::client::state_intel_inspection(&aoww::query::RULES, &w, 0, own_state).unwrap();
    assert!(own_view.factories.iter().all(|c| matches!(c, IntelCount::Exact(_))));
    let enemy_view = crate::query::client::state_intel_inspection(&aoww::query::RULES, &w, 0, enemy_state).unwrap();
    assert_eq!(enemy_view.factories, [IntelCount::Unknown, IntelCount::Unknown, IntelCount::Unknown]);
    let snap = crate::query::take_snapshot_for(&aoww::query::RULES, &w, Some(0));
    let flags = crate::query::app::province_flags(&w, &snap, 0, true);
    assert!(crate::query::presentation::visible_counters(&aoww::query::RULES, &w, &snap, &flags, 0).iter().all(|c| c.country != 2));
    assert_eq!(crate::query::presentation::province_division_count(&aoww::query::RULES, &w, &snap, 0, enemy_prov), IntelCount::Unknown);
}

#[test]
fn intel_visibility_foreign_focus_tree_current_id_and_progress_obey_separate_thresholds() {
    let mut w = intel_fixture();
    let tag = w.st.tags[1].clone();
    let t = w.st.focus.trees.len();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).focus).trees.push(FocusTree::synthetic(
        "hidden_tree",
        &tag,
        &["id = hidden_focus cost = 10"],
    ));
    w.focus.tree[1] = Some(t);
    w.focus.done[1] = vec![false];
    w.focus.current[1] = Some((0, 3));

    let blind = crate::query::app::foreign_focus_intel(&aoww::query::RULES, &w, 0, 1);
    assert_eq!(blind.current, None);
    assert_eq!(blind.progress_days, None);

    idea(&mut w, 1, "open_focus", &[("civilian_intel_to_others", 80.0)]);
    let visible = crate::query::app::foreign_focus_intel(&aoww::query::RULES, &w, 0, 1);
    assert_eq!(visible.current.as_deref(), Some("hidden_focus"));
    assert_eq!(visible.progress_days, Some(3));
}

#[test]
fn intel_visibility_air_zone_uses_native_mission_counts_and_keeps_own_bases_visible() {
    let mut w = intel_fixture();
    w.air.wings.clear();
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    let base = (0..w.st.states.len()).find(|&s| aoww_world::state_holder(&w, s) == 0).unwrap();
    let zone = w.st.state_air_zone[base];
    w.air.wings.push(AirWing { id: 10, owner: 0, base_state: base as u16, count: 23, mission: AirMission::None, ..Default::default() });
    w.air.wings.push(AirWing {
        id: 11,
        owner: 1,
        base_state: base as u16,
        count: 100,
        target_zone: Some(zone),
        mission: AirMission::Recon,
        ..Default::default()
    });
    let blind = crate::query::app::air_zone_intel(&aoww::query::RULES, &w, 0, zone);
    assert_eq!(blind.own_based_planes, 23);
    assert!(blind.activity_countries.contains(&0));
    assert!(!blind.activity_countries.contains(&1));

    idea(&mut w, 1, "mission_range", &[("airforce_intel_to_others", 20.0)]);
    let fuzzy = crate::query::app::air_zone_intel(&aoww::query::RULES, &w, 0, zone);
    let r = fuzzy.mission_counts.iter().find(|r| r.owner == 1 && r.mission == AirMission::Recon as u8).unwrap();
    assert_eq!(r.count, IntelCount::Range { lower: 50, upper: 150 });

    idea(&mut w, 1, "mission_exact", &[("airforce_intel_to_others", 30.0)]);
    let exact = crate::query::app::air_zone_intel(&aoww::query::RULES, &w, 0, zone);
    let r = exact.mission_counts.iter().find(|r| r.owner == 1 && r.mission == AirMission::Recon as u8).unwrap();
    assert_eq!(r.count, IntelCount::Exact(100));
}

#[test]
fn map_zones_preserve_order_and_visibility_across_worker_counts() {
    use crate::query::app::province_colors;
    use crate::view::MapMode;

    let data = grid_data(12, 6, &["GER", "POL"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(grid_map(12, 6, 1)), &data, WarMode::None, 1.0);
    w.politics.ideas.iter_mut().for_each(Vec::clear);
    w.people.country_leaders.fill(None);
    w.politics.ideology.fill(Ideology::Neutrality);
    let st = Arc::make_mut(&mut w.st);
    st.num_air_zones = 64;
    st.num_sea_zones = 64;
    st.country_color[1] = [210, 60, 90];
    st.prov_air_zone.fill(0);
    st.prov_air_zone[10] = 17;
    st.prov_sea_zone.fill(0);
    st.prov_sea_zone[63] = 47;
    w.air.wings = vec![AirWing { id: 11, owner: 1, count: 100, target_zone: Some(17), mission: AirMission::Recon, ..Default::default() }];
    w.naval.fleet_registry.fleets =
        vec![Fleet { id: 5, owner: 1, target_zone: Some(47), mission: NavalMission::Patrol, submarines: 3, ..Default::default() }];

    let check = |w: &World, visible: bool| {
        let snap = crate::query::take_snapshot(&aoww::query::RULES, w);
        let before = aoww_core::sim::world_day::checksum(w);
        let mut reference = None;
        for workers in [1, 8] {
            let pool = rayon::ThreadPoolBuilder::new().num_threads(workers).build().unwrap();
            let layers =
                pool.install(|| [MapMode::Air, MapMode::Naval].map(|mode| province_colors(&aoww::query::RULES, w, &snap, 0, mode)));
            assert_eq!(layers[0][10] != layers[0][11], visible);
            assert_eq!(layers[1][63] != layers[1][64], visible);
            assert_eq!(&layers, reference.get_or_insert_with(|| layers.clone()));
        }
        assert_eq!(before, aoww_core::sim::world_day::checksum(w));
    };
    check(&w, false);
    idea(&mut w, 1, "region_visibility", &[("airforce_intel_to_others", 80.0), ("navy_intel_to_others", 80.0)]);
    check(&w, true);
    w.alive[0] = false;
    check(&w, false);
}

#[test]
fn intel_visibility_navy_zone_midrange_reveals_mission_without_fabricating_count_range() {
    let mut w = intel_fixture();
    Arc::make_mut(&mut w.st).num_sea_zones = 1;
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleet_registry.fleets.push(Fleet {
        id: 4,
        owner: 0,
        target_zone: Some(0),
        mission: NavalMission::Patrol,
        submarines: 3,
        ..Default::default()
    });
    w.naval.fleet_registry.fleets.push(Fleet {
        id: 5,
        owner: 1,
        target_zone: Some(0),
        mission: NavalMission::ConvoyRaiding,
        submarines: 7,
        ..Default::default()
    });
    let low = crate::query::app::naval_zone_intel(&aoww::query::RULES, &w, 0, 0);
    assert_eq!(low.own_assigned_ships, 3);
    assert!(!low.mission_counts.iter().any(|r| r.owner == 1));
    idea(&mut w, 1, "navy_missions", &[("navy_intel_to_others", 30.0)]);
    let mid = crate::query::app::naval_zone_intel(&aoww::query::RULES, &w, 0, 0);
    assert_eq!(mid.mission_counts.iter().find(|r| r.owner == 1).unwrap().count, IntelCount::Unknown);
    idea(&mut w, 1, "navy_counts", &[("navy_intel_to_others", 30.0)]);
    let high = crate::query::app::naval_zone_intel(&aoww::query::RULES, &w, 0, 0);
    assert_eq!(high.mission_counts.iter().find(|r| r.owner == 1).unwrap().count, IntelCount::Exact(1));
    assert!(high.observed_ships.is_empty(), "national thresholds grant no ship identities");
}

#[test]
fn intel_visibility_air_recon_rows_and_province_flags_are_observer_specific() {
    let data = grid_data(24, 6, &["GER", "FRA", "ENG"], 2, 2);
    let w = aoww_core::sim::new_world(Arc::new(grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    let enemy_prov = (0..w.controller.len()).rfind(|&p| w.st.is_land(p) && w.controller[p] == 2).unwrap();
    assert!(crate::query::government::air_recon_rows(&aoww::query::RULES, &w, 0).is_empty());
    let snap = crate::query::take_snapshot_for(&aoww::query::RULES, &w, Some(0));
    assert_eq!(crate::query::app::province_flags(&w, &snap, 0, true)[enemy_prov] & 1, 0);
}

#[test]
fn raids_panel_and_targets_reflect_world_state() {
    let w = intel_fixture();
    let panel = crate::query::raids::panel(&aoww::query::RULES, &w, 0);
    assert!(panel.active.is_empty());
    assert!(crate::query::raids::targets(&aoww::query::RULES, &w, 0, "").is_err());
    assert!(crate::query::raids::candidates(&aoww::query::RULES, &w, 0, "", 0).is_err());
}
