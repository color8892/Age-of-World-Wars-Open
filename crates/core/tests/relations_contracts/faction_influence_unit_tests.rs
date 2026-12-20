use aoww_core::sim::CountryId;
use aoww_core::sim::World;
use aoww_core::sim::{AirWing, WarContribution, WarMode};
use aoww_core::testkit::steps::add_faction_influence_ratio;
use aoww_core::testkit::steps::add_faction_influence_score;
use aoww_sim_politics::faction_influence::faction_members_of;
use aoww_sim_politics::faction_influence::{AIR_PROJECTION_PER_PLANE, INFLUENCE_BASE, INFLUENCE_PER_FACTORY, INFLUENCE_PER_WAR_SCORE};
use std::sync::Arc;

fn three_country_world() -> World {
    let data = aoww_core::testkit::grid_data(18, 6, &["AAA", "BBB", "CCC"], 0, 0);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 6, 0)), &data, WarMode::None, 1.0);
    w.buildings.state_civ.fill(0);
    w.buildings.state_mil.fill(0);
    w.buildings.offsite_buildings.fill([0; 3]);
    w.air.wings.clear();
    w.war.war_contribution.clear();
    w
}

#[test]
fn no_faction_returns_zero_score_ratio_rank_and_empty_members() {
    let w = three_country_world();
    assert!(faction_members_of(&w, CountryId(0)).is_empty());
    assert_eq!(aoww_sim_politics::faction_influence::faction_influence_score(&w, CountryId(0)), 0.0);
    assert_eq!(aoww_sim_politics::faction_influence::faction_influence_ratio(&w, CountryId(0)), 0.0);
    assert_eq!(aoww_sim_politics::faction_influence::faction_influence_rank(&w, CountryId(0)), 0);
}

#[test]
fn faction_members_of_excludes_dead_and_other_faction_countries() {
    let mut w = three_country_world();
    w.diplomacy.factions.leader = vec![Some(0), Some(0), Some(2)];
    assert_eq!(faction_members_of(&w, CountryId(0)), vec![0, 1]);
    assert_eq!(faction_members_of(&w, CountryId(1)), vec![0, 1]);
    assert_eq!(faction_members_of(&w, CountryId(2)), vec![2]);

    w.alive[1] = false;
    assert_eq!(faction_members_of(&w, CountryId(0)), vec![0]);
}

#[test]
fn score_combines_base_factories_offsite_war_score_and_air_projection() {
    let mut w = three_country_world();
    w.diplomacy.factions.leader = vec![Some(0), Some(0), None];
    let s0 = w.state_owner.iter().position(|&c| c == 0).unwrap();
    w.buildings.state_civ[s0] = 3;
    w.buildings.state_mil[s0] = 2;
    w.buildings.offsite_buildings[0][OFFSITE_CIV] = 4;
    w.buildings.offsite_buildings[0][OFFSITE_MIL] = 1;
    w.war.war_contribution.push(WarContribution { actor: 0, enemy: 1, score: 25.0 });
    w.war.war_contribution.push(WarContribution { actor: 1, enemy: 0, score: 99.0 });
    w.air.wings.push(AirWing { owner: 0, count: 500, ..Default::default() });
    w.air.wings.push(AirWing { owner: 1, count: 1000, ..Default::default() });

    let expected = INFLUENCE_BASE + 10.0 * INFLUENCE_PER_FACTORY + 25.0 * INFLUENCE_PER_WAR_SCORE + 500.0 * AIR_PROJECTION_PER_PLANE;
    assert!((aoww_sim_politics::faction_influence::faction_influence_score(&w, CountryId(0)) - expected).abs() < 1e-9);
}

#[test]
fn modifiers_scale_factories_war_score_air_projection_and_total_earned() {
    let mut w = three_country_world();
    w.diplomacy.factions.leader = vec![Some(0), Some(0), None];
    let s0 = w.state_owner.iter().position(|&c| c == 0).unwrap();
    w.buildings.state_civ[s0] = 10;
    w.war.war_contribution.push(WarContribution { actor: 0, enemy: 1, score: 20.0 });
    w.air.wings.push(AirWing { owner: 0, count: 1000, ..Default::default() });

    w.countries.country_mods[0].air_power_projection_factor = 0.5;
    w.countries.country_mods[0].faction_influence_industrial_capacity_factor = 1.0;
    w.countries.country_mods[0].faction_influence_war_score_factor = 0.25;
    w.countries.country_mods[0].faction_influence_contribution_factor = 0.5;

    let projection = 1000.0 * AIR_PROJECTION_PER_PLANE * 1.5;
    let factories = 10.0 * INFLUENCE_PER_FACTORY * 2.0;
    let war = 20.0 * INFLUENCE_PER_WAR_SCORE * 1.25;
    let expected = INFLUENCE_BASE + (projection + factories + war) * 1.5;
    assert!((aoww_sim_politics::faction_influence::faction_influence_score(&w, CountryId(0)) - expected).abs() < 1e-9);
}

