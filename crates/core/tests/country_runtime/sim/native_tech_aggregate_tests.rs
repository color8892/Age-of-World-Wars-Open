//! Installed-source effects tested through research orders and physical production.
//! Geography and starting ownership are bounded synthetic fixtures, not native history.
use super::Command;
use super::CountryId;
use super::EquipmentType;
use super::FULL;
use super::WarMode;
use super::World;
use super::equipment_designs::EquipmentDesign;
use super::res;
use crate::pdx::Script;
use crate::sim::equipment_designs::grant_equipment_design;
use std::sync::Arc;

use crate::testkit::strict_script as script;

fn native_fixture() -> World {
    let (_, native) = crate::testkit::real_world(WarMode::None).expect("installed native data REQUIRED");
    let mut data = crate::testkit::grid_data(8, 2, &["SIA", "GER"], 0, 0);
    data.tech = native.tech.clone();
    data.equipment = native.equipment.clone();
    data.defines = native.defines.clone();
    data.idea_data = native.idea_data.clone();
    data.installed_dlcs = native.installed_dlcs.clone();
    data.history[0].technologies = vec!["infantry_weapons".into()];
    data.history[0].research_slots = 1;
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(8, 3, 1)), &data, WarMode::None, 1.0);
    w.research.tech_manual.fill(true);
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    w
}

fn radio_reward() -> Script {
    // siam.txt: SIA_radio_propaganda's complete native reward, including both
    // guarded technology grants and the idea (which has no research speed).
    let root = crate::testkit::game_dir().expect("native game directory REQUIRED");
    let text = crate::pdx::read_text(&root.join("common/national_focus/siam.txt")).unwrap();
    let (tree, warnings) = crate::pdx::parse(&text);
    assert!(warnings.is_empty(), "{warnings:?}");
    let focus = tree
        .get_all("focus_tree")
        .filter_map(|v| v.as_block())
        .flat_map(|b| b.get_all("focus").filter_map(|v| v.as_block()))
        .find(|b| b.get_str("id") == Some("SIA_radio_propaganda"))
        .expect("native SIAM focus REQUIRED");
    Script::from_block(focus.get_block("completion_reward").unwrap(), &Default::default())
}

fn external_roundtrip(w: &World) -> World {
    let path = crate::testkit::TempSave::new("native-tech-aggregate");
    let before = crate::testkit::world_bytes(w);
    let saved = w.clone();
    crate::sim::save_state::save_to(&saved, &path).unwrap();
    let mut loaded = w.clone();
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(w));
    assert_eq!(crate::testkit::world_bytes(&loaded), before);
    loaded
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed native focus and technology catalogs")]
fn native_siam_focus_technology_grant_shortens_actual_research_order_once_and_survives_external_save() {
    let mut baseline = native_fixture();
    let eme = baseline.st.tech.index("electronic_mechanical_engineering").unwrap();
    let target = baseline.st.tech.index("basic_machine_tools").unwrap();
    assert_eq!(baseline.st.tech.get(eme).unwrap().research_speed, 0.03);
    assert!(!baseline.research.researched[0][eme as usize]);
    let mut granted = baseline.clone();
    let reward = radio_reward();
    crate::script::effect_dispatch::run_effects(&mut granted, &reward, 0);
    assert!(granted.research.researched[0][eme as usize]);
    assert_eq!(granted.research.tech_research_speed[0], 0.03);
    assert_eq!(granted.countries.country_mods[0].research_speed, baseline.countries.country_mods[0].research_speed);
    let stable = crate::testkit::world_bytes(&granted);
    crate::script::effect_dispatch::run_effects(&mut granted, &reward, 0);
    assert_eq!(crate::testkit::world_bytes(&granted), stable, "native conditional reward cannot add a second aggregate bonus");
    for w in [&mut baseline, &mut granted] {
        let _ = crate::sim::world_commands::apply_commands(
            w,
            &[Command::Country(crate::sim::CountryCommand::Research { owner: CountryId(0), slot: 0, tech: target })],
        );
    }
    let plain = baseline.research.current_research[0][0].expect("real baseline research order");
    let fast = granted.research.current_research[0][0].expect("real granted research order");
    assert_eq!(plain, (target, 0, baseline.st.tech.research_days(target, 1936, 0.0)));
    assert_eq!(fast, (target, 0, granted.st.tech.research_days(target, 1936, 0.03)));
    assert!(fast.2 < plain.2, "the source's +3% reaches scheduling, not just the aggregate cache");
    let mut loaded = external_roundtrip(&granted);
    for w in [&mut granted, &mut loaded] {
        aoww_core::testkit::scenarios::research(w);
    }
    assert_eq!(granted.research.current_research[0][0], Some((target, 1, fast.2)));
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&granted));
    assert_eq!(crate::testkit::world_bytes(&loaded), crate::testkit::world_bytes(&granted));
}

