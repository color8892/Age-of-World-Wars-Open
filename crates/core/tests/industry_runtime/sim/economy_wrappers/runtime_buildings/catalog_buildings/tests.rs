//! Actual native catalog IDs, flags and costs in a small explicit geography fixture.
use crate::sim::Command;
use crate::sim::WarMode;
use crate::testkit::script;
use aoww_core::country_ai::BuildingKind;
use aoww_core::sim::CountryId;
use aoww_core::sim::World;
use aoww_core::sim::test_runtime::direct_state_key_supported;
use aoww_core::testkit::scenarios::refresh_nuclear_supply;
use aoww_core::testkit::scenarios::run_build_queue;
use aoww_core::testkit::scenarios::state_energy_consumption_modifier;
use std::sync::Arc;
fn fixture(with_dam: bool) -> (World, usize, u32) {
    let dir = crate::testkit::game_dir().expect("native building and terrain catalog required, no silent skip");
    let mut data = crate::testkit::grid_data(12, 6, &["GER", "POL"], 2, 2);
    data.buildings = crate::buildings::load(&dir.join("common/buildings")).unwrap();
    data.terrain = crate::terrain::load(&dir.join("common/terrain")).unwrap();
    let state = 0;
    let province = data.states[state].provinces[0];
    if with_dam {
        data.states[state].catalog_buildings.push((province, "dam".into(), 1, None));
    }
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 6, 0)), &data, WarMode::None, 1.0);
    w.production.build_manual.fill(true);
    w.focus.manual.fill(true);
    w.production.production_manual.fill(true);
    refresh_nuclear_supply(&mut w);
    (w, state, province)
}
fn effect(w: &mut World, state: usize, text: &str) {
    crate::script::effect_dispatch::run_effects(
        w,
        &script(&format!("{}={{{text}}}", w.st.states[state].id)),
        crate::sim::world_map_state::state_holder(w, state),
    );
}
fn full(w: &World) -> Vec<u8> {
    let path = crate::testkit::TempSave::new("catalog-building");
    crate::sim::save_state::save_to(w, &path).unwrap();
    crate::save::read(&path).unwrap()
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "actual native building/terrain metadata required")]
fn native_catalog_generic_build_and_repair_have_actual_paid_progress_and_caps() {
    let (mut base, state, province) = fixture(false);
    let owner = crate::sim::world_map_state::state_holder(&base, state);
    let def = &base.st.buildings.defs["fuel_silo"];
    assert!(def.is_buildable && def.base_cost_known && def.shares_slots);
    assert!(!def.hide_if_missing_tech, "actual native fuel_silo has no technology admission gate");
    assert_eq!(def.base_cost, 5000);
    let _ = crate::sim::world_commands::apply_commands(
        &mut base,
        &[Command::Economy(crate::sim::EconomyCommand::QueueCatalogConstruction {
            owner: CountryId(owner),
            state: state as u32,
            province: 0,
            building: "fuel_silo".into(),
            repair: false,
            count: 1,
        })],
    );
    assert_eq!(base.buildings.catalog_construction.len(), 1);
    let mut changed = base.clone();
    effect(&mut changed, state, "add_state_modifier={modifier={state_production_speed_fuel_silo_factor=1}}");
    run_build_queue(&mut base, owner, 100);
    run_build_queue(&mut changed, owner, 100);
    assert!(base.buildings.catalog_construction[0].progress > 0);
    assert_eq!(changed.buildings.catalog_construction[0].progress, base.buildings.catalog_construction[0].progress * 2);
    // A paid completion materializes actual stock, and then real damage creates
    // work for the shared native repair action rather than a parallel map value.
    let cost = crate::sim::catalog_buildings::catalog_project_cost(&changed, &changed.buildings.catalog_construction[0]).unwrap();
    changed.buildings.catalog_construction[0].progress = cost - 1;
    run_build_queue(&mut changed, owner, 100);
    assert!(changed.buildings.catalog_construction.is_empty());
    assert_eq!(crate::sim::catalog_buildings::catalog_existing_levels(&changed, state, 0, "fuel_silo"), 1);
    effect(&mut changed, state, "damage_building={type=fuel_silo damage=.5}");
    assert_eq!(changed.buildings.catalog_buildings.iter().find(|r| r.id == "fuel_silo").unwrap().damage_milli, 500);
    assert_eq!(
        crate::country_ai::unqueued_repair_levels(&changed, owner),
        1,
        "generic-only damage enables the actual shared repair action"
    );
    let _ = crate::sim::world_commands::apply_commands(
        &mut changed,
        &[Command::Economy(crate::sim::EconomyCommand::QueueRepairs { owner: CountryId(owner) })],
    );
    assert_eq!(changed.buildings.catalog_construction.len(), 1);
    assert!(changed.buildings.catalog_construction[0].repair);
    assert_eq!(crate::country_ai::unqueued_repair_levels(&changed, owner), 0, "already queued generic damage is not offered twice");
    let mut zero = changed.clone();
    effect(&mut changed, state, "add_state_modifier={modifier={state_repair_speed_fuel_silo_factor=1}}");
    run_build_queue(&mut zero, owner, 100);
    run_build_queue(&mut changed, owner, 100);
    assert!(zero.buildings.catalog_construction[0].progress > 0);
    assert_eq!(changed.buildings.catalog_construction[0].progress, zero.buildings.catalog_construction[0].progress * 2);
    let physical_forts = changed.buildings.land_forts.clone();
    let native = changed.st.terrain_building_limits["plains"]["bunker"];
    assert_eq!(crate::country_ai::queueable_levels(&changed, owner, state as u32, province, BuildingKind::LandFort), native);
    effect(
        &mut changed,
        state,
        "add_state_modifier={modifier={state_bunker_max_level_terrain_limit=1 state_bunker_plains_max_level_terrain_limit=1}}",
    );
    assert_eq!(crate::country_ai::queueable_levels(&changed, owner, state as u32, province, BuildingKind::LandFort), (native + 2).min(10));
    assert_eq!(changed.buildings.land_forts, physical_forts);
    assert!(!direct_state_key_supported(&changed, "state_fuel_silo_invented_terrain_max_level_terrain_limit"));
    assert!(!direct_state_key_supported(&changed, "state_production_speed_invented_building_factor"));
    assert!(
        !direct_state_key_supported(&changed, "state_production_speed_dam_spawn_factor"),
        "a graphical marker with no physical construction source is not a supported building modifier target"
    );
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "actual native fixed-building flags and costs required")]
fn native_two_factory_reward_respects_already_queued_slots() {
    let (mut w, state, _) = fixture(false);
    let owner = crate::sim::world_map_state::state_holder(&w, state);
    let kind = BuildingKind::CivilFactory;
    w.buildings.state_civ[state] = 3;
    let free = crate::country_ai::queueable_levels(&w, owner, state as u32, 0, kind);
    assert!(free >= 3);
    w.buildings.state_mil[state] += free - 3;
    effect(&mut w, state, "add_building_construction={type=industrial_complex level=2}");
    assert_eq!(w.production.build_queue[owner as usize].len(), 2);
    assert_eq!(crate::country_ai::queueable_levels(&w, owner, state as u32, 0, kind), 1);
    let before = full(&w);
    effect(&mut w, state, "add_building_construction={type=industrial_complex level=2 instant_build=yes}");
    assert!(full(&w) == before, "an over-cap reward must not apply even one level");
    effect(&mut w, state, "add_building_construction={type=industrial_complex level=1 instant_build=yes}");
    assert_eq!(w.buildings.state_civ[state], 4);
    effect(
        &mut w,
        state,
        "add_extra_state_shared_building_slots=2 add_building_construction={type=industrial_complex level=2 instant_build=yes}",
    );
    assert_eq!(w.buildings.state_civ[state], 6);
    assert_eq!(w.production.build_queue[owner as usize].len(), 2);
    assert_eq!(crate::country_ai::queueable_levels(&w, owner, state as u32, 0, kind), 0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "actual native fixed-building flags and costs required")]
