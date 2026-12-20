//! `set_technology` accepts boolean aliases and binary 0/1 levels, while
//! rejecting malformed blocks atomically and refreshing derived consumers.
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::FULL;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::equipment_designs::EquipmentDesign;
use aoww_core::sim::equipment_designs::grant_equipment_design;
use aoww_core::sim::res;
use aoww_core::tech::TechData;
use aoww_core::tech::Technology;
use aoww_core::testkit::scenarios::resource_need;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use aoww_core::testkit::scenarios::full_aircraft_batch_properties_valid;
use aoww_core::testkit::script;

fn fixture() -> (World, aoww_core::game_data::GameData) {
    let mut data = aoww_core::testkit::grid_data(12, 6, &["GER", "POL"], 0, 0);
    let mut alpha_mods = aoww_core::modifiers::CountryMods::default();
    alpha_mods.add("land_reinforce_rate", 0.13);
    let mut beta_mods = aoww_core::modifiers::CountryMods::default();
    beta_mods.add("land_reinforce_rate", 0.17);
    let techs = vec![
        Technology {
            id: "level_alpha".into(),
            research_cost: 100.0,
            research_speed: 0.10,
            factory_output: 0.20,
            civ_speed: 0.30,
            soft_attack: 0.04,
            hard_attack: 0.05,
            defense: 0.06,
            country_modifiers: alpha_mods,
            ..Default::default()
        },
        Technology {
            id: "level_beta".into(),
            research_cost: 100.0,
            research_speed: 0.25,
            factory_output: 0.15,
            civ_speed: 0.12,
            soft_attack: 0.07,
            hard_attack: 0.08,
            defense: 0.09,
            country_modifiers: beta_mods,
            ..Default::default()
        },
    ];
    data.tech = TechData { id_to_index: techs.iter().enumerate().map(|(i, t)| (t.id.clone(), i as u16)).collect(), techs };
    for history in &mut data.history {
        history.technologies.clear();
        history.research_slots = 1;
    }
    let map = Arc::new(aoww_core::testkit::grid_map(12, 6, 0));
    let mut w = aoww_core::sim::new_world(map, &data, WarMode::None, 1.0);
    w.research.tech_manual.fill(true);
    (w, data)
}

fn six(w: &World, c: usize) -> [f32; 6] {
    [
        w.research.tech_research_speed[c],
        w.research.tech_factory_output[c],
        w.research.tech_civ_speed[c],
        w.research.tech_soft_attack[c],
        w.research.tech_hard_attack[c],
        w.research.tech_defense[c],
    ]
}

fn assert_close(actual: [f32; 6], expected: [f32; 6]) {
    for (index, (actual, expected)) in actual.into_iter().zip(expected).enumerate() {
        assert!((actual - expected).abs() < 1e-6, "aggregate {index}: expected {expected}, got {actual}");
    }
}

fn design_snapshots(w: &World) -> Vec<(u32, String, u32, Option<EquipmentType>, bool, aoww_core::equipment::DesignPlan)> {
    w.equipment.equipment_designs[0].iter().map(|d| (d.id, d.name.clone(), d.version, d.kind, d.ready, d.plan.clone())).collect()
}

