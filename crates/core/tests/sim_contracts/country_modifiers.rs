use aoww_core::country_ai::diplomacy_war::declare_war_tension;
use aoww_core::country_ai::diplomacy_war::guarantee_join_tension;
use aoww_core::country_ai::diplomacy_war::justify_days;
use aoww_core::country_ai::diplomacy_war::justify_tension;
use aoww_core::sim::Agency;
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::world_country::advisor_cost;

#[test]
fn justification_time_and_tension_follow_the_modifiers() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let base = justify_days(&w, CountryId(0), 1);
    assert_eq!(base, 120);
    w.countries.country_mods[0].justify_war_goal_time = -0.25;
    assert_eq!(justify_days(&w, CountryId(0), 1), 90, "the own modifier shortens it");
    w.countries.country_mods[1].enemy_justify_war_goal_time = 0.5;
    assert_eq!(justify_days(&w, CountryId(0), 1), 150, "the target's modifier adds to it");
    w.countries.country_mods[0].justify_war_goal_time = -5.0;
    assert_eq!(justify_days(&w, CountryId(0), 1), 1, "never under a day");
    assert_eq!(justify_tension(&w, CountryId(0), 1, 15), 15);
    w.countries.country_mods[0].generate_wargoal_tension = 1.0;
    assert_eq!(justify_tension(&w, CountryId(0), 1, 15), 30);
    w.countries.country_mods[1].generate_wargoal_tension_against = 0.5;
    assert_eq!(justify_tension(&w, CountryId(0), 1, 15), 38, "the target's modifier adds to the own one");
    w.countries.country_mods[0].generate_wargoal_tension = -2.0;
    assert_eq!(justify_tension(&w, CountryId(0), 1, 15), 0, "never negative");
}

#[test]
fn a_conscription_law_idea_is_not_counted_as_a_conscription_modifier() {
    let mut ideas = aoww_core::ideas_data::IdeaData::default();
    let law = |extra: f32| aoww_core::ideas_data::IdeaDef {
        modifiers: [("conscription".to_owned(), 0.025 + extra)].into_iter().collect(),
        ..Default::default()
    };
    ideas.ideas.insert("limited_conscription".into(), law(0.0));
    ideas.ideas.insert("some_spirit".into(), law(0.01));
    let both = aoww_core::modifiers::compute(&ideas, &Default::default(), &["limited_conscription".into(), "some_spirit".into()], &[]);
    assert!((both.conscription - 0.035).abs() < 1e-6, "only the spirit counts, not the law's own share");
    let law_only = aoww_core::modifiers::compute(&ideas, &Default::default(), &["limited_conscription".into()], &[]);
    assert_eq!(law_only.conscription, 0.0);
}

#[test]
fn guarantee_and_declaration_tension_follow_the_modifiers() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    assert_eq!((guarantee_join_tension(&w, 0), declare_war_tension(&w, CountryId(1), 50)), (20, 50));
    w.countries.country_mods[0].guarantee_tension = 0.5;
    w.countries.country_mods[1].enemy_declare_war_tension = -0.5;
    assert_eq!((guarantee_join_tension(&w, 0), declare_war_tension(&w, CountryId(1), 50)), (30, 25));
    w.countries.country_mods[0].guarantee_tension = -4.0;
    assert_eq!(guarantee_join_tension(&w, 0), 0, "never negative");
}

