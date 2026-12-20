//! Naval leader sub-skills cap at ten without touching the army leader domain.
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::leader_level;
use aoww_core::testkit::scenarios::leader_stats;
use aoww_sim_naval_air::navy_leader_progress::add_navy_leader_level;
use aoww_sim_naval_air::navy_leader_progress::add_navy_leader_skill;
use aoww_sim_naval_air::navy_leader_progress::navy_leader_level;
use aoww_sim_naval_air::navy_leader_progress::navy_leader_progress_valid;
use aoww_sim_naval_air::navy_leader_progress::navy_leader_stats;
use std::sync::Arc;
fn fixture() -> World {
    let mut data = crate::testkit::grid_data(12, 6, &["GER", "POL"], 2, 2);
    for (i, stats) in [[10, 10, 10, 10], [10, 4, 10, 7]].into_iter().enumerate() {
        let name = format!("TEN_{i}");
        let id = data.characters.characters.len() as u32;
        data.characters.by_id.insert(name.clone(), id);
        data.characters.characters.push(crate::characters::Character {
            id: name.clone(),
            name: name.clone(),
            leader: (i == 0).then(|| crate::characters::Leader {
                rank: "corps_commander".into(),
                skill: 4,
                attack_skill: 3,
                defense_skill: 4,
                ..Default::default()
            }),
            navy_leader: Some(crate::characters::Leader {
                rank: "navy_leader".into(),
                skill: 10,
                attack_skill: stats[0],
                defense_skill: stats[1],
                planning_skill: stats[2],
                logistics_skill: stats[3],
                ..Default::default()
            }),
            ..Default::default()
        });
        data.history[0].recruited_characters.push(name);
    }
    let id = data.characters.characters.len() as u32;
    data.characters.by_id.insert("TEN_CIVILIAN".into(), id);
    data.characters.characters.push(crate::characters::Character { id: "TEN_CIVILIAN".into(), ..Default::default() });
    data.history[0].recruited_characters.push("TEN_CIVILIAN".into());
    crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 7, 1)), &data, WarMode::None, 1.0)
}
#[test]
fn navy_subskills_reach_ten_without_changing_overall_or_army_domains() {
    let mut w = fixture();
    let army = (leader_level(&w, 0), leader_stats(&w, 0), format!("{:?}", w.people.leader_progress));
    assert_eq!(navy_leader_stats(&w, 0), Some([10; 4]));
    assert_eq!(navy_leader_level(&w, 0), Some(9));
    assert!(!add_navy_leader_level(&mut w, 0, i32::MAX));
    for stat in 0..4 {
        assert!(!add_navy_leader_skill(&mut w, 0, stat, 1));
        assert!(add_navy_leader_skill(&mut w, 0, stat, i32::MIN));
        assert_eq!(navy_leader_stats(&w, 0).unwrap()[stat], 0);
        assert!(!add_navy_leader_skill(&mut w, 0, stat, -1));
        assert!(add_navy_leader_skill(&mut w, 0, stat, i32::MAX));
        assert_eq!(navy_leader_stats(&w, 0).unwrap()[stat], 10);
    }
    assert!(w.naval.navy_leader_progress.is_empty());
    assert_eq!((leader_level(&w, 0), leader_stats(&w, 0), format!("{:?}", w.people.leader_progress)), army);
    assert!(navy_leader_progress_valid(&w));
}
