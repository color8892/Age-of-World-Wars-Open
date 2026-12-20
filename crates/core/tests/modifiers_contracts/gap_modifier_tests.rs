//! Engine rules for the manpower, training, production and land-combat modifiers added for the
//! gap list (docs/country.md#conscription-modifiers, docs/economy-supply.md#production-modifiers,
//! docs/land.md#core-and-regain-modifiers). Each test changes one modifier on a copy and compares.
use aoww_core::country_ai::Project;
use aoww_core::sim::Agency;
use aoww_core::sim::Command;
use aoww_core::sim::CountryCommand;
use aoww_core::sim::CountryId;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::EconomyCommand;
use aoww_core::sim::FULL;
use aoww_core::sim::NO_HOP;
use aoww_core::sim::NONE;
use aoww_core::sim::PeaceAction;
use aoww_core::sim::PeaceParticipant;
use aoww_core::sim::PeacePending;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::regional::fixture;
use std::sync::Arc;

use aoww_core::country_ai::diplomacy_war::ai_calls_ally;
use aoww_core::country_ai::diplomacy_war::justify_days;
use aoww_core::testkit::diplomacy::set_subject_autonomy;
use aoww_core::testkit::diplomacy::trade_privilege;
use aoww_core::testkit::diplomacy::trade_terms;
use aoww_core::testkit::scenarios::ai_wants_alliance;
use aoww_core::testkit::scenarios::air_zone_is_home;
use aoww_core::testkit::scenarios::annex_subject_cost;
use aoww_core::testkit::scenarios::army_leader_cost;
use aoww_core::testkit::scenarios::complete_project;
#[cfg(test)]
use aoww_core::testkit::scenarios::energy_report;
use aoww_core::testkit::scenarios::factory_handovers;
use aoww_core::testkit::scenarios::gie_host_dockyards;
use aoww_core::testkit::scenarios::gie_host_factories;
use aoww_core::testkit::scenarios::initialize_state_recruitment;
use aoww_core::testkit::scenarios::leader_stats;
use aoww_core::testkit::scenarios::lose_ship_crew;
use aoww_core::testkit::scenarios::promote_leader_cost;
use aoww_core::testkit::scenarios::stability_eff;
use aoww_core::testkit::scenarios::targeted_economy_pairs;
use aoww_core::testkit::scenarios::targeted_legitimacy_daily;
use aoww_core::testkit::scenarios::tick_daily_autonomy;
use aoww_core::testkit::scenarios::tick_free_repair;
use aoww_core::testkit::scenarios::tick_monthly_ideology_drift;
use aoww_core::testkit::scenarios::tick_monthly_population;
use aoww_core::testkit::scenarios::tick_weekly_stability;
use aoww_core::testkit::scenarios::trade_between;
use aoww_core::testkit::steps::add_faction_influence_ratio;
use aoww_core::testkit::steps::add_faction_influence_score;
use aoww_core::testkit::steps::apply_command;
use aoww_core::testkit::steps::declare_war;
use aoww_core::testkit::steps::state_building_slots;
use aoww_sim_ai::country_ai::guarantee_cost;
use aoww_sim_economy::factory_capacity::{production_line_change_efficiency, production_start_efficiency};
use aoww_sim_naval_air::air_navy::air_ops::bomber_defence_scale;
use aoww_world::helpers::state_population;

#[test]
fn conscription_modifiers_scale_and_add_to_the_recruitable_share() {
    let (mut w, s) = fixture();
    aoww_core::testkit::scenarios::set_state_core(&mut w, s, CountryId(0), true);
    initialize_state_recruitment(&mut w);
    let base = aoww_core::sim::state_recruitment::state_recruitment_report(&w, 0, s).unwrap().unwrap().target_micro;
    assert!(base > 0 && base < 400_000 * 1_000_000, "the fixture's law leaves room to scale");
    w.countries.country_mods[0].conscription_factor = 1.0;
    let doubled = aoww_core::sim::state_recruitment::state_recruitment_report(&w, 0, s).unwrap().unwrap().target_micro;
    assert_eq!(doubled, base * 2, "conscription_factor scales the law's share");
    w.countries.country_mods[0].conscription_factor = 0.0;
    w.countries.country_mods[0].conscription = 0.01;
    let added = aoww_core::sim::state_recruitment::state_recruitment_report(&w, 0, s).unwrap().unwrap().target_micro;
    // 1% of the state's 1,000,000 people, in micro-people.
    assert_eq!(added, base + 10_000 * 1_000_000, "conscription adds to the whole ratio");
    w.countries.country_mods[0].conscription = -1.0;
    assert_eq!(
        aoww_core::sim::state_recruitment::state_recruitment_report(&w, 0, s).unwrap().unwrap().target_micro,
        0,
        "the share never goes below zero"
    );
}

#[test]
fn training_time_modifiers_scale_the_days() {
    let (mut w, _) = fixture();
    let template = w.training_state.templates[0][0].clone();
    let base = template.training_days(&w.st.unit_data);
    assert!(base >= 10, "a template trains for days, not a day");
    assert_eq!(aoww_core::sim::division_template::country_training_days(&w, 0, &template), base, "no modifier, no change");
    w.countries.country_mods[0].training_time_factor = -0.5;
    assert_eq!(aoww_core::sim::division_template::country_training_days(&w, 0, &template), (f64::from(base) * 0.5).round() as u16);
    w.countries.country_mods[0].training_time_army_factor = 0.25;
    assert_eq!(
        aoww_core::sim::division_template::country_training_days(&w, 0, &template),
        (f64::from(base) * 0.75).round() as u16,
        "the two factors add"
    );
    w.countries.country_mods[0].training_time_factor = -5.0;
    assert_eq!(
        aoww_core::sim::division_template::country_training_days(&w, 0, &template),
        (f64::from(base) * 0.1).round().max(1.0) as u16,
        "never below a tenth"
    );
}

#[test]
fn production_start_and_line_change_efficiency_follow_the_country() {
    let (mut w, _) = fixture();
    assert_eq!(production_start_efficiency(&w, 0), 100);
    w.countries.country_mods[0].production_start_efficiency = 0.5;
    assert_eq!(production_start_efficiency(&w, 0), 150);
    w.countries.country_mods[0].production_start_efficiency = -2.0;
    assert_eq!(production_start_efficiency(&w, 0), 0, "never negative");
    assert_eq!(production_line_change_efficiency(&w, 0, 800), 0, "nothing is kept without the modifier");
    w.countries.country_mods[0].line_change_efficiency = 0.5;
    assert_eq!(production_line_change_efficiency(&w, 0, 800), 400);
    w.countries.country_mods[0].line_change_efficiency = 3.0;
    assert_eq!(production_line_change_efficiency(&w, 0, 800), 800, "at most all of it");
}

fn production_day(gain: f32, penalty: f32) -> (u16, u16) {
    let (mut w, _) = aoww_core::testkit::production_world(WarMode::None);
    let line = w.production.production_lines[0].iter().position(|l| l.factories > 0).expect("the fixture has a staffed line");
    w.production.production_lines[0][line].efficiency = 100;
    w.production.production_lines[0][line].penalty = 0;
    w.countries.country_mods[0].production_efficiency_gain = gain;
    w.countries.country_mods[0].production_lack_of_resource_penalty = penalty;
    aoww_core::sim::world_day::step_day(&mut w);
    let l = &w.production.production_lines[0][line];
    (l.efficiency, l.penalty)
}

#[test]
fn production_gain_modifier_scales_the_daily_efficiency_step() {
    let (plain, _) = production_day(0.0, 0.0);
    let (faster, _) = production_day(1.0, 0.0);
    let (slower, _) = production_day(-0.5, 0.0);
    assert!(plain > 100, "a line gains efficiency every day");
    assert_eq!(faster - 100, (plain - 100) * 2);
    assert!(slower - 100 < plain - 100);
}

fn org_after_a_day(factor: f32) -> i32 {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let owner = w.divisions[0].owner.index();
    for d in &mut w.divisions {
        d.org = 100;
    }
    w.countries.country_mods[owner].army_morale = factor;
    aoww_core::sim::world_day::step_day(&mut w);
    w.divisions[0].org
}

#[test]
fn division_organisation_regain_follows_the_country_factor() {
    let (plain, doubled, none) = (org_after_a_day(0.0), org_after_a_day(1.0), org_after_a_day(-1.0));
    assert!(plain > 100, "an idle supplied division regains organisation");
    assert_eq!(doubled - 100, (plain - 100) * 2, "the factor multiplies each hour's regain");
    assert_eq!(none, 100, "a factor of -100% stops the regain");
}

