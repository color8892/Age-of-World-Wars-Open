//! Technology bonuses are derived from each country's researched flags. These
//! tests exercise the real research and production consumers as well as save
//! reconstruction of the serialized cache.
use aoww_core::sim::CountryId;
use aoww_core::sim::World;
use aoww_core::sim::{EquipmentType, KINDS, ProductionLine, WarMode, res};
use aoww_core::tech::{TechData, Technology};
use aoww_core::testkit::steps::clear_dynamic_country_state;
use aoww_core::testkit::steps::grant_special_project_tech;
use aoww_core::testkit::steps::make_dynamic_country;
use aoww_sim_politics::civil_war::free_dynamic_country;
use std::sync::Arc;

fn tech_data() -> TechData {
    let techs = vec![
        Technology {
            id: "fixture_history".into(),
            research_cost: 100.0,
            research_speed: 0.10,
            factory_output: 0.20,
            civ_speed: 0.30,
            soft_attack: 0.04,
            hard_attack: 0.05,
            defense: 0.06,
            ..Default::default()
        },
        Technology {
            id: "fixture_award".into(),
            research_cost: 100.0,
            research_speed: 0.25,
            factory_output: 0.15,
            civ_speed: 0.12,
            soft_attack: 0.07,
            hard_attack: 0.08,
            defense: 0.09,
            ..Default::default()
        },
        Technology {
            id: "fixture_special_project".into(),
            research_cost: 100.0,
            research_speed: 0.05,
            factory_output: 0.03,
            civ_speed: 0.02,
            soft_attack: 0.01,
            hard_attack: 0.015,
            defense: 0.025,
            ..Default::default()
        },
    ];
    let id_to_index = techs.iter().enumerate().map(|(i, t)| (t.id.clone(), i as u16)).collect();
    TechData { techs, id_to_index }
}