fn roundtrip(source: &World, data: &aoww_core::game_data::GameData) -> World {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let path =
        std::env::temp_dir().join(format!("aoww-technology-levels-{}-{}.sav", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let saved = source.clone();
    aoww_core::sim::save_state::save_to(&saved, &path).expect("write full Header save");
    let mut loaded = aoww_core::sim::new_world(source.st.map.clone(), data, WarMode::None, 1.0);
    let result = aoww_core::sim::save_state::load_from(&mut loaded, &path);
    let _ = std::fs::remove_file(path);
    result.expect("read full Header save");
    loaded
}

#[test]
fn binary_level_toggles_refresh_six_caches_and_country_modifiers_immediately() {
    let (mut w, _) = fixture();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_technology = { level_alpha = 1 }"), 0);
    assert!(w.research.researched[0][0]);
    assert_close(six(&w, 0), [0.10, 0.20, 0.30, 0.04, 0.05, 0.06]);
    assert_eq!(w.countries.country_mods[0].land_reinforce_rate, 0.13);

    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_technology = { level_alpha = 0 }"), 0);
    assert!(!w.research.researched[0][0]);
    assert_close(six(&w, 0), [0.0; 6]);
    assert_eq!(w.countries.country_mods[0].land_reinforce_rate, 0.0);

    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_technology = { level_alpha = 1 }"), 0);
    assert!(w.research.researched[0][0]);
    assert_close(six(&w, 0), [0.10, 0.20, 0.30, 0.04, 0.05, 0.06]);
    assert_eq!(w.countries.country_mods[0].land_reinforce_rate, 0.13);

    // Legacy boolean literals remain aliases for the same two levels.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_technology = { level_alpha = no }"), 0);
    assert!(!w.research.researched[0][0]);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_technology = { level_alpha = yes }"), 0);
    assert!(w.research.researched[0][0]);
    assert_close(six(&w, 0), [0.10, 0.20, 0.30, 0.04, 0.05, 0.06]);
}

#[test]
fn multiple_level_swaps_use_current_scope_without_retargeting_root() {
    let (mut w, _) = fixture();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_technology = { level_alpha = 1 level_beta = 1 }"), 0);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("every_country = { limit = { tag = POL } set_technology = { level_alpha = 1 level_beta = 0 } }"),
        0,
    );
    assert_eq!(w.research.researched[0], vec![true, true], "ROOT GER remains unchanged");
    assert_eq!(w.research.researched[1], vec![true, false], "POL current scope, not ROOT, receives this grant");

    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("every_country = { limit = { tag = POL } set_technology = { level_alpha = 0 level_beta = 1 } }"),
        0,
    );
    assert_eq!(w.research.researched[0], vec![true, true], "changing the target cannot revoke ROOT technology");
    assert_eq!(w.research.researched[1], vec![false, true], "the multi-tech swap is applied to one scope");
    assert_close(six(&w, 0), [0.35, 0.35, 0.42, 0.11, 0.13, 0.15]);
    assert_close(six(&w, 1), [0.25, 0.15, 0.12, 0.07, 0.08, 0.09]);
    assert_eq!(w.countries.country_mods[0].land_reinforce_rate, 0.30);
    assert_eq!(w.countries.country_mods[1].land_reinforce_rate, 0.17);
}

#[test]
fn repeated_levels_and_noops_do_not_stack_derived_bonuses() {
    let (mut w, _) = fixture();
    let one = script("set_technology = { level_alpha = 1 level_alpha = 1 level_beta = 0 level_beta = 0 }");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &one, 0);
    aoww_core::testkit::assert_world_unchanged!(w, aoww_core::script::effect_dispatch::run_effects(&mut w, &one, 0));
    assert_close(six(&w, 0), [0.10, 0.20, 0.30, 0.04, 0.05, 0.06]);
    assert_eq!(w.countries.country_mods[0].land_reinforce_rate, 0.13);

    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_technology = { level_alpha = 0 level_alpha = 0 }"), 0);
    assert!(!w.research.researched[0][0]);
    assert_close(six(&w, 0), [0.0; 6]);
    assert_eq!(w.countries.country_mods[0].land_reinforce_rate, 0.0);
}

#[test]
fn invalid_levels_reject_the_entire_set_technology_block_atomically() {
    for bad in ["2", "-1", "0.5", "nan", "{ nested = 1 }", "unresolved"] {
        let (mut w, _) = fixture();
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_technology = { level_alpha = 1 }"), 0);
        let before = aoww_core::testkit::world_bytes(&w);
        let caches = six(&w, 0);
        let mods = w.countries.country_mods[0];
        let effect = script(&format!("set_technology = {{ level_alpha = 0 level_beta = {bad} }}"));
        aoww_core::script::effect_dispatch::run_effects(&mut w, &effect, 0);
        assert_eq!(aoww_core::testkit::world_bytes(&w), before, "invalid value {bad} must not partially revoke alpha");
        assert_eq!(six(&w, 0), caches, "invalid value {bad} changes no derived cache");
        assert_eq!(w.countries.country_mods[0], mods, "invalid value {bad} changes no country modifier");
    }
}