fn native_script_province_selection_is_bounded_and_atomic() {
    let (mut w, state, site) = fixture(false);
    let second = w.st.states[state].provinces[1];
    let foreign = w.st.states[1].provinces[0];
    let original = full(&w);
    effect(&mut w, state, &format!("add_building_construction={{type=naval_base province={foreign} level=10 instant_build=yes}}"));
    assert!(full(&w) == original, "a stale state reference must not redirect the award");
    let before = w.buildings.land_forts[site as usize];
    effect(&mut w, state, &format!("add_building_construction={{type=bunker province={{id={site} id={site}}} level=1 instant_build=yes}}"));
    assert_eq!(w.buildings.land_forts[site as usize], before + 1);
    let previous = full(&w);
    for spec in [
        "".to_string(),
        "unexpected=yes".into(),
        format!("all_provinces=yes id={site}"),
        format!("id={site} id=999999"),
        format!("id={site} limit_to_border=yes"),
        "all_provinces=yes limit_to_victory_point > invalid".into(),
        "all_provinces=yes limit_to_victory_point=yes limit_to_victory_point > 2".into(),
        "all_provinces=yes limit_to_border=no".into(),
        "all_provinces=yes limit_to_border_country=UNKNOWN".into(),
        "all_provinces=yes limit_to_border_country=GER limit_to_border_country=POL".into(),
    ] {
        effect(&mut w, state, &format!("add_building_construction={{type=bunker province={{{spec}}} level=1 instant_build=yes}}"));
        assert!(full(&w) == previous, "invalid selector changed the world: {spec}");
    }
    let other = w.buildings.land_forts[second as usize];
    w.buildings.land_forts[second as usize] = 10;
    let capped = full(&w);
    let owner = CountryId(crate::sim::world_map_state::state_holder(&w, state));
    let reason = aoww_core::sim::test_runtime::scripted_catalog_construction(&mut w, owner, state, second, "bunker", 1, true).unwrap_err();
    for field in ["requested=1", "available=0", "existing=10", "queued=0"] {
        assert!(reason.contains(field), "{reason}");
    }
    effect(
        &mut w,
        state,
        &format!("add_building_construction={{type=bunker province={{id={site} id={second}}} level=1 instant_build=yes}}"),
    );
    assert!(full(&w) == capped, "late refusal must roll back the first province");
    w.buildings.land_forts[second as usize] = other;
    effect(&mut w, state, "add_building_construction={type=bunker province={all_provinces=yes} level=1 instant_build=yes}");
    assert_eq!(w.buildings.land_forts[site as usize], before + 2);
    assert_eq!(w.buildings.land_forts[second as usize], other + 1);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "native provincial building definition required")]