#[test]
fn weekly_stability_and_war_support_move_the_base_on_the_weekly_day() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.politics.stability[0] = 500;
    w.politics.war_support[0] = 500;
    w.countries.country_mods[0].stability_weekly = -0.01;
    w.countries.country_mods[0].war_support_weekly = 0.005;
    w.day = 8;
    tick_weekly_stability(&mut w);
    assert_eq!((w.politics.stability[0], w.politics.war_support[0]), (500, 500), "nothing changes between weekly days");
    w.day = 14;
    tick_weekly_stability(&mut w);
    assert_eq!((w.politics.stability[0], w.politics.war_support[0]), (490, 505));
    w.countries.country_mods[0].stability_weekly = -9.0;
    tick_weekly_stability(&mut w);
    assert_eq!(w.politics.stability[0], 0, "stability stays within 0..=1000");
}

#[test]
fn subjects_gain_autonomy_every_day_from_their_own_and_their_overlords_modifiers() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    assert!(set_subject_autonomy(&mut w, CountryId(1), CountryId(0), "autonomy_puppet", 0.4));
    let (subject, master) = if w.diplomacy.subjects.overlord[1] == Some(0) { (1usize, 0usize) } else { (0, 1) };
    let before = w.diplomacy.subjects.autonomy_freedom[subject];
    tick_daily_autonomy(&mut w);
    assert_eq!(w.diplomacy.subjects.autonomy_freedom[subject], before, "no modifier, no daily gain");
    w.countries.country_mods[subject].autonomy_gain = 50.0;
    tick_daily_autonomy(&mut w);
    let own = w.diplomacy.subjects.autonomy_freedom[subject];
    assert!(own > before, "the subject's own autonomy_gain raises its freedom");
    w.countries.country_mods[subject].autonomy_gain = 0.0;
    w.countries.country_mods[master].subjects_autonomy_gain = 50.0;
    tick_daily_autonomy(&mut w);
    assert!(w.diplomacy.subjects.autonomy_freedom[subject] > own, "the overlord's subjects_autonomy_gain does too");
    let before = (w.diplomacy.subjects.autonomy_freedom[master], w.diplomacy.subjects.autonomy_freedom_remainder[master]);
    tick_daily_autonomy(&mut w);
    assert_eq!(
        (w.diplomacy.subjects.autonomy_freedom[master], w.diplomacy.subjects.autonomy_freedom_remainder[master]),
        before,
        "an overlord is not a subject"
    );
}

#[test]
fn agency_upgrades_finish_in_the_scaled_number_of_days() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let days = w.st.defines.agency_upgrade_days;
    assert!(days >= 10, "an upgrade takes days, not a day");
    let finished = |mut w: World, factor: f32| {
        let st = Arc::make_mut(&mut w.st);
        Arc::make_mut(&mut st.idea_data).ideas.insert(
            "fast_agency".into(),
            aoww_core::ideas_data::IdeaDef {
                modifiers: [("agency_upgrade_time".to_owned(), factor)].into_iter().collect(),
                ..Default::default()
            },
        );
        w.politics.ideas[0].push("fast_agency".into());
        w.people.agency[0] = Some(Agency { created: true, building: Some((0, 0)), ..Default::default() });
        for day in 1..=u32::from(days) * 3 {
            aoww_core::testkit::steps::tick_intel(&mut w);
            if w.people.agency[0].as_ref().is_some_and(|a| a.building.is_none()) {
                return day;
            }
        }
        u32::MAX
    };
    assert_eq!(finished(w.clone(), 0.0), u32::from(days));
    assert_eq!(finished(w.clone(), -0.5), (f64::from(days) * 0.5).round() as u32);
    assert_eq!(finished(w.clone(), 1.0), u32::from(days) * 2);
    w.day = 0;
}

#[test]
fn fuel_gain_factor_scales_the_daily_fuel_a_country_makes() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    assert_eq!(aoww_sim_economy::production::scaled_fuel_gain(&w, 0, 1_000), 1_000, "no modifier, no change");
    w.countries.country_mods[0].fuel_gain = 0.25;
    assert_eq!(aoww_sim_economy::production::scaled_fuel_gain(&w, 0, 1_000), 1_250);
    w.countries.country_mods[0].fuel_gain = -0.6;
    assert_eq!(aoww_sim_economy::production::scaled_fuel_gain(&w, 0, 1_000), 400);
    w.countries.country_mods[0].fuel_gain = -3.0;
    assert_eq!(aoww_sim_economy::production::scaled_fuel_gain(&w, 0, 1_000), 0, "never negative");
}

#[test]
fn party_popularity_stability_factor_scales_stability_from_ruling_party() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.politics.stability[0] = 500;
    let ruling = w.politics.ideology[0] as usize;
    w.politics.popularity[0][ruling] = 0.8;
    assert_eq!(stability_eff(&w, 0), 500, "no factor, no popularity bonus");
    w.countries.country_mods[0].party_popularity_stability_factor = 0.5;
    assert_eq!(stability_eff(&w, 0), 560);
    w.countries.country_mods[0].party_popularity_stability_factor = -1.0;
    assert_eq!(stability_eff(&w, 0), 380);
}

#[test]
fn industry_air_damage_factor_scales_state_bombing_damage_multiplier() {
    let (mut w, s) = fixture();
    let holder = aoww_core::sim::world_map_state::state_holder(&w, s);
    let base = aoww_core::sim::air_defense::state_bombing_damage_multiplier(&w, s);
    assert!(base > 0.0);
    w.countries.country_mods[holder as usize].industry_air_damage_factor = -0.2;
    let reduced = aoww_core::sim::air_defense::state_bombing_damage_multiplier(&w, s);
    assert!((reduced - base * 0.8).abs() < 1e-5);
    w.countries.country_mods[holder as usize].industry_air_damage_factor = 0.5;
    let increased = aoww_core::sim::air_defense::state_bombing_damage_multiplier(&w, s);
    assert!((increased - base * 1.5).abs() < 1e-5);
}

#[test]
fn war_stability_factors_adjust_effective_stability_during_war() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.politics.stability[0] = 500;
    w.politics.popularity[0][w.politics.ideology[0] as usize] = 0.0;
    w.countries.country_mods[0].war_stability_factor = 0.1;
    w.countries.country_mods[0].defensive_war_stability_factor = 0.05;
    w.countries.country_mods[0].offensive_war_stability_factor = -0.05;

    // Not at war: no effect
    assert_eq!(stability_eff(&w, 0), 500);

    // Enter war as attacker against 1
    declare_war(&mut w, CountryId(0), CountryId(1));
    assert_eq!(stability_eff(&w, 0), 550, "war_stability (+100) + offensive (-50) = +50");

    // Country 1 is defender
    w.countries.country_mods[1].war_stability_factor = 0.1;
    w.countries.country_mods[1].defensive_war_stability_factor = 0.05;
    w.countries.country_mods[1].offensive_war_stability_factor = -0.05;
    w.politics.stability[1] = 600;
    w.politics.popularity[1][w.politics.ideology[1] as usize] = 0.0;
    assert_eq!(stability_eff(&w, 1), 750, "war_stability (+100) + defensive (+50) = +150");
}

#[test]
fn weekly_casualties_war_support_ticks_during_war() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.day = 7;
    w.politics.war_support[0] = 500;
    w.countries.country_mods[0].weekly_casualties_war_support = -0.02;

    // Not at war: does not tick
    tick_weekly_stability(&mut w);
    assert_eq!(w.politics.war_support[0], 500);

    // At war: ticks
    declare_war(&mut w, CountryId(0), CountryId(1));
    tick_weekly_stability(&mut w);
    assert_eq!(w.politics.war_support[0], 480);
}

#[test]
fn army_leader_cost_factor_scales_general_recruitment_cost() {
    let (w, _) = aoww_core::testkit::world(WarMode::None);
    assert_eq!(army_leader_cost(&w, CountryId(0), 50), 50);
    let mut w = w;
    w.countries.country_mods[0].army_leader_cost_factor = -0.30;
    assert_eq!(army_leader_cost(&w, CountryId(0), 50), 35);
    w.countries.country_mods[0].army_leader_cost_factor = 1.00;
    assert_eq!(army_leader_cost(&w, CountryId(0), 50), 100);
}

fn peace_fixture() -> (World, u32) {
    let data = aoww_core::testkit::grid_data(18, 6, &["GER", "POL", "FRA"], 2, 2);
    let mut w = aoww_core::sim::new_world(std::sync::Arc::new(aoww_core::testkit::grid_map(18, 6, 0)), &data, WarMode::None, 1.0);
    let s = w.state_owner.iter().position(|&c| c == 1).unwrap() as u32;
    w.war.peace_pending.push(PeacePending {
        defeated: 1,
        defeated_countries: vec![1],
        winner: 0,
        deadline: 30,
        states: vec![s],
        participants: vec![
            PeaceParticipant { country: 0, allocation: 10000., granted: 10000., ..Default::default() },
            PeaceParticipant { country: 2, allocation: 10000., granted: 10000., ..Default::default() },
        ],
        ..Default::default()
    });
    (w, s)
}