#[test]
fn malformed_or_non_country_technology_effects_do_not_mutate_research() {
    let cases = [
        "set_technology = { missing_technology = 1 }",
        "set_technology = { level_alpha = 1 level_alpha = 0 }",
        "set_technology = { level_alpha > 0 }",
        "set_technology = 1",
        "every_owned_state = { set_technology = { level_alpha = 0 } }",
        "set_technology = { level_alpha = 0 popup = maybe }",
    ];
    for input in cases {
        let (mut w, _) = fixture();
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_technology = { level_alpha = 1 }"), 0);
        let before = aoww_core::testkit::world_bytes(&w);
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script(input), 0);
        assert_eq!(aoww_core::testkit::world_bytes(&w), before, "effect must be rejected atomically: {input}");
    }
}

#[test]
fn full_header_roundtrip_persists_revoke_and_allows_a_clean_regrant() {
    let (mut source, data) = fixture();
    aoww_core::script::effect_dispatch::run_effects(&mut source, &script("set_technology = { level_alpha = 1 }"), 0);
    let active = roundtrip(&source, &data);
    assert!(active.research.researched[0][0]);
    assert_close(six(&active, 0), [0.10, 0.20, 0.30, 0.04, 0.05, 0.06]);
    assert_eq!(active.countries.country_mods[0].land_reinforce_rate, 0.13);

    let mut revoked_source = active;
    aoww_core::script::effect_dispatch::run_effects(&mut revoked_source, &script("set_technology = { level_alpha = 0 }"), 0);
    let mut revoked = roundtrip(&revoked_source, &data);
    assert!(!revoked.research.researched[0][0]);
    assert_close(six(&revoked, 0), [0.0; 6]);
    assert_eq!(revoked.countries.country_mods[0].land_reinforce_rate, 0.0);

    aoww_core::script::effect_dispatch::run_effects(&mut revoked, &script("set_technology = { level_alpha = 1 }"), 0);
    aoww_core::testkit::assert_world_unchanged!(
        revoked,
        aoww_core::script::effect_dispatch::run_effects(&mut revoked, &script("set_technology = { level_alpha = 1 }"), 0)
    );
    assert_close(six(&revoked, 0), [0.10, 0.20, 0.30, 0.04, 0.05, 0.06]);
    assert_eq!(revoked.countries.country_mods[0].land_reinforce_rate, 0.13);
}

