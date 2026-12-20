//! Training attrition of equipment during field exercise (B3c).
//! Expected values come from the wiki formula, hours * 0.005 * attrition * pieces * (1 - reliability),
//! computed by hand in each test, not by the code under test.

use aoww_core::sim::equipment_readiness::lose_division_equipment;
use aoww_core::sim::{Command, CountryId, DivisionKind, DivisionTemplate, FULL, NO_HOP, NONE, WarMode, World};
#[cfg(test)]
use aoww_core::testkit::scenarios::plan_exercise_attrition;
use aoww_logistics::lots::EquipmentLots;
use aoww_sim_economy::equipment_slot;
use aoww_sim_land::armor_allocation::armor_models;
use aoww_sim_land::exercise_attrition::apply_exercise_attrition;
use aoww_world::helpers::template_of;
use std::collections::BTreeMap;
use std::sync::Arc;

/// 24 h * 0.005 * 0.05: the daily loss per piece of 0% reliability equipment.
const DAILY: f64 = 24.0 * 0.005 * 0.05;

struct Fixture {
    w: World,
    c: u16,
    id: u32,
    model: u32,
}

/// A German armour division (named light tanks, anonymous everything else) alone in an
/// exercising army on its own soil, with no stock, no manpower and no production to disturb the books.
fn fixture() -> Option<Fixture> {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None)?;
    let c = data.tag("GER").unwrap();
    let script = aoww_core::pdx::parse(
        r#"create_equipment_variant = { name = "Exercise tank" type = light_tank_chassis_1 allow_without_tech = yes
            modules = { main_armament_slot = tank_small_cannon } }"#,
    )
    .0;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &aoww_core::pdx::Script::from_block(&script, &Default::default()), c);
    let model = w.equipment.equipment_designs[c as usize].last().unwrap().id;
    let __cap = w.capital[c as usize].raw();
    let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(c), __cap, DivisionKind::Armor, 2);
    let id = d.id;
    w.divisions = vec![d];
    w.equipment.named_inventory.divisions.clear();
    let n = aoww_core::sim::equipment_readiness::division_equipment_required(&w, &d)[3];
    let mut lots = EquipmentLots::default();
    lots.0.insert(model, n);
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut w, id, FULL, lots);
    w.equipment.stockpiles[c as usize] = [0; aoww_core::sim::KINDS];
    w.equipment.captured[c as usize] = [0; aoww_core::sim::KINDS];
    w.equipment.named_inventory.stock[c as usize].0.clear();
    w.equipment.named_inventory.captured[c as usize].0.clear();
    w.pools.manpower[c as usize] = 0;
    w.training_state.recruit_manual.fill(true);
    w.divisions[0].supply_lack = 0;
    w.pools.fuel[c as usize] = 1_000_000;
    exercise(&mut w, c, &[id], true);
    Some(Fixture { w, c, id, model })
}

fn exercise(w: &mut World, owner: u16, divisions: &[u32], on: bool) {
    if w.army_command.armies.iter().all(|a| a.owner != owner) {
        let _ = aoww_core::sim::world_commands::apply_commands(
            w,
            &[Command::Army(aoww_core::sim::ArmyCommand::CreateArmy { owner: CountryId(owner), name: "Exercise".into() })],
        );
    }
    let army_id = w.army_command.armies.iter().rev().find(|a| a.owner == owner).unwrap().id;
    let _ = aoww_core::sim::world_commands::apply_commands(
        w,
        &[
            Command::Army(aoww_core::sim::ArmyCommand::AddToArmy { owner: CountryId(owner), army_id, divisions: divisions.to_vec() }),
            Command::Army(aoww_core::sim::ArmyCommand::SetArmyExercise { owner: CountryId(owner), army_id, exercising: on }),
        ],
    );
}

fn set_define(w: &mut World, change: impl FnOnce(&mut aoww_core::defines::Defines)) {
    let st = Arc::get_mut(&mut w.st).expect("the test world owns its static data");
    change(Arc::make_mut(&mut st.defines));
}