fn native_script_filters_use_live_points_and_national_borders() {
    let (mut w, _, _) = fixture(false);
    // State 1 spans columns 4..6. Column 3 belongs to the same country, 7 to its neighbour.
    let state = 1;
    let apply = |w: &mut World, filter: &str| {
        effect(
            w,
            state,
            &format!("add_building_construction={{type=bunker province={{all_provinces=yes {filter}}} level=1 instant_build=yes}}"),
        );
    };
    aoww_core::testkit::scenarios::add_victory_points(&mut w, 6, 6);
    apply(&mut w, "limit_to_victory_point > 5");
    assert_eq!(&w.buildings.land_forts[4..=6], &[0, 0, 1]);
    apply(&mut w, "limit_to_victory_point=yes");
    assert_eq!(&w.buildings.land_forts[4..=6], &[1, 0, 2]);
    apply(&mut w, "limit_to_border=yes limit_to_victory_point=yes");
    assert_eq!(&w.buildings.land_forts[4..=6], &[1, 0, 3]);
    assert_eq!(w.buildings.land_forts[18], 0);
    apply(&mut w, "limit_to_border=yes");
    assert_eq!(&w.buildings.land_forts[16..=18], &[0, 0, 1]);
    apply(&mut w, "limit_to_border_country=GER");
    assert_eq!(&w.buildings.land_forts[16..=18], &[0, 0, 1]);
    apply(&mut w, "limit_to_border_country=POL");
    assert_eq!(&w.buildings.land_forts[16..=18], &[0, 0, 2]);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "native tagged building variants required")]
fn tagged_damage_only_targets_present_variants_at_the_selected_site() {
    let (mut w, state, province) = fixture(true);
    let other = w.st.states[state].provinces[1];
    let damage = |w: &mut World, p| {
        effect(w, state, &format!("damage_building={{tags=dam_building province={p} damage=1 repair_speed_modifier=-0.8}}"));
    };
    let before = full(&w);
    damage(&mut w, other);
    assert!(full(&w) == before);
    damage(&mut w, province);
    let row = w.buildings.catalog_buildings.iter().find(|r| r.province == province && r.id == "dam").unwrap();
    assert_eq!((row.damage_milli, row.repair_speed_millionths), (1000, -800_000));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "actual native fixed-building flags and costs required")]
