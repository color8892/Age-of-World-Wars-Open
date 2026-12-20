//! Military industrial organizations: creation, funds and size-ups, the trait tree, line
//! bonuses, scripts, the AI and saves.
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::MioProduction;
use aoww_core::sim::ProductionLicense;
use aoww_core::sim::ProductionLine;
use aoww_core::sim::ResearchBonus;
use aoww_core::sim::ResearchEligibility;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::equipment_bonuses::equipment_batch_reliability;
use aoww_core::sim::equipment_bonuses::production_batch_reliability_delta;
use aoww_core::sim::equipment_designs;
use aoww_core::sim::equipment_designs::line_resource_cost;
use aoww_core::sim::equipment_inventory;
use aoww_core::sim::mio::add_mio_funds;
use aoww_core::sim::mio::add_mio_size;
use aoww_core::sim::mio::mio_design_equipment_bonus;
use aoww_core::sim::mio::mio_line_index;
use aoww_core::sim::mio::mio_production;
use aoww_core::sim::mio::mio_production_for_design;
use aoww_core::sim::mio::mio_reference_number;
use aoww_core::sim::mio::mio_reference_state_valid;
use aoww_core::sim::mio::mio_research_pp_cost;
use aoww_core::sim::mio::types_cover;
use aoww_core::sim::res;
use aoww_core::testkit::scenarios::assign_mio;
use aoww_core::testkit::scenarios::attach_mio_policy;
use aoww_core::testkit::scenarios::cancel_research_with_mio;
use aoww_core::testkit::scenarios::change_research_mio;
use aoww_core::testkit::scenarios::complete_focus_by_id;
use aoww_core::testkit::scenarios::completed_focus;
use aoww_core::testkit::scenarios::init_mios;
use aoww_core::testkit::scenarios::political_power_daily;
use aoww_core::testkit::scenarios::preview_research_days_with_mio;
use aoww_core::testkit::scenarios::reset_mios_of;
use aoww_core::testkit::scenarios::resource_need;
use aoww_core::testkit::scenarios::start_research_with_mio;
use aoww_core::testkit::scenarios::targeted_preview;
use aoww_core::testkit::scenarios::tick_mios;
use aoww_core::testkit::scenarios::trade;
use aoww_core::testkit::scenarios::unlock_mio_trait;
use aoww_core::testkit::steps::diplomatic_opinion_milli;
use aoww_core::testkit::steps::focuses;
use aoww_sim_politics::opinion_modifiers::change_opinion_modifier;
use aoww_sim_politics::opinion_modifiers::script_opinion_modifier_milli;
use std::sync::Arc;

const GROUPS: &str = "test_tanks = { equipment_type = { light_tank_chassis } }";
const ORGS: &str = r#"
test_tank_organization = {
    allowed = { original_tag = GER }
    equipment_type = { test_tanks }
    research_categories = { armor }
    initial_trait = { name = start production_bonus = { production_cost_factor = -0.1 } }
    trait = { token = a position = { x = 0 y = 0 } production_bonus = { production_capacity_factor = 0.5 } on_complete = { FROM = { set_country_flag = mio_a_done } } }
    trait = { token = b any_parent = { a } mutually_exclusive = { c } position = { x = 0 y = 1 } production_bonus = { production_efficiency_cap_factor = 0.1 } }
    trait = { token = c any_parent = { a } mutually_exclusive = { b } position = { x = 1 y = 1 } organization_modifier = { military_industrial_organization_funds_gain = 1.0 } }
    trait = { token = d all_parents = { b c } position = { x = 0 y = 2 } }
    trait = { token = e position = { x = 2 y = 0 } equipment_bonus = { soft_attack = 0.5 reliability = 0.1 build_cost_ic = -0.2 } }
}
test_infantry_organization = {
    include = test_tank_organization
    allowed = { always = yes }
    equipment_type = { infantry_equipment }
    override_trait = { token = a production_bonus = { production_capacity_factor = 0.2 } }
    remove_trait = { d }
}
"#;
const GER: u16 = 0;
const POL: u16 = 1;

fn world() -> World {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    Arc::get_mut(&mut w.st).unwrap().mio = Arc::new(aoww_core::mio::from_texts(&[GROUPS.to_owned()], &[ORGS.to_owned()]));
    init_mios(&mut w);
    w
}

/// Production cases use a loaded catalog with concrete, technology-enabled models.
fn production_world() -> World {
    let (mut w, _) = aoww_core::testkit::production_world_with_tank_model(WarMode::None, true);
    Arc::make_mut(&mut w.st).mio = Arc::new(aoww_core::mio::from_texts(&[GROUPS.to_owned()], &[ORGS.to_owned()]));
    init_mios(&mut w);
    w
}

fn line(w: &mut World, c: u16, kind: EquipmentType) -> u32 {
    let id = w.production.next_line_id;
    w.production.next_line_id += 1;
    w.production.production_lines[c as usize].push(ProductionLine {
        id,
        equipment_type: kind,
        factories: 5,
        efficiency: 500,
        ..Default::default()
    });
    id
}

use aoww_core::testkit::script;

#[test]
fn includes_and_overrides_build_the_trait_trees() {
    let w = world();
    let data = &w.st.mio;
    let infantry = &data.organizations[data.by_token["test_infantry_organization"] as usize];
    assert_eq!(infantry.traits.iter().map(|t| t.token.as_str()).collect::<Vec<_>>(), ["a", "b", "c", "e"], "d removed");
    assert_eq!(infantry.traits[0].production_bonus, vec![("production_capacity_factor".to_owned(), 0.2)]);
    assert_eq!(infantry.traits[0].position, (0.0, 0.0), "the rest of the overridden trait is kept");
    assert!(infantry.initial_trait.is_some() && infantry.research_categories == ["armor"]);
    assert_eq!(data.expand(&["test_tanks".to_owned()]), vec!["light_tank_chassis".to_owned()]);
    // `allowed` decides who has which at the start.
    assert!(
        aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_tank_organization").is_some()
            && aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_infantry_organization").is_some()
    );
    assert!(
        aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(POL), "test_tank_organization").is_none()
            && aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(POL), "test_infantry_organization").is_some()
    );
}

#[test]
fn funds_size_up_and_the_trait_tree_rules() {
    let mut w = world();
    let m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_tank_organization").unwrap();
    // FUNDS_FOR_SIZE_UP at size 0; then + LEVEL_FACTOR x size ^ LEVEL_POW.
    let d = w.st.defines.clone();
    assert_eq!(aoww_core::sim::mio::mio_size_up_cost(&w, m), (d.mio_funds_for_size_up as f64 * 100.0).round() as i64);
    let funds = aoww_core::sim::mio::mio_size_up_cost(&w, m) + 5;
    add_mio_funds(&mut w, m, funds);
    assert_eq!(
        (w.production.mio.mios[m as usize].size, w.production.mio.mios[m as usize].points, w.production.mio.mios[m as usize].funds),
        (1, 1, 5)
    );
    let expected = ((d.mio_funds_for_size_up as f64 + d.mio_size_up_level_factor as f64) * 100.0).round() as i64;
    assert_eq!(aoww_core::sim::mio::mio_size_up_cost(&w, m), expected);
    let def = aoww_core::sim::mio::mio_def(&w, m).unwrap().clone();
    let t = |token: &str| def.trait_index(token).unwrap();
    assert!(!unlock_mio_trait(&mut w, m, t("b"), false), "b needs its parent a");
    assert!(unlock_mio_trait(&mut w, m, t("a"), false));
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("has_country_flag = mio_a_done"), GER),
        Some(true),
        "on_complete ran with FROM the owner"
    );
    assert!(!unlock_mio_trait(&mut w, m, t("b"), false), "no points left");
    add_mio_size(&mut w, m, 2);
    assert!(unlock_mio_trait(&mut w, m, t("b"), false));
    assert!(!unlock_mio_trait(&mut w, m, t("c"), false), "mutually exclusive with b");
    assert!(!unlock_mio_trait(&mut w, m, t("d"), false), "needs both b and c");
    // `complete_mio_trait` ignores the rules.
    assert!(unlock_mio_trait(&mut w, m, t("c"), true));
    assert_eq!(w.production.mio.mios[m as usize].points, 1);
}