fn native_funded_producer() -> (World, u32, i64) {
    let (_, native) = aoww_core::testkit::real_world(WarMode::None).expect("installed game data REQUIRED");
    let mut data = aoww_core::testkit::grid_data(8, 2, &["SIA", "GER"], 0, 0);
    data.tech = native.tech.clone();
    data.equipment = native.equipment.clone();
    data.defines = native.defines.clone();
    data.idea_data = native.idea_data.clone();
    data.installed_dlcs = native.installed_dlcs.clone();
    data.history[0].technologies = vec!["infantry_weapons".into()];
    data.history[0].research_slots = 1;
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(8, 3, 1)), &data, WarMode::None, 1.0);
    w.research.tech_manual.fill(true);
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    let tech = w.st.tech.index("concentrated_industry").expect("native industrial technology");
    assert!(!w.research.researched[0][tech as usize], "the bounded native fixture starts with this technology unreached");

    let mut design = EquipmentDesign { name: "Technology level actual-production witness".into(), ..Default::default() };
    design.plan.equipment = "infantry_equipment_0".into();
    let model = grant_equipment_design(&mut w, CountryId(0), design, &Default::default(), &Default::default(), 0)
        .expect("grant a complete native base model");
    let cost = aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(0), model).expect("model exists").plan.ic_cost;
    assert!(cost > 0);

    w.buildings.state_mil.fill(0);
    w.buildings.state_civ.fill(0);
    w.buildings.state_dock.fill(0);
    w.buildings.offsite_buildings.fill([0; 3]);
    w.buildings.offsite_buildings[0][1] = 100;
    w.state_grid.state_eff.fill(FULL);
    w.commerce.trade.res_shortage.fill([0.0; res::N]);
    w.commerce.trade.res_imported[0].fill(1_000_000);
    w.equipment.stockpiles[0].fill(0);
    let line = aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(0), model, 100, 0.0, None, true)
        .expect("funded model line");
    let line_data = w.production.production_lines[0].iter_mut().find(|l| l.id == line).unwrap();
    line_data.efficiency = 500;
    assert!(aoww_core::sim::equipment_designs::production_line_technology_ready(
        &w,
        aoww_types::CountryId(0),
        &w.production.production_lines[0][0]
    ));
    assert_eq!(aoww_core::sim::energy::energy_report_checked(&w, 0).unwrap().class_coverage[1], 1.0);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
    (w, model, cost)
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native enabled infantry model and industrial technology")]
fn native_set_technology_levels_control_actual_funded_model_output_and_revoke() {
    let (baseline, model, cost) = native_funded_producer();
    let mut enabled = baseline.clone();
    let mut revoked = baseline.clone();
    let technology = enabled.st.tech.index("concentrated_industry").unwrap();
    let expected_bonus = enabled.st.tech.get(technology).unwrap().factory_output;
    assert!(expected_bonus > 0.0, "native tech must carry a nonzero factory output modifier");
    aoww_core::script::effect_dispatch::run_effects(&mut enabled, &script("set_technology = { concentrated_industry = 1 }"), 0);
    aoww_core::script::effect_dispatch::run_effects(&mut revoked, &script("set_technology = { concentrated_industry = 1 }"), 0);
    aoww_core::script::effect_dispatch::run_effects(&mut revoked, &script("set_technology = { concentrated_industry = 0 }"), 0);
    assert!((enabled.research.tech_factory_output[0] - baseline.research.tech_factory_output[0] - expected_bonus).abs() < 1e-6);
    assert_eq!(revoked.research.tech_factory_output[0], baseline.research.tech_factory_output[0]);
    assert!(aoww_core::sim::equipment_designs::production_line_technology_ready(
        &enabled,
        aoww_types::CountryId(0),
        &enabled.production.production_lines[0][0]
    ));

    let before = baseline.equipment.named_inventory.stock[0].count(model);
    let work =
        |w: &World| (w.equipment.named_inventory.stock[0].count(model) - before) * cost + w.production.production_lines[0][0].progress;
    let (mut baseline, mut enabled, mut revoked) = (baseline, enabled, revoked);
    for w in [&mut baseline, &mut enabled, &mut revoked] {
        assert_eq!(aoww_core::sim::energy::energy_report_checked(w, 0).unwrap().class_coverage[1], 1.0);
        aoww_core::testkit::scenarios::try_production(w).expect("actual funded output");
    }
    let plain = work(&baseline);
    let boosted = work(&enabled);
    let restored = work(&revoked);
    assert!(plain > 0, "baseline must have real physical production");
    assert!(boosted > plain, "technology level one must increase the actual production ledger");
    assert_eq!(restored, plain, "revoking level one restores baseline production");
    assert!(
        aoww_core::sim::equipment_inventory::named_inventory_valid(&baseline)
            && aoww_core::sim::equipment_inventory::named_inventory_valid(&enabled)
            && aoww_core::sim::equipment_inventory::named_inventory_valid(&revoked)
    );
}

