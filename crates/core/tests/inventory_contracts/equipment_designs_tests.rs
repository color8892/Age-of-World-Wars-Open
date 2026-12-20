use aoww_core::pdx::{Script, ScriptValue};
use aoww_core::sim::equipment_designs::country_equipment_design_xp;
use aoww_core::sim::equipment_designs::set_production_design;
use aoww_core::sim::{EquipmentType, World};
use aoww_core::testkit::scenarios::rebalance_production;
use aoww_core::testkit::scenarios::resource_need;
use aoww_types::res;
use std::collections::BTreeMap;
#[test]
fn country_design_cost_adds_global_and_branch_after_license_and_keeps_mio_independent() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    assert_eq!(country_equipment_design_xp(&w, CountryId(0), 10001.0, 0).unwrap(), 10001);
    w.countries.country_mods[0].equipment_upgrade_xp_cost = -0.2;
    w.countries.country_mods[0].land_equipment_upgrade_xp_cost = -0.2;
    // 100 XP licensed design fee plus independent 5 XP MIO fee.
    assert_eq!(country_equipment_design_xp(&w, CountryId(0), 10000.0, 0).unwrap() + 500, 6500);
    assert_eq!(country_equipment_design_xp(&w, CountryId(0), 10000.0, 1).unwrap() + 500, 8500);
    w.countries.country_mods[0].land_equipment_upgrade_xp_cost = -1.0;
    assert_eq!(country_equipment_design_xp(&w, CountryId(0), 10000.0, 0).unwrap() + 500, 500);
    assert!(country_equipment_design_xp(&w, CountryId(0), f64::NAN, 0).is_err());
    assert!(country_equipment_design_xp(&w, CountryId(0), 1.0, 3).is_err());
}