#[test]
fn a_manufacturer_brings_its_production_bonuses_and_earns_funds() {
    let mut w = production_world();
    assert_eq!(
        aoww_core::sim::equipment_designs::selected_anonymous_production_model(&w, aoww_types::CountryId(GER), EquipmentType::Tanks)
            .unwrap()
            .equipment,
        "light_tank_chassis_1"
    );
    assert_eq!(
        aoww_core::sim::equipment_designs::selected_anonymous_production_model(
            &w,
            aoww_types::CountryId(GER),
            EquipmentType::InfantryWeapons
        )
        .unwrap()
        .equipment,
        "infantry_equipment_1"
    );
    let tanks = line(&mut w, GER, EquipmentType::Tanks);
    let rifles = line(&mut w, GER, EquipmentType::InfantryWeapons);
    let m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_tank_organization").unwrap();
    assert!(!assign_mio(&mut w, CountryId(GER), rifles, Some(m)), "a tank organization makes no rifles");
    assert!(assign_mio(&mut w, CountryId(GER), tanks, Some(m)));
    assert_eq!(mio_production(&w, m, EquipmentType::Tanks), MioProduction { cost: -0.1, ..Default::default() });
    w.production.mio.mios[m as usize].points = 1;
    let a = aoww_core::sim::mio::mio_def(&w, m).unwrap().trait_index("a").unwrap();
    unlock_mio_trait(&mut w, m, a, false);
    assert_eq!(mio_production(&w, m, EquipmentType::Tanks), MioProduction { cost: -0.1, capacity: 0.5, ..Default::default() });
    // A day of production: funds from the IC it put into the line, and more of it.
    let mut plain = w.clone();
    assign_mio(&mut plain, CountryId(GER), tanks, None);
    aoww_core::testkit::scenarios::production(&mut w);
    aoww_core::testkit::scenarios::production(&mut plain);
    assert!(w.production.mio.mios[m as usize].funds > 0);
    let progress = |w: &World| {
        w.production.production_lines[GER as usize]
            .iter()
            .find(|l| l.id == tanks)
            .map(|l| (l.progress, w.equipment.stockpiles[GER as usize]))
            .unwrap()
    };
    assert_ne!(progress(&w), progress(&plain), "the line works faster and cheaper");
    // Reassigning moves it; the AI fills lines without a manufacturer and spends points.
    let mut ai = production_world();
    let l = line(&mut ai, GER, EquipmentType::InfantryWeapons);
    ai.production.mio.mios.iter_mut().for_each(|i| i.points = 1);
    tick_mios(&mut ai);
    let inf = aoww_core::sim::mio::mio_of(&ai, aoww_types::CountryId(GER), "test_infantry_organization").unwrap();
    assert_eq!(mio_line_index(&ai).get(&(GER, l)), Some(&inf));
    assert_eq!(ai.production.mio.mios[inf as usize].traits.len(), 1, "the first open trait");
    ai.session.human_country = Some(POL);
    let p = line(&mut ai, POL, EquipmentType::InfantryWeapons);
    tick_mios(&mut ai);
    assert!(!mio_line_index(&ai).contains_key(&(POL, p)), "the player assigns its own");
    aoww_core::testkit::assert_statecraft_matches_preview(
        &ai,
        &Command::Economy(aoww_core::sim::EconomyCommand::AssignMio {
            owner: CountryId(POL),
            line_id: p,
            organization: Some("test_infantry_organization".into()),
        }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut ai,
        &[Command::Economy(aoww_core::sim::EconomyCommand::AssignMio {
            owner: CountryId(POL),
            line_id: p,
            organization: Some("test_infantry_organization".into()),
        })],
    );
    assert!(mio_line_index(&ai).contains_key(&(POL, p)));
}

#[test]
fn mio_trait_unlock_and_reset_match_cold_template_combat() {
    use aoww_core::testkit::{refresh_fixture_template_combat, reload};

    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../content/own");
    let map = Arc::new(aoww_core::map::load(&dir).unwrap());
    let mut data = aoww_core::game_data::load(&dir).unwrap();
    // No production between the unlock and the next use of the template.
    let org = r#"maker = {
        allowed = { always = yes }
        equipment_type = { infantry_equipment }
        trait = { token = improved position = { x = 0 y = 0 } equipment_bonus = { soft_attack = 0.5 } }
    }"#;
    data.mio = Arc::new(aoww_core::mio::from_texts(&[], &[org.to_owned()]));
    let mut w = aoww_core::sim::new_world(map, &data, WarMode::None, 1.0);
    let owner = CountryId(0);
    let maker = aoww_core::sim::mio::mio_of(&w, owner, "maker").unwrap() as usize;
    w.production.mio.mios[maker].shares = vec![(0, 1_000_000)];
    w.production.mio.mios[maker].points = 1;
    refresh_fixture_template_combat(&mut w, owner.raw());
    let attack = |world: &World| world.countries.template_combat[owner.index()][0].unwrap().attack;
    let base = attack(&w);
    for ai in [true, false] {
        let mut run = w.clone();
        if ai {
            tick_mios(&mut run);
        } else {
            assert!(unlock_mio_trait(&mut run, maker as u32, 0, true));
        }
        assert_eq!(run.production.mio.mios[maker].traits, [0]);
        let cold = attack(&reload(&run));
        assert!(cold > base, "the unlocked trait must improve the template");
        assert_eq!(attack(&run), cold, "stale combat after unlock, ai={ai}");
        reset_mios_of(&mut run, owner);
        assert_eq!(attack(&run), base, "reset must also retire the bonus");
        assert_eq!(attack(&run), attack(&reload(&run)));
    }
}

#[test]
fn actual_new_anonymous_manufacturer_batches_freeze_reliability_without_rewriting_old_stock() {
    use equipment_inventory::{BatchModel, EquipmentBatchKey};
    let mut w = production_world();
    let plan = aoww_core::sim::equipment_designs::selected_anonymous_production_model(
        &w,
        aoww_types::CountryId(GER),
        EquipmentType::InfantryWeapons,
    )
    .unwrap();
    assert_eq!(plan.equipment, "infantry_equipment_1");
    assert_eq!(w.st.equipment.reliability_of(&plan.equipment), 0.5, "the selected concrete rifle keeps the explicit fixture baseline");
    let id = line(&mut w, GER, EquipmentType::InfantryWeapons);
    let maker = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_infantry_organization").unwrap();
    assert!(assign_mio(&mut w, CountryId(GER), id, Some(maker)));
    w.production.production_lines[GER as usize].retain(|line| line.id == id);
    w.production.production_lines[GER as usize][0].factories = 255;
    let org = w.production.mio.mios[maker as usize].org as usize;
    let def = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).mio).organizations[org];
    let initial = def.initial_trait.as_mut().unwrap();
    initial.production_bonus.push(("reliability".into(), 0.25));
    initial.equipment_bonus.push(("reliability".into(), 0.2));
    let before = w.equipment.stockpiles[GER as usize][0];
    let delta = production_batch_reliability_delta(
        &w,
        CountryId(GER),
        EquipmentType::InfantryWeapons,
        0,
        Some(maker),
        mio_production(&w, maker, EquipmentType::InfantryWeapons),
    );
    assert!(delta > 0);
    aoww_core::testkit::scenarios::production(&mut w);
    let made = w.equipment.stockpiles[GER as usize][0] - before;
    assert!(made > 0);
    let key = EquipmentBatchKey { model: BatchModel::Anonymous(0), origin: None, reliability_delta_ppm: delta };
    assert_eq!(w.equipment.named_inventory.stock[GER as usize].2.get(&key), Some(&made));
    assert_eq!(
        w.equipment.named_inventory.stock[GER as usize]
            .reliability_batches(BatchModel::Anonymous(0), before + made)
            .iter()
            .find(|r| r.0 == 0)
            .unwrap()
            .1,
        before
    );
    let saved = w.equipment.named_inventory.stock[GER as usize].clone();
    assign_mio(&mut w, CountryId(GER), id, None);
    aoww_core::testkit::scenarios::production(&mut w);
    assert_eq!(
        w.equipment.named_inventory.stock[GER as usize].2, saved.2,
        "removing the manufacturer cannot rewrite already-produced pieces"
    );
    let design = equipment_designs::EquipmentDesign {
        plan: aoww_core::equipment::DesignPlan {
            stats: std::collections::BTreeMap::from([("reliability".into(), 0.5)]),
            ..Default::default()
        },
        mio_equipment_bonus: std::collections::BTreeMap::from([("reliability".into(), 0.4)]),
        ..Default::default()
    };
    let model = w.equipment.next_design_id;
    w.equipment.next_design_id += 1;
    let mut design = design;
    design.id = model;
    w.equipment.equipment_designs[GER as usize].push(design);
    let delta = production_batch_reliability_delta(
        &w,
        CountryId(GER),
        EquipmentType::InfantryWeapons,
        model,
        Some(maker),
        MioProduction { reliability: 0.5, ..Default::default() },
    );
    assert_eq!(delta, 350_000, "the production layer freezes the effective named baseline once");
    assert!(
        (equipment_batch_reliability(
            &w,
            CountryId(GER),
            aoww_core::sim::equipment_inventory::equipment_design_any(&w, model).unwrap(),
            delta
        ) - 1.05)
            .abs()
            < 1e-6
    );
}

#[test]
fn scripts_reach_organizations() {
    let mut w = world();
    let check = |w: &World, text: &str| aoww_core::script::conditions::trigger(w, &script(text), GER);
    assert_eq!(
        check(
            &w,
            "mio:test_tank_organization = { has_mio_size = 0 has_mio_equipment_type = test_tanks has_mio_research_category = armor }"
        ),
        Some(true)
    );
    assert_eq!(check(&w, "mio:test_tank_organization = { has_mio_equipment_type = infantry_equipment }"), Some(false));
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("mio:test_tank_organization = { has_mio_size = 0 }"), POL),
        Some(false),
        "POL has none"
    );
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("mio:test_tank_organization = { add_mio_size = 2 complete_mio_trait = c add_mio_funds = 10 }"),
        GER,
    );
    let m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_tank_organization").unwrap();
    assert_eq!(
        (w.production.mio.mios[m as usize].size, w.production.mio.mios[m as usize].points, w.production.mio.mios[m as usize].funds),
        (2, 2, 1000)
    );
    assert_eq!(
        check(
            &w,
            "mio:test_tank_organization = { has_mio_size > 1 is_mio_trait_completed = c has_mio_trait = c NOT = { has_mio_trait = b } }"
        ),
        Some(true)
    );
    assert_eq!(
        check(&w, "any_military_industrial_organization = { is_military_industrial_organization = test_infantry_organization }"),
        Some(true)
    );
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("every_military_industrial_organization = { limit = { has_mio_size < 1 } add_mio_funds_gain_factor = 0.5 }"),
        GER,
    );
    let inf = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_infantry_organization").unwrap();
    assert_eq!((w.production.mio.mios[inf as usize].funds_gain, w.production.mio.mios[m as usize].funds_gain), (500, 0));
    // A country trigger in the organization's scope is its owner's.
    assert_eq!(check(&w, "mio:test_tank_organization = { tag = GER owner = { tag = GER } }"), Some(true));
}