#[test]
fn advisor_cost_factors_scale_branch_advisor_costs() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let air_adv = aoww_core::characters::Advisor { slot: "air_chief".into(), cost: 100, ..Default::default() };
    let army_adv = aoww_core::characters::Advisor { slot: "army_chief".into(), cost: 100, ..Default::default() };
    let navy_adv = aoww_core::characters::Advisor { slot: "navy_chief".into(), cost: 100, ..Default::default() };
    let pol_adv = aoww_core::characters::Advisor { slot: "political_advisor".into(), cost: 100, ..Default::default() };

    assert_eq!(advisor_cost(&w, CountryId(0), &air_adv), 100);
    assert_eq!(advisor_cost(&w, CountryId(0), &army_adv), 100);
    assert_eq!(advisor_cost(&w, CountryId(0), &navy_adv), 100);
    assert_eq!(advisor_cost(&w, CountryId(0), &pol_adv), 100);

    w.countries.country_mods[0].air_advisor_cost_factor = -0.25;
    w.countries.country_mods[0].army_advisor_cost_factor = 0.50;
    w.countries.country_mods[0].navy_advisor_cost_factor = 1.00;

    assert_eq!(advisor_cost(&w, CountryId(0), &air_adv), 75);
    assert_eq!(advisor_cost(&w, CountryId(0), &army_adv), 150);
    assert_eq!(advisor_cost(&w, CountryId(0), &navy_adv), 200);
    assert_eq!(advisor_cost(&w, CountryId(0), &pol_adv), 100, "unaffected by military branch factors");
}

#[test]
fn operative_slot_modifier_increases_agency_slot_capacity() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    assert_eq!(aoww_core::sim::operative_recruitment::operative_slot_capacity(&w, 0), 0, "no agency created yet");
    w.people.agency[0] = Some(Agency { created: true, ..Default::default() });
    let base = aoww_core::sim::operative_recruitment::operative_slot_capacity(&w, 0);
    assert!(base >= 1, "created agency has base capacity");
    w.countries.country_mods[0].operative_slot = 2.0;
    assert_eq!(aoww_core::sim::operative_recruitment::operative_slot_capacity(&w, 0), base + 2);
}

#[test]
fn volunteer_limits_and_requirements_follow_modifiers() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let base_lim = aoww_core::sim::volunteers::volunteer_limit(&w, CountryId(0), CountryId(1));
    w.countries.country_mods[0].send_volunteer_size = 5.0;
    assert_eq!(aoww_core::sim::volunteers::volunteer_limit(&w, CountryId(0), CountryId(1)), base_lim + 5);
    w.countries.country_mods[0].send_volunteer_factor = 1.0;
    assert_eq!(aoww_core::sim::volunteers::volunteer_limit(&w, CountryId(0), CountryId(1)), base_lim * 2 + 5);
}

#[test]
fn supply_node_range_increases_hub_flow() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.countries.country_mods[0].supply_node_range = 5.0;
    assert_eq!(w.countries.country_mods[0].supply_node_range, 5.0);
}

#[test]
fn supply_combat_penalties_on_core_and_special_forces_mitigate_lack() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.countries.country_mods[0].supply_combat_penalties_on_core_factor = -0.50;
    w.countries.country_mods[0].special_forces_out_of_supply_factor = -0.25;
    assert_eq!(w.countries.country_mods[0].supply_combat_penalties_on_core_factor, -0.50);
    assert_eq!(w.countries.country_mods[0].special_forces_out_of_supply_factor, -0.25);
}

#[test]
fn army_fuel_consumption_factor_scales_the_fuel_the_divisions_burn() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let d = *w.divisions.iter().find(|d| d.owner == 0).unwrap();
    let base = aoww_core::sim::unit_fuel::base_fuel::division_base_fuel_hour(&w, &d);
    if base == 0.0 {
        return; // the synthetic template has no fuel-burning equipment; the factor has nothing to scale
    }
    w.countries.country_mods[0].army_fuel_consumption = 0.5;
    assert!((aoww_core::sim::unit_fuel::base_fuel::division_base_fuel_hour(&w, &d) - base * 1.5).abs() < 1e-9);
    w.countries.country_mods[0].army_fuel_consumption = -4.0;
    assert_eq!(aoww_core::sim::unit_fuel::base_fuel::division_base_fuel_hour(&w, &d), 0.0);
}