pub(super) fn named_fixture() -> (World, aoww_core::game_data::GameData, [&'static str; 2], [u32; 2], [u32; 2]) {
    use std::collections::BTreeMap;

    static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);
    let mut data = aoww_core::testkit::grid_data(12, 6, &["GER", "POL"], 2, 2);
    data.defines.base_country_energy = 0.0;
    data.defines.base_energy_cost = 1.0;
    data.defines.energy_scaling_cost = 0.0;
    data.defines.energy_per_coal = 1.0;
    data.states[0].coal = 1_000_000;
    data.states[0].resources[aoww_core::sim::res::COAL] = 1_000_000;
    data.tech = TechData {
        techs: vec![
            Technology { id: "land_base_unlock".into(), enables: vec!["infantry_equipment_1".into()], ..Default::default() },
            Technology { id: "air_base_unlock".into(), enables: vec!["test_plane".into()], ..Default::default() },
        ],
        id_to_index: [("land_base_unlock".into(), 0), ("air_base_unlock".into(), 1)].into_iter().collect(),
    };
    data.history[0].technologies.clear();

    let temp = std::env::temp_dir().canonicalize().unwrap();
    let root = temp.join(format!("aoww-tech-level-land-air-{}-{}", std::process::id(), NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed)));
    assert!(root.starts_with(&temp));
    let equipment_dir = root.join("common/units/equipment");
    let modules_dir = equipment_dir.join("modules");
    std::fs::create_dir_all(&modules_dir).unwrap();
    std::fs::write(
        equipment_dir.join("land_models.txt"),
        r#"equipments = {
            infantry_equipment = { is_archetype = yes build_cost_ic = 0.5 resources = { steel = 1 } }
            infantry_equipment_1 = { archetype = infantry_equipment year = 1936 }
        }"#,
    )
    .unwrap();
    std::fs::write(
        equipment_dir.join("plane_airframes.txt"),
        r#"equipments = {
            test_frame = {
                is_archetype = yes type = fighter type_override = fixed_main_weapon_slot
                allowed_types = { fighter } allow_mission_type = { air_superiority }
                build_cost_ic = 10 reliability = 0.8 fuel_consumption = 1
                resources = { aluminium = 2 }
                module_slots = {
                    fixed_main_weapon_slot = { required = yes allowed_module_categories = { fighter_weapon } }
                    engine_type_slot = { required = yes allowed_module_categories = { plane_engine_type } }
                }
                default_modules = { fixed_main_weapon_slot = empty engine_type_slot = engine_1 }
            }
            test_plane = { archetype = test_frame module_slots = inherit weight = 3 air_range = 200 air_defence = 10 air_agility = 20 maximum_speed = 300 }
        }"#,
    )
    .unwrap();
    std::fs::write(equipment_dir.join("x_plane_airframes.txt"), "equipments = {}").unwrap();
    std::fs::write(
        modules_dir.join("00_plane_modules.txt"),
        r#"equipment_modules = {
            engine_1 = { category = plane_engine_type add_stats = { thrust = 10 build_cost_ic = 3 } }
            gun = { category = fighter_weapon add_equipment_type = { fighter }
                allow_mission_type = { air_superiority } xp_cost = 1
                add_stats = { weight = 2 air_attack = 4 build_cost_ic = 2 } }
        }"#,
    )
    .unwrap();
    data.equipment = aoww_core::equipment::load(&equipment_dir).unwrap();
    assert!(!data.equipment.is_empty(), "fixture must load actual model definitions");
    let aircraft = aoww_core::aircraft_catalog::AircraftCatalog::load(&root).expect("synthetic land and air model catalogs");
    assert!(aircraft.issues.is_empty(), "{:?}", aircraft.issues);
    data.aircraft_catalog = Arc::new(Some(aircraft));

    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 6, 0)), &data, WarMode::None, 1.0);
    assert_eq!(root.canonicalize().unwrap().parent(), Some(temp.as_path()));
    std::fs::remove_dir_all(&root).unwrap();
    w.research.tech_manual.fill(true);
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_technology = { land_base_unlock = 1 air_base_unlock = 1 }"), 0);
    assert!(aoww_core::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(0), "infantry_equipment_1"));
    assert!(aoww_core::sim::equipment_designs::design_type_unlocked(&w, aoww_types::CountryId(0), "test_plane"));

    let land_plan = w.st.equipment.resolve_design("infantry_equipment_1", None, &BTreeMap::new(), &BTreeMap::new()).unwrap();
    let land_model = grant_equipment_design(
        &mut w,
        CountryId(0),
        EquipmentDesign { name: "Named land base model".into(), plan: land_plan, ..Default::default() },
        &BTreeMap::new(),
        &BTreeMap::new(),
        0,
    )
    .unwrap();
    w.air.experience[0] = 50_000;
    let air_model = aoww_core::sim::aircraft_designs::create_aircraft_design(
        &mut w,
        CountryId(0),
        "test_plane",
        "Named air base model",
        &BTreeMap::from([("fixed_main_weapon_slot".into(), "gun".into()), ("engine_type_slot".into(), "engine_1".into())]),
    )
    .unwrap()
    .0;
    let land_line =
        aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(0), land_model, 7, 0.0, Some(1_000), true).unwrap();
    let air_line =
        aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(0), air_model, 7, 0.0, Some(1_000), true).unwrap();
    assert_eq!(w.production.production_lines[0].len(), 2);
    assert_eq!((w.production.production_lines[0][0].id, w.production.production_lines[0][1].id), (land_line, air_line));
    for line in &mut w.production.production_lines[0] {
        line.efficiency = 1000;
    }
    w.buildings.state_mil.fill(0);
    w.buildings.state_civ.fill(0);
    w.buildings.state_dock.fill(0);
    w.buildings.offsite_buildings.fill([0; 3]);
    // All controlled factory capacity belongs to these two lines. Separate
    // allocation tests cover spare capacity and legacy untyped IC.
    w.buildings.offsite_buildings[0][1] = w.production.production_lines[0].iter().map(|line| line.factories as i32).sum();
    w.state_grid.state_eff.fill(FULL);
    w.commerce.trade.res_shortage.fill([0.0; aoww_core::sim::res::N]);
    w.commerce.trade.res_imported[0].fill(1_000_000);
    w.equipment.stockpiles[0].fill(0);
    assert_eq!(aoww_core::sim::energy::energy_report_checked(&w, 0).unwrap().class_coverage[1], 1.0);
    assert!(aoww_core::sim::equipment_designs::production_line_technology_ready(
        &w,
        aoww_types::CountryId(0),
        &w.production.production_lines[0][0]
    ));
    assert!(aoww_core::sim::equipment_designs::production_line_technology_ready(
        &w,
        aoww_types::CountryId(0),
        &w.production.production_lines[0][1]
    ));
    aoww_core::testkit::scenarios::try_production(&mut w).expect("funded baseline production");
    aoww_core::testkit::scenarios::try_production(&mut w).expect("second funded baseline day leaves unfinished IC");

    // Give both otherwise productive lines a valid unfinished remainder so the
    // pause assertion covers IC already committed to an open order as well as
    // future output. Baseline production above supplies the physical witness.
    let remainders: Vec<_> = w.production.production_lines[0]
        .iter()
        .map(|line| {
            let cost = aoww_core::sim::equipment_designs::line_profile(&w, 0, line).0;
            (line.id, (cost / 3).max(1), cost)
        })
        .collect();
    for line in &mut w.production.production_lines[0] {
        let (_, progress, cost) = remainders.iter().find(|(id, _, _)| *id == line.id).unwrap();
        assert!(progress < cost);
        line.progress = *progress;
    }
    (w, data, ["land_base_unlock", "air_base_unlock"], [land_model, air_model], [land_line, air_line])
}

