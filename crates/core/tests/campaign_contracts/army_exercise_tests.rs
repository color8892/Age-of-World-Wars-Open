//! Field exercise XP follows the division's actual stored fuel and survives save/load.
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::FULL;
use aoww_core::sim::NO_HOP;
use aoww_core::sim::NONE;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::template_of;
use aoww_core::testkit::scenarios::current_domestic_supply_plan;
use std::sync::Arc;

fn fixture(kind: DivisionKind, fuel_mult: f32) -> (World, u16) {
    let mut data = aoww_core::testkit::grid_data(12, 6, &["GER", "POL"], 2, 2);
    data.defines.out_of_fuel_training_xp_mult = fuel_mult;
    let owner = data.tag("GER").unwrap();
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 6, 0)), &data, WarMode::None, 1.0);
    let mut d = *w.divisions.iter().find(|d| d.owner == owner).unwrap();
    d.kind = kind;
    d.loc = w.capital[owner as usize].raw();
    d.strength = FULL;
    d.exp = 0;
    d.front = aoww_types::CountryId(NONE);
    d.order = NO_HOP;
    d.next = NO_HOP;
    w.divisions = vec![d];
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_core::sim::ArmyCommand::CreateArmy { owner: CountryId(owner), name: "Exercise regression".into() })],
    );
    let army_id = w.army_command.armies.last().unwrap().id;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Army(aoww_core::sim::ArmyCommand::AddToArmy { owner: CountryId(owner), army_id, divisions: vec![d.id] }),
            Command::Army(aoww_core::sim::ArmyCommand::SetArmyExercise { owner: CountryId(owner), army_id, exercising: true }),
        ],
    );
    w.experience.army_experience[owner as usize] = 0;
    w.experience.army_training_xp_carry[owner as usize] = 0;
    w.countries.country_mods[owner as usize].army_experience_factor = 0.0;
    w.pools.fuel[owner as usize] = 0;
    (w, owner)
}

// Advance only the actual fuel scheduler so these XP witnesses can set a full
// or empty physical buffer without accidentally awarding training XP first.
fn fuel_hour(w: &mut World) {
    let hour = w.logistics.unit_fuel_last_hour.map_or(0, |h| h + 1);
    w.day = (hour / 24) as u32;
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(w, hour);
}
fn fill_fuel(w: &mut World, owner: u16) {
    w.pools.fuel[owner as usize] = 100000;
    aoww_core::testkit::scenarios::supply(w);
    let d = w.divisions[0];
    let p = d.loc as usize;
    assert!(aoww_core::sim::airport_fuel::airport_fuel_reach(w)[p], "exercise fixture needs a capital-to-division route");
    let plan = current_domestic_supply_plan(w);
    let roots: Vec<_> = plan.roots.iter().filter(|r| r.owner == owner).collect();
    let nodes: Vec<_> = plan
        .nodes
        .iter()
        .filter(|n| n.owner == owner)
        .filter_map(|n| n.reach.iter().find(|r| r.0 == d.loc).map(|r| (n.province, n.capacity, r.1)))
        .collect();
    assert_eq!(
        w.logistics.supply_ratio[p],
        1000,
        "exercise fixture needs sufficient actual supply: p={p}, owner={owner}, controller={}, alive={}, local={}, supply={}, demand={}, capital={}, capital_capacity={}, roots={roots:?}, matching_nodes(province,capacity,reach)={nodes:?}, allocated={}",
        w.controller[p],
        w.alive[owner as usize],
        w.buildings.local_supply[p],
        w.supply[p],
        w.logistics.supply_demand[p],
        w.capital[owner as usize],
        aoww_sim_economy::supply::domestic_plan::capital_supply_capacity100(w, CountryId(owner)),
        plan.allocation.delivered[p]
    );
    // Training consumes fuel while delivery fills the store. Wait for the
    // native threshold instead of assuming all templates fill in 48 hours.
    for _ in 0..96 {
        if aoww_core::sim::unit_fuel::ratios::division_fuel_ratio(w, d.id) == 1000 {
            break;
        }
        fuel_hour(w);
    }
    assert_eq!(
        aoww_core::sim::unit_fuel::ratios::division_fuel_ratio(w, d.id),
        1000,
        "exercise fixture failed to fill: {:?}",
        w.logistics.unit_fuel_buffers
    );
}
fn drain_fuel(w: &mut World, owner: u16) {
    w.pools.fuel[owner as usize] = 0;
    w.air.fuel_carry[owner as usize] = 0;
    for _ in 0..100 {
        fuel_hour(w);
    }
    assert_eq!(aoww_core::sim::unit_fuel::ratios::division_fuel_ratio(w, w.divisions[0].id), 0);
}