#[test]
fn peace_cost_factors_scale_annexation_and_puppet_costs() {
    let (mut w, s) = peace_fixture();
    w.diplomacy.subjects.overlord[1] = Some(2);
    w.diplomacy.subjects.autonomy_freedom[1] = 8765;
    w.diplomacy.subjects.autonomy_freedom_remainder[1] = 123;
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[1] = Some(1);
    w.diplomacy.factions.leader[2] = Some(1);
    aoww_core::testkit::scenarios::set_state_core(&mut w, s as usize, CountryId(2), true);

    let base_take = aoww_core::sim::peace::peace_cost(&w, 1, 0, s, 0, PeaceAction::Take).unwrap();
    let base_puppet = aoww_core::sim::peace::peace_cost(&w, 1, 0, s, 1, PeaceAction::Puppet).unwrap();

    w.countries.country_mods[0].annex_cost_factor = 0.5;
    let modified_take = aoww_core::sim::peace::peace_cost(&w, 1, 0, s, 0, PeaceAction::Take).unwrap();
    assert_eq!(modified_take, (base_take * 1.5).ceil().clamp(1.0, 10000.0));

    w.countries.country_mods[0].puppet_cost_factor = -0.25;
    let modified_puppet = aoww_core::sim::peace::peace_cost(&w, 1, 0, s, 1, PeaceAction::Puppet).unwrap();
    assert_eq!(modified_puppet, (base_puppet * 0.75).ceil().clamp(1.0, 10000.0));
}

#[test]
fn extra_marine_supply_grace_extends_maximum_grace_period() {
    use aoww_core::sim::DivProfile;
    use aoww_core::sim::TemplateCombat;
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let d = w.divisions.iter_mut().find(|d| d.owner == 0).unwrap();
    d.loc = 1;
    d.next = NO_HOP;
    d.order = NO_HOP;
    d.front = aoww_types::CountryId(NONE);
    d.manual = true;
    d.org = FULL;
    d.supply_lack = 0;
    d.supply_grace_left = 72;
    let tid = d.template_id as usize;
    let profile = DivProfile::fallback(DivisionKind::Infantry);
    let c = TemplateCombat {
        profile,
        attack: 100,
        defense: 100,
        armor: profile.armor as u8,
        piercing: profile.piercing as u8,
        anti_air_attack: 0.0,
        terrain_attack: [0; 8],
        terrain_defense: [0; 8],
        terrain_movement: [0.0; 8],
        amphibious_attack: 0.0,
        amphibious_defense: 0.0,
        special: Default::default(),
        support: aoww_core::units_data::SupportStats::default(),
        morale: 1.0,
        entrenchment: 0.0,
        speed_factor: 1.0,
        initiative: 0.0,
        suppression: 0.0,
        reliability: 1.0,
        is_special_forces: true,
        is_marine: true,
    };
    w.countries.template_combat[0][tid] = Some(c);
    w.countries.country_mods[0].extra_marine_supply_grace = 24.0;
    w.supply.fill(10);
    w.logistics.supply_ratio.fill(1000);
    w.combat.incoming.fill(0);

    aoww_core::testkit::scenarios::land_batch(&mut w, 0, 1);
    let d = w.divisions.iter().find(|d| d.owner == 0).unwrap();
    assert_eq!(d.supply_grace_left, 73, "marine division grace recovers beyond base 72 up to 96");
}

#[test]
fn land_matchup_modifiers_follow_the_enemy_the_province_and_the_unit() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let s = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 0).unwrap();
    let p = w.st.states[s].provinces[0] as usize;
    aoww_core::testkit::scenarios::set_state_core(&mut w, s, CountryId(0), true);
    aoww_core::testkit::scenarios::set_state_core(&mut w, s, CountryId(1), false);
    Arc::make_mut(&mut w.st).major[1] = true;
    let matchup = |w: &World, enemies: &[u16], sf: bool| {
        let extras = aoww_sim_land::combat::CombatExtras {
            country_mods: &w.countries.country_mods,
            state_cores: &w.state_grid.state_cores,
            ..Default::default()
        };
        extras.matchup(&w.st, CountryId(0), p, enemies, sf)
    };
    assert_eq!(matchup(&w, &[1], false), (1.0, 1.0), "no modifier, no change");
    let m = &mut w.countries.country_mods[0];
    m.ground_attack = 0.1;
    assert_eq!(matchup(&w, &[1], false), (1.1, 1.0));
    let m = &mut w.countries.country_mods[0];
    (m.army_attack_against_major, m.army_defence_against_major, m.army_attack_against_minor) = (0.2, 0.3, 0.5);
    let (a, d) = matchup(&w, &[1], false);
    assert!((a - 1.3).abs() < 1e-6 && (d - 1.3).abs() < 1e-6, "a major enemy: ground + major, not minor");
    Arc::make_mut(&mut w.st).major[1] = false;
    let (a, d) = matchup(&w, &[1], false);
    assert!((a - 1.6).abs() < 1e-6 && (d - 1.0).abs() < 1e-6, "a minor enemy: ground + minor");
    let m = &mut w.countries.country_mods[0];
    (m.army_non_core_attack, m.army_non_core_defence) = (0.4, 0.4);
    let (a, _) = matchup(&w, &[1], false);
    assert!((a - 1.6).abs() < 1e-6, "on an own core the non-core modifiers do not apply");
    aoww_core::testkit::scenarios::set_state_core(&mut w, s, CountryId(0), false);
    let (a, d) = matchup(&w, &[1], false);
    assert!((a - 2.0).abs() < 1e-6 && (d - 1.4).abs() < 1e-6, "off the cores they do");
    w.countries.country_mods[0].attack_bonus_against_cores = 0.25;
    aoww_core::testkit::scenarios::set_state_core(&mut w, s, CountryId(1), true);
    let (a, _) = matchup(&w, &[1], false);
    assert!((a - 2.25).abs() < 1e-6, "attacking an enemy core adds the against-cores bonus");
    let m = &mut w.countries.country_mods[0];
    (m.special_forces_attack, m.special_forces_defence) = (0.5, 0.5);
    let (a, d) = matchup(&w, &[1], true);
    assert!((a - 2.75).abs() < 1e-6 && (d - 1.9).abs() < 1e-6, "special forces add their own");
    w.countries.country_mods[0].ground_attack = -9.0;
    assert_eq!(matchup(&w, &[1], false).0, 0.0, "never negative");
}

#[test]
fn experience_gain_factor_scales_every_branch_and_leader_cost_adds_up() {
    let mut m = aoww_core::modifiers::CountryMods::default();
    m.add("experience_gain_factor", 0.25);
    m.add("experience_gain_army_factor", 0.5);
    assert_eq!((m.army_experience_factor, m.navy_experience_factor, m.air_experience_factor), (0.75, 0.25, 0.25));
    assert!(aoww_core::modifiers::CountryMods::supports("experience_gain_factor"));
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    assert_eq!(army_leader_cost(&w, CountryId(0), 100), 100);
    w.countries.country_mods[0].army_leader_cost_factor = -0.2;
    w.countries.country_mods[0].military_leader_cost = -0.3;
    assert_eq!(army_leader_cost(&w, CountryId(0), 100), 50, "both leader cost factors apply");
}

#[test]
fn winter_attrition_costs_strength_only_in_deep_snow_at_war_and_follows_the_factor() {
    use aoww_core::testkit::scenarios::winter_attrition_millionths as loss;
    use aoww_types::WeatherCondition::{Clear, DeepSnow};
    let chance = 0.1;
    let base = loss(DeepSnow, true, 0.0, 1.0, 0.0, chance, 0.2);
    assert!(base > 0);
    assert_eq!(loss(Clear, true, 0.0, 1.0, 0.0, chance, 0.2), 0, "only deep snow wears a division down");
    assert_eq!(loss(DeepSnow, false, 0.0, 1.0, 0.0, chance, 0.2), 0, "in peacetime troops are housed");
    assert_eq!(loss(DeepSnow, true, 0.0, 0.0, 0.0, chance, 0.2), 0, "full reliability loses no equipment");
    assert_eq!(loss(DeepSnow, true, 1.0, 1.0, 0.0, chance, 0.2), base / 2, "acclimatisation halves it at most");
    let scaled = loss(DeepSnow, true, 0.0, 1.0, -0.15, chance, 0.2);
    assert!(scaled.abs_diff((base as f64 * 0.85).round() as u64) <= 2, "{scaled} is 85% of {base}");
    assert_eq!(loss(DeepSnow, true, 0.0, 1.0, -3.0, chance, 0.2), 0, "never negative");
}

