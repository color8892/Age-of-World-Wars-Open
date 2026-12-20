//! Query/view-asserting tests extracted from `aoww-core` land and root sim test files.

use aoww_commands::{ArmyCommand, Command};
use aoww_core::sim::{AirWing, ArmyAbilityScope, CountryId, DivisionTemplate, WarMode};
use aoww_core::testkit::{script, world, world_bytes};
use aoww_world::types::{AirMission, AirWingType};
use std::sync::Arc;

#[test]
fn captured_army_leaders_raids_queries_project_and_filter_targets() {
    let (mut w, _) = world(WarMode::None);
    w.wars.declare(0, 1);
    let prov = w.capital[1].raw();
    let chars = Arc::make_mut(&mut w.people.character_data);
    w.people.captured_army_leaders.resize_with(2, Default::default);
    for (idx, name) in ["test_border_general_0", "test_border_general_1"].into_iter().enumerate() {
        let ch = chars.characters.len() as u32;
        chars.by_id.insert(name.into(), ch);
        chars.characters.push(aoww_core::characters::Character {
            id: name.into(),
            leader: Some(aoww_core::characters::Leader { rank: "corps_commander".into(), ..Default::default() }),
            ..Default::default()
        });
        w.people.characters[0].insert(name.into());
        let cap = &mut w.people.captured_army_leaders[idx];
        cap.id = (idx + 1) as u64;
        cap.character = ch;
        cap.owner = 0;
        cap.captor = 1;
        cap.province = prov;
    }
    w.buildings.state_air_base[0] = 1;
    let st = Arc::make_mut(&mut w.st);
    st.raids = Arc::new(
        aoww_core::raids::RaidData::from_texts(
            &["categories = { rescue = {} }"],
            &["types = { rescue = { category = rescue target_type = { captured_army_leader = yes } starting_point = { building_types = { air_base } } unit_requirements = { battalion_types = { infantry = { min = 1 } } } } }"],
        )
        .unwrap(),
    );

    let div = w.divisions.iter_mut().find(|d| d.owner == 0).unwrap();
    let unit_id = div.id;
    let source = w.capital[0].raw();
    div.loc = source;
    div.strength = aoww_core::sim::FULL;
    w.training_state.templates[0][div.template_id as usize].infantry_battalions = 3;

    let before = aoww_core::sim::world_day::checksum(&w);
    let targets = crate::query::raids::captured_leader_targets(&aoww::query::RULES, &w, 0, "rescue").unwrap();
    assert_eq!(targets.len(), 2);
    assert_eq!(targets[0].province, targets[1].province);
    assert_ne!(targets[0].character, targets[1].character);
    assert!(crate::query::raids::targets(&aoww::query::RULES, &w, 0, "rescue").unwrap().is_empty());
    let command =
        crate::query::raids::create_captured_leader_command(&aoww::query::RULES, &w, 0, "rescue", 1, 2, source, "division", unit_id, 0)
            .unwrap();
    assert!(matches!(command, Command::Operations(_)));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(
        crate::query::raids::create_captured_leader_command(&aoww::query::RULES, &w, 0, "rescue", 0, 999, source, "division", unit_id, 0)
            .is_err()
    );

    let hidden_ch = targets[0].character;
    Arc::make_mut(&mut w.people.character_data).characters[hidden_ch as usize].leader.as_mut().unwrap().visible =
        Some(script("always = no"));
    assert!(
        crate::query::raids::captured_leader_targets(&aoww::query::RULES, &w, 0, "rescue")
            .unwrap()
            .iter()
            .all(|t| t.character != hidden_ch)
    );
}

#[test]
fn energy_output_snapshots_reflect_powered_output_and_skip_unrelated_eval() {
    let (mut w, _) = world(WarMode::None);
    w.countries.country_mods[0].factory_powered_output = 0.125;
    let before = world_bytes(&w);
    let snapshot = crate::query::take_snapshot_for(&aoww::query::RULES, &w, Some(0));
    assert_eq!(snapshot.build_free, aoww_core::country_ai::construction_free_factories(&w, 0, aoww_core::sim::trade::economy(&w)[0].1));
    assert_eq!(crate::query::take_snapshot(&aoww::query::RULES, &w).output_mult[0], 1.125);
    assert_eq!(world_bytes(&w), before);
}

