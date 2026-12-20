//! Role-specific admiral progression through actual faction and save consumers.
use super::WarMode;
use super::World;
use crate::sim::CountryId;
use aoww_core::sim::test_runtime::faction_theater_unit_mastery_recipient;
use aoww_core::testkit::scenarios::add_faction_initiative;
use aoww_core::testkit::steps::clear_dynamic_country_state;
use aoww_sim_naval_air::navy_leader_progress::add_navy_leader_level;
use aoww_sim_naval_air::navy_leader_progress::add_navy_leader_skill;
use aoww_sim_naval_air::navy_leader_progress::navy_leader_level;
use aoww_sim_naval_air::navy_leader_progress::navy_leader_progress_valid;
use aoww_sim_naval_air::navy_leader_progress::navy_leader_stats;
use std::sync::Arc;

fn fixture() -> (World, u32, u32, u32) {
    let mut data = crate::testkit::grid_data(24, 6, &["GER", "FRA", "ENG", "USA"], 2, 2);
    let mut ids = Vec::new();
    for owner in 0..2 {
        let name = format!("integration_admiral_{owner}");
        let id = data.characters.characters.len() as u32;
        data.characters.characters.push(crate::characters::Character {
            id: name.clone(),
            // A dual-role corps commander must not use land deltas for its navy office.
            leader: Some(crate::characters::Leader {
                rank: "corps_commander".into(),
                skill: 1,
                attack_skill: 1,
                defense_skill: 1,
                ..Default::default()
            }),
            navy_leader: Some(crate::characters::Leader {
                rank: "navy_leader".into(),
                skill: 1,
                attack_skill: 2,
                defense_skill: 3,
                planning_skill: 1,
                logistics_skill: 1,
                ..Default::default()
            }),
            ..Default::default()
        });
        data.characters.by_id.insert(name.clone(), id);
        data.history[owner].recruited_characters.push(name);
        ids.push(id);
    }
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    let p = w.capital[1];
    let st = Arc::make_mut(&mut w.st);
    st.installed_dlcs.insert("Thunder at Our Gates".into());
    st.region_ids = vec![11, 12, 13];
    st.prov_air_zone[p.index()] = 0;
    let rules = Arc::make_mut(&mut st.defines);
    rules.mastery_hq_per_skill = 0.125;
    rules.faction_theaters.country_base = 0;
    rules.faction_theaters.country_skill = 1;
    rules.faction_theaters.region_base = 0;
    rules.faction_theaters.region_skill = 1;
    w.diplomacy.factions.leader[..4].fill(Some(0));
    add_faction_initiative(&mut w, CountryId(0), 10.0).unwrap();
    (w, ids[0], ids[1], p.raw())
}

#[test]
fn admiral_progress_changes_actual_theater_capacity_and_mastery_without_land_leakage() {
    let (mut w, ch, _, p) = fixture();
    assert_eq!(aoww_core::testkit::scenarios::character_country(&w, ch), 0);
    assert!(crate::sim::faction_theaters::set_faction_theater(&mut w, CountryId(0), 0, ch, &[0, 1, 2], &[11, 12, 13]).is_err());
    aoww_core::sim::test_runtime::add_leader_level(&mut w, ch, 8);
    aoww_core::testkit::scenarios::add_leader_skill(&mut w, ch, 0, 8);
    assert!(crate::sim::faction_theaters::set_faction_theater(&mut w, CountryId(0), 0, ch, &[0, 1, 2], &[11, 12, 13]).is_err());
    assert!(add_navy_leader_level(&mut w, ch, 2));
    crate::sim::faction_theaters::set_faction_theater(&mut w, CountryId(0), 0, ch, &[0, 1, 2], &[11, 12, 13]).unwrap();
    assert_eq!(faction_theater_unit_mastery_recipient(&w, CountryId(1), p), Some((0, 0.625)));
    assert!(add_navy_leader_skill(&mut w, ch, 0, 1));
    assert!(add_navy_leader_skill(&mut w, ch, 1, 2));
    assert_eq!(faction_theater_unit_mastery_recipient(&w, CountryId(1), p), Some((0, 1.0)));
    aoww_core::testkit::scenarios::add_leader_skill(&mut w, ch, 1, 8);
    assert_eq!(faction_theater_unit_mastery_recipient(&w, CountryId(1), p), Some((0, 1.0)));
    let before = w.diplomacy.factions.theaters.clone();
    assert!(crate::sim::faction_theaters::set_faction_theater(&mut w, CountryId(1), 0, ch, &[1], &[11]).is_err());
    assert_eq!(w.diplomacy.factions.theaters, before);
}

#[test]
fn admiral_progress_is_cleared_only_for_reset_country_recruits() {
    let (mut w, ch, foreign, _) = fixture();
    assert!(add_navy_leader_level(&mut w, ch, 2));
    assert!(add_navy_leader_skill(&mut w, foreign, 1, 2));
    clear_dynamic_country_state(&mut w, 1);
    assert_eq!(navy_leader_level(&w, foreign), Some(1));
    assert_eq!(navy_leader_stats(&w, foreign), Some([2, 3, 1, 1]));
    assert_eq!(navy_leader_level(&w, ch), Some(3));
    assert_eq!(w.naval.navy_leader_progress.len(), 1);
    assert_eq!(w.naval.navy_leader_progress[0].character, ch);
    assert!(navy_leader_progress_valid(&w));
}