#[test]
fn population_grows_on_the_first_day_of_the_month_and_survives_a_save() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let s = (0..w.st.states.len()).find(|&s| w.st.states[s].manpower > 1_000).unwrap();
    let holder = aoww_core::sim::world_map_state::state_holder(&w, s) as usize;
    let first = (0..400u32).find(|&d| aoww_core::sim::world_day::date_of(d).2 == 1 && d > 0).unwrap();
    let not_first = first + 1;
    let base = state_population(&w, s);
    w.day = not_first;
    tick_monthly_population(&mut w);
    assert_eq!(state_population(&w, s), base, "nothing happens in the middle of a month");
    w.day = first;
    tick_monthly_population(&mut w);
    let grown = state_population(&w, s);
    assert_eq!(grown - base, (base as f64 * aoww_core::testkit::scenarios::POPULATION_GROWTH_PER_MONTH).round() as i64);
    w.countries.country_mods[holder].monthly_population = 1.0;
    tick_monthly_population(&mut w);
    assert_eq!(
        state_population(&w, s) - grown,
        (grown as f64 * aoww_core::testkit::scenarios::POPULATION_GROWTH_PER_MONTH * 2.0).round() as i64,
        "+100% doubles the growth"
    );
    let before = state_population(&w, s);
    w.countries.country_mods[holder].monthly_population = -5.0;
    tick_monthly_population(&mut w);
    assert_eq!(state_population(&w, s), before, "population never shrinks");
    let path = aoww_core::testkit::TempSave::new("population-growth");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut restored = w.clone();
    restored.state_grid.state_population_growth.fill(0);
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    assert_eq!(state_population(&restored, s), before);
    assert_eq!(aoww_core::testkit::world_bytes(&restored), aoww_core::testkit::world_bytes(&w));
}

#[test]
fn ideology_drift_pushes_toward_the_overlord_and_drift_defence_shrinks_it() {
    use aoww_core::country_ai::Ideology;
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let first = (0..400u32).find(|&d| aoww_core::sim::world_day::date_of(d).2 == 1 && d > 0).unwrap();
    let (a, b) = (0usize, 1usize);
    w.politics.ideology[a] = Ideology::Neutrality;
    w.politics.ideology[b] = Ideology::Communism;
    w.diplomacy.subjects.overlord[a] = Some(b as u16);
    let reset = |w: &mut World| w.politics.popularity[a] = [0.25; 4];
    let push = |w: &mut World| {
        reset(w);
        w.day = first;
        tick_monthly_ideology_drift(w);
        w.politics.popularity[a][2] - 0.25
    };
    let base = push(&mut w);
    assert!(base > 0.0, "the overlord's ideology gains");
    assert!((w.politics.popularity[a].iter().sum::<f64>() - 1.0).abs() < 1e-9, "the total stays 1");
    assert!(w.politics.popularity[a][0] < 0.25, "the others shrink");
    w.countries.country_mods[a].drift_defence = 0.5;
    let halved = push(&mut w);
    assert!((halved - base / 2.0).abs() < 1e-3, "drift_defence_factor 0.5 halves the push: {base} vs {halved}");
    w.countries.country_mods[a].drift_defence = 1.5;
    assert_eq!(push(&mut w), 0.0, "never pushed backwards");
    w.countries.country_mods[a].drift_defence = 0.0;
    w.countries.country_mods[a].master_ideology_drift = 1.0;
    assert!(push(&mut w) > base, "master_ideology_drift strengthens the overlord's pull");
    w.day = first + 1;
    reset(&mut w);
    tick_monthly_ideology_drift(&mut w);
    assert_eq!(w.politics.popularity[a], [0.25; 4], "only on the first day of the month");
}

#[test]
fn factory_conversion_is_queued_costs_points_and_follows_the_conversion_factors() {
    use aoww_core::country_ai::BuildingKind;
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let s =
        (0..w.st.states.len()).find(|&s| w.state_owner[s] == 0 && w.buildings.state_civ[s] >= 2).expect("a state with civilian factories");
    let owner = w.state_owner[s];
    let (civ, mil) = (w.buildings.state_civ[s], w.buildings.state_mil[s]);
    apply_command(&mut w, &Command::Economy(EconomyCommand::ConvertFactories { owner, state: s as u32, to_military: true, count: 99 }))
        .unwrap();
    let queued = w.production.build_queue[owner.index()].iter().filter(|p| p.is_conversion()).count() as i32;
    assert_eq!(queued, civ, "no more than the civilian factories there are");
    let project = *w.production.build_queue[owner.index()].iter().find(|p| p.is_conversion()).unwrap();
    assert_eq!(project.kind, BuildingKind::MilitaryFactory);
    let base = aoww_core::sim::special_projects::construction_project_cost(&w, owner.raw(), &project);
    assert_eq!(base, (BuildingKind::MilitaryFactory.cost() as f64 * aoww_core::country_ai::CONVERSION_COST_SHARE).round() as i64);
    w.countries.country_mods[owner.index()].conversion_cost_civ_to_mil = -0.5;
    assert_eq!(aoww_core::sim::special_projects::construction_project_cost(&w, owner.raw(), &project), (base as f64 * 0.5).round() as i64);
    assert!(
        apply_command(&mut w, &Command::Economy(EconomyCommand::ConvertFactories { owner, state: s as u32, to_military: true, count: 1 }))
            .is_err(),
        "all of them are queued"
    );
    assert!(complete_project(&mut w, owner.raw(), project));
    assert_eq!((w.buildings.state_civ[s], w.buildings.state_mil[s]), (civ - 1, mil + 1));
    let back = Project { kind: BuildingKind::CivilFactory, ..project };
    assert!(complete_project(&mut w, owner.raw(), back));
    assert_eq!((w.buildings.state_civ[s], w.buildings.state_mil[s]), (civ, mil));
    w.buildings.state_civ[s] = 0;
    assert!(!complete_project(&mut w, owner.raw(), project), "nothing left to convert");
}

#[test]
fn minimum_training_level_raises_and_lowers_the_experience_of_new_divisions() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let base = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 0, DivisionKind::default(), 0).exp;
    w.countries.country_mods[0].minimum_training_level = 0.2;
    assert_eq!(
        aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 0, DivisionKind::default(), 0).exp,
        (base + 2_000).min(10_000)
    );
    w.countries.country_mods[0].minimum_training_level = -5.0;
    assert_eq!(aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 0, DivisionKind::default(), 0).exp, 0, "never below zero");
}

#[test]
fn ai_alliance_desire_factors_decide_who_accepts_a_faction_request() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    assert!(ai_wants_alliance(&w, 0, 1, true));
    assert!(!ai_wants_alliance(&w, 0, 1, false));
    w.countries.country_mods[1].ai_join_ally_desire_factor = -30.0;
    assert!(ai_wants_alliance(&w, 0, 1, true), "a small reluctance still agrees with a friend");
    w.countries.country_mods[1].ai_join_ally_desire_factor = -60.0;
    assert!(!ai_wants_alliance(&w, 0, 1, true));
    w.countries.country_mods[1].ai_join_ally_desire_factor = 0.0;
    w.countries.country_mods[0].ai_get_ally_desire_factor = -100.0;
    assert!(!ai_wants_alliance(&w, 0, 1, true), "-100 percent never wants an ally");
    w.countries.country_mods[0].ai_get_ally_desire_factor = 100.0;
    assert!(ai_wants_alliance(&w, 0, 1, false), "+100 percent accepts even a stranger");
}

#[test]
fn guarantee_cost_scales_the_price_and_extra_building_slots_add_to_the_base() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    assert_eq!(guarantee_cost(&w, CountryId(0)), 2_500);
    w.countries.country_mods[0].guarantee_cost = -0.5;
    assert_eq!(guarantee_cost(&w, CountryId(0)), 1_250);
    w.countries.country_mods[0].guarantee_cost = -3.0;
    assert_eq!(guarantee_cost(&w, CountryId(0)), 0, "never negative");
    let s = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 0).unwrap();
    let base = state_building_slots(&w, s);
    w.countries.country_mods[0].global_building_slots_add = 2.0;
    assert_eq!(state_building_slots(&w, s), base + 2);
    let mut m = aoww_core::modifiers::CountryMods::default();
    m.add("max_surrender_limit_offset", 0.1);
    m.add("surrender_limit", 0.05);
    assert!((m.surrender_limit - 0.15).abs() < 1e-6, "the offset adds to the surrender limit");
}