use aoww_core::sim::WarMode;
use aoww_core::sim::{Command, CountryId, FULL};
use aoww_core::testkit::strict_script as script;
fn tank(w: &mut World, owner: u16, name: &str) -> u32 {
    aoww_core::script::effect_dispatch::run_effects(
        w,
        &script(&format!(
            r#"create_equipment_variant = {{
        name = "{name}" type = light_tank_chassis_1 allow_without_tech = yes
        name_group = TEST_TANK modules = {{ main_armament_slot = tank_small_cannon }}
        upgrades = {{ tank_nsb_engine_upgrade = 2 tank_nsb_armor_upgrade = 5 }}
    }}"#
        )),
        owner,
    );
    w.equipment.equipment_designs[owner as usize].last().expect("reward design registered").id
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_design_rewards_resolve_inherited_modules_and_resource_thresholds() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let owner = data.tag("GER").unwrap();
    let id = tank(&mut w, owner, "Test tank");
    let first = aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), id).unwrap().clone();
    assert!(first.ready && first.plan.complete);
    assert_eq!(first.kind, Some(EquipmentType::Tanks));
    assert_eq!(first.plan.stats["soft_attack"], 10.0);
    assert_eq!(first.plan.stats["armor_value"], 27.5);
    assert_eq!(first.plan.resources[res::STEEL], 2);
    assert_eq!(tank(&mut w, owner, "Test tank"), id, "duplicate reward is idempotent");
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            r#"create_equipment_variant = {
        name = "Test tank II" type = light_tank_chassis_1 parent_version = 1
        allow_without_tech = yes mark_older_equipment_obsolete = yes
        upgrades = { tank_nsb_armor_upgrade = 10 }
    }"#,
        ),
        owner,
    );
    let second = w.equipment.equipment_designs[owner as usize].last().unwrap();
    assert_eq!(second.version, 2);
    assert_eq!(second.name_group, "TEST_TANK");
    assert_eq!(second.plan.modules, first.plan.modules);
    assert_eq!(second.plan.upgrades["tank_nsb_engine_upgrade"], 2);
    assert_eq!(second.plan.resources[res::STEEL], 2, "thresholds do not accumulate");
    assert!(second.plan.ic_cost > first.plan.ic_cost);
    assert!(
        aoww_core::sim::equipment_designs::design_production_kind(&w, aoww_types::CountryId(owner), id).is_err(),
        "older design obsoleted"
    );
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_design_pending_technology_and_missing_modules_block_production() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let owner = data.tag("GER").unwrap();
    let c = owner as usize;
    let equipment = "light_tank_chassis_3";
    let tech = w.st.tech.techs.iter().position(|t| t.enables.iter().any(|e| e == equipment)).unwrap();
    w.research.researched[c][tech] = false;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            r#"create_equipment_variant = {
        name = "Future tank" type = light_tank_chassis_3
        modules = { main_armament_slot = tank_small_cannon }
    }"#,
        ),
        owner,
    );
    let id = w.equipment.equipment_designs[c].last().unwrap().id;
    assert!(!aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), id).unwrap().ready);
    assert!(aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(owner), id, 1, 0.0, None, true).is_err());
    w.research.current_research[c][0] = Some((tech as u16, 0, 1));
    aoww_core::sim::world_day::step_day(&mut w);
    assert!(aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), id).unwrap().ready);
    assert!(aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(owner), id, 1, 0.0, None, true).is_ok());
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            r#"create_equipment_variant = {
        name = "Empty gun" type = light_tank_chassis_3 parent_version = 1
        modules = { main_armament_slot = empty }
    }"#,
        ),
        owner,
    );
    let empty = w.equipment.equipment_designs[c].last().unwrap().id;
    assert!(!aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), empty).unwrap().plan.complete);
    assert!(aoww_core::sim::equipment_designs::design_production_kind(&w, aoww_types::CountryId(owner), empty).is_err());
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_design_invalid_rewards_leave_designs_and_lines_unchanged() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let owner = data.tag("GER").unwrap();
    let id = tank(&mut w, owner, "Valid");
    let count = w.equipment.equipment_designs[owner as usize].len();
    let next = w.equipment.next_design_id;
    for body in [
        "type = missing_equipment",
        "type = light_tank_chassis_1 modules = { main_armament_slot = tank_gasoline_engine }",
        "type = light_tank_chassis_1 upgrades = { tank_nsb_armor_upgrade = 99 }",
        "type = light_tank_chassis_1 modules = { unknown_slot = empty }",
    ] {
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script(&format!("create_equipment_variant = {{ name = Invalid {body} }}")),
            owner,
        );
    }
    assert_eq!(w.equipment.equipment_designs[owner as usize].len(), count);
    assert_eq!(w.equipment.next_design_id, next);
    let lines = w.production.production_lines[owner as usize].len();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            r#"add_equipment_production = {
        equipment = { type = light_tank_chassis_1 version_name = Valid creator = XXX }
    }"#,
        ),
        owner,
    );
    assert_eq!(w.production.production_lines[owner as usize].len(), lines);
    assert!(set_production_design(&mut w, CountryId(owner), u32::MAX, id).is_err());
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_design_named_production_uses_design_cost_resources_and_finite_quantity() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let owner = data.tag("GER").unwrap();
    let c = owner as usize;
    let id = tank(&mut w, owner, "Limited tank");
    w.production.production_lines[c].clear();
    w.state_grid.state_eff.fill(FULL);
    w.commerce.trade.res_shortage[c] = [0.0; aoww_types::res::N];
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            r#"add_equipment_production = {
        equipment = { type = light_tank_chassis_1 version_name = "Limited tank" creator = GER }
        requested_factories = 4 amount = 3 progress = 1.0
    }"#,
        ),
        owner,
    );
    assert_eq!(w.production.production_lines[c].len(), 1);
    w.production.production_lines[c][0].efficiency = 800;
    let plan = &aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), id).unwrap().plan;
    let cost = plan.ic_cost;
    let steel = plan.resources[res::STEEL];
    let mult = 1.0 + (w.research.tech_factory_output[c] + w.countries.country_mods[c].factory_output) as f64;
    // Four factories are assigned; output multipliers and efficiency do not change what they use.
    let expected_need = 4 * steel;
    assert_eq!(resource_need(&w)[c][res::STEEL], expected_need);
    let before = w.equipment.stockpiles[c][EquipmentType::Tanks as usize];
    let expected_first = ((cost + (4.0 * w.st.defines.mil_ic_per_factory_day() as f64 * mult * 0.8) as i64) / cost).min(3);
    aoww_core::testkit::scenarios::production(&mut w);
    assert_eq!(w.equipment.stockpiles[c][EquipmentType::Tanks as usize] - before, expected_first);
    for _ in 0..40 {
        aoww_core::testkit::scenarios::production(&mut w);
    }
    assert_eq!(w.equipment.stockpiles[c][EquipmentType::Tanks as usize] - before, 3);
    assert_eq!(w.production.production_lines[c][0].remaining, Some(0));
    assert_eq!(w.production.production_lines[c][0].factories, 0);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn native_default_production_freezes_actual_model_and_saved_named_output() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let owner = data.tag("GER").unwrap();
    let c = owner as usize;
    w.production.production_lines[c].clear();
    w.research.researched[c].fill(false);
    let readiness: Vec<_> = w.equipment.equipment_designs[c]
        .iter()
        .map(|d| {
            d.allow_without_tech
                || aoww_core::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(owner), &d.plan.equipment)
        })
        .collect();
    for (d, ready) in w.equipment.equipment_designs[c].iter_mut().zip(readiness) {
        if !d.retired {
            d.ready = ready;
        }
    }
    let before = (w.equipment.next_design_id, w.production.next_line_id, w.equipment.equipment_designs[c].len());
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::AddProductionLine {
            owner: CountryId(owner),
            equipment_type: EquipmentType::ArmoredCar,
            factories: 1,
        })],
    );
    assert!(w.production.production_lines[c].is_empty());
    assert_eq!(
        (w.equipment.next_design_id, w.production.next_line_id, w.equipment.equipment_designs[c].len()),
        before,
        "locked default request is atomic"
    );
    let basic = w.st.tech.index("armored_car2").unwrap() as usize;
    let advanced = w.st.tech.index("armored_car3").unwrap() as usize;
    w.research.researched[c][basic] = true;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::AddProductionLine {
            owner: CountryId(owner),
            equipment_type: EquipmentType::ArmoredCar,
            factories: 1,
        })],
    );
    assert_eq!(w.production.production_lines[c].len(), 1);
    let line_id = w.production.production_lines[c][0].id;
    let first = w.production.production_lines[c][0].design_id;
    assert_ne!(first, 0);
    assert_eq!(
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), first).unwrap().plan.equipment,
        "armored_car_equipment_1"
    );
    let old_plan = aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), first).unwrap().plan.clone();
    w.research.researched[c][advanced] = true;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::SetProductionLine {
            owner: CountryId(owner),
            line_id,
            equipment_type: EquipmentType::ArmoredCar,
            factories: 1,
        })],
    );
    assert_eq!(w.production.production_lines[c][0].design_id, first, "factory edit cannot upgrade a physical model");
    assert_eq!(
        aoww_core::sim::equipment_designs::line_profile(&w, c, &w.production.production_lines[c][0]).0,
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), first).unwrap().effective_ic_cost()
    );
    assert_eq!(aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), first).unwrap().plan, old_plan);
    set_production_design(&mut w, CountryId(owner), line_id, 0).unwrap();
    let second = w.production.production_lines[c][0].design_id;
    assert_ne!(second, 0);
    assert_ne!(second, first);
    assert_eq!(
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), second).unwrap().plan.equipment,
        "armored_car_equipment_2"
    );
    assert_eq!(aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), first).unwrap().plan, old_plan);
    w.state_grid.state_eff.fill(FULL);
    w.commerce.trade.res_shortage[c] = [0.0; res::N];
    let cost = aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), second).unwrap().effective_ic_cost();
    w.production.production_lines[c][0].progress = cost;
    w.production.production_lines[c][0].remaining = Some(1);
    let before_stock = w.equipment.stockpiles[c][9];
    aoww_core::testkit::scenarios::production(&mut w);
    assert_eq!(w.equipment.stockpiles[c][9] - before_stock, 1);
    assert_eq!(w.equipment.named_inventory.stock[c].count(second), 1, "known output retains its actual model");
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
    let path = aoww_core::testkit::TempSave::new("native-default");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let Some((mut loaded, _)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(
        aoww_core::sim::equipment_designs::equipment_design(&loaded, aoww_types::CountryId(owner), second).unwrap().plan,
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), second).unwrap().plan
    );
    assert_eq!(loaded.equipment.named_inventory.stock[c].count(second), 1);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    assert_eq!(
        aoww_core::testkit::world_bytes(&loaded),
        aoww_core::testkit::world_bytes(&w),
        "actual save/load preserves complete world bytes"
    );
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    w.production.production_lines[c][0].factories = 1;
    w.production.production_lines[c][0].remaining = None;
    loaded.production.production_lines[c][0].factories = 1;
    loaded.production.production_lines[c][0].remaining = None;
    for _ in 0..8 {
        one.install(|| aoww_core::testkit::scenarios::production(&mut w));
        eight.install(|| aoww_core::testkit::scenarios::production(&mut loaded));
    }
    assert_eq!(
        aoww_core::sim::world_day::checksum(&loaded),
        aoww_core::sim::world_day::checksum(&w),
        "saved production resumes identically on 1 and 8 workers"
    );
    assert_eq!(
        aoww_core::testkit::world_bytes(&loaded),
        aoww_core::testkit::world_bytes(&w),
        "actual save/load continuation on 8 workers matches uninterrupted production on 1 worker byte for byte"
    );
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_design_scripted_lines_survive_monthly_ai_rebalance() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let owner = data.tag("GER").unwrap();
    let c = owner as usize;
    let id = tank(&mut w, owner, "AI tank");
    let line = aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(owner), id, 3, 0.0, Some(1), false).unwrap();
    rebalance_production(&mut w);
    assert_eq!(w.production.production_lines[c].iter().find(|l| l.id == line).unwrap().factories, 3);
    w.state_grid.state_eff.fill(FULL);
    for _ in 0..40 {
        aoww_core::testkit::scenarios::production(&mut w);
    }
    rebalance_production(&mut w);
    let finished = w.production.production_lines[c].iter().find(|l| l.id == line).unwrap();
    assert_eq!(finished.remaining, Some(0));
    assert_eq!(finished.factories, 0, "AI does not restart finished reward lines");
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_design_original_chinese_t26_reward_is_composed_from_real_script() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let owner = data.tag("CHI").unwrap();
    let tree = w.st.focus.trees.iter().find(|t| t.focuses.iter().any(|f| f.id == "CHI_organise_the_200th_division")).unwrap();
    let focus = tree.focuses.iter().find(|f| f.id == "CHI_organise_the_200th_division").unwrap();
    fn variant(s: &Script) -> Option<Script> {
        for item in &s.items {
            if item.key.as_deref() == Some("create_equipment_variant")
                && item.value.as_block()?.get_str("type") == Some("light_tank_chassis_1")
            {
                return Some(Script { items: vec![item.clone()] });
            }
            if let ScriptValue::Block(block) = &item.value
                && let Some(found) = variant(block)
            {
                return Some(found);
            }
        }
        None
    }
    let reward = variant(focus.reward.as_ref().unwrap()).unwrap();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &reward, owner);
    let design = w.equipment.equipment_designs[owner as usize].last().unwrap();
    assert_eq!(design.name, "T-26TU mod. 1933");
    assert_eq!(design.plan.upgrades["tank_nsb_engine_upgrade"], 2);
    assert_eq!(design.plan.upgrades["tank_nsb_armor_upgrade"], 2);
    assert_eq!(design.plan.modules["special_type_slot_1"], "tank_radio_1");
    assert!(design.ready && design.plan.complete);
    let design_id = design.id;
    assert!(aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(owner), design_id, 1, 0.0, None, true).is_ok());
}