#[test]
fn land_and_air_named_lines_pause_on_binary_revoke_and_resume_after_header_load() {
    let (mut w, data, techs, models, lines) = named_fixture();
    let [land_model, air_model] = models;
    let [land_line, air_line] = lines;
    let land_before = w.equipment.named_inventory.stock[0].count(land_model);
    let air_before = w.air.air_service.aircraft_service.named_stock(0, air_model);
    assert!(land_before > 0, "the named land design has physical stock");
    assert!(air_before > 0, "the named air design has physical stock");
    let designs_before = design_snapshots(&w);
    let land_state = *w.production.production_lines[0].iter().find(|line| line.id == land_line).unwrap();
    let air_state = *w.production.production_lines[0].iter().find(|line| line.id == air_line).unwrap();

    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("set_technology = {{ {} = 0 {} = 0 }}", techs[0], techs[1])),
        0,
    );
    assert!(!aoww_core::sim::equipment_designs::production_line_technology_ready(&w, aoww_types::CountryId(0), &land_state));
    assert!(!aoww_core::sim::equipment_designs::production_line_technology_ready(&w, aoww_types::CountryId(0), &air_state));
    assert_eq!(design_snapshots(&w), designs_before, "revocation preserves both admitted models");
    let stock_before = w.equipment.stockpiles.clone();
    assert_eq!(resource_need(&w)[0][..aoww_core::sim::res::LEGACY_N], [0; aoww_core::sim::res::LEGACY_N]);
    let inventory_bytes = |w: &World| {
        let mut b = aoww_core::save::Bin::writer();
        b.item(&mut w.equipment.named_inventory.clone());
        b.written().expect("serialize complete inventory ledger for equality")
    };
    let named_before = inventory_bytes(&w);
    let service_before = w.air.air_service.aircraft_service.clone();
    let imports_before = w.commerce.trade.res_imported.clone();
    let shortages_before = w.commerce.trade.res_shortage.clone();
    let next_ids = (w.equipment.next_design_id, w.production.next_line_id);
    aoww_core::testkit::scenarios::try_production(&mut w).expect("locked lines pause cleanly");
    assert_eq!(w.production.production_lines[0][0], land_state, "locked land line spends no IC or order");
    assert_eq!(w.production.production_lines[0][1], air_state, "locked air line spends no IC or order");
    assert_eq!(w.equipment.stockpiles, stock_before);
    assert_eq!(inventory_bytes(&w), named_before);
    assert_eq!(w.air.air_service.aircraft_service, service_before);
    assert_eq!(w.commerce.trade.res_imported, imports_before);
    assert_eq!(w.commerce.trade.res_shortage, shortages_before);
    assert_eq!((w.equipment.next_design_id, w.production.next_line_id), next_ids);
    assert_eq!(w.equipment.named_inventory.stock[0].count(land_model), land_before);
    assert_eq!(w.air.air_service.aircraft_service.named_stock(0, air_model), air_before);

    let mut resumed = roundtrip(&w, &data);
    assert_eq!(design_snapshots(&resumed), designs_before);
    assert!(!resumed.research.researched[0][0] && !resumed.research.researched[0][1]);
    assert!(!aoww_core::sim::equipment_designs::production_line_technology_ready(
        &resumed,
        aoww_types::CountryId(0),
        &resumed.production.production_lines[0][0]
    ));
    assert!(!aoww_core::sim::equipment_designs::production_line_technology_ready(
        &resumed,
        aoww_types::CountryId(0),
        &resumed.production.production_lines[0][1]
    ));
    assert_eq!(resumed.equipment.named_inventory.stock[0].count(land_model), land_before);
    assert_eq!(resumed.air.air_service.aircraft_service.named_stock(0, air_model), air_before);
    let paused = resumed.production.production_lines[0].clone();
    aoww_core::script::effect_dispatch::run_effects(
        &mut resumed,
        &script(&format!("set_technology = {{ {} = 1 {} = 1 }}", techs[0], techs[1])),
        0,
    );
    assert!(aoww_core::sim::equipment_designs::production_line_technology_ready(
        &resumed,
        aoww_types::CountryId(0),
        &resumed.production.production_lines[0][0]
    ));
    assert!(aoww_core::sim::equipment_designs::production_line_technology_ready(
        &resumed,
        aoww_types::CountryId(0),
        &resumed.production.production_lines[0][1]
    ));
    aoww_core::testkit::scenarios::try_production(&mut resumed).expect("re-granted models resume production");
    assert_ne!(resumed.production.production_lines[0], paused, "resumed lines advance after re-grant");
    assert!(resumed.equipment.named_inventory.stock[0].count(land_model) > land_before);
    assert!(resumed.air.air_service.aircraft_service.named_stock(0, air_model) > air_before);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&resumed) && full_aircraft_batch_properties_valid(&resumed));
}
