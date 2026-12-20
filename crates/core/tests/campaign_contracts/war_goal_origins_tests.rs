use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::scenarios::clear_war_goal_origins_of;
use aoww_core::testkit::scenarios::prune_war_goal_origins;
use aoww_core::testkit::scenarios::war_goal_origins_valid;
use aoww_core::testkit::steps::has_war_with_wargoal_origin;
use aoww_core::testkit::steps::record_war_goal_origin;
use aoww_world::state::war_goal_origins::WarGoalOrigin;
use std::sync::Arc;

fn fixture() -> World {
    let data = aoww_core::testkit::grid_data(18, 3, &["AAA", "BBB", "CCC"], 1, 2);
    aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 3, 0)), &data, WarMode::None, 1.0)
}

fn row(owner: u16, target: u16, kinds: &[&str], untyped: bool) -> WarGoalOrigin {
    WarGoalOrigin { owner, target, kinds: kinds.iter().map(|kind| (*kind).into()).collect(), untyped, selections: Vec::new() }
}

#[test]
fn war_goal_origin_queries_preserve_direction_typed_and_old_unknown() {
    let mut w = fixture();
    assert_eq!(has_war_with_wargoal_origin(&w, CountryId(0), 1, None), Some(false));
    assert_eq!(has_war_with_wargoal_origin(&w, CountryId(0), 0, None), Some(false));
    assert_eq!(has_war_with_wargoal_origin(&w, CountryId(0), 9, None), None);
    w.wars.declare(0, 1);
    assert_eq!(has_war_with_wargoal_origin(&w, CountryId(0), 1, None), None);
    record_war_goal_origin(&mut w, CountryId(0), 1, vec!["modular_goal".into()], false).unwrap();
    assert_eq!(has_war_with_wargoal_origin(&w, CountryId(0), 1, None), Some(true));
    assert_eq!(has_war_with_wargoal_origin(&w, CountryId(1), 0, None), None);
    assert_eq!(has_war_with_wargoal_origin(&w, CountryId(0), 1, Some("modular_goal")), Some(true));
    assert_eq!(has_war_with_wargoal_origin(&w, CountryId(0), 1, Some("annex")), Some(false));
    record_war_goal_origin(&mut w, CountryId(0), 1, Vec::new(), true).unwrap();
    assert_eq!(has_war_with_wargoal_origin(&w, CountryId(0), 1, Some("annex")), None);
    assert_eq!(has_war_with_wargoal_origin(&w, CountryId(0), 1, Some("modular_goal")), Some(true));
}

#[test]
fn war_goal_origin_record_merges_retry_once_and_rejects_before_relation_atomically() {
    let mut w = fixture();
    assert!(record_war_goal_origin(&mut w, CountryId(0), 1, vec!["annex".into()], false).is_err());
    assert!(w.war.war_goal_origins.is_empty());
    w.wars.declare(0, 1);
    record_war_goal_origin(&mut w, CountryId(0), 1, vec!["z".into(), "a".into(), "z".into()], false).unwrap();
    assert_eq!(w.war.war_goal_origins, vec![row(0, 1, &["a", "z"], false)]);
    let before = w.war.war_goal_origins.clone();
    record_war_goal_origin(&mut w, CountryId(0), 1, vec!["z".into()], false).unwrap();
    assert_eq!(w.war.war_goal_origins, before);
    for kinds in [Vec::new(), vec!["".into()], vec!["new".into(), "".into()]] {
        assert!(record_war_goal_origin(&mut w, CountryId(0), 1, kinds, false).is_err());
        assert_eq!(w.war.war_goal_origins, before);
    }
}

#[test]
fn war_goal_origin_peace_and_tag_reset_remove_both_directions_only() {
    let mut w = fixture();
    for (a, b) in [(0, 1), (0, 2), (1, 2)] {
        w.wars.declare(a, b);
    }
    for (a, b) in [(0, 1), (1, 0), (0, 2), (2, 0), (1, 2)] {
        record_war_goal_origin(&mut w, CountryId(a), b, vec!["annex".into()], false).unwrap();
    }
    w.wars.end(0, 1);
    assert!(!war_goal_origins_valid(&w));
    assert_eq!(has_war_with_wargoal_origin(&w, CountryId(0), 1, Some("annex")), Some(false));
    prune_war_goal_origins(&mut w);
    assert!(war_goal_origins_valid(&w));
    assert_eq!(w.war.war_goal_origins.len(), 3);
    clear_war_goal_origins_of(&mut w, CountryId(0));
    assert_eq!(w.war.war_goal_origins, vec![row(1, 2, &["annex"], false)]);
}