#[test]
fn manufacturer_daily_pp_charges_only_actual_owned_active_lines() {
    let mut w = world();
    let m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_tank_organization").unwrap();
    w.production.mio.mios[m as usize].task_capacity = 20;
    let first = line(&mut w, GER, EquipmentType::Tanks);
    let second = line(&mut w, GER, EquipmentType::Tanks);
    let idle = line(&mut w, GER, EquipmentType::Tanks);
    let complete = line(&mut w, GER, EquipmentType::Tanks);
    for id in [first, second, idle, complete] {
        assert!(assign_mio(&mut w, CountryId(GER), id, Some(m)));
    }
    w.production.production_lines[GER as usize].iter_mut().find(|l| l.id == idle).unwrap().factories = 0;
    w.production.production_lines[GER as usize].iter_mut().find(|l| l.id == complete).unwrap().remaining = Some(0);
    let foreign = line(&mut w, POL, EquipmentType::InfantryWeapons);
    let foreign_mio = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(POL), "test_infantry_organization").unwrap();
    assert!(assign_mio(&mut w, CountryId(POL), foreign, Some(foreign_mio)));
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).mio_manufacturer_pp_per_day = 0.0;
    let baseline = political_power_daily(&w, GER);
    let foreign_baseline = political_power_daily(&w, POL);
    w.countries.country_mods[GER as usize].mio_manufacturer_assign_cost = -0.25;
    let org = w.production.mio.mios[m as usize].org as usize;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).mio).organizations[org]
        .initial_trait
        .as_mut()
        .unwrap()
        .organization_modifier
        .push(("military_industrial_organization_industrial_manufacturer_assign_cost".into(), -0.25));
    assert_eq!(political_power_daily(&w, GER), baseline, "native default zero preserves daily PP");
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).mio_manufacturer_pp_per_day = 0.2;
    assert!(
        (baseline - political_power_daily(&w, GER) - 0.2).abs() < 1e-6,
        "two active MIL lines each pay .2 * (1 - .25 country - .25 trait)"
    );
    assert!((foreign_baseline - political_power_daily(&w, POL) - 0.2).abs() < 1e-6, "foreign manufacturer is charged to its actual owner");
    assign_mio(&mut w, CountryId(GER), first, None);
    assert!((baseline - political_power_daily(&w, GER) - 0.1).abs() < 1e-6);
    w.countries.country_mods[GER as usize].mio_manufacturer_assign_cost = -2.0;
    assert_eq!(political_power_daily(&w, GER), baseline, "cost reductions clamp at zero instead of generating PP");
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn real_germany_runs_its_organizations() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let d = &w.st.defines;
    assert_eq!(
        (d.mio_funds_for_size_up, d.mio_size_up_level_factor, d.mio_size_up_level_pow, d.mio_traits_per_size_up),
        (700.0, 100.0, 1.8, 1)
    );
    assert_eq!((d.mio_funds_per_ic, d.mio_max_funds_per_day), (0.1, 100.0));
    let ger = data.tag("GER").unwrap();
    let mine: Vec<u32> = (0..w.production.mio.mios.len() as u32).filter(|&m| w.production.mio.mios[m as usize].country == ger).collect();
    assert!(mine.len() >= 10, "Germany's organizations: {}", mine.len());
    assert!(
        aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(ger), "GER_krupp_organization").is_some()
            || mine.iter().any(|&m| aoww_core::sim::mio::mio_def(&w, m).is_some_and(|d| d.token.starts_with("GER_")))
    );
    for _ in 0..30 {
        aoww_core::sim::world_day::step_day(&mut w);
    }
    let working: Vec<u32> = mine.iter().copied().filter(|&m| !w.production.mio.mios[m as usize].lines.is_empty()).collect();
    assert!(!working.is_empty(), "the AI gives its lines manufacturers");
    assert!(
        working.iter().any(|&m| w.production.mio.mios[m as usize].funds > 0 || w.production.mio.mios[m as usize].size > 0),
        "and they earn funds"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn real_infantry_made_by_an_organization_hits_harder() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    // A German organization for infantry equipment with a soft attack trait.
    let (m, t) = (0..w.production.mio.mios.len() as u32)
        .filter(|&m| w.production.mio.mios[m as usize].country == ger)
        .find_map(|m| {
            let d = aoww_core::sim::mio::mio_def(&w, m)?;
            if !types_cover(&w, &d.equipment_type, EquipmentType::InfantryWeapons) {
                return None;
            }
            let t = d.traits.iter().position(|t| {
                t.limit_to_equipment_type.is_empty() && t.equipment_bonus.iter().any(|(k, v)| k == "soft_attack" && *v > 0.0)
            })?;
            Some((m, t))
        })
        .expect("Germany has an infantry organization with a soft attack trait");
    let soft = |w: &World| w.countries.template_combat[ger as usize].iter().flatten().map(|t| t.profile.soft_attack).sum::<f32>();
    let base = soft(&w);
    assert!(unlock_mio_trait(&mut w, m, t, true));
    w.production.mio.mios[m as usize].shares = vec![(0, 500_000)];
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, aoww_core::sim::CountryId(ger));
    assert!(aoww_core::sim::mio::mio_equipment_bonus(&w, ger)[0].soft_attack > 0.0);
    assert!(soft(&w) > base, "{base} -> {}", soft(&w));
    // A day of production keeps shares current and the world runs on.
    aoww_core::sim::world_day::step_day(&mut w);
}

fn research_world() -> World {
    let mut w = world();
    let tech = aoww_core::tech::Technology {
        tactics: Vec::new(),
        id: "test_armor".into(),
        folder: "armor_folder".into(),
        source_file: String::new(),
        sub_technology_parents: Vec::new(),
        x: 0,
        y: 0,
        start_year: 1936,
        research_cost: 1.0,
        prerequisites: Vec::new(),
        leads_to: Vec::new(),
        xor: Vec::new(),
        ai_weight: 1.0,
        categories: vec!["armor".into()],
        ai_will_do: None,
        allow: None,
        research_speed: 0.0,
        factory_output: 0.0,
        civ_speed: 0.0,
        soft_attack: 0.0,
        hard_attack: 0.0,
        defense: 0.0,
        enables: Vec::new(),
        enables_subunits: Vec::new(),
        enables_modules: Vec::new(),
        enables_buildings: Vec::new(),
        refinery_rubber: 0,
        sub_unit_modifiers: Default::default(),
        country_modifiers: Default::default(),
        ideology_acceptance: Default::default(),
        special_project_speed_modifiers: Default::default(),
        special_project_specialization: Vec::new(),
    };
    let mut other = tech.clone();
    other.id = "test_infantry".into();
    other.categories = vec!["infantry".into()];
    other.folder = "infantry_folder".into();
    Arc::get_mut(&mut w.st).unwrap().tech =
        Arc::new(aoww_core::tech::TechData { id_to_index: [(tech.id.clone(), 0), (other.id.clone(), 1)].into(), techs: vec![tech, other] });
    for r in &mut w.research.researched {
        *r = vec![false; 2];
    }
    for r in &mut w.research.current_research {
        r.clear();
    }
    w.research.tech_manual.fill(true);
    w
}

fn research_command(owner: u16, slot: u8, tech: u16) -> Command {
    Command::Country(aoww_core::sim::CountryCommand::ResearchWithMio {
        owner: CountryId(owner),
        slot,
        tech,
        organization: "test_tank_organization".into(),
    })
}

use aoww_core::testkit::encode_world as save_research;

use aoww_core::testkit::decode_world as load_research;

fn install_research_callbacks(w: &mut World, m: u32) {
    let org = w.production.mio.mios[m as usize].org as usize;
    let d = &mut Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().mio).organizations[org];
    d.on_design_team_assigned_to_tech =
        Some(script("add_mio_research_bonus = 0.01 FROM = { add_to_variable = { var = assigned value = 1 } }"));
    d.on_tech_research_cancelled = Some(script("FROM = { add_to_variable = { var = cancelled value = 1 } }"));
    d.on_tech_research_completed = Some(script(
        "if = { limit = { has_mio_size > 0 owner = { has_tech = test_armor } } add_mio_funds = 1 FROM = { add_to_variable = { var = completed value = 1 } } }",
    ));
}

fn callback_count(w: &World, country: u16, name: &str) -> f64 {
    w.script_vars.country_vars[country as usize].get(name).copied().unwrap_or(0.0)
}