fn fixture(duplicate_history: bool) -> (World, aoww_core::game_data::GameData) {
    static NEXT_MODEL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let mut data = aoww_core::testkit::grid_data(12, 6, &["GER", "POL"], 2, 2);
    data.defines.base_country_energy = 0.0;
    data.defines.base_energy_cost = 1.0;
    data.defines.energy_scaling_cost = 0.0;
    data.defines.energy_per_coal = 1.0;
    data.states[0].coal = 1_000_000;
    data.states[0].resources[res::COAL] = 1_000_000;
    data.tech = tech_data();
    // A real production line needs an actual admitted model, including in a
    // synthetic accounting test. This is fixture data, not a native model.
    let temp = std::env::temp_dir().canonicalize().unwrap();
    let root =
        temp.join(format!("aoww-tech-models-{}-{}", std::process::id(), NEXT_MODEL.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir(&root).unwrap();
    std::fs::write(
        root.join("models.txt"),
        r#"equipments = {
        infantry_equipment = { is_archetype = yes build_cost_ic = 0.5 }
        infantry_equipment_1 = { archetype = infantry_equipment year = 1936 }
    }"#,
    )
    .unwrap();
    data.equipment = aoww_core::equipment::load(&root).unwrap();
    assert_eq!(root.canonicalize().unwrap().parent(), Some(temp.as_path()));
    std::fs::remove_dir_all(&root).unwrap();
    data.tech.techs[0].enables = vec!["infantry_equipment_1".into()];
    data.history[0].technologies =
        if duplicate_history { vec!["fixture_history".into(), "fixture_history".into()] } else { vec!["fixture_history".into()] };
    // This supported country-scoped technology modifier must also be restored
    // by the normal post-load modifier rebuild.
    data.tech.techs[1].country_modifiers.add("land_reinforce_rate", 0.13);
    let map = Arc::new(aoww_core::testkit::grid_map(12, 6, 0));
    let world = aoww_core::sim::new_world(map, &data, WarMode::None, 1.0);
    (world, data)
}

fn non_associative_fixture() -> (World, aoww_core::game_data::GameData) {
    let mut data = aoww_core::testkit::grid_data(12, 6, &["GER", "POL"], 2, 2);
    data.tech = tech_data();
    data.history[0].technologies = vec!["fixture_history".into()];
    // Catalog order must always sum (1e20 + -1e20) + 3. Acquisition order
    // can instead produce (1e20 + 3) + -1e20, which differs in f32.
    for (index, value) in [(0, 1.0e20_f32), (1, -1.0e20_f32), (2, 3.0_f32)] {
        let tech = &mut data.tech.techs[index];
        tech.research_speed = value;
        tech.factory_output = value;
        tech.civ_speed = value;
        tech.soft_attack = value;
        tech.hard_attack = value;
        tech.defense = value;
    }
    let map = Arc::new(aoww_core::testkit::grid_map(12, 6, 0));
    (aoww_core::sim::new_world(map, &data, WarMode::None, 1.0), data)
}

use aoww_core::testkit::script;

fn six(w: &World, country: usize) -> [f32; 6] {
    [
        w.research.tech_research_speed[country],
        w.research.tech_factory_output[country],
        w.research.tech_civ_speed[country],
        w.research.tech_soft_attack[country],
        w.research.tech_hard_attack[country],
        w.research.tech_defense[country],
    ]
}

fn expected(with_award: bool) -> [f32; 6] {
    if with_award { [0.35, 0.35, 0.42, 0.11, 0.13, 0.15] } else { [0.10, 0.20, 0.30, 0.04, 0.05, 0.06] }
}

fn assert_six_close(actual: [f32; 6], expected: [f32; 6]) {
    for (index, (actual, expected)) in actual.into_iter().zip(expected).enumerate() {
        assert!((actual - expected).abs() < 1.0e-6, "aggregate {index}: expected {expected}, got {actual}");
    }
}

fn script_award(w: &mut World) {
    aoww_core::script::effect_dispatch::run_effects(w, &script("set_technology = { fixture_award = yes }"), 0);
}

fn production_fixture(mut w: World) -> World {
    w.buildings.state_civ.fill(0);
    w.buildings.state_mil.fill(0);
    w.buildings.state_dock.fill(0);
    w.buildings.offsite_buildings.fill([0; 3]);
    w.buildings.offsite_buildings[0] = [0, 10, 0];
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    w.equipment.stockpiles.fill([0; KINDS]);
    w.countries.country_mods.fill(Default::default());
    w.production.production_lines[0].push(ProductionLine {
        id: 1,
        equipment_type: EquipmentType::InfantryWeapons,
        factories: 10,
        efficiency: 1000,
        progress: 0,
        penalty: 0,
        design_id: 0,
        remaining: None,
    });
    assert_eq!(
        aoww_core::sim::energy::energy_report_checked(&w, 0).unwrap().class_coverage[1],
        1.0,
        "physical coal supplies the factories so the technology bonus is observable"
    );
    assert!(
        aoww_core::sim::equipment_designs::production_line_technology_ready(
            &w,
            aoww_types::CountryId(0),
            &w.production.production_lines[0][0]
        ),
        "baseline line must have an unlocked exact model"
    );
    assert_eq!(
        aoww_core::sim::equipment_designs::line_profile(&w, 0, &w.production.production_lines[0][0]).0,
        50,
        "synthetic model source build_cost_ic=0.5 gives fifty integer IC"
    );
    w
}

fn accounted_infantry_ic(w: &World, country: usize) -> i64 {
    w.equipment.stockpiles[country][EquipmentType::InfantryWeapons as usize] * EquipmentType::InfantryWeapons.ic_cost()
        + w.production.production_lines[country].iter().map(|line| line.progress).sum::<i64>()
}

#[test]
fn duplicate_starting_history_research_contributes_once_to_all_six_caches() {
    let (w, _) = fixture(true);
    assert_eq!(w.research.researched[0], vec![true, false, false]);
    assert_six_close(six(&w, 0), expected(false));
    assert_eq!(six(&w, 1), [0.0; 6]);
}

#[test]
fn script_grant_is_scoped_idempotent_and_changes_real_research_days() {
    let (mut w, _) = fixture(false);
    let before_days =
        aoww_core::sim::research_eligibility::preview_research_days(&w, CountryId(0), 1).expect("award tech can be researched");
    let other_country_days =
        aoww_core::sim::research_eligibility::preview_research_days(&w, CountryId(1), 1).expect("other country can research it");

    script_award(&mut w);
    assert_eq!(w.research.researched[0], vec![true, true, false]);
    assert_eq!(w.research.researched[1], vec![false; 3], "script ROOT owns the grant");
    assert_six_close(six(&w, 0), expected(true));
    assert_eq!(six(&w, 1), [0.0; 6]);
    assert_eq!(w.countries.country_mods[0].land_reinforce_rate, 0.13);
    let after_days =
        aoww_core::sim::research_eligibility::preview_research_days(&w, CountryId(0), 2).expect("remaining project remains eligible");
    assert!(after_days < before_days, "research_speed_factor must reach the actual research-days calculation");
    assert_eq!(
        aoww_core::sim::research_eligibility::preview_research_days(&w, CountryId(1), 1),
        Some(other_country_days),
        "grant must not leak to another country"
    );

    script_award(&mut w);
    assert_six_close(six(&w, 0), expected(true));
    assert_eq!(w.countries.country_mods[0].land_reinforce_rate, 0.13);
}

#[test]
fn natural_research_and_script_grant_rebuild_the_same_aggregates() {
    let (mut natural, _) = fixture(false);
    let (mut scripted, _) = fixture(false);
    natural.research.tech_manual[0] = true;
    natural.research.current_research[0][0] = Some((1, 0, 1));
    aoww_core::testkit::steps::research(&mut natural);
    script_award(&mut scripted);

    assert!(natural.research.researched[0][1]);
    assert_eq!(natural.research.researched[0], scripted.research.researched[0]);
    assert_eq!(six(&natural, 0), six(&scripted, 0));
    assert_eq!(natural.countries.country_mods[0].land_reinforce_rate, scripted.countries.country_mods[0].land_reinforce_rate);
    assert_eq!(
        aoww_core::sim::research_eligibility::preview_research_days(&natural, CountryId(0), 2),
        aoww_core::sim::research_eligibility::preview_research_days(&scripted, CountryId(0), 2)
    );
}

#[test]
fn technology_factory_output_reaches_actual_production_accounting() {
    let (base, _) = fixture(false);
    let mut plain = production_fixture(base.clone());
    let mut upgraded = production_fixture(base);
    script_award(&mut upgraded);

    aoww_core::testkit::steps::production(&mut plain);
    aoww_core::testkit::steps::production(&mut upgraded);
    assert!(accounted_infantry_ic(&plain, 0) > 0, "baseline must actually produce");
    assert!(
        accounted_infantry_ic(&upgraded, 0) > accounted_infantry_ic(&plain, 0),
        "industrial_capacity_factory must reach actual factory output, not only the cached field"
    );
    assert_eq!(accounted_infantry_ic(&upgraded, 1), accounted_infantry_ic(&plain, 1));
}

#[test]
fn special_project_and_script_grants_share_idempotent_aggregate_path() {
    let (mut via_project, _) = fixture(false);
    let (mut via_script, _) = fixture(false);
    grant_special_project_tech(&mut via_project, 0, 2);
    aoww_core::script::effect_dispatch::run_effects(&mut via_script, &script("set_technology = { fixture_special_project = yes }"), 0);
    assert_eq!(via_project.research.researched[0], via_script.research.researched[0]);
    assert_eq!(six(&via_project, 0), six(&via_script, 0));
    grant_special_project_tech(&mut via_project, 0, 2);
    assert_six_close(six(&via_project, 0), [0.15, 0.23, 0.32, 0.05, 0.065, 0.085]);
}

#[test]
fn grant_order_produces_bitwise_identical_catalog_order_aggregates() {
    let (mut award_then_project, _) = non_associative_fixture();
    let (mut project_then_award, _) = non_associative_fixture();

    script_award(&mut award_then_project);
    grant_special_project_tech(&mut award_then_project, 0, 2);
    grant_special_project_tech(&mut project_then_award, 0, 2);
    script_award(&mut project_then_award);

    assert_eq!(award_then_project.research.researched[0], project_then_award.research.researched[0]);
    let left: Vec<_> = six(&award_then_project, 0).map(f32::to_bits).into();
    let right: Vec<_> = six(&project_then_award, 0).map(f32::to_bits).into();
    assert_eq!(left, right, "same researched set must rebuild identically regardless of grant order");
    assert_eq!(left, vec![3.0_f32.to_bits(); 6], "aggregate uses fixed technology-catalog order");
}

#[test]
fn dynamic_country_research_inheritance_and_reuse_rebuild_only_its_current_membership() {
    let mut data = aoww_core::testkit::grid_data(18, 3, &["GER", "POL", "D01"], 1, 1);
    data.tech = tech_data();
    data.history[0].technologies = vec!["fixture_history".into(), "fixture_award".into()];
    // Make D01 genuinely free, with no starting territory or forces to inherit.
    for state in &mut data.states {
        if state.owner == Some(2) {
            state.owner = Some(0);
            state.cores = vec![0];
            state.undated_core_order = Some(vec![0]);
        }
    }
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 3, 0)), &data, WarMode::None, 1.0);
    assert_eq!(free_dynamic_country(&w), Some(2));
    make_dynamic_country(&mut w, 2, 0, Some(0));
    assert_eq!(w.research.researched[2], w.research.researched[0]);
    assert_eq!(six(&w, 2), six(&w, 0));
    let parent = six(&w, 0);
    clear_dynamic_country_state(&mut w, 2);
    assert!(w.research.researched[2].iter().all(|&done| !done));
    assert_eq!(six(&w, 2), [0.0; 6]);
    make_dynamic_country(&mut w, 2, 1, Some(1));
    assert_eq!(w.research.researched[2], w.research.researched[1]);
    assert_eq!(six(&w, 2), [0.0; 6], "a reused country cannot keep the old parent's technology bonuses");
    assert_eq!(six(&w, 0), parent);
}