fn native_fixed_dam_requires_proven_location_and_supports_paid_repair_without_unlocking_new_sites() {
    let (mut w, state, province) = fixture(true);
    let owner = crate::sim::world_map_state::state_holder(&w, state);
    let def = &w.st.buildings.defs["dam"];
    assert!(!def.is_buildable && def.base_cost_known);
    assert_eq!(crate::sim::catalog_buildings::catalog_existing_levels(&w, state, province, "dam"), 1);
    assert!(
        crate::sim::catalog_buildings::catalog_construction_check(&w, CountryId(owner), state, province, "dam", false).is_err(),
        "a modifier does not unlock a source-marked fixed building"
    );
    let before = full(&w);
    let other = w.st.states[state].provinces[1];
    effect(&mut w, state, &format!("add_building_construction={{type=dam province={other} level=1 instant_build=yes}}"));
    assert!(full(&w) == before, "unproven fixed site never manufactures a dam");
    let full_energy = state_energy_consumption_modifier(&w, CountryId(owner), state).unwrap();
    effect(&mut w, state, &format!("damage_building={{type=dam province={province} damage=.5 repair_speed_modifier=-.5}}"));
    let damaged_energy = state_energy_consumption_modifier(&w, CountryId(owner), state).unwrap();
    assert_ne!(damaged_energy, full_energy, "the real physical building modifier loses half its working stock");
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::QueueStateRepairs { owner: CountryId(owner), state: state as u16 })],
    );
    assert_eq!(w.buildings.catalog_construction.len(), 1);
    let mut zero = w.clone();
    effect(&mut w, state, "add_state_modifier={modifier={state_repair_speed_dam_factor=1}}");
    run_build_queue(&mut zero, owner, 100);
    run_build_queue(&mut w, owner, 100);
    assert!(w.buildings.catalog_construction[0].progress > zero.buildings.catalog_construction[0].progress);
    let cost = crate::sim::catalog_buildings::catalog_project_cost(&w, &w.buildings.catalog_construction[0]).unwrap();
    w.buildings.catalog_construction[0].progress = cost - 1;
    run_build_queue(&mut w, owner, 100);
    assert_eq!(w.buildings.catalog_buildings.iter().find(|r| r.id == "dam").unwrap().damage_milli, 0);
    assert_eq!(state_energy_consumption_modifier(&w, CountryId(owner), state).unwrap(), full_energy);
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "actual native catalog construction budget required")]
fn native_catalog_and_typed_projects_share_one_factory_budget_and_formal_queue_identity() {
    let (mut w, state, _) = fixture(false);
    let owner = crate::sim::world_map_state::state_holder(&w, state);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Economy(crate::sim::EconomyCommand::Build {
                owner: CountryId(owner),
                state: state as u32,
                province: 0,
                kind: BuildingKind::CivilFactory,
                count: 1,
            }),
            Command::Economy(crate::sim::EconomyCommand::QueueCatalogConstruction {
                owner: CountryId(owner),
                state: state as u32,
                province: 0,
                building: "fuel_silo".into(),
                repair: false,
                count: 2,
            }),
        ],
    );
    assert_eq!(w.production.build_queue[owner as usize].len(), 1);
    assert_eq!(w.buildings.catalog_construction.len(), 2);
    // Exact free-factory input is chosen to fund the typed project alone.
    let available = (1..100)
        .find(|&civ| {
            crate::country_ai::construction_free_factories(&w, owner, civ) > 0
                && crate::country_ai::construction_free_factories(&w, owner, civ) <= crate::country_ai::MAX_FACTORIES_PER_PROJECT
        })
        .unwrap();
    run_build_queue(&mut w, owner, available);
    assert!(w.production.build_queue[owner as usize][0].progress > 0);
    assert!(w.buildings.catalog_construction.iter().all(|p| p.progress == 0), "same factories cannot also fund catalog work");
    w.buildings.catalog_construction[0].progress = 7;
    w.buildings.catalog_construction[1].progress = 9;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::MoveCatalogConstruction { owner: CountryId(owner), index: 1, up: true })],
    );
    assert_eq!(w.buildings.catalog_construction[0].progress, 9);
    let foreign = if owner == 0 { 1 } else { 0 };
    let before = full(&w);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::CancelCatalogConstruction { owner: CountryId(foreign), index: 0 })],
    );
    assert!(full(&w) == before);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::CancelCatalogConstruction { owner: CountryId(owner), index: 0 })],
    );
    assert_eq!(w.buildings.catalog_construction.len(), 1);
    assert_eq!(w.buildings.catalog_construction[0].progress, 7);
    assert!(crate::sim::catalog_buildings::catalog_building_rows(&w, foreign).is_empty());
    assert!(!crate::sim::catalog_buildings::catalog_building_rows(&w, owner).is_empty());
    let bytes = full(&w);
    let mut resumed = w.clone();
    crate::testkit::load_complete(&mut resumed, bytes.clone()).unwrap();
    assert!(full(&resumed) == bytes);
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    one.install(|| crate::sim::world_day::step_day(&mut w));
    eight.install(|| crate::sim::world_day::step_day(&mut resumed));
    assert_eq!(crate::sim::world_day::checksum(&w), crate::sim::world_day::checksum(&resumed));
    assert!(full(&w) == full(&resumed));
}