const GOAL_POLICIES: &str = r#"
one = { cost = 10 cooldown = 3 allowed = { always = yes } available = { has_mio_size > 5 }
    equipment_bonus = { same_as_mio = { soft_attack = 0.2 reliability = 0.1 build_cost_ic = -0.1 } }
    production_bonus = { armor = { production_resource_need_factor = -0.1 production_conversion_speed_factor = 0.3 } }
    organization_modifier = { military_industrial_organization_research_bonus = 0.2 }
    on_add = { FROM = { add_to_variable = { var = policy_add value = 1 } } }
    on_remove = { FROM = { add_to_variable = { var = policy_remove value = 1 } } }
}
two = { cost = 20 cooldown = 4 allowed = { always = yes } }
never = { allowed = { owner = { has_country_flag = start_eligible } } }
"#;

fn goal_policy_world() -> World {
    let mut w = research_world();
    Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().mio).load_policy_texts(&[GOAL_POLICIES.into()]);
    init_mios(&mut w);
    w.politics.political_power[GER as usize] = 10_000;
    w
}

#[test]
fn mio_policy_cost_cooldown_callbacks_and_atomic_failure() {
    let mut w = goal_policy_world();
    let m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_tank_organization").unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(!attach_mio_policy(&mut w, CountryId(GER), m, Some(0)), "size condition");
    assert!(!attach_mio_policy(&mut w, CountryId(POL), m, Some(1)), "owner");
    assert!(!attach_mio_policy(&mut w, CountryId(GER), m, Some(u16::MAX)), "unknown policy");
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    add_mio_size(&mut w, m, 6);
    w.politics.political_power[GER as usize] = 999;
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(!attach_mio_policy(&mut w, CountryId(GER), m, Some(0)));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    w.politics.political_power[GER as usize] = 10_000;
    assert!(attach_mio_policy(&mut w, CountryId(GER), m, Some(0)));
    assert_eq!(w.politics.political_power[GER as usize], 9000);
    assert_eq!(callback_count(&w, GER, "policy_add"), 1.0);
    assert!(attach_mio_policy(&mut w, CountryId(GER), m, Some(0)), "same policy is a no-op");
    assert!(!attach_mio_policy(&mut w, CountryId(GER), m, Some(1)));
    assert!(!attach_mio_policy(&mut w, CountryId(GER), m, None));
    w.day = 3;
    assert!(attach_mio_policy(&mut w, CountryId(GER), m, Some(1)));
    assert_eq!(w.politics.political_power[GER as usize], 7000);
    assert_eq!(callback_count(&w, GER, "policy_remove"), 1.0);
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("mio:test_tank_organization = { has_mio_policy_active = two }"), GER),
        Some(true)
    );
}

#[test]
fn mio_policy_allowed_snapshot_and_typed_bonuses() {
    let mut w = goal_policy_world();
    let m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_tank_organization").unwrap();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_country_flag = start_eligible"), GER);
    assert_eq!(
        aoww_core::script::conditions::trigger(&w, &script("mio:test_tank_organization = { has_mio_policy = never }"), GER),
        Some(false)
    );
    assert!(!attach_mio_policy(&mut w, CountryId(GER), m, Some(2)), "allowed was frozen before this flag");
    add_mio_size(&mut w, m, 6);
    assert!(attach_mio_policy(&mut w, CountryId(GER), m, Some(0)));
    let p = mio_production(&w, m, EquipmentType::Tanks);
    assert!((p.resource_need + 0.1).abs() < 0.0001 && (p.conversion_speed - 0.3).abs() < 0.0001);
    assert_eq!(mio_production(&w, m, EquipmentType::InfantryWeapons).resource_need, 0.0);
    let bonus = mio_design_equipment_bonus(&w, m, "light_tank_chassis", EquipmentType::Tanks);
    assert!((bonus["soft_attack"] - 0.2).abs() < 0.0001);
    assert!((aoww_core::sim::mio::mio_research_bonus(&w, m) - 0.25).abs() < 0.0001);
}

fn goal_resource_line(manufacturer_resource_factor: f32) -> (World, u32, u32) {
    let mut w = world();
    let c = GER as usize;
    for lines in &mut w.production.production_lines {
        lines.clear();
    }
    for resources in &mut w.resources.state_resources {
        resources[res::STEEL] = 0;
    }
    w.session.human_country = Some(GER);
    w.research.tech_factory_output[c] = 0.0;
    w.countries.country_mods[c].factory_output = 0.0;
    let m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_infantry_organization").unwrap();
    let org = w.production.mio.mios[m as usize].org as usize;
    let def = &mut Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().mio).organizations[org];
    def.initial_trait.as_mut().unwrap().production_bonus.push(("production_resource_need_factor".into(), manufacturer_resource_factor));
    let id = w.equipment.next_design_id;
    w.equipment.next_design_id += 1;
    let mut plan =
        aoww_core::equipment::DesignPlan { equipment: "infantry_equipment".into(), ic_cost: 100, complete: true, ..Default::default() };
    plan.resources[res::STEEL] = 3;
    w.equipment.equipment_designs[c].push(aoww_core::sim::equipment_designs::EquipmentDesign {
        id,
        version: 1,
        name: "resource fixture".into(),
        plan,
        kind: Some(EquipmentType::InfantryWeapons),
        ready: true,
        allow_without_tech: true,
        mio_equipment_bonus: std::collections::BTreeMap::from([("resources".into(), -0.5)]),
        ..Default::default()
    });
    let l = line(&mut w, GER, EquipmentType::InfantryWeapons);
    let line = w.production.production_lines[c].iter_mut().find(|line| line.id == l).unwrap();
    line.design_id = id;
    line.factories = 2;
    line.efficiency = 1000;
    assert!(assign_mio(&mut w, CountryId(GER), l, Some(m)));
    (w, m, l)
}

#[test]
fn manufacturer_throughput_leaves_resource_orders_alone() {
    let (mut w, m, _) = goal_resource_line(0.0);
    let c = GER as usize;
    let org = w.production.mio.mios[m as usize].org as usize;
    let def = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).mio).organizations[org];
    def.initial_trait.as_mut().unwrap().production_bonus =
        vec![("production_cost_factor".into(), -0.5), ("production_capacity_factor".into(), 0.5)];
    // Two factories at 1.5 steel each, however many items they make.
    assert_eq!(resource_need(&w)[c][res::STEEL], 3);
    w.production.production_lines[c][0].remaining = Some(2);
    assert_eq!(resource_need(&w)[c][res::STEEL], 3, "an open order keeps its factories supplied");
    w.production.production_lines[c][0].remaining = Some(0);
    assert_eq!(resource_need(&w)[c][res::STEEL], 0, "a finished order needs nothing");
}

#[test]
fn mio_fractional_design_and_manufacturer_resources_reach_trade_and_production() {
    let (mut w, m, l) = goal_resource_line(-0.5);
    let c = GER as usize;
    let line = w.production.production_lines[c].iter().find(|line| line.id == l).unwrap();
    let bonus = mio_production_for_design(&w, m, line.equipment_type, line.design_id);
    assert_eq!(line_resource_cost(&w, c, line, bonus.resource_need)[res::STEEL], 0.75);
    assert_eq!(bonus.cost, -0.1);
    // Two factories at 0.75: rounding per factory to an integer would change the total.
    let expected = 2;
    assert_eq!(resource_need(&w)[c][res::STEEL], expected);
    trade(&mut w);
    assert_eq!(w.commerce.trade.res_need[c][res::STEEL], expected);
    assert!(w.commerce.trade.res_shortage[c][res::STEEL] > 0.0);
    let before = w.equipment.stockpiles[c][0];
    aoww_core::testkit::scenarios::production(&mut w);
    assert_eq!(w.production.production_lines[c].iter().find(|line| line.id == l).unwrap().penalty, 50);
    assert!(w.equipment.stockpiles[c][0] > before);
}

#[test]
fn mio_zero_resource_need_avoids_requests_and_other_lines_shortage_penalty() {
    let (mut w, m, l) = goal_resource_line(-1.0);
    let c = GER as usize;
    let design = w.production.production_lines[c].iter().find(|line| line.id == l).unwrap().design_id;
    assert_eq!(resource_need(&w)[c][res::STEEL], 0);
    let other = line(&mut w, GER, EquipmentType::InfantryWeapons);
    let other_line = w.production.production_lines[c].iter_mut().find(|line| line.id == other).unwrap();
    other_line.design_id = design;
    other_line.factories = 2;
    other_line.efficiency = 1000;
    assert_eq!(w.production.mio.mios[m as usize].lines, [l]);
    let other_need = 3;
    assert_eq!(resource_need(&w)[c][res::STEEL], other_need);
    trade(&mut w);
    assert_eq!(w.commerce.trade.res_need[c][res::STEEL], other_need, "only the unassigned line requests steel");
    assert!(w.commerce.trade.res_shortage[c][res::STEEL] > 0.0);
    let before = w.equipment.stockpiles[c][0];
    aoww_core::testkit::scenarios::production(&mut w);
    assert_eq!(w.production.production_lines[c].iter().find(|line| line.id == l).unwrap().penalty, 0);
    assert_eq!(w.production.production_lines[c].iter().find(|line| line.id == other).unwrap().penalty, 50);
    assert!(w.equipment.stockpiles[c][0] > before);
}

