use super::{country, geography, military};
use aoww_data::{map::Railway, world_data::CountryHistory};

#[test]
fn rail_graph_uses_best_level_in_both_directions_and_keeps_isolated_provinces() {
    let lines = [Railway { level: 2, provinces: vec![0, 2, 1] }, Railway { level: 4, provinces: vec![2, 0, 9] }];
    let expected = (vec![0, 1, 2, 4, 4], vec![2, 2, 0, 1], vec![4, 2, 4, 2]);
    assert_eq!(geography::build_rail_graph(&lines, 4), expected);
    assert_eq!(geography::build_rail_graph(&[], 0), (vec![0], vec![], vec![]));
}

#[test]
fn initial_politics_preserves_explicit_popularity_and_falls_back_to_ruling_party() {
    let history = [
        CountryHistory { ruling_party: Some("communism".into()), stability: Some(0.75), ..Default::default() },
        CountryHistory { popularity: Some([0.25; 4]), war_support: Some(0.125), ..Default::default() },
        CountryHistory::default(),
    ];
    let p = country::politics(history.len(), &history);
    assert_eq!(p.stability, [750, 500, 500]);
    assert_eq!(p.war_support, [500, 125, 500]);
    assert_eq!(p.popularity, [[0., 0., 1., 0.], [0.25; 4], [0., 0., 0., 1.]]);
}

#[test]
fn combat_and_experience_size_province_and_country_arrays_independently() {
    let scratch = military::combat(5, 2);
    assert_eq!(scratch.div_start, [0; 6]);
    assert_eq!(scratch.controller_alt, [aoww_types::CountryId::NONE; 5]);
    assert_eq!(scratch.tactics.enabled_tactics.len(), 2);
    assert_eq!(military::experience(2, 125).command_power, [125; 2]);
    assert_eq!(military::combat(0, 0).div_start, [0]);
}

#[test]
#[should_panic(expected = "country history must match the roster")]
fn incomplete_history_rejected_before_seeding() {
    let _ = country::politics(1, &[]);
}