fn funded_infantry_line(w: &mut World) -> (u32, i64) {
    // Resolve an unmodified native enabled base model through the official
    // design grant path; the new-family bind helper excludes legacy infantry.
    let mut design = EquipmentDesign { name: "Native baseline infantry".into(), ..Default::default() };
    design.plan.equipment = "infantry_equipment_0".into();
    let model = grant_equipment_design(w, CountryId(0), design, &Default::default(), &Default::default(), 0).unwrap();
    let cost = crate::sim::equipment_designs::equipment_design(w, aoww_types::CountryId(0), model).unwrap().plan.ic_cost;
    assert!(cost > 0);
    w.buildings.state_mil.fill(0);
    w.buildings.state_civ.fill(0);
    w.buildings.state_dock.fill(0);
    w.buildings.offsite_buildings.fill([0; 3]);
    w.buildings.offsite_buildings[0][1] = 100;
    w.state_grid.state_eff.fill(FULL);
    w.commerce.trade.res_shortage.fill([0.0; res::N]);
    w.commerce.trade.res_imported[0].fill(1_000_000);
    let line = crate::sim::equipment_designs::add_design_production(w, CountryId(0), model, 100, 0.0, None, true).unwrap();
    w.production.production_lines[0].iter_mut().find(|l| l.id == line).unwrap().efficiency = 500;
    assert!(crate::sim::equipment_designs::production_line_technology_ready(
        w,
        aoww_types::CountryId(0),
        &w.production.production_lines[0][0]
    ));
    assert_eq!(crate::sim::energy::energy_report_checked(w, 0).unwrap().class_coverage[1], 1.0);
    (model, cost)
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed native industrial technology and equipment")]
fn native_concentrated_industry_script_grant_reaches_funded_physical_production_once_and_saved_continuation() {
    let mut baseline = native_fixture();
    let tech = baseline.st.tech.index("concentrated_industry").unwrap();
    assert_eq!(baseline.st.tech.get(tech).unwrap().factory_output, 0.15);
    assert!(!baseline.research.researched[0][tech as usize]);
    let (model, cost) = funded_infantry_line(&mut baseline);
    let mut granted = baseline.clone();
    let effect = script("set_technology = { concentrated_industry = 1 }");
    crate::script::effect_dispatch::run_effects(&mut granted, &effect, 0);
    assert_eq!(granted.research.tech_factory_output[0], 0.15);
    crate::testkit::assert_world_unchanged!(granted, crate::script::effect_dispatch::run_effects(&mut granted, &effect, 0));
    let mut loaded = external_roundtrip(&granted);
    let before = baseline.equipment.named_inventory.stock[0].count(model);
    for w in [&mut baseline, &mut granted, &mut loaded] {
        aoww_core::testkit::scenarios::try_production(w).unwrap();
    }
    let work =
        |w: &World| (w.equipment.named_inventory.stock[0].count(model) - before) * cost + w.production.production_lines[0][0].progress;
    let plain = work(&baseline);
    let fast = work(&granted);
    assert!(plain > 0 && fast > plain, "native factory technology changes funded actual output");
    // Independent native source rate and physical/partial-IC conservation.
    // Both lines remain below their efficiency caps, so tech does not change
    // this day's efficiency growth; full energy removes a separate modifier.
    assert_eq!(baseline.production.production_lines[0][0].efficiency, granted.production.production_lines[0][0].efficiency);
    let base = 100.0 * baseline.st.defines.mil_ic_per_factory_day() as f64;
    let efficiency = baseline.production.production_lines[0][0].efficiency as f64 / 1000.0;
    assert_eq!(plain, (base * efficiency) as i64);
    assert_eq!(fast, (base * (1.0 + 0.15f32 as f64) * efficiency) as i64);
    let slot = EquipmentType::InfantryWeapons.stock_slot().unwrap();
    assert_eq!(
        granted.equipment.stockpiles[0][slot] - baseline.equipment.stockpiles[0][slot],
        granted.equipment.named_inventory.stock[0].count(model) - baseline.equipment.named_inventory.stock[0].count(model)
    );
    assert!(crate::sim::equipment_inventory::named_inventory_valid(&granted));
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&granted));
    assert_eq!(crate::testkit::world_bytes(&loaded), crate::testkit::world_bytes(&granted));
    external_roundtrip(&granted);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed native French naval history and technology")]