#[test]
fn mio_policy_country_adjustments_and_modifiers() {
    let mut w = goal_policy_world();
    let m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_tank_organization").unwrap();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_mio_policy_cost = { policy = two value = -10 } add_mio_policy_cooldown = { policy = two value = -3 }"),
        GER,
    );
    w.countries.country_mods[GER as usize].mio_policy_cost = -0.5;
    w.countries.country_mods[GER as usize].mio_policy_cooldown = 1.0;
    assert!(attach_mio_policy(&mut w, CountryId(GER), m, Some(1)));
    assert_eq!(w.politics.political_power[GER as usize], 9500);
    w.day = 1;
    assert!(!attach_mio_policy(&mut w, CountryId(GER), m, None));
    w.day = 2;
    assert!(attach_mio_policy(&mut w, CountryId(GER), m, None));
}

#[test]
fn mio_task_capacity_counts_research_and_manufacturing() {
    let mut w = goal_policy_world();
    let m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_tank_organization").unwrap();
    let defs = Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().defines);
    defs.mio_enable_task_capacity = true;
    defs.mio_initial_task_capacity = 1;
    let l = line(&mut w, GER, EquipmentType::Tanks);
    assert!(assign_mio(&mut w, CountryId(GER), l, Some(m)));
    assert!(!start_research_with_mio(&mut w, CountryId(GER), 0, 0, Some(m)));
    assert_eq!(aoww_core::sim::mio::mio_tasks(&w, m), 1);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("mio:test_tank_organization = { add_mio_task_capacity = 1 }"), GER);
    assert_eq!(aoww_core::sim::mio::mio_task_capacity(&w, m), 2);
    assert!(start_research_with_mio(&mut w, CountryId(GER), 0, 0, Some(m)));
    assert_eq!(aoww_core::sim::mio::mio_tasks(&w, m), 2);
    assert!(change_research_mio(&mut w, CountryId(GER), 0, 0, Some(m)), "existing slot is not a new task");
    assert!(assign_mio(&mut w, CountryId(GER), l, Some(m)), "existing line is not a new task");
    cancel_research_with_mio(&mut w, CountryId(GER), 0);
    assert_eq!(aoww_core::sim::mio::mio_tasks(&w, m), 1);
    assert!(assign_mio(&mut w, CountryId(GER), l, None));
    assert_eq!(aoww_core::sim::mio::mio_tasks(&w, m), 0);
}

#[test]
fn mio_typed_variable_scope_copy_clear_and_number_collision() {
    let mut w = goal_policy_world();
    let m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_tank_organization").unwrap();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "set_variable = { chosen = mio:test_tank_organization } set_variable = { copied = var:chosen } var:copied = { add_mio_funds = 10 owner = { set_country_flag = typed_owner } }",
        ),
        GER,
    );
    assert_eq!(w.production.mio.mios[m as usize].funds, 1000);
    assert_eq!(
        aoww_core::script::conditions::trigger(
            &w,
            &script("var:chosen = { has_mio_size = 0 owner = { has_country_flag = typed_owner } FROM = { original_tag = GER } }"),
            GER
        ),
        Some(true)
    );
    let encoded = mio_reference_number(GER, w.production.mio.mios[m as usize].org);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("set_variable = {{ ordinary = {encoded:.0} }} var:ordinary = {{ add_mio_funds = 99 }}")),
        GER,
    );
    assert_eq!(w.production.mio.mios[m as usize].funds, 1000, "same negative number without a type tag cannot resolve a MIO");
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_to_variable = { chosen = 0 } var:chosen = { add_mio_funds = 99 } clear_variable = copied"),
        GER,
    );
    assert_eq!(w.production.mio.mios[m as usize].funds, 1000, "arithmetic strips reference type, including +0");
    assert!(w.production.mio.mios.iter().all(|i| i.variable_refs.is_empty()));
}

#[test]
fn mio_typed_variable_foreign_owner_is_preserved() {
    let mut w = goal_policy_world();
    let foreign = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(POL), "test_infantry_organization").unwrap();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "POL = { set_variable = { chosen = mio:test_infantry_organization } } set_variable = { foreign = var:POL.chosen } var:foreign = { add_mio_funds = 3 owner = { set_country_flag = actual_owner } }",
        ),
        GER,
    );
    assert_eq!(w.production.mio.mios[foreign as usize].funds, 300);
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_country_flag = actual_owner"), POL), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_country_flag = actual_owner"), GER), Some(false));
    assert!(mio_reference_state_valid(&w));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn mio_real_foreign_invitation_actual_targeted_command() {
    use aoww_core::targeted_decision_candidates::TargetId;
    use aoww_core::targeted_decision_runtime::TargetedVerdict;
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let eth = data.tag("ETH").unwrap();
    let ger = data.tag("GER").unwrap();
    assert!(w.st.installed_dlcs.contains("Arms Against Tyranny") && w.st.installed_dlcs.contains("By Blood Alone"));
    let category = "foreign_mio_decisions_category";
    let decision = "invite_GER_henschel_organization";
    assert!(w.st.targeted_decisions.find_record(category, decision).is_some());
    complete_focus_by_id(&mut w, eth, "ETH_invite_foreign_industrialists");
    assert!(completed_focus(&w, eth, "ETH_invite_foreign_industrialists"));
    let baseline = diplomatic_opinion_milli(&w, ger, eth).unwrap();
    assert!(change_opinion_modifier(&mut w, ger, eth, "cheat_opinion_modifier_good", false));
    assert_eq!(script_opinion_modifier_milli(&w, ger, eth, "cheat_opinion_modifier_good"), Some(100_000));
    assert_eq!(
        diplomatic_opinion_milli(&w, ger, eth),
        Some((baseline + 100_000).clamp(-100_000, 100_000)),
        "template trust cap applies before the final relation cap"
    );
    w.politics.political_power[eth as usize] = 50_000;
    let m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(eth), "GER_henschel_organization")
        .expect("allowed creates the invited country's local instance at start");
    assert!(!aoww_core::sim::mio::mio_enabled(&w, m));
    let before = aoww_core::sim::world_day::checksum(&w);
    let preview = targeted_preview(&mut w, eth, category, decision).unwrap();
    assert!(preview.entries.iter().any(|e| e.target == TargetId::Country(ger) && e.verdict == TargetedVerdict::Allowed), "{preview:?}");
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::TakeTargetedDecision {
            owner: CountryId(eth),
            category: category.into(),
            decision: decision.into(),
            target: TargetId::Country(ger),
        })],
    );
    assert_eq!(w.politics.political_power[eth as usize], 45_000);
    assert!(w.script_vars.flags[eth as usize].contains("has_invited_henschel_mio_flag"));
    assert!(aoww_core::sim::mio::mio_enabled(&w, m));
    let l = line(&mut w, eth, EquipmentType::Tanks);
    assert!(assign_mio(&mut w, CountryId(eth), l, Some(m)));
    let before = aoww_core::sim::world_day::checksum(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::TakeTargetedDecision {
            owner: CountryId(eth),
            category: category.into(),
            decision: decision.into(),
            target: TargetId::Country(ger),
        })],
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "fire_only_once blocks repeated invitation");
    let bytes = save_research(&w).unwrap();
    let Some((mut loaded, _)) = aoww_core::testkit::real_world(WarMode::None) else { panic!("game data vanished") };
    load_research(&mut loaded, bytes).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    let m = aoww_core::sim::mio::mio_of(&loaded, aoww_types::CountryId(eth), "GER_henschel_organization").unwrap();
    assert!(aoww_core::sim::mio::mio_enabled(&loaded, m));
    assert!(loaded.production.mio.mios[m as usize].lines.contains(&l));
}

fn manufacturer_callbacks(w: &mut World, m: u32) {
    let org = w.production.mio.mios[m as usize].org as usize;
    let d = &mut Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().mio).organizations[org];
    d.on_industrial_manufacturer_assigned = Some(script("FROM = { add_to_variable = { var = maker_assigned value = 1 } }"));
    d.on_industrial_manufacturer_unassigned =
        Some(script("FROM = { add_to_variable = { var = maker_unassigned value = 1 } set_country_flag = old_maker_cleared }"));
}

#[test]
fn mio_manufacturer_callbacks_actual_changes_only_and_atomic() {
    let mut w = world();
    let tank = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_tank_organization").unwrap();
    let inf = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_infantry_organization").unwrap();
    let foreign = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(POL), "test_infantry_organization").unwrap();
    manufacturer_callbacks(&mut w, tank);
    manufacturer_callbacks(&mut w, inf);
    let l = line(&mut w, GER, EquipmentType::Tanks);
    let rifles = line(&mut w, GER, EquipmentType::InfantryWeapons);
    let before = aoww_core::sim::world_day::checksum(&w);
    for (line, mio) in [(u32::MAX, Some(tank)), (rifles, Some(tank)), (l, Some(foreign)), (l, Some(u32::MAX))] {
        assert!(!assign_mio(&mut w, CountryId(GER), line, mio));
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    }
    assert!(assign_mio(&mut w, CountryId(GER), l, Some(tank)));
    assert_eq!(callback_count(&w, GER, "maker_assigned"), 1.0);
    assert!(assign_mio(&mut w, CountryId(GER), l, Some(tank)));
    assert_eq!(callback_count(&w, GER, "maker_assigned"), 1.0);
    assert!(assign_mio(&mut w, CountryId(GER), l, None));
    assert!(assign_mio(&mut w, CountryId(GER), l, None));
    assert_eq!(callback_count(&w, GER, "maker_unassigned"), 1.0);
    assert_eq!(callback_count(&w, POL, "maker_assigned"), 0.0, "FROM is the actual owner");
}