#[cfg(test)]
mod module_tech_tests {
    use super::{BTreeMap, WarMode, World, res};
    use aoww_core::sim::CountryId;
    use aoww_core::sim::equipment_designs::EquipmentDesign;
    use aoww_core::sim::equipment_designs::activate_equipment_designs;
    use aoww_core::sim::equipment_designs::design_missing_modules;
    use aoww_core::sim::equipment_designs::grant_equipment_design;
    use aoww_core::testkit::scenarios::resource_need;
    fn pending() -> Option<(World, u16, u32, Vec<usize>)> {
        let (mut w, data) = aoww_core::testkit::real_world(WarMode::None)?;
        let c = data.tag("GER").unwrap();
        w.research.researched[c as usize].fill(true);
        let gates: Vec<_> =
            w.st.tech
                .techs
                .iter()
                .enumerate()
                .filter(|(_, t)| t.enables_modules.iter().any(|m| m == "tank_medium_howitzer"))
                .map(|(i, _)| i)
                .collect();
        assert!(!gates.is_empty());
        for &t in &gates {
            w.research.researched[c as usize][t] = false;
        }
        let modules = BTreeMap::from([
            ("main_armament_slot".into(), "tank_medium_howitzer".into()),
            ("turret_type_slot".into(), "tank_medium_two_man_tank_turret".into()),
        ]);
        let mut d = EquipmentDesign { name: "Research SPG".into(), ..Default::default() };
        d.plan.equipment = "medium_tank_artillery_chassis_1".into();
        let id = grant_equipment_design(&mut w, CountryId(c), d, &modules, &BTreeMap::new(), 0).unwrap();
        Some((w, c, id, gates))
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn module_tech_blocks_production_until_research_and_preserves_failed_command() {
        let Some((mut w, c, id, gates)) = pending() else { return };
        assert_eq!(
            design_missing_modules(
                &w,
                CountryId(c),
                aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), id).unwrap()
            ),
            vec!["tank_medium_howitzer"]
        );
        let before = aoww_core::sim::world_day::checksum(&w);
        assert!(
            aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(c), id, 3, 0.0, None, true)
                .unwrap_err()
                .to_string()
                .contains("tank_medium_howitzer")
        );
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
        assert!(!w.st.tech.module_unlocked(&w.research.researched[c as usize], "tank_medium_howitzer"));
        assert!(w.st.tech.module_unlocked(&w.research.researched[c as usize], "module_without_research_gate"));
        w.research.current_research[c as usize][0] = Some((gates[0] as u16, 0, 1));
        aoww_core::sim::world_day::step_day(&mut w);
        assert!(aoww_core::sim::equipment_designs::design_technology_ready(
            &w,
            aoww_types::CountryId(c),
            aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), id).unwrap()
        ));
        assert!(aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(c), id, 3, 0.0, None, true).is_ok());
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn module_tech_old_line_pauses_resources_progress_and_resumes() {
        let Some((mut w, c, id, gates)) = pending() else { return };
        for &t in &gates {
            w.research.researched[c as usize][t] = true;
        }
        w.production.production_lines[c as usize].clear();
        aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(c), id, 3, 0.5, Some(12), true).unwrap();
        w.production.production_lines[c as usize][0].efficiency = 800;
        for &t in &gates {
            w.research.researched[c as usize][t] = false;
        }
        let before = w.production.production_lines[c as usize][0];
        assert_eq!(resource_need(&w)[c as usize][..aoww_types::res::LEGACY_N], [0; 6], "no line needs anything (coal is for energy)");
        let stock = w.equipment.named_inventory.stock[c as usize].count(id);
        aoww_core::testkit::scenarios::production(&mut w);
        let paused = &w.production.production_lines[c as usize][0];
        assert_eq!((paused.progress, paused.efficiency, paused.remaining), (before.progress, before.efficiency, before.remaining));
        assert_eq!(w.equipment.named_inventory.stock[c as usize].count(id), stock);
        let path = std::env::temp_dir().join(format!("aoww-module-tech-{}.aoww", std::process::id()));
        aoww_core::sim::save_state::save_to(&w, &path).unwrap();
        let (mut loaded, _, _, _) = pending().unwrap();
        aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
        assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
        if let Some(file) = std::env::var_os("AOWW_TEST_MODULE_SAVE") {
            aoww_core::sim::save_state::save_to(&loaded, std::path::Path::new(&file)).unwrap();
        }
        for &t in &gates {
            loaded.research.researched[c as usize][t] = true;
        }
        assert!(resource_need(&loaded)[c as usize][res::STEEL] > 0);
        aoww_core::testkit::scenarios::production(&mut loaded);
        assert!(
            loaded.production.production_lines[c as usize][0].progress != before.progress
                || loaded.equipment.named_inventory.stock[c as usize].count(id) > stock
        );
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn module_tech_pending_successor_does_not_obsolete_a_producible_design() {
        let Some((mut w, c, id, gates)) = pending() else { return };
        w.equipment.equipment_designs[c as usize][0].allow_without_tech = true;
        let modules = aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), id).unwrap().plan.modules.clone();
        let mut d = EquipmentDesign { name: "Pending successor".into(), mark_older: true, ..Default::default() };
        d.plan.equipment = "medium_tank_artillery_chassis_1".into();
        let next = grant_equipment_design(&mut w, CountryId(c), d, &modules, &BTreeMap::new(), 0).unwrap();
        assert!(!aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), id).unwrap().obsolete);
        assert!(!aoww_core::sim::equipment_designs::design_technology_ready(
            &w,
            aoww_types::CountryId(c),
            aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), next).unwrap()
        ));
        w.research.researched[c as usize][gates[0]] = true;
        activate_equipment_designs(&mut w, CountryId(c));
        assert!(aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), id).unwrap().obsolete);
        assert!(aoww_core::sim::equipment_designs::design_technology_ready(
            &w,
            aoww_types::CountryId(c),
            aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), next).unwrap()
        ));
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn module_tech_script_exception_and_exact_module_gates() {
        let Some((mut w, c, id, gates)) = pending() else { return };
        let tech = w.st.tech.techs.iter().find(|t| t.enables_modules.iter().any(|m| m == "tank_high_velocity_cannon_2")).unwrap();
        assert_eq!(tech.id, "antitank4");
        w.equipment.equipment_designs[c as usize].iter_mut().find(|d| d.id == id).unwrap().allow_without_tech = true;
        assert!(aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(c), id, 1, 0.0, None, true).is_ok());
        let mut only = vec![false; w.st.tech.techs.len()];
        only[gates[0]] = true;
        assert!(w.st.tech.module_unlocked(&only, "tank_medium_howitzer"));
        assert!(!w.st.tech.module_unlocked(&only, "tank_medium_howitzer_2"));
    }
}