#[test]
fn focus_selection_error_returns_none_when_resolved() {
    let (w, _) = world(WarMode::None);
    let before = world_bytes(&w);
    assert_eq!(crate::query::app::focus_selection_error(&w, 0), None);
    assert_eq!(world_bytes(&w), before);
}

#[test]
fn kamikaze_country_rule_gates_air_wing_missions_menu() {
    let (mut w, _) = world(WarMode::None);
    w.air.wings.clear();
    let wing = 910u32;
    w.air.wings.push(AirWing { id: wing, owner: 0, base_state: 0, wing_type: AirWingType::Fighter, count: 10, ..Default::default() });
    assert!(
        !crate::query::presentation::air_wing_missions(&aoww::query::RULES, &w, wing)
            .iter()
            .any(|&(id, m)| id == 12 && m == AirMission::NavalKamikaze)
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_rule = { can_use_kamikaze_pilots = yes }"), 0);
    assert!(
        crate::query::presentation::air_wing_missions(&aoww::query::RULES, &w, wing)
            .iter()
            .any(|&(id, m)| id == 12 && m == AirMission::NavalKamikaze)
    );
}

#[test]
fn logistics_runtime_query_is_pure_and_foreign_added_buildings_are_hidden() {
    let (mut w, _) = world(WarMode::None);
    let prov = w.capital[0].raw();
    w.buildings.state_air_base[0] = 0;
    w.logistics.logistics_buildings.resize_with(1, Default::default);
    w.logistics.logistics_buildings[0].province = prov;
    w.logistics.logistics_buildings[0].naval_extra = 1;
    let before = aoww_core::sim::world_day::checksum(&w);
    let own = crate::query::logistics::panel(&aoww::query::RULES, &w, 0);
    assert!(own.buildings.iter().any(|b| b.province == prov && b.added_port_levels == 1));
    assert!(!crate::query::logistics::panel(&aoww::query::RULES, &w, 1).buildings.iter().any(|b| b.province == prov));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

#[test]
fn ability_query_preflight_are_pure_and_show_only_owned_actual_commands() {
    let (mut w, _) = world(WarMode::None);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).border_war_traits).abilities.entry("glider_planes".into()).or_default();
    w.army_command.armies.clear();
    w.army_command.army_groups.clear();
    w.experience.command_power.fill(100_000);
    let div_id = w.divisions.iter().find(|d| d.owner == 0).unwrap().id;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Army(ArmyCommand::CreateArmy { owner: CountryId(0), name: "Home Army".into() }),
            Command::Army(ArmyCommand::CreateArmyGroup { owner: CountryId(0), name: "Home Group".into() }),
            Command::Army(ArmyCommand::CreateArmy { owner: CountryId(1), name: "Foreign Army".into() }),
        ],
    );
    let army = w.army_command.armies.iter().find(|a| a.owner == 0).unwrap().id;
    let group = w.army_command.army_groups.iter().find(|g| g.owner == 0).unwrap().id;
    w.divisions.iter_mut().find(|d| d.id == div_id).unwrap().army = army as u16;
    w.army_command.armies.iter_mut().find(|a| a.id == army).unwrap().divisions.push(div_id);
    w.army_command.army_groups.iter_mut().find(|g| g.id == group).unwrap().armies.push(army);
    let before = world_bytes(&w);
    let view = crate::query::army_abilities::panel(&aoww::query::RULES, &w, 0);
    assert_eq!(view.scopes.len(), 2);
    assert_eq!(
        view.scopes.iter().map(|s| (s.kind.as_str(), s.id, s.battalions)).collect::<Vec<_>>(),
        [("army", army, 12), ("group", group, 12)]
    );
    assert!(
        crate::query::army_abilities::activate_command(&aoww::query::RULES, &w, 1, ArmyAbilityScope::Army(army), "glider_planes").is_err()
    );
    assert_eq!(world_bytes(&w), before);
}

#[test]
fn light_tank_recon_designer_has_an_independent_mutually_exclusive_choice() {
    let mut t = DivisionTemplate::standard_infantry();
    t.recon = false;
    t.support_extra = 1 << 9;
    assert!(t.support_selection_valid());
    assert!(crate::query::designers::division_support_enabled(&t, 12));
    assert!(!crate::query::designers::division_toggle_support(&mut t, 2));
    assert!(!crate::query::designers::division_toggle_support(&mut t, 11));
    assert!(crate::query::designers::division_toggle_support(&mut t, 12));
    assert!(crate::query::designers::division_toggle_support(&mut t, 11));
    assert!(!crate::query::designers::division_toggle_support(&mut t, 12));
}