#[test]
fn mio_manufacturer_replacement_callback_order_and_deleted_line() {
    let mut w = world();
    let old = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_tank_organization").unwrap();
    let new = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_infantry_organization").unwrap();
    manufacturer_callbacks(&mut w, old);
    let org = w.production.mio.mios[new as usize].org as usize;
    let d = &mut Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().mio).organizations[org];
    d.equipment_type = vec!["test_tanks".into()];
    d.on_industrial_manufacturer_assigned = Some(script(
        "FROM = { if = { limit = { has_country_flag = old_maker_cleared } add_to_variable = { var = replacement_assigned value = 1 } } }",
    ));
    d.on_industrial_manufacturer_unassigned = Some(script("FROM = { add_to_variable = { var = replacement_unassigned value = 1 } }"));
    let l = line(&mut w, GER, EquipmentType::Tanks);
    assert!(assign_mio(&mut w, CountryId(GER), l, Some(old)));
    assert!(assign_mio(&mut w, CountryId(GER), l, Some(new)));
    assert_eq!(callback_count(&w, GER, "maker_unassigned"), 1.0);
    assert_eq!(callback_count(&w, GER, "replacement_assigned"), 1.0, "old unassignment precedes new assignment");
    w.production.production_lines[GER as usize].retain(|line| line.id != l);
    tick_mios(&mut w);
    tick_mios(&mut w);
    assert_eq!(callback_count(&w, GER, "replacement_unassigned"), 1.0);
    assert!(!mio_line_index(&w).contains_key(&(GER, l)));
}

#[test]
fn backend_batch_789_mio_callback_scope_replacement_and_cancel_once() {
    let mut w = research_world();
    let m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_tank_organization").unwrap();
    install_research_callbacks(&mut w, m);
    w.event_queue.script_from = POL;
    w.event_queue.script_from_state = w.st.states.len() - 1;
    let previous_from = (w.event_queue.script_from, w.event_queue.script_from_state);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[research_command(GER, 0, 0)]);
    assert_eq!(callback_count(&w, GER, "assigned"), 1.0);
    assert_eq!(callback_count(&w, POL, "assigned"), 0.0);
    assert_eq!(w.production.mio.mios[m as usize].research_bonus, 10, "effect runs in organization scope");
    assert_eq!(
        (w.event_queue.script_from, w.event_queue.script_from_state),
        previous_from,
        "country and state FROM restored after callback"
    );
    w.research.research_bonuses[GER as usize].push(ResearchBonus {
        bonus: 1.0,
        uses: 1,
        categories: vec!["armor".into()],
        ..Default::default()
    });
    let before = aoww_core::sim::world_day::checksum(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[research_command(GER, 0, 1), research_command(GER, 99, 0)]);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "invalid replacements fire no callback and spend no reward");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(GER), slot: 0, tech: 1 })],
    );
    assert_eq!(callback_count(&w, GER, "cancelled"), 1.0);
    assert!(w.production.mio.mio_research_teams.is_empty());
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[research_command(GER, 0, 0)]);
    assert_eq!(callback_count(&w, GER, "assigned"), 2.0);
    assert!(w.research.research_bonuses[GER as usize].is_empty());
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Country(aoww_core::sim::CountryCommand::CancelResearch { owner: CountryId(GER), slot: 0 }),
            Command::Country(aoww_core::sim::CountryCommand::CancelResearch { owner: CountryId(GER), slot: 0 }),
        ],
    );
    assert_eq!(callback_count(&w, GER, "cancelled"), 2.0);
    assert_eq!(callback_count(&w, GER, "completed"), 0.0);
    assert_eq!(w.production.mio.mios[m as usize].funds, 0);
}

#[test]
fn backend_batch_789_mio_replacement_callbacks_commit_before_effects() {
    let mut w = research_world();
    Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().tech).techs[1].categories = vec!["armor".into()];
    let old = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_tank_organization").unwrap();
    let new = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_infantry_organization").unwrap();
    let (old_org, new_org) = (w.production.mio.mios[old as usize].org as usize, w.production.mio.mios[new as usize].org as usize);
    let defs = &mut Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().mio).organizations;
    defs[old_org].on_tech_research_cancelled =
        Some(script("FROM = { set_country_flag = cancelled_old_team add_tech_bonus = { bonus = 0.5 uses = 1 category = armor } }"));
    defs[new_org].on_design_team_assigned_to_tech = Some(script(
        "FROM = { if = { limit = { has_country_flag = cancelled_old_team } add_to_variable = { var = assigned value = 1 } } }",
    ));
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[research_command(GER, 0, 0)]);
    w.research.research_bonuses[GER as usize].push(ResearchBonus {
        bonus: 1.0,
        uses: 1,
        categories: vec!["armor".into()],
        ..Default::default()
    });
    let days = preview_research_days_with_mio(&w, CountryId(GER), 1, Some(new)).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::ResearchWithMio {
            owner: CountryId(GER),
            slot: 0,
            tech: 1,
            organization: "test_infantry_organization".into(),
        })],
    );
    assert_eq!(w.research.current_research[GER as usize][0], Some((1, 0, days)));
    assert_eq!(aoww_core::sim::mio::mio_research_team(&w, aoww_types::CountryId(GER), 0), Some(new));
    assert_eq!(callback_count(&w, GER, "assigned"), 1.0, "old cancellation precedes new assignment");
    assert_eq!(w.research.research_bonuses[GER as usize].len(), 1);
    assert_eq!(
        w.research.research_bonuses[GER as usize][0].bonus, 0.5,
        "old hook reward survives; original reward was spent before effects"
    );
}

#[test]
fn backend_batch_789_license_research_combines_mio_country_and_limited_reward() {
    let mut w = research_world();
    Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().tech).techs[0].enables = vec!["licensed_tank".into()];
    w.commerce.equipment_market.licenses.push(ProductionLicense {
        licensor: POL,
        licensee: GER,
        equipment: "licensed_tank".into(),
        ..Default::default()
    });
    w.countries.country_mods[GER as usize].research_speed = 0.1;
    w.research.research_bonuses[GER as usize].push(ResearchBonus {
        bonus: 1.0,
        uses: 1,
        categories: vec!["armor".into()],
        ..Default::default()
    });
    let m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_tank_organization").unwrap();
    assert_eq!(preview_research_days_with_mio(&w, CountryId(GER), 0, Some(m)), Some(37));
    assert_eq!(
        aoww_core::sim::research_eligibility::preview_research_bonus_desc(&w, CountryId(GER), 0).as_deref(),
        Some("+100%; license +20% speed")
    );
    let before = aoww_core::sim::world_day::checksum(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[research_command(GER, 99, 0)]);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[research_command(GER, 0, 0)]);
    assert_eq!(w.research.current_research[GER as usize][0], Some((0, 0, 37)));
    assert!(w.research.research_bonuses[GER as usize].is_empty());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn backend_batch_789_mio_real_hook_contract_and_lifecycle() {
    let Some(dir) = aoww_core::testkit::game_dir() else { return };
    let documentation =
        std::fs::read_to_string(dir.join("common/military_industrial_organization/organizations/_documentation.md")).unwrap();
    for key in ["on_design_team_assigned_to_tech", "on_tech_research_cancelled", "on_tech_research_completed"] {
        assert!(documentation.contains(key), "original data documents {key}");
    }
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let (m, tech) = (0..w.production.mio.mios.len() as u32)
        .filter(|&m| w.production.mio.mios[m as usize].country == ger)
        .find_map(|m| {
            (0..w.st.tech.techs.len() as u16)
                .find(|&t| {
                    aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(ger), t) == ResearchEligibility::Allowed
                        && aoww_core::sim::mio::mio_can_research(&w, aoww_types::CountryId(ger), t, m)
                })
                .map(|t| (m, t))
        })
        .unwrap();
    // Vanilla documents these optional hooks; this fixture supplies them to a real organization.
    let org = w.production.mio.mios[m as usize].org as usize;
    let d = &mut Arc::make_mut(&mut Arc::make_mut(&mut w.st).mio).organizations[org];
    d.on_design_team_assigned_to_tech = Some(script("FROM = { add_to_variable = { var = assigned value = 1 } }"));
    d.on_tech_research_cancelled = Some(script("FROM = { add_to_variable = { var = cancelled value = 1 } }"));
    d.on_tech_research_completed = Some(script("FROM = { add_to_variable = { var = completed value = 1 } }"));
    let command = Command::Country(aoww_core::sim::CountryCommand::ResearchWithMio {
        owner: CountryId(ger),
        slot: 0,
        tech,
        organization: aoww_core::sim::mio::mio_def(&w, m).unwrap().token.clone(),
    });
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[command.clone(), Command::Country(aoww_core::sim::CountryCommand::CancelResearch { owner: CountryId(ger), slot: 0 }), command],
    );
    let total = w.research.current_research[ger as usize][0].unwrap().2;
    w.research.current_research[ger as usize][0] = Some((tech, total - 1, total));
    aoww_core::testkit::scenarios::research(&mut w);
    aoww_core::testkit::scenarios::research(&mut w);
    assert_eq!(
        (callback_count(&w, ger, "assigned"), callback_count(&w, ger, "cancelled"), callback_count(&w, ger, "completed")),
        (2.0, 1.0, 1.0)
    );
}