fn reliability_of_model(w: &World, model: u32) -> f64 {
    aoww_core::sim::equipment_inventory::equipment_design_any(w, model).unwrap().plan.stats["reliability"]
}

/// Mean pieces planned lost per day for (category, model) over `days` days of the same holdings.
fn mean_plan(w: &mut World, ids: &[u32], kind: usize, model: Option<u32>, days: u32) -> f64 {
    let mut sum = 0i64;
    for day in 0..days {
        w.day = day;
        sum += plan_exercise_attrition(w, ids).iter().filter(|l| l.1 == kind && l.2 == model).map(|l| l.3).sum::<i64>();
    }
    sum as f64 / days as f64
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn exercise_attrition_reads_the_games_reliability_through_inheritance() {
    let Some((w, _)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let e = &w.st.equipment;
    // The archetype sets 0.9, the 1936 variant inherits it; the improved rifle sets its own 0.8.
    assert_eq!(e.reliability_of("infantry_equipment"), 0.9);
    assert_eq!(e.reliability_of("infantry_equipment_1"), 0.9);
    assert_eq!(e.reliability_of("infantry_equipment_3"), 0.8);
    assert_eq!(e.reliability_of("support_equipment_1"), 0.8);
    assert_eq!(e.reliability_of("artillery_equipment_2"), 0.8);
    assert_eq!(e.reliability_of("no_such_equipment"), 0.0);
    assert_eq!(w.st.defines.training_attrition, 0.05);
    assert_eq!(w.st.defines.attrition_equipment_loss_chance, 0.005);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn exercise_attrition_named_tanks_follow_the_formula_and_the_rounding_is_unbiased() {
    let Some(mut f) = fixture() else { return };
    let n = f.w.equipment.named_inventory.divisions[&f.id].lots.count(f.model);
    assert!(n > 0);
    let r = reliability_of_model(&f.w, f.model);
    assert!((0.0..1.0).contains(&r), "{r}");
    // Hand value: 24 h * 0.005 * 0.05 * n * (1 - r) pieces a day.
    let want = DAILY * n as f64 * (1.0 - r);
    let got = mean_plan(&mut f.w, &[f.id], 3, Some(f.model), 6000);
    assert!((got - want).abs() < 0.03, "got {got}, expected {want}");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn exercise_attrition_a_more_reliable_model_loses_fewer_pieces() {
    let Some(mut f) = fixture() else { return };
    // A second light tank with an engine upgrade is less reliable (the game's upgrades cost reliability).
    f.w.research.researched[f.c as usize].fill(true);
    f.w.experience.army_experience[f.c as usize] = 50_000;
    let modules = BTreeMap::from([("main_armament_slot".to_string(), "tank_small_cannon".to_string())]);
    let upgrades = BTreeMap::from([("tank_nsb_engine_upgrade".to_string(), 10u32)]);
    let (other, _) = aoww_core::sim::equipment_designs::create_player_design_with_upgrades(
        &mut f.w,
        CountryId(f.c),
        "light_tank_chassis_1",
        "Exercise tank 2",
        None,
        &modules,
        &upgrades,
    )
    .unwrap();
    let (r1, r2) = (reliability_of_model(&f.w, f.model), reliability_of_model(&f.w, other));
    assert!(r2 < r1, "the upgraded tank is less reliable: {r1} {r2}");
    let n = aoww_core::sim::equipment_readiness::division_equipment_required(&f.w, &f.w.divisions[0])[3];
    let mut lots = EquipmentLots::default();
    lots.0.insert(f.model, n / 2);
    lots.0.insert(other, n - n / 2);
    f.w.equipment.named_inventory.divisions.clear();
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut f.w, f.id, FULL, lots);
    let (a, b) = (mean_plan(&mut f.w, &[f.id], 3, Some(f.model), 4000), mean_plan(&mut f.w, &[f.id], 3, Some(other), 4000));
    let (want_a, want_b) = (DAILY * (n / 2) as f64 * (1.0 - r1), DAILY * (n - n / 2) as f64 * (1.0 - r2));
    assert!((a - want_a).abs() < 0.03 && (b - want_b).abs() < 0.03, "{a} {b} vs {want_a} {want_b}");
    assert!(b / (n - n / 2) as f64 > a / (n / 2) as f64, "per piece the less reliable model loses more");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn exercise_attrition_anonymous_pieces_use_the_representative_models_reliability() {
    let Some(mut f) = fixture() else { return };
    let held = aoww_core::sim::equipment_readiness::division_equipment_held(&f.w, &f.w.divisions[0]);
    assert!(held[0] >= 0);
    // The armour division's rifles (if it has any) and every other anonymous category lose at their own rate.
    let wants: Vec<(usize, f64)> = {
        let enabled: std::collections::HashSet<&str> =
            f.w.st
                .tech
                .techs
                .iter()
                .zip(&f.w.research.researched[f.c as usize])
                .filter(|&(_, &done)| done)
                .flat_map(|(t, _)| t.enables.iter().map(String::as_str))
                .collect();
        let t = template_of(&f.w.training_state.templates, &f.w.divisions[0]).unwrap();
        let mut wants = Vec::new();
        for k in [0usize, 1, 2, 4] {
            if held[k] == 0 {
                continue;
            }
            // Weighted by the battalions' needs of each archetype of the category.
            let (mut sum, mut weight) = (0.0, 0.0);
            for (name, n) in t.sub_units() {
                let Some(u) = f.w.st.unit_data.get(name).filter(|_| n > 0) else { continue };
                for (eq, &amount) in &u.need {
                    if equipment_slot(eq) == Some(k) {
                        sum += (n as f64 * amount as f64) * f.w.st.equipment.best_enabled_reliability(eq, &enabled).clamp(0.0, 1.0) as f64;
                        weight += n as f64 * amount as f64;
                    }
                }
            }
            wants.push((k, DAILY * held[k] as f64 * (1.0 - sum / weight)));
        }
        wants
    };
    for (k, want) in wants {
        let got = mean_plan(&mut f.w, &[f.id], k, None, 6000);
        assert!((got - want).abs() < 0.03 + want * 0.02, "category {k}: got {got}, expected {want}");
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn exercise_attrition_only_exercising_eligible_divisions_with_equipment_lose_anything() {
    let Some(mut f) = fixture() else { return };
    let lots = f.w.equipment.named_inventory.divisions[&f.id].lots.clone();
    let sweep = |w: &mut World| {
        for day in 0..400 {
            w.day = day;
            aoww_core::testkit::scenarios::tick_army_exercise(w);
        }
    };
    // Not exercising.
    exercise(&mut f.w, f.c, &[f.id], false);
    sweep(&mut f.w);
    assert!(f.w.equipment.equipment_deficits.is_empty());
    exercise(&mut f.w, f.c, &[f.id], true);
    // Below the minimum strength, away from home, at the front or moving: no exercise, no loss.
    let saved = f.w.divisions[0];
    f.w.divisions[0].strength = 1;
    sweep(&mut f.w);
    assert!(f.w.equipment.equipment_deficits.is_empty(), "too weak to exercise");
    f.w.divisions[0] = saved;
    f.w.divisions[0].order = 5;
    sweep(&mut f.w);
    assert!(f.w.equipment.equipment_deficits.is_empty(), "moving");
    f.w.divisions[0].order = NO_HOP;
    f.w.divisions[0].front = aoww_types::CountryId(3);
    sweep(&mut f.w);
    assert!(f.w.equipment.equipment_deficits.is_empty(), "at a front");
    f.w.divisions[0].front = aoww_types::CountryId(NONE);
    let foreign = (0..f.w.controller.len()).find(|&p| f.w.st.is_land(p) && f.w.controller[p] != f.c && f.w.controller[p] != NONE).unwrap();
    f.w.divisions[0].loc = foreign as u32;
    sweep(&mut f.w);
    assert!(f.w.equipment.equipment_deficits.is_empty(), "outside own territory");
    f.w.divisions[0].loc = saved.loc;
    // Zero attrition or zero loss chance switches it off, whatever the army does.
    set_define(&mut f.w, |d| d.training_attrition = 0.0);
    sweep(&mut f.w);
    assert!(f.w.equipment.equipment_deficits.is_empty());
    set_define(&mut f.w, |d| d.training_attrition = 0.05);
    set_define(&mut f.w, |d| d.attrition_equipment_loss_chance = 0.0);
    sweep(&mut f.w);
    assert!(f.w.equipment.equipment_deficits.is_empty());
    assert_eq!(f.w.equipment.named_inventory.divisions[&f.id].lots, lots, "the named holdings are untouched too");
    // A division holding nothing has nothing to lose.
    set_define(&mut f.w, |d| d.attrition_equipment_loss_chance = 0.005);
    let empty_lots = EquipmentLots::default();
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut f.w, f.id, FULL, empty_lots);
    for k in 0..aoww_core::sim::KINDS {
        let held = aoww_core::sim::equipment_readiness::division_equipment_held(&f.w, &f.w.divisions[0])[k];
        let _ = lose_division_equipment(&mut f.w, f.id, k, held, None);
    }
    assert!(aoww_core::sim::equipment_readiness::division_equipment_held(&f.w, &f.w.divisions[0]).iter().all(|&n| n == 0));
    assert!(plan_exercise_attrition(&f.w, &[f.id]).is_empty());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn exercise_attrition_charges_only_the_equipment_shortage() {
    let Some(mut f) = fixture() else { return };
    // A loss chance so high the whole holding is lost in one day: capped at what is held.
    set_define(&mut f.w, |d| d.attrition_equipment_loss_chance = 1_000.0);
    let before = f.w.divisions[0];
    let required = aoww_core::sim::equipment_readiness::division_equipment_required(&f.w, &before);
    let need_before = aoww_sim_economy::trade::equipment_need(&f.w, CountryId(f.c));
    let (stock, captured, men, named) = (
        f.w.equipment.stockpiles.clone(),
        f.w.equipment.captured.clone(),
        f.w.pools.manpower.clone(),
        f.w.equipment.named_inventory.stock.clone(),
    );
    f.w.day = 7;
    aoww_core::testkit::scenarios::tick_army_exercise(&mut f.w);
    let after = f.w.divisions[0];
    assert_eq!((after.strength, after.owner), (before.strength, before.owner), "no personnel casualties");
    assert!(after.exp >= before.exp, "experience is never charged");
    assert_eq!(
        (f.w.equipment.stockpiles.clone(), f.w.equipment.captured.clone(), f.w.pools.manpower.clone()),
        (stock, captured, men),
        "no national pool is touched"
    );
    assert_eq!(f.w.equipment.named_inventory.stock, named);
    let held = aoww_core::sim::equipment_readiness::division_equipment_held(&f.w, &after);
    let missing = aoww_core::sim::equipment_readiness::division_equipment_missing(&f.w, &after);
    for k in 0..aoww_core::sim::KINDS {
        assert!(held[k] >= 0 && missing[k] >= 0 && held[k] + missing[k] == required[k], "category {k}: {held:?} {missing:?} {required:?}");
    }
    assert!(missing.iter().sum::<i64>() > 0 && held[3] == 0, "every tank is gone: {held:?}");
    assert_eq!(f.w.equipment.named_inventory.divisions.get(&f.id).map_or(0, |a| a.lots.count(f.model)), 0);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&f.w));
    // Production now wants them back, and a supplied division gets them back at the daily rate without men.
    let demand = aoww_sim_economy::trade::equipment_need(&f.w, CountryId(f.c));
    assert!(demand[3] >= required[3], "{demand:?}");
    f.w.equipment.stockpiles[f.c as usize] = [100_000; aoww_core::sim::KINDS];
    // Anonymous tank stock cannot fill a named armour gap: stock the lost real model too.
    *f.w.equipment.named_inventory.stock[f.c as usize].0.entry(f.model).or_default() += required[3];
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&f.w));
    set_define(&mut f.w, |d| d.attrition_equipment_loss_chance = 0.0);
    for _ in 0..200 {
        aoww_core::sim::equipment_readiness::reinforce_equipment_deficits(&mut f.w);
    }
    assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_held(&f.w, &f.w.divisions[0])[3], required[3]);
    assert!(f.w.equipment.equipment_deficits.is_empty());
    assert_eq!(f.w.pools.manpower[f.c as usize], 0);
    assert_eq!(
        aoww_sim_economy::trade::equipment_need(&f.w, CountryId(f.c)),
        need_before,
        "demand falls back once the pieces are replaced"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn exercise_attrition_is_the_same_as_calling_the_single_loss_interface_piece_by_piece() {
    let Some(mut a) = fixture() else { return };
    let Some(mut b) = fixture() else { return };
    // Lots of damage so several categories and the named model are hit.
    for f in [&mut a, &mut b] {
        set_define(&mut f.w, |d| d.attrition_equipment_loss_chance = 30.0);
        f.w.day = 11;
    }
    let plan = plan_exercise_attrition(&a.w, &[a.id]);
    assert!(plan.len() >= 2, "{plan:?}");
    apply_exercise_attrition(&mut a.w, aoww_core::sim::land_rules(), vec![a.id]);
    for &(id, kind, model, count) in &plan {
        lose_division_equipment(&mut b.w, id, kind, count, model).unwrap();
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&a.w), aoww_core::sim::world_day::checksum(&b.w));
    assert_eq!(a.w.equipment.equipment_deficits, b.w.equipment.equipment_deficits);
    let lots =
        |w: &World| w.equipment.named_inventory.divisions.iter().map(|(k, v)| (*k, v.strength, v.lots.0.clone())).collect::<Vec<_>>();
    assert_eq!(lots(&a.w), lots(&b.w));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn exercise_attrition_foreign_captured_models_keep_their_identity() {
    let Some(mut f) = fixture() else { return };
    // A French light tank design in the German division's lots, as if captured and issued.
    let script = aoww_core::pdx::parse(
        r#"create_equipment_variant = { name = "Captured tank" type = light_tank_chassis_1 allow_without_tech = yes
            modules = { main_armament_slot = tank_small_cannon } }"#,
    )
    .0;
    let other_owner = (0..f.w.st.n_countries as u16).find(|&c| c != f.c && f.w.alive[c as usize]).unwrap();
    aoww_core::script::effect_dispatch::run_effects(
        &mut f.w,
        &aoww_core::pdx::Script::from_block(&script, &Default::default()),
        other_owner,
    );
    let foreign = f.w.equipment.equipment_designs[other_owner as usize].last().unwrap().id;
    let n = aoww_core::sim::equipment_readiness::division_equipment_required(&f.w, &f.w.divisions[0])[3];
    let mut lots = EquipmentLots::default();
    lots.0.insert(f.model, n / 2);
    lots.0.insert(foreign, n - n / 2);
    f.w.equipment.named_inventory.divisions.clear();
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut f.w, f.id, FULL, lots);
    f.w.divisions[0].supply_lack = 0;
    set_define(&mut f.w, |d| d.attrition_equipment_loss_chance = 20.0);
    f.w.day = 3;
    let plan = plan_exercise_attrition(&f.w, &[f.id]);
    assert!(plan.iter().any(|l| l.2 == Some(foreign)) && plan.iter().any(|l| l.2 == Some(f.model)), "{plan:?}");
    let before = f.w.equipment.named_inventory.divisions[&f.id].lots.clone();
    apply_exercise_attrition(&mut f.w, aoww_core::sim::land_rules(), vec![f.id]);
    let lots = f.w.equipment.named_inventory.divisions.get(&f.id).map(|a| a.lots.clone()).unwrap_or_default();
    for l in plan.iter().filter(|l| l.1 == 3) {
        let m = l.2.unwrap();
        assert_eq!(lots.count(m), before.count(m) - l.3, "model {m} lost exactly its planned pieces");
    }
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&f.w));
}