#[cfg(test)]
mod player_design_tests {
    use super::{BTreeMap, WarMode, World, res};
    use aoww_core::sim::CountryId;
    #[cfg(test)]
    use aoww_core::sim::equipment_designs::preview_player_design;
    use aoww_core::testkit::scenarios::resource_need;
    fn fixture() -> Option<(World, u16, BTreeMap<String, String>)> {
        let (mut w, data) = aoww_core::testkit::real_world(WarMode::None)?;
        let c = data.tag("GER").unwrap();
        w.research.researched[c as usize].fill(true);
        w.experience.army_experience[c as usize] = 50_000;
        Some((w, c, BTreeMap::from([("main_armament_slot".into(), "tank_small_cannon".into())])))
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn tank_upgrade_thresholds_require_each_original_technology_and_fail_atomically() {
        let Some((mut w, c, modules)) = fixture() else { return };
        for (upgrade, prefix) in [("tank_nsb_engine_upgrade", "engine_tech_"), ("tank_nsb_armor_upgrade", "armor_tech_")] {
            let gates: Vec<_> = (1..=4).map(|n| w.st.tech.techs.iter().position(|t| t.id == format!("{}{}", prefix, n)).unwrap()).collect();
            for &t in &gates {
                w.research.researched[c as usize][t] = false;
            }
            for (&threshold, &gate) in [5, 10, 15, 18].iter().zip(&gates) {
                let lower = BTreeMap::from([(upgrade.into(), threshold - 1)]);
                assert!(
                    aoww_core::sim::equipment_designs::preview_player_design_with_upgrades(
                        &w,
                        CountryId(c),
                        "light_tank_chassis_1",
                        "Boundary",
                        None,
                        &modules,
                        &lower
                    )
                    .is_ok()
                );
                let levels = BTreeMap::from([(upgrade.into(), threshold)]);
                let before = aoww_core::sim::world_day::checksum(&w);
                assert!(
                    aoww_core::sim::equipment_designs::create_player_design_with_upgrades(
                        &mut w,
                        CountryId(c),
                        "light_tank_chassis_1",
                        "Boundary",
                        None,
                        &modules,
                        &levels
                    )
                    .unwrap_err()
                    .to_string()
                    .contains("upgrade technology")
                );
                assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
                w.research.researched[c as usize][gate] = true;
                assert!(
                    aoww_core::sim::equipment_designs::preview_player_design_with_upgrades(
                        &w,
                        CountryId(c),
                        "light_tank_chassis_1",
                        "Boundary",
                        None,
                        &modules,
                        &levels
                    )
                    .is_ok()
                );
            }
            for (level, valid) in [(20, true), (21, false)] {
                assert_eq!(
                    aoww_core::sim::equipment_designs::preview_player_design_with_upgrades(
                        &w,
                        CountryId(c),
                        "light_tank_chassis_1",
                        "Maximum",
                        None,
                        &modules,
                        &BTreeMap::from([(upgrade.into(), level)])
                    )
                    .is_ok(),
                    valid
                );
            }
        }
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn player_tank_global_and_land_xp_modifiers_discount_actual_module_and_upgrade_payment() {
        let Some((mut w, c, modules)) = fixture() else { return };
        let levels = BTreeMap::from([("tank_nsb_engine_upgrade".into(), 4)]);
        w.countries.country_mods[c as usize].equipment_upgrade_xp_cost = 0.0;
        w.countries.country_mods[c as usize].land_equipment_upgrade_xp_cost = 0.0;
        let (_, ordinary, _) = aoww_core::sim::equipment_designs::preview_player_design_with_upgrades(
            &w,
            CountryId(c),
            "light_tank_chassis_1",
            "Ordinary",
            None,
            &modules,
            &levels,
        )
        .unwrap();
        w.countries.country_mods[c as usize].equipment_upgrade_xp_cost = -0.25;
        w.countries.country_mods[c as usize].land_equipment_upgrade_xp_cost = -0.25;
        let (_, preview, _) = aoww_core::sim::equipment_designs::preview_player_design_with_upgrades(
            &w,
            CountryId(c),
            "light_tank_chassis_1",
            "Discounted",
            None,
            &modules,
            &levels,
        )
        .unwrap();
        assert_eq!(preview, (ordinary as f64 * 0.5).round() as i32);
        let before = w.experience.army_experience[c as usize];
        let (_, paid) = aoww_core::sim::equipment_designs::create_player_design_with_upgrades(
            &mut w,
            CountryId(c),
            "light_tank_chassis_1",
            "Discounted",
            None,
            &modules,
            &levels,
        )
        .unwrap();
        assert_eq!(paid, preview);
        assert_eq!(w.experience.army_experience[c as usize], before - paid);
        w.countries.country_mods[c as usize].equipment_upgrade_xp_cost = -2.0;
        let (_, free) = aoww_core::sim::equipment_designs::create_player_design(
            &mut w,
            CountryId(c),
            "light_tank_chassis_1",
            "Clamped",
            None,
            &modules,
        )
        .unwrap();
        assert_eq!(free, 0);
        assert_eq!(w.experience.army_experience[c as usize], before - paid);
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn tank_upgrade_xp_is_incremental_and_save_retains_inherited_levels() {
        let Some((mut w, c, modules)) = fixture() else { return };
        if let Some(file) = std::env::var_os("AOWW_TEST_TANK_UPGRADE_SAVE") {
            aoww_core::sim::save_state::save_to(&w, std::path::Path::new(&file)).unwrap();
        }
        let levels = BTreeMap::from([("tank_nsb_engine_upgrade".into(), 4), ("tank_nsb_armor_upgrade".into(), 4)]);
        let (_, base, _) = preview_player_design(&w, CountryId(c), "light_tank_chassis_1", "Base", None, &modules).unwrap();
        let xp = w.experience.army_experience[c as usize];
        let (id, cost) = aoww_core::sim::equipment_designs::create_player_design_with_upgrades(
            &mut w,
            CountryId(c),
            "light_tank_chassis_1",
            "Upgraded",
            None,
            &modules,
            &levels,
        )
        .unwrap();
        assert_eq!(cost, base + 800);
        let original = aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), id).unwrap().plan.clone();
        let (next, paid) = aoww_core::sim::equipment_designs::create_player_design_with_upgrades(
            &mut w,
            CountryId(c),
            "light_tank_chassis_1",
            "Successor",
            Some(id),
            &BTreeMap::new(),
            &BTreeMap::from([("tank_nsb_engine_upgrade".into(), 6), ("tank_nsb_armor_upgrade".into(), 5)]),
        )
        .unwrap();
        assert_eq!(paid, 300);
        assert_eq!(aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), id).unwrap().plan, original);
        let (_, unchanged, _) =
            preview_player_design(&w, CountryId(c), "light_tank_chassis_1", "Copy", Some(next), &BTreeMap::new()).unwrap();
        let (_, lower, _) = aoww_core::sim::equipment_designs::preview_player_design_with_upgrades(
            &w,
            CountryId(c),
            "light_tank_chassis_1",
            "Downgrade",
            Some(next),
            &BTreeMap::new(),
            &BTreeMap::from([("tank_nsb_engine_upgrade".into(), 0)]),
        )
        .unwrap();
        assert_eq!((unchanged, lower), (0, 0));
        assert_eq!(w.experience.army_experience[c as usize], xp - cost - paid);
        let path = aoww_core::testkit::TempSave::new("tank-upgrade");
        aoww_core::sim::save_state::save_to(&w, &path).unwrap();
        let (mut loaded, _, _) = fixture().unwrap();
        aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
        assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
        assert_eq!(
            aoww_core::sim::equipment_designs::equipment_design(&loaded, aoww_types::CountryId(c), next).unwrap().plan.upgrades["tank_nsb_engine_upgrade"],
            6
        );
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn tank_upgrade_original_stats_and_resource_thresholds_are_applied_once() {
        let Some((w, c, modules)) = fixture() else { return };
        let (base, _, _) = preview_player_design(&w, CountryId(c), "light_tank_chassis_1", "Base", None, &modules).unwrap();
        let (engine, _, _) = aoww_core::sim::equipment_designs::preview_player_design_with_upgrades(
            &w,
            CountryId(c),
            "light_tank_chassis_1",
            "Engine",
            None,
            &modules,
            &BTreeMap::from([("tank_nsb_engine_upgrade".into(), 10)]),
        )
        .unwrap();
        let (armor, _, _) = aoww_core::sim::equipment_designs::preview_player_design_with_upgrades(
            &w,
            CountryId(c),
            "light_tank_chassis_1",
            "Armor",
            None,
            &modules,
            &BTreeMap::from([("tank_nsb_armor_upgrade".into(), 15)]),
        )
        .unwrap();
        assert!(engine.stats["maximum_speed"] > base.stats["maximum_speed"]);
        assert!(armor.stats["armor_value"] > base.stats["armor_value"]);
        assert!(armor.stats["breakthrough"] > base.stats["breakthrough"]);
        assert!(engine.stats["reliability"] < base.stats["reliability"]);
        assert!(armor.stats["reliability"] < base.stats["reliability"]);
        assert!(engine.ic_cost > base.ic_cost && armor.ic_cost > base.ic_cost);
        assert_eq!(
            armor.resources[res::STEEL],
            base.resources[res::STEEL] + 1,
            "threshold entries specify total extra resources, not accumulated costs"
        );
        assert_eq!(engine.resources, base.resources);
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn tank_upgrade_production_pauses_and_research_resumes_without_losing_progress() {
        let Some((mut w, c, modules)) = fixture() else { return };
        let (id, _) = aoww_core::sim::equipment_designs::create_player_design_with_upgrades(
            &mut w,
            CountryId(c),
            "light_tank_chassis_1",
            "Research engine",
            None,
            &modules,
            &BTreeMap::from([("tank_nsb_engine_upgrade".into(), 5), ("tank_nsb_armor_upgrade".into(), 5)]),
        )
        .unwrap();
        w.production.production_lines[c as usize].clear();
        aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(c), id, 3, 0.5, Some(12), true).unwrap();
        w.production.production_lines[c as usize][0].efficiency = 800;
        let gate = w.st.tech.techs.iter().position(|t| t.id == "engine_tech_1").unwrap();
        w.research.researched[c as usize][gate] = false;
        let before = w.production.production_lines[c as usize][0];
        assert_eq!(resource_need(&w)[c as usize][..aoww_types::res::LEGACY_N], [0; 6], "no line needs anything (coal is for energy)");
        assert!(
            aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(c), id, 1, 0.0, None, true)
                .unwrap_err()
                .to_string()
                .contains("engine_tech_1")
        );
        aoww_core::testkit::scenarios::production(&mut w);
        let paused = &w.production.production_lines[c as usize][0];
        assert_eq!((paused.progress, paused.efficiency, paused.remaining), (before.progress, before.efficiency, before.remaining));
        w.research.current_research[c as usize][0] = Some((gate as u16, 0, 1));
        aoww_core::sim::world_day::step_day(&mut w);
        assert!(aoww_core::sim::equipment_designs::design_technology_ready(
            &w,
            aoww_types::CountryId(c),
            aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), id).unwrap()
        ));
        assert!(resource_need(&w)[c as usize][res::STEEL] > 0);
        w.research.researched[c as usize][gate] = false;
        w.equipment.equipment_designs[c as usize].iter_mut().find(|d| d.id == id).unwrap().allow_without_tech = true;
        assert!(aoww_core::sim::equipment_designs::design_technology_ready(
            &w,
            aoww_types::CountryId(c),
            aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), id).unwrap()
        ));
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn player_design_preview_creation_derivation_and_save_preserve_original_models() {
        let Some((mut w, c, changes)) = fixture() else { return };
        let before = aoww_core::sim::world_day::checksum(&w);
        let (plan, cost, _) = preview_player_design(&w, CountryId(c), "light_tank_chassis_1", "Player light", None, &changes).unwrap();
        assert!(cost > 100);
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
        if let Some(file) = std::env::var_os("AOWW_TEST_PLAYER_SAVE") {
            aoww_core::sim::save_state::save_to(&w, std::path::Path::new(&file)).unwrap();
        }
        let xp = w.experience.army_experience[c as usize];
        let (id, paid) = aoww_core::sim::equipment_designs::create_player_design(
            &mut w,
            CountryId(c),
            "light_tank_chassis_1",
            "Player light",
            None,
            &changes,
        )
        .unwrap();
        assert_eq!(paid, cost);
        assert_eq!(w.experience.army_experience[c as usize], xp - cost);
        assert_eq!(aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), id).unwrap().plan, plan);
        let original = aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), id).unwrap().clone();
        aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(c), id, 3, 0.5, Some(10), true).unwrap();
        let upgrade = BTreeMap::from([("main_armament_slot".into(), "tank_small_cannon_2".into())]);
        let (next, paid) = aoww_core::sim::equipment_designs::create_player_design(
            &mut w,
            CountryId(c),
            "light_tank_chassis_1",
            "Player light II",
            Some(id),
            &upgrade,
        )
        .unwrap();
        assert_eq!(paid, 100, "the original module explicitly costs 1 XP");
        assert_eq!(aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), id).unwrap().plan, original.plan);
        assert!(!aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), id).unwrap().obsolete);
        assert_eq!(w.production.production_lines[c as usize].last().unwrap().design_id, id);
        assert!(
            aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), next).unwrap().plan.combat_stats().ap_attack
                > original.plan.combat_stats().ap_attack
        );
        let path = aoww_core::testkit::TempSave::new("player-design");
        aoww_core::sim::save_state::save_to(&w, &path).unwrap();
        let (mut loaded, _, _) = fixture().unwrap();
        aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
        assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
        assert_eq!(loaded.experience.army_experience[c as usize], xp - cost - paid);
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
    fn player_design_rejections_are_atomic_and_script_exemption_is_not_inherited() {
        let Some((mut w, c, changes)) = fixture() else { return };
        w.experience.army_experience[c as usize] = 0;
        let before = aoww_core::sim::world_day::checksum(&w);
        assert!(
            aoww_core::sim::equipment_designs::create_player_design(&mut w, CountryId(c), "light_tank_chassis_1", "No XP", None, &changes)
                .unwrap_err()
                .to_string()
                .contains("experience")
        );
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
        w.experience.army_experience[c as usize] = 50_000;
        let (id, _) = aoww_core::sim::equipment_designs::create_player_design(
            &mut w,
            CountryId(c),
            "light_tank_chassis_1",
            "Player light",
            None,
            &changes,
        )
        .unwrap();
        let original = aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), id).unwrap().plan.clone();
        let before = aoww_core::sim::world_day::checksum(&w);
        for (equipment, name, parent, modules) in [
            ("light_tank_chassis_1", "Player light", None, changes.clone()),
            ("light_tank_chassis_1", "Incomplete", None, BTreeMap::from([("main_armament_slot".into(), "empty".into())])),
            ("medium_tank_chassis_1", "Wrong chassis", Some(id), changes.clone()),
            ("light_tank_chassis_1", "Foreign", Some(u32::MAX), changes.clone()),
            ("light_tank_chassis_1", "Illegal gun", None, BTreeMap::from([("main_armament_slot".into(), "tank_medium_howitzer".into())])),
        ] {
            assert!(
                aoww_core::sim::equipment_designs::create_player_design(&mut w, CountryId(c), equipment, name, parent, &modules).is_err()
            );
            assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
        }
        w.equipment.equipment_designs[c as usize].iter_mut().find(|d| d.id == id).unwrap().allow_without_tech = true;
        w.research.researched[c as usize].fill(false);
        let before = aoww_core::sim::world_day::checksum(&w);
        assert!(
            aoww_core::sim::equipment_designs::create_player_design(
                &mut w,
                CountryId(c),
                "light_tank_chassis_1",
                "No inherited exemption",
                Some(id),
                &changes
            )
            .is_err()
        );
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
        w.research.researched[c as usize].fill(true);
        w.equipment.next_design_id = u32::MAX;
        let before = aoww_core::sim::world_day::checksum(&w);
        assert!(
            aoww_core::sim::equipment_designs::create_player_design(
                &mut w,
                CountryId(c),
                "light_tank_chassis_1",
                "Overflow",
                None,
                &changes
            )
            .is_err()
        );
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
        assert_eq!(aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(c), id).unwrap().plan, original);
    }
}