#[test]
fn backend_daily_mio_research_bonus_preview_cost_and_completion() {
    let mut w = research_world();
    let m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_tank_organization").unwrap();
    assert_eq!(aoww_core::sim::research_eligibility::preview_research_days(&w, CountryId(GER), 0), Some(100));
    assert_eq!(preview_research_days_with_mio(&w, CountryId(GER), 0, Some(m)), Some(95));
    let base_pp = political_power_daily(&w, GER);
    let before = aoww_core::sim::world_day::checksum(&w);
    for _ in 0..2 {
        preview_research_days_with_mio(&w, CountryId(GER), 0, Some(m));
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "preview has no cost or state changes");
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[research_command(GER, 0, 0)]);
    assert_eq!(w.research.current_research[GER as usize][0], Some((0, 0, 95)));
    assert_eq!(aoww_core::sim::mio::mio_research_team(&w, aoww_types::CountryId(GER), 0), Some(m));
    assert!((base_pp - political_power_daily(&w, GER) - 0.1).abs() < 1e-6);
    assert_eq!(w.production.mio.mios[m as usize].funds, 0);
    w.research.current_research[GER as usize][0] = Some((0, 94, 95));
    aoww_core::testkit::scenarios::research(&mut w);
    assert!(w.research.researched[GER as usize][0]);
    assert!(w.production.mio.mio_research_teams.is_empty());
    assert_eq!(w.production.mio.mios[m as usize].funds, 50_000, "cost 1 x 500 funds, stored in hundredths");
    assert_eq!(political_power_daily(&w, GER), base_pp);
    aoww_core::testkit::scenarios::research(&mut w);
    assert_eq!(w.production.mio.mios[m as usize].funds, 50_000, "completion cannot reward twice");
}

#[test]
fn backend_daily_mio_research_stacks_definition_country_traits_scripts_and_limited_reward() {
    let mut w = research_world();
    let m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_tank_organization").unwrap();
    let org = w.production.mio.mios[m as usize].org as usize;
    let data = Arc::get_mut(&mut w.st).unwrap();
    let def = &mut Arc::make_mut(&mut data.mio).organizations[org];
    def.research_bonus = Some(0.1);
    def.initial_trait.as_mut().unwrap().organization_modifier = vec![
        ("military_industrial_organization_research_bonus".into(), 0.05),
        ("military_industrial_organization_design_team_assign_cost".into(), -0.25),
    ];
    w.countries.country_mods[GER as usize].mio_research_bonus = 0.05;
    w.countries.country_mods[GER as usize].mio_design_team_assign_cost = -0.25;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            "mio:test_tank_organization = { add_mio_research_bonus = 0.05 add_mio_design_team_assign_cost = -0.25 add_mio_funds_gain_factor = 0.5 }",
        ),
        GER,
    );
    assert!((aoww_core::sim::mio::mio_research_bonus(&w, m) - 0.25).abs() < 1e-6);
    assert!((mio_research_pp_cost(&w, m) - 0.025).abs() < 1e-6);
    w.research.research_bonuses[GER as usize].push(ResearchBonus {
        bonus: 1.0,
        uses: 1,
        categories: vec!["armor".into()],
        ..Default::default()
    });
    assert_eq!(preview_research_days_with_mio(&w, CountryId(GER), 0, Some(m)), Some(40));
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[research_command(GER, 0, 0)]);
    assert_eq!(w.research.current_research[GER as usize][0], Some((0, 0, 40)));
    assert!(w.research.research_bonuses[GER as usize].is_empty());
    w.research.current_research[GER as usize][0] = Some((0, 39, 40));
    aoww_core::testkit::scenarios::research(&mut w);
    assert_eq!(
        (w.production.mio.mios[m as usize].size, w.production.mio.mios[m as usize].points, w.production.mio.mios[m as usize].funds),
        (1, 1, 5_000)
    );
}

#[test]
fn backend_daily_mio_research_invalid_assignment_is_atomic_and_cancel_has_no_funds() {
    let mut w = research_world();
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[research_command(GER, 0, 0)]);
    for cmd in [
        research_command(GER, 0, 1),
        research_command(GER, 99, 0),
        research_command(GER, 1, 0),
        research_command(POL, 0, 0),
        research_command(999, 0, 0),
    ] {
        let before = aoww_core::sim::world_day::checksum(&w);
        let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[cmd]);
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "invalid team/technology/slot leaves the active project intact");
    }
    let m = aoww_core::sim::mio::mio_research_team(&w, aoww_types::CountryId(GER), 0).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(GER), slot: 0, tech: 1 })],
    );
    assert!(w.production.mio.mio_research_teams.is_empty(), "replacement without a team releases it");
    assert_eq!(w.production.mio.mios[m as usize].funds, 0);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[research_command(GER, 0, 0), Command::Country(aoww_core::sim::CountryCommand::CancelResearch { owner: CountryId(GER), slot: 0 })],
    );
    assert!(w.production.mio.mio_research_teams.is_empty());
    assert_eq!(w.research.current_research[GER as usize][0], None);
    assert_eq!(w.production.mio.mios[m as usize].funds, 0);
    let org = w.production.mio.mios[m as usize].org as usize;
    Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().mio).organizations[org].available = Some(script("always = no"));
    let before = aoww_core::sim::world_day::checksum(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[research_command(GER, 0, 0)]);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "unavailable MIO is rejected");
}

#[test]
fn backend_daily_mio_research_catalog_link_survives_another_countrys_reset() {
    let mut w = research_world();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::ResearchWithMio {
            owner: CountryId(POL),
            slot: 0,
            tech: 0,
            organization: "test_infantry_organization".into(),
        })],
    );
    let org = w.production.mio.mios[aoww_core::sim::mio::mio_research_team(&w, aoww_types::CountryId(POL), 0).unwrap() as usize].org;
    reset_mios_of(&mut w, CountryId(GER));
    let m = aoww_core::sim::mio::mio_research_team(&w, aoww_types::CountryId(POL), 0).unwrap();
    assert_eq!((w.production.mio.mios[m as usize].country, w.production.mio.mios[m as usize].org), (POL, org));
    w.research.current_research[POL as usize][0] = Some((0, 94, 95));
    aoww_core::testkit::scenarios::research(&mut w);
    assert_eq!(w.production.mio.mios[m as usize].funds, 50_000);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn backend_daily_mio_research_real_defines_categories_and_completion() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let d = &w.st.defines;
    assert_eq!((d.mio_design_team_research_bonus, d.mio_design_team_pp_per_day, d.mio_funds_per_research_cost), (0.05, 0.1, 500.0));
    let ger = data.tag("GER").unwrap();
    let (m, tech) = (0..w.production.mio.mios.len() as u32)
        .filter(|&m| w.production.mio.mios[m as usize].country == ger)
        .find_map(|m| {
            (0..w.st.tech.techs.len() as u16)
                .find(|&t| {
                    aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(ger), t) == ResearchEligibility::Allowed
                        && aoww_core::sim::mio::mio_can_research(&w, aoww_types::CountryId(ger), t, m)
                })
                .map(|t| (m, t))
        })
        .expect("original data has an eligible German design team and technology");
    let token = aoww_core::sim::mio::mio_def(&w, m).unwrap().token.clone();
    let plain = aoww_core::sim::research_eligibility::preview_research_days(&w, CountryId(ger), tech).unwrap();
    let boosted = preview_research_days_with_mio(&w, CountryId(ger), tech, Some(m)).unwrap();
    assert!(boosted < plain);
    let expected_funds = w.st.tech.get(tech).unwrap().research_cost as f64 * 500.0;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::ResearchWithMio { owner: CountryId(ger), slot: 0, tech, organization: token })],
    );
    assert_eq!(w.research.current_research[ger as usize][0].unwrap().2, boosted);
    let size = w.production.mio.mios[m as usize].size;
    w.research.current_research[ger as usize][0] = Some((tech, boosted - 1, boosted));
    aoww_core::testkit::scenarios::research(&mut w);
    assert!(w.research.researched[ger as usize][tech as usize]);
    assert!(
        w.production.mio.mios[m as usize].funds > 0 || w.production.mio.mios[m as usize].size > size,
        "completion grants {expected_funds} base funds"
    );
    assert!(aoww_core::sim::mio::mio_research_team(&w, aoww_types::CountryId(ger), 0).is_none());
}

#[test]
fn backend_daily_mio_research_daily_political_cost_counts_each_slot() {
    let mut w = research_world();
    let techs = Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().tech);
    techs.techs[1].categories = vec!["armor".into()];
    w.focus.manual.fill(true);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[research_command(GER, 0, 0), research_command(GER, 1, 1)]);
    assert_eq!(w.production.mio.mio_research_teams.len(), 2, "same MIO may serve two matching projects");
    let before = w.politics.political_power[GER as usize];
    focuses(&mut w);
    assert_eq!(w.politics.political_power[GER as usize] - before, 180, "2 PP minus 0.1 per slot, in hundredths");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::CancelResearch { owner: CountryId(GER), slot: 1 })],
    );
    let before = w.politics.political_power[GER as usize];
    focuses(&mut w);
    assert_eq!(w.politics.political_power[GER as usize] - before, 190);
}

fn change_team(token: Option<&str>) -> Command {
    Command::Country(aoww_core::sim::CountryCommand::ChangeResearchMio {
        owner: CountryId(GER),
        slot: 0,
        tech: 0,
        organization: token.map(str::to_owned),
    })
}