#[test]
fn army_exercise_fuel_stops_both_xp_pools_and_resumes_without_a_new_order() {
    for kind in [DivisionKind::Armor, DivisionKind::Motorized] {
        let (mut w, owner) = fixture(kind, 0.0);
        let c = owner as usize;
        for _ in 0..30 {
            aoww_core::testkit::scenarios::tick_army_exercise(&mut w);
        }
        assert_eq!((w.divisions[0].exp, w.experience.army_experience[c]), (0, 0));
        assert_eq!(w.experience.army_training_xp_carry[c], 0);
        assert_eq!(w.divisions[0].org, 200, "exercise still limits organisation");
        fill_fuel(&mut w, owner);
        for _ in 0..30 {
            aoww_core::testkit::scenarios::tick_army_exercise(&mut w);
        }
        assert_eq!((w.divisions[0].exp, w.experience.army_experience[c]), (450, 240));
        drain_fuel(&mut w, owner);
        for _ in 0..30 {
            aoww_core::testkit::scenarios::tick_army_exercise(&mut w);
        }
        assert_eq!((w.divisions[0].exp, w.experience.army_experience[c]), (450, 240));
    }
}

#[test]
fn army_exercise_non_motorised_units_train_without_fuel() {
    for kind in [DivisionKind::Infantry, DivisionKind::Cavalry] {
        let (mut w, owner) = fixture(kind, 0.0);
        for _ in 0..30 {
            aoww_core::testkit::scenarios::tick_army_exercise(&mut w);
        }
        assert_eq!(w.divisions[0].exp, 450);
        assert_eq!(w.experience.army_experience[owner as usize], 240);
    }
}

#[test]
fn army_exercise_partial_fuel_multiplier_applies_before_unit_xp_rounding() {
    let (mut w, owner) = fixture(DivisionKind::Armor, 0.4);
    for _ in 0..100 {
        aoww_core::testkit::scenarios::tick_army_exercise(&mut w);
    }
    // 0.0015 * 0.4 * 10000 = 6 unit points/day. National XP, the wiki's formula for the lone
    // division: its battalions and companies / 10 × 0.093 × 0.4 fuel / 1 division, under 0.08.
    assert_eq!(w.divisions[0].exp, 600);
    let units: u32 = template_of(&w.training_state.templates, &w.divisions[0]).unwrap().sub_units().iter().map(|&(_, n)| n).sum();
    let daily = (units as f64 / 10.0 * 0.0015 * 62.0 * 0.4).min(0.08);
    assert_eq!(w.experience.army_experience[owner as usize], (daily * 100.0 * 100.0).round() as i32);
}