/// Four families in one division (the B2b mixed-armour layout), one named model each.
fn mixed_fixture() -> Option<(World, u16, u32, Vec<u32>)> {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None)?;
    let c = data.tag("GER").unwrap();
    w.research.researched[c as usize].fill(true);
    w.experience.army_experience[c as usize] = 50_000;
    w.pools.manpower[c as usize] = 10_000_000;
    w.training_state.recruit_manual[c as usize] = true;
    let mut models = Vec::new();
    for (unit, gun) in [
        ("light_armor", "tank_small_cannon"),
        ("medium_armor", "tank_small_cannon"),
        ("heavy_sp_artillery_brigade", "tank_close_support_gun"),
        ("medium_tank_destroyer_brigade", "tank_small_cannon"),
    ] {
        let family = w.st.unit_data.get(unit).unwrap().need.keys().find(|a| equipment_slot(a) == Some(3)).unwrap();
        let text = format!(
            r#"create_equipment_variant = {{ name = "Mixed {unit}" type = {family}_1 allow_without_tech = yes modules = {{ main_armament_slot = {gun} }} }}"#
        );
        let block = aoww_core::pdx::parse(&text).0;
        aoww_core::script::effect_dispatch::run_effects(&mut w, &aoww_core::pdx::Script::from_block(&block, &Default::default()), c);
        models.push(w.equipment.equipment_designs[c as usize].last().unwrap().id);
    }
    let mut t = DivisionTemplate { name: "Mixed armor".into(), ..Default::default() };
    t.set_layout_cells(
        &[(0, 0, "light_armor"), (0, 1, "medium_armor"), (0, 2, "heavy_sp_artillery_brigade"), (0, 3, "medium_tank_destroyer_brigade")],
        &w.st.unit_data,
    )
    .unwrap();
    let index = w.training_state.templates[c as usize].len() as u8;
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(aoww_core::sim::ArmyCommand::CreateTemplate { owner: CountryId(c), template: t }),
    );
    let __cap = w.capital[c as usize].raw();
    let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(c), __cap, DivisionKind::Armor, index);
    let id = d.id;
    w.divisions = vec![d];
    w.equipment.named_inventory.divisions.clear();
    let needs = w.training_state.templates[c as usize][index as usize].armor_needs(&w.st.unit_data, FULL);
    let models_by_family = armor_models(&w);
    let mut lots = EquipmentLots::default();
    for &m in &models {
        let family = &models_by_family[&m];
        lots.0.insert(m, needs[family]);
    }
    aoww_core::sim::equipment_inventory::assign_named_equipment(&mut w, id, FULL, lots);
    w.equipment.stockpiles[c as usize] = [0; aoww_core::sim::KINDS];
    w.equipment.captured[c as usize] = [0; aoww_core::sim::KINDS];
    w.pools.manpower[c as usize] = 0;
    w.pools.fuel[c as usize] = 1_000_000;
    w.divisions[0].supply_lack = 0;
    exercise(&mut w, c, &[id], true);
    Some((w, c, id, models))
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn exercise_attrition_mixed_armor_families_lose_pieces_by_their_own_models() {
    let Some((mut w, c, id, models)) = mixed_fixture() else { return };
    let held0 = aoww_core::sim::equipment_readiness::division_equipment_held(&w, &w.divisions[0])[3];
    assert_eq!(held0, 190);
    for &m in &models {
        let n = w.equipment.named_inventory.divisions[&id].lots.count(m);
        let r = reliability_of_model(&w, m);
        let want = DAILY * n as f64 * (1.0 - r.clamp(0.0, 1.0));
        let got = mean_plan(&mut w, &[id], 3, Some(m), 6000);
        assert!((got - want).abs() < 0.03, "model {m}: got {got}, expected {want}");
    }
    // A big hit takes every family but keeps the family boundary: each model loses at most what it holds.
    set_define(&mut w, |d| d.attrition_equipment_loss_chance = 25.0);
    w.day = 2;
    let before = w.equipment.named_inventory.divisions[&id].lots.clone();
    apply_exercise_attrition(&mut w, aoww_core::sim::land_rules(), vec![id]);
    let after = w.equipment.named_inventory.divisions.get(&id).map(|a| a.lots.clone()).unwrap_or_default();
    for &m in &models {
        assert!(after.count(m) <= before.count(m) && after.count(m) >= 0);
    }
    let missing = aoww_core::sim::equipment_readiness::division_equipment_missing(&w, &w.divisions[0])[3];
    let lost: i64 = models.iter().map(|&m| before.count(m) - after.count(m)).sum();
    assert_eq!(missing, lost, "the shortage is exactly the pieces lost");
    assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_held(&w, &w.divisions[0])[3] + missing, 190);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
    let _ = c;
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn exercise_attrition_save_and_reload_mid_exercise_continue_identically() {
    let Some(mut f) = fixture() else { return };
    set_define(&mut f.w, |d| d.attrition_equipment_loss_chance = 0.5);
    for _ in 0..12 {
        aoww_core::testkit::scenarios::tick_army_exercise(&mut f.w);
        f.w.day += 1;
    }
    assert!(!f.w.equipment.equipment_deficits.is_empty(), "the exercise really cost equipment");
    let path = aoww_core::testkit::TempSave::new("save");
    aoww_core::sim::save_state::save_to(&f.w, &path).unwrap();
    let Some(mut g) = fixture() else { return };
    set_define(&mut g.w, |d| d.attrition_equipment_loss_chance = 0.5);
    aoww_core::sim::save_state::load_from(&mut g.w, &path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&f.w), aoww_core::sim::world_day::checksum(&g.w));
    for _ in 0..20 {
        for w in [&mut f.w, &mut g.w] {
            aoww_core::testkit::scenarios::tick_army_exercise(w);
            aoww_core::sim::equipment_readiness::reinforce_equipment_deficits(w);
            w.day += 1;
        }
        assert_eq!(aoww_core::sim::world_day::checksum(&f.w), aoww_core::sim::world_day::checksum(&g.w));
    }
    assert_eq!(f.w.equipment.equipment_deficits, g.w.equipment.equipment_deficits);
}

