//! Production conservation, ownership, construction gates and nuclear persistence.
//! These fixtures are written for the user's final combined test run; not yet executed.
use aoww_core::country_ai::BuildingKind;
use aoww_core::country_ai::Project;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::nuclear::NUCLEAR_PROGRESS_SCALE;
use aoww_core::sim::nuclear::NuclearProduction;
use aoww_core::testkit::scenarios::queue_repairs;
use std::collections::BTreeMap;
use std::sync::Arc;

fn world() -> World {
    let mut data = aoww_core::testkit::grid_data(12, 4, &["GER", "POL"], 1, 2);
    for (i, kind) in BuildingKind::REACTORS.into_iter().enumerate() {
        data.buildings.defs.insert(
            kind.vanilla_id().into(),
            aoww_core::buildings::BuildingDef {
                name: kind.vanilla_id().into(),
                base_cost: kind.cost() as i32,
                is_nuclear_reactor: true,
                hide_if_missing_tech: true,
                shares_slots: true,
                state_max: 1,
                level_cap_group: "reactors".into(),
                country_modifiers: BTreeMap::from([
                    ("nuclear_production_factor".into(), if i == 1 { 2.0 } else { 3.0 }),
                    ("thermonuclear_production_factor".into(), if i == 1 { 1.0 } else { 2.0 }),
                ]),
                ..Default::default()
            },
        );
        let t = data.tech.techs.len() as u16;
        let id = format!("test_{}", kind.vanilla_id());
        data.tech.id_to_index.insert(id.clone(), t);
        data.tech.techs.push(aoww_core::tech::Technology {
            id,
            enables_buildings: vec![(kind.vanilla_id().into(), 1)],
            ..Default::default()
        });
    }
    let defaults = aoww_core::modifiers::CountryMods::default();
    let mods = aoww_core::modifiers::CountryMods { nuclear_production: 0.5, thermonuclear_production: 1.0, ..defaults };
    data.tech.techs.push(aoww_core::tech::Technology { id: "test_bombs".into(), country_modifiers: mods, ..Default::default() });
    data.defines.nuclear_production_scale = [10.0; 2];
    aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 4, 0)), &data, WarMode::None, 1.0)
}
fn unlock(w: &mut World, c: usize) {
    w.research.researched[c].fill(true);
    aoww_core::testkit::steps::refresh_country_mods_of(w, c as u16);
}
use aoww_core::testkit::scenarios::change_reactor_levels;
use aoww_core::testkit::scenarios::complete_project;
use aoww_core::testkit::scenarios::damage_reactor;
use aoww_core::testkit::scenarios::repair_reactor;
use aoww_core::testkit::scenarios::tick_nuclear_production;
use aoww_core::testkit::script;

#[test]
fn reactors_need_unlocks_and_share_completed_and_queued_capacity() {
    let mut w = world();
    let kind = BuildingKind::NuclearReactor;
    assert_eq!(aoww_core::country_ai::queueable_levels(&w, 0, 0, 0, kind), 0);
    unlock(&mut w, 0);
    assert_eq!(aoww_core::country_ai::queueable_levels(&w, 0, 0, 0, kind), 1);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::Build { owner: CountryId(0), state: 0, province: 0, kind, count: 2 })],
    );
    assert_eq!(w.production.build_queue[0].iter().filter(|p| p.kind == kind).count(), 1);
    assert_eq!(aoww_core::country_ai::queueable_levels(&w, 0, 0, 0, BuildingKind::HeavyWaterReactor), 0);
    w.production.build_queue[0].clear();
    assert!(complete_project(&mut w, 0, Project { state: 0, kind, ..Default::default() }));
    assert_eq!(aoww_core::country_ai::queueable_levels(&w, 0, 0, 0, BuildingKind::CommercialReactor), 0);
    assert!(!complete_project(&mut w, 0, Project { state: 0, kind: BuildingKind::HeavyWaterReactor, ..Default::default() }));
    assert_eq!(w.strategic.nuclear_reactors.len(), 1);
}

#[test]
fn production_keeps_fractional_carry_and_never_repeats_the_same_day() {
    let mut w = world();
    unlock(&mut w, 0);
    change_reactor_levels(&mut w, 0, BuildingKind::NuclearReactor, 1);
    w.strategic.nuclear_production[0].progress = [NUCLEAR_PROGRESS_SCALE * 9 / 10; 2];
    tick_nuclear_production(&mut w);
    assert_eq!(w.strategic.nuclear_stock[0], [1, 1]);
    assert_eq!(w.strategic.nuclear_production[0].progress, [NUCLEAR_PROGRESS_SCALE / 5, NUCLEAR_PROGRESS_SCALE / 10]);
    let before = aoww_core::sim::world_day::checksum(&w);
    tick_nuclear_production(&mut w);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    w.day += 1;
    tick_nuclear_production(&mut w);
    assert_eq!(w.strategic.nuclear_stock[0], [1, 1]);
    assert_eq!(w.strategic.nuclear_production[0].progress, [NUCLEAR_PROGRESS_SCALE / 2, NUCLEAR_PROGRESS_SCALE * 3 / 10]);
}