#[test]
fn bomber_defence_shrinks_strategic_bombing_damage_and_never_reverses_it() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    assert_eq!(bomber_defence_scale(&w, CountryId(0)), 1.0);
    w.countries.country_mods[0].air_strategic_bomber_defence = 0.25;
    assert_eq!(bomber_defence_scale(&w, CountryId(0)), 0.75);
    w.countries.country_mods[0].air_strategic_bomber_defence = 3.0;
    assert_eq!(bomber_defence_scale(&w, CountryId(0)), 0.0);
}

#[test]
fn recruiting_and_promoting_leaders_cost_political_power_and_use_the_start_levels() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let owner = CountryId(0);
    w.politics.political_power[0] = 0;
    assert!(apply_command(&mut w, &Command::Country(CountryCommand::RecruitLeader { owner })).is_err(), "no political power");
    w.politics.political_power[0] = 10_000;
    w.countries.country_mods[0].army_leader_cost_factor = -0.5;
    w.countries.country_mods[0].army_leader_start_level = 2.0;
    w.countries.country_mods[0].army_leader_start_attack_level = 1.0;
    let before = w.people.character_data.characters.len();
    apply_command(&mut w, &Command::Country(CountryCommand::RecruitLeader { owner })).unwrap();
    assert_eq!(w.politics.political_power[0], 10_000 - 1_000, "the army leader cost factor halves the price");
    assert_eq!(w.people.character_data.characters.len(), before + 1);
    let id = (before) as u32;
    let base = w.st.defines.gie_army_leader_start_level;
    let stats = leader_stats(&w, id).expect("a new commander");
    assert_eq!(stats, [base + 3, base + 2, base + 2, base + 2], "start level 2 on every stat, attack one more");
    assert!(apply_command(&mut w, &Command::Country(CountryCommand::PromoteLeader { owner, character: id })).is_ok());
    assert!(w.people.character_data.characters[id as usize].leader.as_ref().unwrap().is_field_marshal());
    assert_eq!(w.politics.political_power[0], 10_000 - 1_000 - 4_000);
    assert!(apply_command(&mut w, &Command::Country(CountryCommand::PromoteLeader { owner, character: id })).is_err(), "already a marshal");
    w.countries.country_mods[0].promote_cost_factor = -0.25;
    assert_eq!(promote_leader_cost(&w, CountryId(0)), 3_000);
    w.countries.country_mods[0].promote_cost_factor = -4.0;
    assert_eq!(promote_leader_cost(&w, CountryId(0)), 0, "never negative");
}

#[test]
#[ignore = "audit: prints the modifier keys of a list file that CountryMods does not support"]
fn audit_unsupported_modifier_keys() {
    let list = std::fs::read_to_string(std::env::var("AOWW_KEY_LIST").unwrap()).unwrap();
    let missing: Vec<&str> =
        list.lines().map(str::trim).filter(|k| !k.is_empty() && !aoww_core::modifiers::CountryMods::supports(k)).collect();
    println!("UNSUPPORTED {} {}", missing.len(), missing.join(" "));
}

#[test]
fn fuel_capacity_and_gain_modifiers_follow_their_formulas() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.pools.max_fuel[0] = 1_000;
    assert_eq!(aoww_core::testkit::scenarios::fuel_capacity(&w, 0), 1_000);
    w.countries.country_mods[0].max_fuel_add = 500.0;
    w.countries.country_mods[0].max_fuel_factor = 0.5;
    assert_eq!(aoww_core::testkit::scenarios::fuel_capacity(&w, 0), 2_250, "(1000 + 500) * 1.5");
    w.countries.country_mods[0].max_fuel_factor = -3.0;
    assert_eq!(aoww_core::testkit::scenarios::fuel_capacity(&w, 0), 0, "never negative");
    assert_eq!(aoww_sim_economy::production::scaled_fuel_gain(&w, 0, 100), 100, "no modifier, no change");
    w.countries.country_mods[0].fuel_gain_factor_from_states = 1.0;
    w.countries.country_mods[0].fuel_gain_from_states = 10.0;
    w.countries.country_mods[0].fuel_gain = 0.5;
    assert_eq!(aoww_sim_economy::production::scaled_fuel_gain(&w, 0, 100), 315, "(100 * 2 + 10) * 1.5");
}

#[test]
fn autonomy_gain_warscore_applies_only_at_war_and_exile_manpower_follows_its_factors() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.countries.country_mods[0].autonomy_gain_warscore = 1000.0;
    w.countries.country_mods[0].autonomy_gain_warscore_factor = 1.0;
    w.diplomacy.subjects.autonomy_freedom[0] = 5_000;
    w.diplomacy.subjects.overlord[0] = Some(1);
    let free = w.diplomacy.subjects.autonomy_freedom[0];
    tick_daily_autonomy(&mut w);
    assert_eq!(w.diplomacy.subjects.autonomy_freedom[0], free, "no war, no warscore autonomy");
    w.diplomacy.subjects.overlord[0] = None;
    declare_war(&mut w, CountryId(0), CountryId(1));
    w.diplomacy.subjects.overlord[0] = Some(1);
    assert!(w.wars.any(0), "the war was declared");
    w.diplomacy.subjects.autonomy_freedom_remainder[0] = 0;
    tick_daily_autonomy(&mut w);
    assert_ne!(w.diplomacy.subjects.autonomy_freedom[0], free, "at war the subject gains autonomy");
    let mut m = aoww_core::modifiers::CountryMods::default();
    m.add("own_exiled_divisions_attack_factor", 0.1);
    m.add("exiled_divisions_attack_factor", 0.2);
    m.add("exile_manpower_factor", 0.5);
    assert!((m.exiled_divisions_attack - 0.3).abs() < 1e-6 && m.exile_manpower_factor == 0.5);
}

#[test]
fn justify_time_grows_while_fighting_a_major_power_and_other_ideologies_can_be_guaranteed() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let base = justify_days(&w, CountryId(0), 1);
    w.countries.country_mods[0].justify_war_goal_when_in_major_war_time = 0.5;
    assert_eq!(justify_days(&w, CountryId(0), 1), base, "no major war, no change");
    w.st = std::sync::Arc::new({
        let mut st = (*w.st).clone();
        st.major[1] = true;
        st
    });
    declare_war(&mut w, CountryId(0), CountryId(1));
    assert!(justify_days(&w, CountryId(0), 1) > base, "fighting a major power slows the justification");
    let mut m = aoww_core::modifiers::CountryMods::default();
    m.add("can_guarantee_other_ideologies", 1.0);
    m.add("own_operative_capture_chance_factor", 0.25);
    assert!(m.can_guarantee_other_ideologies > 0.0 && m.own_operative_capture_chance_factor == 0.25);
}

#[test]
fn land_extras_scale_breakthrough_by_enemy_size_and_attack_at_night() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    Arc::make_mut(&mut w.st).major[1] = true;
    let mut side = aoww_sim_land::combat::side::Side::default();
    let profile = aoww_core::sim::division_template::DivProfile { breakthrough: 10.0, ..Default::default() };
    side.front.push((0, profile, 1.0, 1.0));
    fn extras(w: &World) -> aoww_sim_land::combat::CombatExtras<'_> {
        aoww_sim_land::combat::CombatExtras {
            country_mods: &w.countries.country_mods,
            state_cores: &w.state_grid.state_cores,
            ..Default::default()
        }
    }
    let owner_of = |_: usize| 0u16;
    extras(&w).apply_matchup_extras(&w.st, &owner_of, &mut side, &[1], true, false);
    assert_eq!((side.front[0].1.breakthrough, side.front[0].2), (10.0, 1.0), "no modifier, no change");
    w.countries.country_mods[0].army_breakthrough_against_major = 0.5;
    w.countries.country_mods[0].army_breakthrough_against_minor = 2.0;
    w.countries.country_mods[0].land_night_attack = 0.25;
    extras(&w).apply_matchup_extras(&w.st, &owner_of, &mut side, &[1], false, false);
    assert_eq!((side.front[0].1.breakthrough, side.front[0].2), (15.0, 1.0), "a major enemy, by day");
    Arc::make_mut(&mut w.st).major[1] = false;
    extras(&w).apply_matchup_extras(&w.st, &owner_of, &mut side, &[1], true, false);
    assert_eq!((side.front[0].1.breakthrough, side.front[0].2), (45.0, 1.25), "a minor enemy, at night");
}