#[test]
fn instant_infrastructure_respects_existing_levels_and_queue() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    let state = 0;
    let holder = crate::sim::world_map_state::state_holder(&w, state);
    let sites = w.st.states[state].provinces.clone();
    assert!(!sites.is_empty());
    for &p in &sites {
        Arc::make_mut(&mut w.st).infra[p as usize] = 3;
        w.buildings.infra_bonus[p as usize] = 0;
    }
    let failures = w.event_queue.script_reward_failures.clone();
    let grant = "add_building_construction={type=infrastructure level=5 instant_build=yes}";
    w.production.build_queue[holder as usize].push(crate::country_ai::Project {
        state: 0,
        kind: BuildingKind::Infrastructure,
        ..Default::default()
    });
    effect(&mut w, state, grant);
    effect(&mut w, state, grant);
    assert_eq!(w.production.build_queue[holder as usize].len(), 1);
    for &p in &sites {
        assert_eq!(w.buildings.infra_bonus[p as usize], 1);
    }
    w.production.build_queue[holder as usize].clear();
    effect(&mut w, state, grant);
    effect(&mut w, state, grant);
    for &p in &sites {
        assert_eq!(w.buildings.infra_bonus[p as usize], 2);
    }
    assert_eq!(w.event_queue.script_reward_failures, failures);
}

#[test]
fn instant_state_and_hub_rewards_are_idempotent_at_capacity() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    let state = 0;
    let site = w.st.states[state].provinces.iter().copied().find(|&p| p > 0).unwrap();
    Arc::make_mut(&mut w.st).hub[site as usize] = true;
    w.buildings.state_anti_air[state] = 1;
    let failures = w.event_queue.script_reward_failures.clone();
    for _ in 0..2 {
        effect(&mut w, state, "add_building_construction={type=anti_air_building level=5 instant_build=yes}");
        effect(&mut w, state, &format!("add_building_construction={{type=supply_node province={site} level=1 instant_build=yes}}"));
        assert_eq!(w.buildings.state_anti_air[state], 5);
        assert_eq!(crate::sim::catalog_buildings::catalog_existing_levels(&w, state, site, "supply_node"), 1);
        assert_eq!(w.event_queue.script_reward_failures, failures);
    }
    effect(&mut w, state, &format!("add_building_construction={{type=supply_node province={site} level=2 instant_build=yes}}"));
    assert_ne!(w.event_queue.script_reward_failures, failures);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires original map splits and landmark definitions")]
fn split_sites_and_repeated_landmark_swaps_preserve_exact_stock() {
    let (mut w, _) = crate::testkit::real_world(WarMode::None).unwrap();
    let capped = crate::script::state_by_id(&w, 146).unwrap();
    w.buildings.land_forts[9105] = 2;
    for _ in 0..2 {
        effect(&mut w, capped, "add_building_construction={type=bunker province=9105 level=3 instant_build=yes}");
        assert_eq!(w.buildings.land_forts[9105], 4);
    }
    let legacy = crate::script::state_by_id(&w, 335).unwrap();
    for site in [7381usize, 4608] {
        let previous = w.buildings.land_forts[site];
        effect(&mut w, legacy, &format!("add_building_construction={{type=bunker level=2 province={site} instant_build=yes}}"));
        assert_eq!(w.buildings.land_forts[site], previous + 2);
        let mut contested = w.clone();
        contested.controller[site] = CountryId::NONE;
        effect(&mut contested, legacy, &format!("add_building_construction={{type=bunker level=1 province={site} instant_build=yes}}"));
        assert_eq!(contested.buildings.land_forts[site], previous + 2);
        effect(&mut w, legacy, &format!("add_building_construction={{state=335 type=bunker level=1 province={site} instant_build=yes}}"));
        assert_eq!(w.buildings.land_forts[site], previous + 2);
    }
    let s = crate::script::state_by_id(&w, 1035).unwrap();
    let a = "landmark_nanjing_presidential_palace";
    let b = "landmark_nanjing_presidential_palace_gen";
    let stock = |w: &World, id: &str| crate::sim::catalog_buildings::catalog_existing_levels(w, s, 11913, id);
    assert_eq!((stock(&w, a), stock(&w, b)), (1, 0));
    for (from, to) in [(a, b), (b, a), (a, b)] {
        effect(
            &mut w,
            s,
            &format!(
                "remove_building={{type={from} level=1 province=11913}} add_building_construction={{type={to} level=1 province=11913 instant_build=yes}}"
            ),
        );
        assert_eq!((stock(&w, from), stock(&w, to)), (0, 1));
    }
    assert!(!full(&w).is_empty());
}