#[test]
fn army_exercise_fuel_does_not_bypass_readiness_or_the_training_cap() {
    let (mut w, owner) = fixture(DivisionKind::Armor, 0.0);
    fill_fuel(&mut w, owner);
    for blocked in 0..4 {
        let original = w.divisions[0];
        let controller = w.controller[original.loc as usize];
        match blocked {
            0 => w.divisions[0].strength = 99,
            1 => w.divisions[0].order = 42,
            2 => w.divisions[0].front = aoww_types::CountryId(1),
            _ => w.controller[original.loc as usize] = aoww_types::CountryId(NONE),
        }
        aoww_core::testkit::scenarios::tick_army_exercise(&mut w);
        assert_eq!(w.divisions[0].exp, 0);
        assert_eq!(w.experience.army_experience[owner as usize], 0);
        w.divisions[0] = original;
        w.controller[original.loc as usize] = controller;
    }
    w.divisions[0].exp = 7495;
    aoww_core::testkit::scenarios::tick_army_exercise(&mut w);
    assert_eq!(w.divisions[0].exp, 7499);
    aoww_core::testkit::scenarios::tick_army_exercise(&mut w);
    assert_eq!(w.divisions[0].exp, 7499);
}

#[test]
fn army_exercise_fuel_state_and_recovery_survive_save_load() {
    let (mut w, owner) = fixture(DivisionKind::Motorized, 0.0);
    fill_fuel(&mut w, owner);
    for _ in 0..7 {
        aoww_core::testkit::scenarios::tick_army_exercise(&mut w);
    }
    w.pools.fuel[owner as usize] = 0;
    let path = aoww_core::testkit::TempSave::new("save");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = fixture(DivisionKind::Motorized, 0.0);
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    aoww_core::testkit::scenarios::tick_army_exercise(&mut w);
    aoww_core::testkit::scenarios::tick_army_exercise(&mut loaded);
    assert_eq!(loaded.divisions[0].exp, 120, "saved local fuel still runs when the national tank is empty");
    drain_fuel(&mut w, owner);
    drain_fuel(&mut loaded, owner);
    for _ in 0..20 {
        aoww_core::testkit::scenarios::tick_army_exercise(&mut w);
        aoww_core::testkit::scenarios::tick_army_exercise(&mut loaded);
    }
    assert_eq!(loaded.divisions[0].exp, 120);
    fill_fuel(&mut w, owner);
    fill_fuel(&mut loaded, owner);
    for _ in 0..7 {
        aoww_core::testkit::scenarios::tick_army_exercise(&mut w);
        aoww_core::testkit::scenarios::tick_army_exercise(&mut loaded);
    }
    assert_eq!(loaded.divisions[0].exp, 225);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    assert_eq!(loaded.experience.army_experience, w.experience.army_experience);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn army_exercise_fuel_uses_the_installed_vanilla_rule() {
    let Some(dir) = aoww_core::testkit::game_dir() else {
        return;
    };
    let sections = aoww_core::defines::read_sections(&dir.join("common/defines"));
    assert_eq!(sections["NMILITARY"]["OUT_OF_FUEL_TRAINING_XP_GAIN_MULT"], "0.0");
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let owner = data.tag("GER").unwrap();
    let mut d = *w.divisions.iter().find(|d| d.owner == owner && d.kind == DivisionKind::Armor).unwrap();
    d.loc = w.capital[owner as usize].raw();
    d.strength = FULL;
    d.front = aoww_types::CountryId(NONE);
    d.order = NO_HOP;
    d.next = NO_HOP;
    d.exp = 0;
    w.divisions = vec![d];
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_core::sim::ArmyCommand::CreateArmy { owner: CountryId(owner), name: "Real-data exercise".into() })],
    );
    let army_id = w.army_command.armies.last().unwrap().id;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Army(aoww_core::sim::ArmyCommand::AddToArmy { owner: CountryId(owner), army_id, divisions: vec![d.id] }),
            Command::Army(aoww_core::sim::ArmyCommand::SetArmyExercise { owner: CountryId(owner), army_id, exercising: true }),
        ],
    );
    w.pools.fuel[owner as usize] = 0;
    for _ in 0..30 {
        aoww_core::testkit::scenarios::tick_army_exercise(&mut w);
    }
    assert_eq!(w.divisions[0].exp, 0);
    fill_fuel(&mut w, owner);
    aoww_core::testkit::scenarios::tick_army_exercise(&mut w);
    assert_eq!(w.divisions[0].exp, 15);
}