#[test]
fn backend_batch_1011_mio_preserves_work_rewards_and_daily_cost() {
    let mut w = research_world();
    let fast = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_infantry_organization").unwrap();
    w.production.mio.mios[fast as usize].research_bonus = 450;
    w.production.mio.mios[fast as usize].design_team_cost = 1000;
    w.research.research_bonuses[GER as usize].push(ResearchBonus {
        bonus: 1.0,
        uses: 2,
        categories: vec!["armor".into()],
        ..Default::default()
    });
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[research_command(GER, 0, 0)]);
    let original = w.research.current_research[GER as usize][0].unwrap().2;
    for _ in 0..10 {
        aoww_core::testkit::scenarios::research(&mut w);
    }
    let pp = w.politics.political_power[GER as usize];
    let before = aoww_core::sim::world_day::checksum(&w);
    let info = aoww_core::sim::mio::preview_research_team_change(&w, aoww_types::CountryId(GER), 0, 0, Some(fast)).unwrap();
    assert!(info.days < original);
    assert_eq!(info.pp_per_day, 0.2);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "preview has no side effects");
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[change_team(Some("test_infantry_organization"))]);
    assert_eq!(w.politics.political_power[GER as usize], pp, "no equipment-designer XP fee is charged for research");
    assert_eq!(w.research.research_bonuses[GER as usize][0].uses, 1, "switch never consumes the reward twice");
    assert_eq!(
        (w.production.mio.mio_research_work[0].completed, w.production.mio.mio_research_work[0].total),
        (10_000_000, original as u64 * 1_000_000)
    );
    w.focus.manual.fill(true);
    focuses(&mut w);
    assert_eq!(w.politics.political_power[GER as usize] - pp, 180);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[change_team(None)]);
    assert!(w.production.mio.mio_research_teams.is_empty());
    assert_eq!(w.production.mio.mio_research_work[0].completed, 10_000_000);
    let pp = w.politics.political_power[GER as usize];
    focuses(&mut w);
    assert_eq!(w.politics.political_power[GER as usize] - pp, 200);
}

#[test]
fn backend_batch_1011_mio_switches_do_not_round_away_work_or_complete_early() {
    let mut w = research_world();
    let m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_infantry_organization").unwrap();
    w.production.mio.mios[m as usize].research_bonus = 280;
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[research_command(GER, 0, 0)]);
    for _ in 0..17 {
        aoww_core::testkit::scenarios::research(&mut w);
    }
    let original = w.research.current_research[GER as usize][0];
    for _ in 0..20 {
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[change_team(Some("test_infantry_organization")), change_team(None), change_team(Some("test_tank_organization"))],
        );
        assert_eq!(w.research.current_research[GER as usize][0], original);
        assert_eq!(w.production.mio.mio_research_work[0].completed, 17_000_000);
    }
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[change_team(Some("test_infantry_organization"))]);
    aoww_core::testkit::scenarios::research(&mut w);
    let fractional = w.production.mio.mio_research_work[0].completed;
    assert!(fractional > 18_000_000 && fractional < 19_000_000);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[change_team(None), change_team(Some("test_infantry_organization"))]);
    assert_eq!(w.production.mio.mio_research_work[0].completed, fractional);
    let remaining =
        aoww_core::sim::mio::preview_research_team_change(&w, aoww_types::CountryId(GER), 0, 0, Some(m)).unwrap().remaining_days;
    for _ in 1..remaining {
        aoww_core::testkit::scenarios::research(&mut w);
        assert!(!w.research.researched[GER as usize][0]);
    }
    aoww_core::testkit::scenarios::research(&mut w);
    assert!(w.research.researched[GER as usize][0]);
    assert!(w.production.mio.mio_research_work.is_empty());
    assert_eq!(w.production.mio.mios[m as usize].funds, 50_000);
}

#[test]
fn backend_batch_1011_mio_invalid_and_identical_switches_are_atomic() {
    let mut w = research_world();
    let m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_tank_organization").unwrap();
    install_research_callbacks(&mut w, m);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[research_command(GER, 0, 0)]);
    let before = aoww_core::sim::world_day::checksum(&w);
    for cmd in [
        change_team(Some("missing")),
        change_team(Some("test_tank_organization")),
        Command::Country(aoww_core::sim::CountryCommand::ChangeResearchMio {
            owner: CountryId(GER),
            slot: 99,
            tech: 0,
            organization: None,
        }),
        Command::Country(aoww_core::sim::CountryCommand::ChangeResearchMio { owner: CountryId(GER), slot: 0, tech: 1, organization: None }),
        Command::Country(aoww_core::sim::CountryCommand::ChangeResearchMio {
            owner: CountryId(u16::MAX),
            slot: 0,
            tech: 0,
            organization: None,
        }),
    ] {
        let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[cmd]);
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    }
    let other = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_infantry_organization").unwrap();
    let org = w.production.mio.mios[other as usize].org as usize;
    Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().mio).organizations[org].research_categories = vec!["infantry".into()];
    assert!(aoww_core::sim::mio::preview_research_team_change(&w, aoww_types::CountryId(GER), 0, 0, Some(other)).is_none());
    assert!(
        aoww_core::sim::mio::preview_research_team_change(
            &w,
            aoww_types::CountryId(GER),
            0,
            0,
            aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(POL), "test_infantry_organization")
        )
        .is_none()
    );
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[change_team(Some("test_infantry_organization"))]);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    w.alive[GER as usize] = false;
    let before = aoww_core::sim::world_day::checksum(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[change_team(None)]);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

#[test]
fn backend_batch_1011_mio_callbacks_reward_only_the_finishing_team() {
    let mut w = research_world();
    let a = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_tank_organization").unwrap();
    let b = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(GER), "test_infantry_organization").unwrap();
    install_research_callbacks(&mut w, a);
    install_research_callbacks(&mut w, b);
    w.production.mio.mios[b as usize].funds = 30_000; // Completion crosses the callback's size > 0 gate.
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[research_command(GER, 0, 0)]);
    for _ in 0..5 {
        aoww_core::testkit::scenarios::research(&mut w);
    }
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[change_team(Some("test_infantry_organization"))]);
    assert_eq!(callback_count(&w, GER, "cancelled"), 1.0);
    assert_eq!(callback_count(&w, GER, "assigned"), 2.0);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[change_team(Some("test_infantry_organization"))]);
    assert_eq!(callback_count(&w, GER, "assigned"), 2.0);
    while w.research.current_research[GER as usize][0].is_some() {
        aoww_core::testkit::scenarios::research(&mut w);
    }
    assert_eq!(callback_count(&w, GER, "completed"), 1.0);
    assert_eq!(w.production.mio.mios[a as usize].funds, 0);
    assert!(w.production.mio.mios[b as usize].funds > 0);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[research_command(GER, 0, 1)]); // invalid category
    assert!(w.production.mio.mio_research_work.is_empty());
}

#[test]
fn backend_batch_1011_mio_cancellation_replacement_and_reset_clear_work() {
    for mode in 0..3 {
        let mut w = research_world();
        let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[research_command(GER, 0, 0), change_team(None)]);
        assert_eq!(w.production.mio.mio_research_work.len(), 1);
        match mode {
            0 => {
                let _ = aoww_core::sim::world_commands::apply_commands(
                    &mut w,
                    &[Command::Country(aoww_core::sim::CountryCommand::CancelResearch { owner: CountryId(GER), slot: 0 })],
                );
            }
            1 => {
                let _ = aoww_core::sim::world_commands::apply_commands(
                    &mut w,
                    &[Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(GER), slot: 0, tech: 1 })],
                );
            }
            _ => reset_mios_of(&mut w, CountryId(GER)),
        }
        assert!(w.production.mio.mio_research_work.is_empty());
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn backend_batch_1011_mio_real_research_switch_retains_progress() {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("real data required");
    let c = data.tag("GER").unwrap();
    let (m, tech) = (0..w.production.mio.mios.len() as u32)
        .find_map(|m| {
            (0..w.st.tech.techs.len() as u16)
                .find(|&t| {
                    aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(c), t) == ResearchEligibility::Allowed
                        && aoww_core::sim::mio::mio_can_research(&w, aoww_types::CountryId(c), t, m)
                })
                .map(|t| (m, t))
        })
        .unwrap();
    let token = aoww_core::sim::mio::mio_def(&w, m).unwrap().token.clone();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::ResearchWithMio {
            owner: CountryId(c),
            slot: 0,
            tech,
            organization: token.clone(),
        })],
    );
    w.research.tech_manual.fill(true);
    for _ in 0..3 {
        aoww_core::testkit::scenarios::research(&mut w);
    }
    let original = w.research.current_research[c as usize][0];
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Country(aoww_core::sim::CountryCommand::ChangeResearchMio { owner: CountryId(c), slot: 0, tech, organization: None }),
            Command::Country(aoww_core::sim::CountryCommand::ChangeResearchMio {
                owner: CountryId(c),
                slot: 0,
                tech,
                organization: Some(token),
            }),
        ],
    );
    assert_eq!(w.research.current_research[c as usize][0], original);
    assert_eq!(w.production.mio.mio_research_work[0].completed, 3_000_000);
    let docs = std::fs::read_to_string(aoww_core::testkit::game_dir().unwrap().join("documentation/effects_documentation.md")).unwrap();
    let start = docs.find("## add_mio_design_team_change_cost").unwrap();
    assert!(docs[start..start + 700].contains("equipment designer"));
    assert_eq!(w.st.defines.mio_design_team_pp_per_day, 0.1);
}