fn native_concentrated_industry_dockyard_grant_reaches_actual_ship_work_once_and_external_save_continuation() {
    let (mut baseline, data) = crate::testkit::real_world(WarMode::None).expect("full native World REQUIRED");
    let owner = data.tag("FRA").unwrap();
    let c = owner as usize;
    assert!(data.installed_dlcs.contains("Man the Guns"), "native MTG fixture REQUIRED");
    let tech = baseline.st.tech.index("concentrated_industry").unwrap();
    assert_eq!(
        baseline.st.tech.get(tech).unwrap().country_modifiers.dockyard_output,
        0.1,
        "industry.txt's root industrial_capacity_dockyard must reach the loaded technology"
    );
    // Controlled counterfactual fixture: keep the actual initial-history fit
    // and its admitted technologies, but exclude this single output source.
    // This setup does not claim native scripted technology revocation support.
    baseline.research.researched[c][tech as usize] = false;
    aoww_core::testkit::scenarios::refresh_technology_effects(&mut baseline, CountryId(owner));
    assert!(!baseline.research.researched[c][tech as usize]);
    baseline.production.production_lines.iter_mut().for_each(Vec::clear);
    baseline.naval.work.clear();
    baseline.buildings.state_civ.fill(0);
    baseline.buildings.state_mil.fill(0);
    baseline.buildings.state_dock.fill(0);
    baseline.buildings.offsite_buildings.fill([0; 3]);
    crate::testkit::set_offsite_dockyards(&mut baseline, owner, 3);
    baseline.commerce.trade.res_imported[c].fill(1_000_000);
    baseline.commerce.trade.res_shortage[c].fill(0.0);
    crate::sim::naval_construction::work_orders::set_naval_repair_limit(&mut baseline, CountryId(owner), 0).unwrap();
    let port = baseline
        .st
        .naval_base_provinces
        .iter()
        .copied()
        .find(|&p| crate::sim::naval_construction::work_orders::naval_port_capacity(&baseline, CountryId(owner), p) > 0)
        .expect("native controlled French port");
    let order = crate::sim::naval_construction::work_orders::queue_named_ship(
        &mut baseline,
        CountryId(owner),
        "ship_hull_cruiser_submarine",
        Some("Surcouf Class"),
        "Native industrial technology witness",
        port,
        3,
    )
    .unwrap();
    let index = baseline.naval.work.iter().position(|w| w.id == order).unwrap();
    assert_eq!(baseline.naval.work[index].progress, 0.0);
    assert_eq!(crate::sim::energy::energy_report_checked(&baseline, c).unwrap().class_coverage[2], 1.0);
    let hulls = baseline.naval.runtime.active_ships().count();
    let before_bonus = baseline.countries.country_mods[c].dockyard_output;
    let powered_bonus = baseline.countries.country_mods[c].dockyard_powered_output;
    let mut granted = baseline.clone();
    let effect = script("set_technology = { concentrated_industry = 1 }");
    crate::script::effect_dispatch::run_effects(&mut granted, &effect, owner);
    assert!((granted.countries.country_mods[c].dockyard_output - before_bonus - 0.1).abs() < 0.00001);
    let stable = crate::testkit::world_bytes(&granted);
    crate::script::effect_dispatch::run_effects(&mut granted, &effect, owner);
    assert_eq!(crate::testkit::world_bytes(&granted), stable, "repeated technology grant cannot add another dockyard bonus");
    let mut loaded = external_roundtrip(&granted);
    let rate = baseline.st.defines.factory_speeds_at_energy(1.0)[2] as f32;
    for w in [&mut baseline, &mut granted, &mut loaded] {
        aoww_core::testkit::scenarios::try_production(w).unwrap();
    }
    let plain = baseline.naval.work[index].progress;
    let fast = granted.naval.work[index].progress;
    assert_eq!(baseline.naval.work[index].allocated, 3);
    assert_eq!(granted.naval.work[index].allocated, 3);
    assert_eq!(granted.naval.work[index].status, "working");
    assert!(plain > 0.0 && fast > plain, "native +10% reaches funded actual ship engineering");
    let expected_plain = 3.0 * rate * (1.0 + before_bonus + powered_bonus).max(0.0);
    let expected_fast = 3.0 * rate * (1.0 + granted.countries.country_mods[c].dockyard_output + powered_bonus).max(0.0);
    assert!((plain - expected_plain).abs() < 0.0001, "baseline source/native dockyard rate: {plain} vs {expected_plain}");
    assert!((fast - expected_fast).abs() < 0.0001, "technology source/native dockyard rate: {fast} vs {expected_fast}");
    assert!(fast < granted.naval.work[index].cost, "one funded day must remain real partial construction");
    assert_eq!(granted.naval.runtime.active_ships().count(), hulls, "partial work cannot duplicate physical hulls");
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&granted));
    assert_eq!(crate::testkit::world_bytes(&loaded), crate::testkit::world_bytes(&granted));
    let mut resumed = external_roundtrip(&granted);
    for w in [&mut granted, &mut resumed] {
        w.day += 1;
        aoww_core::testkit::scenarios::try_production(w).unwrap();
    }
    assert!(granted.naval.work[index].progress > fast);
    assert_eq!(crate::sim::world_day::checksum(&resumed), crate::sim::world_day::checksum(&granted));
    assert_eq!(crate::testkit::world_bytes(&resumed), crate::testkit::world_bytes(&granted));
}