#[test]
fn negative_modifiers_and_negative_added_score_clamp_at_zero() {
    let mut w = three_country_world();
    w.diplomacy.factions.leader = vec![Some(0), Some(0), None];
    let s0 = w.state_owner.iter().position(|&c| c == 0).unwrap();
    w.buildings.state_civ[s0] = 10;
    w.war.war_contribution.push(WarContribution { actor: 0, enemy: 1, score: 20.0 });
    w.air.wings.push(AirWing { owner: 0, count: 500, ..Default::default() });

    w.countries.country_mods[0].air_power_projection_factor = -2.0;
    w.countries.country_mods[0].faction_influence_industrial_capacity_factor = -2.0;
    w.countries.country_mods[0].faction_influence_war_score_factor = -2.0;
    assert!((aoww_sim_politics::faction_influence::faction_influence_score(&w, CountryId(0)) - INFLUENCE_BASE).abs() < 1e-9);

    w.countries.country_mods[0] = Default::default();
    w.countries.country_mods[0].faction_influence_contribution_factor = -2.0;
    assert!((aoww_sim_politics::faction_influence::faction_influence_score(&w, CountryId(0)) - INFLUENCE_BASE).abs() < 1e-9);

    add_faction_influence_score(&mut w, CountryId(0), -500.0);
    assert_eq!(aoww_sim_politics::faction_influence::faction_influence_score(&w, CountryId(0)), 0.0);
}

#[test]
fn ratio_and_rank_handle_ties_in_country_id_order() {
    let mut w = three_country_world();
    w.diplomacy.factions.leader = vec![Some(0), Some(0), Some(0)];
    assert_eq!(aoww_sim_politics::faction_influence::faction_influence_rank(&w, CountryId(0)), 1);
    assert_eq!(aoww_sim_politics::faction_influence::faction_influence_rank(&w, CountryId(1)), 2);
    assert_eq!(aoww_sim_politics::faction_influence::faction_influence_rank(&w, CountryId(2)), 3);
    assert!((aoww_sim_politics::faction_influence::faction_influence_ratio(&w, CountryId(0)) - 1.0 / 3.0).abs() < 1e-9);
    assert!((aoww_sim_politics::faction_influence::faction_influence_ratio(&w, CountryId(1)) - 1.0 / 3.0).abs() < 1e-9);
    assert!((aoww_sim_politics::faction_influence::faction_influence_ratio(&w, CountryId(2)) - 1.0 / 3.0).abs() < 1e-9);

    add_faction_influence_score(&mut w, CountryId(2), 5.0);
    assert_eq!(aoww_sim_politics::faction_influence::faction_influence_rank(&w, CountryId(2)), 1);
    assert_eq!(aoww_sim_politics::faction_influence::faction_influence_rank(&w, CountryId(0)), 2);
    assert_eq!(aoww_sim_politics::faction_influence::faction_influence_rank(&w, CountryId(1)), 3);
}

#[test]
fn add_faction_influence_score_ignores_non_finite_and_unfactioned() {
    let mut w = three_country_world();
    w.diplomacy.factions.leader = vec![Some(0), None, None];

    add_faction_influence_score(&mut w, CountryId(0), f64::NAN);
    add_faction_influence_score(&mut w, CountryId(0), f64::INFINITY);
    add_faction_influence_score(&mut w, CountryId(0), f64::NEG_INFINITY);
    assert_eq!(w.countries.faction_influence_added[0], 0);

    add_faction_influence_score(&mut w, CountryId(1), 50.0);
    assert_eq!(w.countries.faction_influence_added[1], 0);
    assert_eq!(aoww_sim_politics::faction_influence::faction_influence_score(&w, CountryId(1)), 0.0);
}

#[test]
fn add_faction_influence_ratio_adds_share_of_current_faction_total() {
    let mut w = three_country_world();
    w.diplomacy.factions.leader = vec![Some(0), Some(0), None];
    add_faction_influence_score(&mut w, CountryId(1), 20.0);
    // Total is now 10 (country 0) + 30 (country 1) = 40.
    add_faction_influence_ratio(&mut w, CountryId(0), 0.25);
    assert!((aoww_sim_politics::faction_influence::faction_influence_score(&w, CountryId(0)) - 20.0).abs() < 1e-6);
}

use aoww_world::{OFFSITE_CIV, OFFSITE_MIL};