/// All of Germany's field divisions exercise on the real map for `days` days.
fn real_exercise_run(threads: usize, days: usize) -> Option<(u64, Vec<i64>)> {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None)?;
    let c = data.tag("GER").unwrap();
    let ids: Vec<u32> = w.divisions.iter().filter(|d| d.owner == c).map(|d| d.id).collect();
    w.pools.fuel[c as usize] = 1_000_000;
    exercise(&mut w, c, &ids, true);
    Some(rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
        let mut log = Vec::new();
        for _ in 0..days {
            aoww_core::sim::world_day::step_day(&mut w);
            let missing: i64 = w.equipment.equipment_deficits.values().map(|e| e.missing.iter().sum::<i64>()).sum();
            log.push(missing);
        }
        (aoww_core::sim::world_day::checksum(&w), log)
    }))
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn exercise_attrition_real_map_exercise_is_identical_on_one_and_eight_threads() {
    // The one-worker and eight-worker runs each use their own pool.
    let [one, eight] = aoww_core::testkit::per_thread_count([1, 8], |threads| real_exercise_run(threads, 25));
    let Some(one) = one else { return };
    assert_eq!(one, eight.unwrap());
    assert!(one.1.iter().any(|&m| m > 0), "German divisions exercising for 25 days lost equipment: {:?}", one.1);
}
