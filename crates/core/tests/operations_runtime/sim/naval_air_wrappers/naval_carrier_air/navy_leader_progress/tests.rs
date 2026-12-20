use crate::characters::NAVY_STAT_MAX;
use crate::characters::SKILL_MAX;
use crate::sim::WarMode;
use crate::sim::World;
use aoww_core::testkit::scenarios::leader_level;
use aoww_core::testkit::scenarios::leader_stats;
use aoww_sim_naval_air::navy_leader_progress::add_navy_leader_level;
use aoww_sim_naval_air::navy_leader_progress::add_navy_leader_skill;
use aoww_sim_naval_air::navy_leader_progress::navy_leader_level;
use aoww_sim_naval_air::navy_leader_progress::navy_leader_progress_valid;
use aoww_sim_naval_air::navy_leader_progress::navy_leader_stats;
use std::sync::Arc;

fn fixture() -> (World, u32, u32) {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    let data = Arc::make_mut(&mut w.people.character_data);
    let dual = data.characters.len() as u32;
    data.characters.push(crate::characters::Character {
        id: "navy_progress_dual".into(),
        leader: Some(crate::characters::Leader {
            rank: "corps_commander".into(),
            skill: 2,
            attack_skill: 1,
            defense_skill: 2,
            planning_skill: 3,
            logistics_skill: 4,
            ..Default::default()
        }),
        navy_leader: Some(crate::characters::Leader {
            rank: "navy_leader".into(),
            skill: 4,
            attack_skill: 5,
            defense_skill: 6,
            planning_skill: 7,
            logistics_skill: 8,
            ..Default::default()
        }),
        ..Default::default()
    });
    let army = data.characters.len() as u32;
    data.characters.push(crate::characters::Character {
        id: "navy_progress_army_only".into(),
        leader: Some(crate::characters::Leader { skill: 3, ..Default::default() }),
        ..Default::default()
    });
    (w, dual, army)
}

#[test]
fn navy_script_signed_changes_are_isolated_from_dual_land_role_and_remove_empty_rows() {
    let (mut w, ch, army) = fixture();
    aoww_core::sim::test_runtime::add_leader_level(&mut w, ch, 1);
    aoww_core::testkit::scenarios::add_leader_skill(&mut w, ch, 0, 1);
    let land = (leader_level(&w, ch), leader_stats(&w, ch), format!("{:?}", w.people.leader_progress));
    assert_eq!(navy_leader_level(&w, ch), Some(4));
    assert_eq!(navy_leader_stats(&w, ch), Some([5, 6, 7, 8]));
    assert!(add_navy_leader_level(&mut w, ch, -3));
    assert!(add_navy_leader_skill(&mut w, ch, 2, -6));
    assert_eq!(navy_leader_level(&w, ch), Some(1));
    assert_eq!(navy_leader_stats(&w, ch), Some([5, 6, 1, 8]));
    assert_eq!((leader_level(&w, ch), leader_stats(&w, ch), format!("{:?}", w.people.leader_progress)), land);
    let navy = w.naval.navy_leader_progress.clone();
    aoww_core::sim::test_runtime::add_leader_level(&mut w, ch, 1);
    assert_eq!(w.naval.navy_leader_progress, navy);
    assert!(!add_navy_leader_skill(&mut w, ch, 4, 1));
    assert!(!add_navy_leader_level(&mut w, army, 1));
    assert!(!add_navy_leader_level(&mut w, u32::MAX, 1));
    assert_eq!(navy_leader_stats(&w, army), None);
    assert!(add_navy_leader_level(&mut w, ch, 3));
    assert!(add_navy_leader_skill(&mut w, ch, 2, 6));
    assert!(w.naval.navy_leader_progress.is_empty());
    assert!(!add_navy_leader_level(&mut w, ch, 0));
}

#[test]
fn navy_script_extreme_deltas_and_native_ten_use_existing_engine_domain() {
    let (mut w, ch, _) = fixture();
    Arc::make_mut(&mut w.people.character_data).characters[ch as usize].navy_leader.as_mut().unwrap().skill = 10;
    assert_eq!(navy_leader_level(&w, ch), Some(SKILL_MAX));
    assert!(!add_navy_leader_level(&mut w, ch, i32::MAX));
    assert!(w.naval.navy_leader_progress.is_empty());
    assert!(add_navy_leader_level(&mut w, ch, i32::MIN));
    assert_eq!(navy_leader_level(&w, ch), Some(0));
    assert!(!add_navy_leader_level(&mut w, ch, -1));
    assert!(add_navy_leader_skill(&mut w, ch, 0, i32::MAX));
    assert_eq!(navy_leader_stats(&w, ch).unwrap()[0], NAVY_STAT_MAX);
    assert!(navy_leader_progress_valid(&w));
    assert!(add_navy_leader_level(&mut w, ch, i32::MAX));
    assert!(add_navy_leader_skill(&mut w, ch, 0, -5));
    assert!(w.naval.navy_leader_progress.is_empty());
}