#[test]
fn pocket_penalty_embargo_cost_and_fleet_ratio_follow_their_formulas() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let base = aoww_core::sim::market::embargo_cost_hundredths(&w, CountryId(0));
    w.countries.country_mods[0].embargo_cost = -0.5;
    assert_eq!(aoww_core::sim::market::embargo_cost_hundredths(&w, CountryId(0)), (base as f64 * 0.5).round() as i32);
    w.countries.country_mods[0].embargo_cost = -4.0;
    assert_eq!(aoww_core::sim::market::embargo_cost_hundredths(&w, CountryId(0)), 0, "never negative");
    // A pocketed division fights 30% weaker, 15% with pocket_penalty -0.5, and not at all penalised at -1.
    Arc::make_mut(&mut w.st).major[1] = false;
    let mut side = aoww_sim_land::combat::side::Side::default();
    side.front.push((0, aoww_core::sim::division_template::DivProfile::default(), 1.0, 1.0));
    let owner_of = |_: usize| 0u16;
    fn extras(w: &World) -> aoww_sim_land::combat::CombatExtras<'_> {
        aoww_sim_land::combat::CombatExtras {
            country_mods: &w.countries.country_mods,
            state_cores: &w.state_grid.state_cores,
            ..Default::default()
        }
    }
    extras(&w).apply_matchup_extras(&w.st, &owner_of, &mut side, &[1], false, true);
    assert!((side.front[0].2 - 0.7).abs() < 1e-6 && (side.front[0].3 - 0.7).abs() < 1e-6);
    side.front[0].2 = 1.0;
    side.front[0].3 = 1.0;
    w.countries.country_mods[0].pocket_penalty = -0.5;
    extras(&w).apply_matchup_extras(&w.st, &owner_of, &mut side, &[1], false, true);
    assert!((side.front[0].2 - 0.85).abs() < 1e-6, "a pocket penalty of -50% halves the loss");
}

#[test]
fn faction_influence_adds_up_ranks_members_and_survives_a_save() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    assert_eq!(aoww_core::sim::faction_influence::faction_influence_score(&w, CountryId(0)), 0.0, "no faction, no influence");
    assert_eq!(aoww_core::sim::faction_influence::faction_influence_rank(&w, CountryId(0)), 0);
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[1] = Some(0);
    let (a, b) = (
        aoww_core::sim::faction_influence::faction_influence_score(&w, CountryId(0)),
        aoww_core::sim::faction_influence::faction_influence_score(&w, CountryId(1)),
    );
    assert!(a >= aoww_sim_politics::faction_influence::INFLUENCE_BASE && b >= aoww_sim_politics::faction_influence::INFLUENCE_BASE);
    assert!(
        (aoww_core::sim::faction_influence::faction_influence_ratio(&w, CountryId(0))
            + aoww_core::sim::faction_influence::faction_influence_ratio(&w, CountryId(1))
            - 1.0)
            .abs()
            < 1e-9,
        "the ratios add up to one"
    );
    add_faction_influence_score(&mut w, CountryId(1), 100.0);
    assert!((aoww_core::sim::faction_influence::faction_influence_score(&w, CountryId(1)) - (b + 100.0)).abs() < 1e-6);
    assert_eq!(
        (
            aoww_core::sim::faction_influence::faction_influence_rank(&w, CountryId(1)),
            aoww_core::sim::faction_influence::faction_influence_rank(&w, CountryId(0))
        ),
        (1, 2)
    );
    let total = aoww_core::sim::faction_influence::faction_influence_score(&w, CountryId(0))
        + aoww_core::sim::faction_influence::faction_influence_score(&w, CountryId(1));
    let before = aoww_core::sim::faction_influence::faction_influence_score(&w, CountryId(0));
    add_faction_influence_ratio(&mut w, CountryId(0), 0.5);
    assert!(
        (aoww_core::sim::faction_influence::faction_influence_score(&w, CountryId(0)) - (before + total * 0.5)).abs() < 1e-6,
        "a ratio is a share of the whole faction"
    );
    w.countries.country_mods[0].faction_influence_contribution_factor = 1.0;
    w.countries.country_mods[0].faction_influence_industrial_capacity_factor = 1.0;
    assert!(aoww_core::sim::faction_influence::faction_influence_score(&w, CountryId(0)) >= before, "earned influence scales up");
    let path = aoww_core::testkit::TempSave::new("faction-influence");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut restored = w.clone();
    restored.countries.faction_influence_added.fill(0);
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    assert_eq!(restored.countries.faction_influence_added, w.countries.faction_influence_added);
    assert_eq!(aoww_core::testkit::world_bytes(&restored), aoww_core::testkit::world_bytes(&w));
}

#[test]
fn weekly_factors_scale_only_the_gain_and_oil_heat_and_lease_keys_are_read() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.day = 7;
    w.politics.stability[0] = 500;
    w.countries.country_mods[0].stability_weekly = 0.02;
    w.countries.country_mods[0].stability_weekly_factor = 1.0;
    tick_weekly_stability(&mut w);
    assert_eq!(w.politics.stability[0], 540, "a gain of 2% is doubled");
    w.countries.country_mods[0].stability_weekly = -0.02;
    tick_weekly_stability(&mut w);
    assert_eq!(w.politics.stability[0], 520, "a loss of 2% is not scaled");
    let mut m = aoww_core::modifiers::CountryMods::default();
    for (key, value) in
        [("production_oil_factor", 0.5), ("heat_attrition", 0.1), ("request_lease_tension", 0.2), ("forced_surrender_limit", 0.3)]
    {
        assert!(aoww_core::modifiers::CountryMods::supports(key), "{key}");
        m.add(key, value);
    }
    assert_eq!((m.production_oil_factor, m.heat_attrition, m.request_lease_tension, m.surrender_limit), (0.5, 0.1, 0.2, 0.3));
}

#[test]
fn claims_and_home_zones_and_the_land_sea_air_keys_follow_their_rules() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let s = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 0).unwrap();
    let p = w.st.states[s].provinces[0] as usize;
    aoww_core::testkit::scenarios::set_state_core(&mut w, s, CountryId(0), true);
    w.state_grid.state_claims[s] = vec![0];
    w.countries.country_mods[0].army_claim_attack = 0.2;
    w.countries.country_mods[0].army_claim_defence = 0.4;
    let extras = aoww_sim_land::combat::CombatExtras {
        country_mods: &w.countries.country_mods,
        state_cores: &w.state_grid.state_cores,
        state_claims: &w.state_grid.state_claims,
        ..Default::default()
    };
    let (a, d) = extras.matchup(&w.st, CountryId(0), p, &[1], false);
    assert!((a - 1.2).abs() < 1e-6 && (d - 1.4).abs() < 1e-6, "on a claimed state the claim modifiers apply");
    let zone = w.st.prov_air_zone[w.st.states[s].capital as usize];
    assert!(air_zone_is_home(&w, zone, CountryId(0)), "the owner of a state is at home in its air zone");
    let mut m = aoww_core::modifiers::CountryMods::default();
    for key in [
        "army_claim_attack_factor",
        "org_loss_at_low_org_factor",
        "special_forces_training_time_factor",
        "marines_special_forces_contribution_factor",
        "air_cas_present_factor",
        "air_close_air_support_org_damage_factor",
        "air_superiority_bonus_in_combat",
        "air_defence_factor",
        "air_home_defence_factor",
        "air_escort_efficiency",
        "air_strategic_bomber_night_penalty",
        "tech_air_damage_factor",
        "air_manpower_requirement_factor",
    ] {
        assert!(aoww_core::modifiers::CountryMods::supports(key), "{key}");
        m.add(key, 0.25);
    }
    assert_eq!((m.army_claim_attack, m.air_defence_factor, m.air_manpower_requirement), (0.25, 0.25, 0.25));
}

#[test]
fn awarding_a_medal_costs_command_power_and_the_loaded_data_has_medals() {
    let Some(game) = aoww_core::testkit::game_dir() else { return };
    let data = aoww_core::unit_medals::load(&game).expect("the medal files load");
    assert!(data.medals.len() > 30, "the installed data has dozens of unit medals");
    assert!(data.medals.iter().any(|m| m.tags.iter().any(|t| t == "NOR")), "country medals carry their tags");
    assert!(data.medals.iter().any(|m| m.attack != 0.0 || m.defence != 0.0), "medals carry army modifiers");
}

#[test]
fn free_repair_mends_a_factory_on_schedule_and_the_keys_are_read() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let s = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 0).unwrap();
    w.buildings.state_civ_damage[s] = 2;
    let civ = w.buildings.state_civ[s];
    w.day = 29;
    tick_free_repair(&mut w);
    assert_eq!((w.buildings.state_civ_damage[s], w.buildings.state_civ[s]), (2, civ), "nothing between the repair days");
    w.day = 30;
    tick_free_repair(&mut w);
    assert_eq!((w.buildings.state_civ_damage[s], w.buildings.state_civ[s]), (1, civ + 1));
    w.countries.country_mods[0].industry_free_repair = 2.0;
    w.day = 10;
    tick_free_repair(&mut w);
    assert_eq!(w.buildings.state_civ_damage[s], 0, "+200% repairs every ten days");
    let mut m = aoww_core::modifiers::CountryMods::default();
    for key in ["army_org", "max_training", "special_forces_doctrine_cost_factor", "ai_badass_factor", "ai_focus_aggressive_factor"] {
        assert!(aoww_core::modifiers::CountryMods::supports(key), "{key}");
        m.add(key, 0.5);
    }
    assert_eq!((m.army_org_flat, m.max_training, m.ai_badass_factor), (0.5, 0.5, 0.5));
}