#[test]
fn reactors_and_bomb_gates_are_independent_and_carry_survives_a_pause() {
    let mut w = world();
    change_reactor_levels(&mut w, 0, BuildingKind::NuclearReactor, 1);
    tick_nuclear_production(&mut w);
    assert_eq!(w.strategic.nuclear_production[0], NuclearProduction::default());
    unlock(&mut w, 0);
    tick_nuclear_production(&mut w);
    let progress = w.strategic.nuclear_production[0].progress;
    w.day += 1;
    w.research.researched[0].fill(false);
    aoww_core::testkit::steps::refresh_country_mods_of(&mut w, 0);
    tick_nuclear_production(&mut w);
    assert_eq!(w.strategic.nuclear_production[0].progress, progress);
    unlock(&mut w, 0);
    tick_nuclear_production(&mut w);
    assert_eq!(w.strategic.nuclear_production[0].progress[0], NUCLEAR_PROGRESS_SCALE * 6 / 10);
}

#[test]
fn occupation_redirects_output_without_transferring_existing_progress() {
    let mut w = world();
    unlock(&mut w, 0);
    unlock(&mut w, 1);
    change_reactor_levels(&mut w, 0, BuildingKind::NuclearReactor, 1);
    tick_nuclear_production(&mut w);
    let previous = w.strategic.nuclear_production[0].progress;
    w.day += 1;
    for p in w.st.states[0].provinces.clone() {
        w.controller[p as usize] = aoww_types::CountryId(1);
    }
    assert_eq!(w.state_owner[0], 0);
    tick_nuclear_production(&mut w);
    assert_eq!(w.strategic.nuclear_production[0].progress, previous);
    assert_eq!(w.strategic.nuclear_production[1].progress, previous);
    assert!(damage_reactor(&mut w, 0, BuildingKind::NuclearReactor, 1.0));
    assert_eq!(aoww_core::sim::nuclear::nuclear_daily_rate(&w, CountryId(1)), [0.0; 2]);
    assert!(!repair_reactor(&mut w, CountryId(0), 0, BuildingKind::NuclearReactor));
    assert_eq!(queue_repairs(&mut w, 1), 1);
    let project = w.production.build_queue[1].remove(0);
    assert_eq!(aoww_core::sim::special_projects::construction_project_cost(&w, 1, &project), 15_000);
    assert!(complete_project(&mut w, 1, project));
    assert!(aoww_core::sim::nuclear::nuclear_daily_rate(&w, CountryId(1)).iter().all(|r| *r > 0.0));
}

#[test]
fn script_grants_damage_and_removal_preserve_building_identity() {
    let mut w = world();
    let state = w.st.states[0].id;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!(
            "{state} = {{ add_building_construction = {{ type = nuclear_reactor_heavy_water level = 1 instant_build = yes }} damage_building = {{ type = nuclear_reactor_heavy_water damage = 0.5 }} }}"
        )),
        0,
    );
    assert_eq!((w.strategic.nuclear_reactors[0].kind, w.strategic.nuclear_reactors[0].damage_fraction), (1, 500));
    assert_eq!(queue_repairs(&mut w, 0), 1);
    assert_eq!(aoww_core::sim::special_projects::construction_project_cost(&w, 0, &w.production.build_queue[0][0]), 6_250);
    let before = aoww_core::sim::world_day::checksum(&w);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("damage_building = { type = nuclear_reactor_heavy_water state = -1 damage = 1 }"),
        0,
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{state} = {{ remove_building = {{ type = nuclear_reactor_heavy_water level = 1 }} }}")),
        0,
    );
    assert!(w.strategic.nuclear_reactors.is_empty());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "needs installed game data")]
fn installed_reactor_coefficients_and_nuclear_technology_are_loaded() {
    let Some(dir) = aoww_core::testkit::game_dir() else { return };
    let buildings = aoww_core::buildings::load(&dir.join("common/buildings")).unwrap();
    let defines = aoww_core::defines::load(&dir.join("common/defines")).unwrap();
    let tech = aoww_core::tech::load(&dir).unwrap();
    for (kind, cost, output) in [
        (BuildingKind::NuclearReactor, 30_000, 3.0),
        (BuildingKind::HeavyWaterReactor, 25_000, 2.0),
        (BuildingKind::CommercialReactor, 35_000, 3.0),
    ] {
        let def = &buildings.defs[kind.vanilla_id()];
        assert!(def.is_nuclear_reactor && def.shares_slots && def.hide_if_missing_tech);
        assert_eq!((def.base_cost, def.state_max, def.level_cap_group.as_str()), (cost, 1, "reactors"));
        assert_eq!(def.country_modifiers["nuclear_production_factor"], output);
    }
    assert_eq!(defines.nuclear_production_scale, [2555.0; 2]);
    assert_eq!(tech.techs[tech.id_to_index["nukes"] as usize].country_modifiers.nuclear_production, 0.5);
    assert_eq!(tech.techs[tech.id_to_index["thermonuclear_bombs"] as usize].country_modifiers.thermonuclear_production, 1.0);
}