#[test]
fn full_header_save_load_rebuilds_stale_technology_caches_and_consumers() {
    let (base, data) = fixture(false);
    let mut original = production_fixture(base);
    script_award(&mut original);
    let expected_days = aoww_core::sim::research_eligibility::preview_research_days(&original, CountryId(0), 2);
    let expected_rate = original.countries.country_mods[0].land_reinforce_rate;
    let expected_ic = {
        let mut output = production_fixture(original.clone());
        aoww_core::testkit::steps::production(&mut output);
        accounted_infantry_ic(&output, 0)
    };

    // These vectors are serialized derived caches. A load must replace these
    // stale values from the authoritative researched flags.
    original.research.tech_research_speed[0] = 7.0;
    original.research.tech_factory_output[0] = 8.0;
    original.research.tech_civ_speed[0] = 9.0;
    original.research.tech_soft_attack[0] = 10.0;
    original.research.tech_hard_attack[0] = 11.0;
    original.research.tech_defense[0] = 12.0;
    let stale_before_write = six(&original, 0);
    let path = aoww_core::testkit::TempSave::new("tech-aggregate");
    aoww_core::sim::save_state::save_to(&original, &path).expect("write full Header save");
    assert_eq!(six(&original, 0), stale_before_write, "writer must not repair derived caches as a side effect");
    let mut loaded = aoww_core::sim::new_world(original.st.map.clone(), &data, WarMode::None, 1.0);
    let load_result = aoww_core::sim::save_state::load_from(&mut loaded, &path);
    load_result.expect("load full Header save");

    assert_six_close(six(&loaded, 0), expected(true));
    assert_eq!(aoww_core::sim::research_eligibility::preview_research_days(&loaded, CountryId(0), 2), expected_days);
    assert_eq!(loaded.countries.country_mods[0].land_reinforce_rate, expected_rate);
    aoww_core::testkit::steps::production(&mut loaded);
    assert_eq!(accounted_infantry_ic(&loaded, 0), expected_ic);
}