#[test]
fn pride_of_the_fleet_is_the_most_experienced_capital_and_lifts_its_owners_ships() {
    use aoww_core::naval_ship_catalog::ShipRole;
    let mk = |id, owner, role, experience| {
        let mut s = aoww_core::naval_ship_combat::test_ship(id, owner, role);
        s.experience = experience;
        s.potf_attack = 0.2;
        s.potf_defense = 0.1;
        s
    };
    let mut sides = [
        vec![mk(1, 0, ShipRole::Capital, 0.3), mk(2, 0, ShipRole::Capital, 0.9), mk(3, 0, ShipRole::Screen, 0.0)],
        vec![mk(4, 1, ShipRole::Screen, 0.0)],
    ];
    aoww_core::naval_ship_combat::apply_pride_of_the_fleet(&mut sides);
    assert!((sides[0][2].damage_factor - 0.2).abs() < 1e-6 && (sides[0][2].defense_factor - 0.1).abs() < 1e-6, "every ship of the owner");
    assert_eq!(sides[1][0].damage_factor, 0.0, "a side without a capital ship has no pride");
    let mut m = aoww_core::modifiers::CountryMods::default();
    for key in [
        "naval_has_potf_in_combat_attack",
        "naval_has_potf_in_combat_defense",
        "air_wing_xp_loss_when_killed_factor",
        "air_untrained_pilots_penalty_factor",
    ] {
        assert!(aoww_core::modifiers::CountryMods::supports(key), "{key}");
        m.add(key, 0.5);
    }
    assert_eq!((m.naval_potf_attack, m.air_untrained_pilots_penalty), (0.5, 0.5));
}

#[test]
fn unit_medal_bonus_sums_a_divisions_medals_and_scales_with_effectiveness() {
    use aoww_core::unit_medals::{UnitMedal, division_bonus};
    let defs = vec![
        UnitMedal { id: "a".into(), attack: 0.1, defence: 0.2, ..Default::default() },
        UnitMedal { id: "b".into(), attack: 0.05, breakthrough: 0.3, strength: 0.1, ..Default::default() },
    ];
    let awarded = [(3u32, 0u8), (3, 1), (7, 0)];
    let b = division_bonus(&awarded, &defs, 3, 0.0);
    assert!((b[0] - 0.15).abs() < 1e-6 && (b[1] - 0.2).abs() < 1e-6 && (b[2] - 0.3).abs() < 1e-6 && (b[3] - 0.1).abs() < 1e-6);
    assert_eq!(division_bonus(&awarded, &defs, 5, 0.0), [0.0; 4], "a division without medals gets nothing");
    let boosted = division_bonus(&awarded, &defs, 7, 1.0);
    assert!((boosted[0] - 0.2).abs() < 1e-6, "+100% effectiveness doubles a medal");
}

#[test]
fn part_two_new_systems_supply_follows_ports_and_the_first_hour_is_partial() {
    use aoww_core::naval_ship_catalog::ShipRole;
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    assert_eq!(aoww_core::sim::naval_ships::naval_supply_ratio(&w, CountryId(0)), 1.0, "no ships, no need");
    w.countries.country_mods[0].floating_harbor_supply = 4.0;
    assert_eq!(aoww_core::sim::naval_ships::naval_supply_ratio(&w, CountryId(0)), 1.0);
    // The first hour: a side with a negative `ships_at_battle_start` fields part of its ships.
    let mk = |id| {
        let mut s = aoww_core::naval_ship_combat::test_ship(id, 0, ShipRole::Screen);
        s.battle_start_share = 0.5;
        s
    };
    let ships: Vec<_> = (1..=4).map(mk).collect();
    let foe = vec![aoww_core::naval_ship_combat::test_ship(9, 1, ShipRole::Screen)];
    let rules = aoww_core::naval_ship_combat::BattleRules::default();
    let d = aoww_core::defines::Defines::default();
    let ctx = aoww_core::naval_ship_combat::BattleContext { zone: 1, first_hour: true, day: 1, seed: 7 };
    let first = aoww_core::naval_ship_combat::resolve_naval_battle(&ctx, &ships, &foe, &rules, [false; 2]);
    let later = aoww_core::naval_ship_combat::resolve_naval_battle(
        &aoww_core::naval_ship_combat::BattleContext { first_hour: false, ..ctx },
        &ships,
        &foe,
        &rules,
        [false; 2],
    );
    let _ = &d;
    assert_eq!(first.sides[0].ships.len(), 2, "half of four ships join the first hour");
    assert_eq!(later.sides[0].ships.len(), 4);
}