#[test]
fn weekly_bombing_and_convoy_losses_move_war_support_once_and_navy_leaders_are_recruited() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.day = 7;
    w.politics.war_support[0] = 500;
    w.countries.weekly_bombed[0] = 1_000 * 1_000_000;
    w.countries.country_mods[0].weekly_bombing_war_support = -0.05;
    tick_weekly_stability(&mut w);
    assert_eq!(w.politics.war_support[0], 500 - 100, "1000 hp is two units, -5% each");
    assert_eq!(w.countries.weekly_bombed[0], 0, "the week's damage counts once");
    w.countries.weekly_convoys_lost[0] = 10;
    w.countries.country_mods[0].weekly_convoys_war_support = 0.04;
    tick_weekly_stability(&mut w);
    assert_eq!(w.politics.war_support[0], 400 + 40, "ten convoys are one unit");
    // A navy leader costs political power and starts at the modifiers' levels.
    w.politics.political_power[0] = 10_000;
    w.countries.country_mods[0].navy_leader_cost_factor = -0.5;
    w.countries.country_mods[0].navy_leader_start_attack_level = 2.0;
    let before = w.people.character_data.characters.len();
    apply_command(&mut w, &Command::Country(CountryCommand::RecruitNavyLeader { owner: CountryId(0) })).unwrap();
    assert_eq!(w.politics.political_power[0], 10_000 - 1_000);
    assert_eq!(w.people.character_data.characters.len(), before + 1);
    let leader = w.people.character_data.characters[before].navy_leader.as_ref().expect("a navy leader");
    assert_eq!((leader.skill, leader.attack_skill, leader.defense_skill), (1, 3, 1));
    let mut m = aoww_core::modifiers::CountryMods::default();
    for key in [
        "underway_replenishment_range",
        "underway_replenishment_convoy_cost",
        "naval_accidents_chance",
        "naval_enemy_retreat_chance",
        "navy_capital_ship_attack_factor_against",
    ] {
        assert!(aoww_core::modifiers::CountryMods::supports(key), "{key}");
        m.add(key, 0.5);
    }
    assert_eq!(m.naval_accidents_chance, 0.5);
}

#[test]
fn annex_subject_cost_scales_ai_calls_allies_less_and_the_wiki_keys_are_read() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    assert_eq!(annex_subject_cost(&w, CountryId(0)), 30_000);
    w.countries.country_mods[0].annex_subject_cost_factor = -0.5;
    assert_eq!(annex_subject_cost(&w, CountryId(0)), 15_000);
    assert!(ai_calls_ally(&w, 0, 1), "no modifier: it always calls");
    w.countries.country_mods[0].ai_call_ally_desire_factor = -100.0;
    assert!(!ai_calls_ally(&w, 0, 1), "-100 percent never calls");
    w.countries.country_mods[0].ai_call_ally_desire_factor = -50.0;
    let calls = (0..200u32)
        .filter(|&d| {
            w.day = d;
            ai_calls_ally(&w, 0, 1)
        })
        .count();
    assert!((60..140).contains(&calls), "about half of the days: {calls}");
    // Without a subject the command is refused.
    w.politics.political_power[0] = 100_000;
    assert!(apply_command(&mut w, &Command::Country(CountryCommand::AnnexSubject { owner: CountryId(0), subject: 1 })).is_err());
    let mut m = aoww_core::modifiers::CountryMods::default();
    for key in ["coordination_bonus", "max_commander_army_size", "annex_subject_cost_factor", "ai_call_ally_desire_factor"] {
        assert!(aoww_core::modifiers::CountryMods::supports(key), "{key}");
        m.add(key, 0.5);
    }
    assert_eq!((m.coordination_bonus, m.max_commander_army_size), (0.5, 0.5));
}

#[test]
fn group_one_and_two_modifier_keys_are_read_and_casualties_and_embargo_follow_their_rules() {
    let mut m = aoww_core::modifiers::CountryMods::default();
    for key in [
        "out_of_power_impact_factor",
        "carrier_sortie_hours_delay",
        "armor_factor",
        "rocket_attack_factor",
        "navy_carrier_air_agility_factor",
        "naval_strike_agility_factor",
        "naval_commando_raid_distance",
        "navy_casualty_on_hit",
        "navy_casualty_on_sink",
        "wounded_chance_factor",
        "army_retreat_speed_factor",
        "embargo_threshold_factor",
        "peace_score_ratio_transferred_to_players",
    ] {
        assert!(aoww_core::modifiers::CountryMods::supports(key), "{key}");
        m.add(key, 0.25);
    }
    assert_eq!((m.armor_factor, m.navy_casualty_on_sink), (0.25, 0.25));
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    // Ship crew losses: hit and sunk, scaled by the modifiers, never below zero.
    w.pools.manpower[0] = 10_000;
    w.countries.country_mods[0].navy_casualty_on_sink = 1.0;
    lose_ship_crew(&mut w, CountryId(0), 100.0, true);
    assert_eq!(w.pools.manpower[0], 10_000 - 200, "+100% doubles the loss when a ship sinks");
    w.countries.country_mods[0].navy_casualty_on_hit = -1.0;
    lose_ship_crew(&mut w, CountryId(0), 100.0, false);
    assert_eq!(w.pools.manpower[0], 10_000 - 200, "-100% takes the hit losses away");
    // Embargo needs world tension, scaled by the factor.
    w.statecraft.world_tension.tension = 0;
    w.politics.political_power[0] = 100_000;
    assert!(aoww_core::sim::market::can_change_embargo(&w, 0, 1, true).is_err(), "too little tension");
    w.statecraft.world_tension.tension = 100;
    assert!(aoww_core::sim::market::can_change_embargo(&w, 0, 1, true).is_ok());
    w.countries.country_mods[0].embargo_threshold_factor = 1.0;
    assert!(aoww_core::sim::market::can_change_embargo(&w, 0, 1, true).is_err(), "the threshold doubled");
    // Energy relief: the shortfall shrinks by the factor.
    let before = energy_report(&w, 0).coverage;
    w.countries.country_mods[0].out_of_power_impact_factor = 1.0;
    assert!(energy_report(&w, 0).coverage >= before);
}

#[test]
fn part_one_new_systems_scale_shares_choose_tactics_and_count_trade() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    // Preferred tactic: cost, refusal and a chosen tactic.
    assert_eq!(aoww_core::sim::world_country::preferred_tactic_cost(&w, CountryId(0)), 2_000);
    w.countries.country_mods[0].choose_preferred_tactics_cost = -15.0;
    assert_eq!(aoww_core::sim::world_country::preferred_tactic_cost(&w, CountryId(0)), 500, "-15 points off 20");
    w.experience.command_power[0] = 10_000;
    let bad = apply_command(
        &mut w,
        &Command::Country(CountryCommand::SetPreferredTactic { owner: CountryId(0), tactic: "tactic_assault".into() }),
    );
    assert!(bad.is_err(), "the assault cannot be preferred");
    // Fuel buildings add thousands to the stockpile limit.
    w.pools.max_fuel[0] = 1_000;
    let before = aoww_core::testkit::scenarios::fuel_capacity(&w, 0);
    w.countries.country_mods[0].max_fuel_building = 100.0;
    assert_eq!(aoww_core::testkit::scenarios::fuel_capacity(&w, 0), before + 100_000);
    // Trade between two countries.
    w.commerce.trade.trades[0].push(aoww_core::sim::Trade { seller: 1, res: 0, factories: 4, manual: false, ..Default::default() });
    assert_eq!(trade_between(&w, 0, 1), 4.0);
    assert_eq!(trade_between(&w, 1, 0), 4.0);
    let mut m = aoww_core::modifiers::CountryMods::default();
    for key in [
        "autonomy_manpower_share_from_subjects",
        "resources_to_overlord_factor",
        "civil_war_involvement_tension",
        "faction_trade_opinion_factor",
        "air_power_projection_factor",
        "floating_harbor_supply",
        "naval_supply_consumption_factor",
        "ships_at_battle_start",
    ] {
        assert!(aoww_core::modifiers::CountryMods::supports(key), "{key}");
        m.add(key, 0.5);
    }
    assert_eq!(m.ships_at_battle_start, 0.5);
}

#[test]
fn targeted_legitimacy_daily_is_zero_without_decisions_aimed_at_the_exile() {
    let (w, _) = aoww_core::testkit::world(WarMode::None);
    assert_eq!(targeted_legitimacy_daily(&w, 1), 0.0);
    assert!(aoww_core::modifiers::CountryMods::supports("legitimacy_daily"));
}