#[test]
fn railway_conversion_cooldown_and_supply_snapshot_stay_pure() {
    let (mut w, _) = world(WarMode::None);
    let p = w.capital[0].index();
    w.logistics.railway_conversion_cooldown[p] = 7;
    let before = world_bytes(&w);
    let snap = crate::query::take_snapshot_for(&aoww::query::RULES, &w, Some(0));
    assert_eq!(snap.railway_conversion_cooldown[p], 7);
    assert_eq!(snap.supply[p], w.supply[p]);
    assert_eq!(snap.supply_ratio[p], w.logistics.supply_ratio[p]);
    assert_eq!(world_bytes(&w), before);
}

#[test]
fn tank_chassis_query_lists_flame_chassis_types() {
    let (mut w, _) = world(WarMode::None);
    let temp = std::env::temp_dir();
    let root = temp.join(format!("aoww-query-tank-{}", std::process::id()));
    let eq_dir = root.join("common/units/equipment");
    std::fs::create_dir_all(eq_dir.join("modules")).unwrap();
    std::fs::write(
        eq_dir.join("models.txt"),
        r#"
            equipments = {
                medium_tank_chassis = { is_archetype=yes type=armor build_cost_ic=10 hardness=.8 resources={steel=1}
                    module_slots={ gun={required=yes allowed_module_categories={gun}} } default_modules={gun=basic_gun} }
                medium_tank_chassis_1 = { archetype=medium_tank_chassis year=1938 }
            }
            duplicate_archetypes = {
                medium_tank_flame_chassis = { archetype=medium_tank_chassis type={armor flame} }
            }"#,
    )
    .unwrap();
    std::fs::write(
        eq_dir.join("modules/guns.txt"),
        r#"equipment_modules={ basic_gun={category=gun add_stats={build_cost_ic=1 soft_attack=10}} }"#,
    )
    .unwrap();
    Arc::make_mut(&mut w.st).equipment = Arc::new(aoww_core::equipment::load(&eq_dir).unwrap());
    std::fs::remove_dir_all(root).unwrap();
    let q = crate::query::designers::DesignerQueries::new(&w, 0);
    assert!(q.tank_chassis().contains(&"medium_tank_flame_chassis_1".into()));
}

#[test]
fn unit_fuel_logistics_panel_hides_foreign_and_zeroes_inactive_rows() {
    let (mut w, _) = world(WarMode::None);
    w.divisions.clear();
    w.naval.fleet_registry.fleets.clear();
    w.logistics.unit_fuel_buffers.resize_with(2, Default::default);
    w.logistics.unit_fuel_buffers[0].owner = 0;
    w.logistics.unit_fuel_buffers[0].branch = 0;
    w.logistics.unit_fuel_buffers[0].id = 1;
    w.logistics.unit_fuel_buffers[0].capacity_micro = 400_000;
    w.logistics.unit_fuel_buffers[0].transferred_micro = 400_000;
    w.logistics.unit_fuel_buffers[0].stored_micro = 400_000;
    w.logistics.unit_fuel_buffers[1].owner = 0;
    w.logistics.unit_fuel_buffers[1].branch = 1;
    w.logistics.unit_fuel_buffers[1].id = 2;
    w.logistics.unit_fuel_buffers[1].capacity_micro = 200_000;
    w.logistics.unit_fuel_buffers[1].transferred_micro = 200_000;
    w.logistics.unit_fuel_buffers[1].stored_micro = 200_000;
    let before = aoww_core::sim::world_day::checksum(&w);
    let panel = crate::query::logistics::panel(&aoww::query::RULES, &w, 0);
    assert_eq!(panel.fuel.len(), 2);
    assert!(crate::query::logistics::panel(&aoww::query::RULES, &w, 1).fuel.is_empty());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);

    for row in &mut w.logistics.unit_fuel_buffers {
        row.consumed_micro = row.transferred_micro;
        row.stored_micro = 0;
    }
    assert!(crate::query::logistics::panel(&aoww::query::RULES, &w, 0).fuel.iter().all(|r| !r.active && r.stored_micro == 0));
}