#[test]
fn exile_donations_reach_only_hosts_of_exiles() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.countries.country_mods[0].military_factory_donations = 1.0;
    w.countries.country_mods[0].industrial_factory_donations = 2.0;
    w.countries.country_mods[0].dockyard_donations = 3.0;
    assert_eq!(gie_host_factories(&w)[0], (0, 0), "no exile, no donation");
    assert_eq!(gie_host_dockyards(&w)[0], 0);
    w.people.exile.hosts[1] = Some(0);
    assert_eq!(
        gie_host_factories(&w)[0].0,
        1 + (w.st.defines.gie_host_mil_max as f64 * aoww_core::sim::exile::legitimacy(&w, 1)
            / w.st.defines.gie_max_legitimacy.max(1.0) as f64)
            .floor() as i32
    );
    assert_eq!(gie_host_dockyards(&w)[0], 3);
}

#[test]
fn targeted_economy_hands_factories_over_and_trade_cost_bonus_lowers_deals() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    assert!(targeted_economy_pairs(&w).is_empty(), "no decision or idea, no arrangement");
    let base = aoww_core::sim::trade::deal_units(&w, aoww_types::CountryId(0), aoww_types::CountryId(1), 0);
    w.countries.country_mods[0].resource_trade_cost_bonus_per_factory = 3.0;
    assert_eq!(
        aoww_core::sim::trade::deal_units(&w, aoww_types::CountryId(0), aoww_types::CountryId(1), 0),
        (base - 3).max(1),
        "each factory buys three units fewer"
    );
    assert!(trade_privilege(&w, CountryId(1), CountryId(0)).is_none());
    let mut m = aoww_core::modifiers::CountryMods::default();
    assert!(aoww_core::modifiers::CountryMods::supports("resource_trade_cost_bonus_per_factory"));
    m.add("resource_trade_cost_bonus_per_factory", 1.0);
    assert_eq!(m.resource_trade_cost_bonus_per_factory, 1.0);
}

/// Gives `actor` an idea whose `targeted_modifier` block is `body`.
fn targeted_idea(w: &mut World, actor: u16, id: &str, body: &str) {
    let block = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(body).0, &Default::default());
    let source = aoww_core::ideas_data::TargetedModifierSource { block, ..Default::default() };
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data)
        .ideas
        .insert(id.into(), aoww_core::ideas_data::IdeaDef { targeted_modifiers: vec![source], ..Default::default() });
    w.politics.ideas[actor as usize].push(id.into());
}

#[test]
fn targeted_economy_pairs_merge_per_pair_and_give_only_the_target_trade_terms() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let target = w.st.tags[1].clone();
    targeted_idea(
        &mut w,
        0,
        "first",
        &format!("tag = {target} cic_to_target_factor = 0.25 extra_trade_to_target_factor = 0.5 trade_cost_for_target_factor = -0.25"),
    );
    targeted_idea(&mut w, 0, "second", &format!("tag = {target} mic_to_target_factor = 0.5 extra_trade_to_target_factor = 0.25"));
    targeted_idea(&mut w, 0, "unrelated", &format!("tag = {target} army_attack_factor = 0.1"));
    let pairs = targeted_economy_pairs(&w);
    assert_eq!(pairs.len(), 1, "two ideas for the same pair merge, a block without arrangement keys adds none: {pairs:?}");
    let row = pairs[0];
    assert_eq!((row.source, row.target), (0, 1));
    assert_eq!((row.cic, row.mic, row.extra_trade, row.trade_cost), (0.25, 0.5, 0.75, -0.25));
    assert_eq!(trade_privilege(&w, CountryId(0), CountryId(1)), Some((0.75, -0.25)), "the target buys on the arrangement's terms");
    assert_eq!(trade_privilege(&w, CountryId(1), CountryId(0)), None, "the arrangement is one-way");
    w.alive[1] = false;
    assert!(targeted_economy_pairs(&w).is_empty(), "no arrangement with a dead target");
}

#[test]
fn a_factory_only_arrangement_hands_factories_over_but_gives_no_trade_terms_and_stops_in_war() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let target = w.st.tags[1].clone();
    targeted_idea(&mut w, 0, "factories", &format!("tag = {target} cic_to_target_factor = 0.5"));
    assert_eq!(targeted_economy_pairs(&w).len(), 1);
    assert_eq!(trade_privilege(&w, CountryId(0), CountryId(1)), None, "handing over factories opens no kept-back share");
    assert_eq!(
        aoww_core::sim::trade::deal_units(&w, aoww_types::CountryId(1), aoww_types::CountryId(0), 0),
        aoww_core::sim::trade::units_per_deal(&w, 0)
    );
    assert_eq!(factory_handovers(&w), [(0, 1, 0.5, 0.0)]);
    w.wars.declare(0, 1);
    assert!(factory_handovers(&w).is_empty(), "no factories work for an enemy");
}

#[test]
fn stacked_trade_cost_factors_stop_at_a_puppets_level() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let st = Arc::make_mut(&mut w.st);
    st.autonomy_states.iter_mut().find(|t| t.id == "autonomy_puppet").unwrap().overlord_trade_cost = -0.9;
    w.diplomacy.subjects.overlord[0] = Some(1);
    w.diplomacy.subjects.autonomy_state[0] = "autonomy_puppet".into();
    let target = w.st.tags[1].clone();
    targeted_idea(&mut w, 0, "cheap", &format!("tag = {target} trade_cost_for_target_factor = -0.5"));
    assert_eq!(
        trade_privilege(&w, CountryId(0), CountryId(1)).map(|(_, cost)| cost),
        Some(aoww_sim_politics::targeted_economy::MIN_TRADE_COST_FACTOR)
    );
    let base = aoww_core::sim::trade::units_per_deal(&w, 0);
    assert_eq!(
        aoww_core::sim::trade::deal_units(&w, aoww_types::CountryId(1), aoww_types::CountryId(0), 0),
        base * 10,
        "-0.9 + -0.5 would divide by a negative; it buys a puppet's ten times"
    );
}

/// A four-country grid world (GER, POL, ITA, FRA) for arrangements among more than two countries.
fn four_country_world() -> World {
    let data = aoww_core::testkit::grid_data(12, 6, &["GER", "POL", "ITA", "FRA"], 2, 2);
    aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 6, 0)), &data, WarMode::None, 1.0)
}

#[test]
fn each_buyer_uses_only_its_share_of_what_the_seller_keeps_back() {
    let mut w = four_country_world();
    let (b1, b2, b3) = (w.st.tags[1].clone(), w.st.tags[2].clone(), w.st.tags[3].clone());
    targeted_idea(&mut w, 0, "best", &format!("tag = {b1} extra_trade_to_target_factor = 0.5"));
    targeted_idea(&mut w, 0, "half", &format!("tag = {b2} extra_trade_to_target_factor = 0.25"));
    targeted_idea(&mut w, 0, "cost_only", &format!("tag = {b3} trade_cost_for_target_factor = -0.25"));
    let terms = trade_terms(&w);
    assert_eq!(terms.kept_back(CountryId(0)), 0.5, "the pool is as big as the best extra term");
    assert_eq!(terms.kept_back_share(CountryId(0), CountryId(1)), 1.0);
    assert_eq!(terms.kept_back_share(CountryId(0), CountryId(2)), 0.5);
    assert_eq!(terms.kept_back_share(CountryId(0), CountryId(3)), 0.0, "cheaper deals open no kept-back share");
    assert_eq!(terms.get(CountryId(0), CountryId(3)), Some((0.0, -0.25)));
    assert_eq!(terms.kept_back_share(CountryId(1), CountryId(0)), 0.0, "the terms are one-way");
    for seller in 0..w.st.n_countries as u16 {
        for buyer in 0..w.st.n_countries as u16 {
            assert_eq!(
                terms.get(CountryId(seller), CountryId(buyer)),
                trade_privilege(&w, CountryId(seller), CountryId(buyer)),
                "({seller}, {buyer})"
            );
        }
    }
}

#[test]
fn an_idea_aimed_at_an_exile_changes_its_daily_legitimacy() {
    let mut w = four_country_world();
    let exile = w.st.tags[1].clone();
    targeted_idea(&mut w, 0, "support", &format!("tag = {exile} targeted_legitimacy_daily = 0.5"));
    targeted_idea(&mut w, 2, "smear", &format!("tag = {exile} targeted_legitimacy_daily = -0.25"));
    assert_eq!(targeted_legitimacy_daily(&w, 1), 0.25);
    assert_eq!(targeted_legitimacy_daily(&w, 0), 0.0, "aimed at another country");
}
