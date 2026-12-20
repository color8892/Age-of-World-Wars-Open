use aoww_core::sim::{CountryId, EquipmentType, ProductionLine, World, res};
use aoww_sim_economy::production_allocation::allocate_factories;
use aoww_sim_economy::production_plan::adjust_material_scores;

#[test]
fn ai_factory_work_prices_capacity_and_rounded_cost_before_allocation() {
    use aoww_economy::mio::MioProduction;
    use aoww_sim_economy::production_allocation::factory_work_per_item;
    let mut bonus = MioProduction { cost: -0.1, capacity: 0.5, ..Default::default() };
    let work = factory_work_per_item(100, bonus).unwrap();
    assert_eq!(work, 60);
    let scores = [(EquipmentType::InfantryWeapons, work as u128), (EquipmentType::SupportEquipment, 100)];
    assert_eq!(allocate_factories(&scores, 16), [(EquipmentType::InfantryWeapons, 6), (EquipmentType::SupportEquipment, 10)]);
    bonus.capacity = -1.0;
    assert_eq!(factory_work_per_item(100, bonus), None);
}

#[test]
fn ai_material_supply_moves_only_uncommitted_weight_and_counts_deliveries() {
    use EquipmentType::{Fighter, InfantryWeapons};
    let (mut w, _) = aoww_core::testkit::production_world(aoww_core::sim::WarMode::None);
    w.session.human_country = None;
    w.production.production_manual[0] = false;
    w.countries.line_costs[0][Fighter as usize].fill(0);
    w.countries.line_costs[0][Fighter as usize][res::RUBBER] = 1;
    w.commerce.trade.res_need[0].fill(0);
    w.commerce.trade.res_need[0][res::STEEL] = 20;
    w.commerce.trade.res_production[0][res::STEEL] = 4;
    w.commerce.trade.res_exported[0][res::STEEL] = 4;
    w.commerce.trade.res_imported[0][res::STEEL] = 0;
    let allocate = |w: &World| {
        let mut scores = [(InfantryWeapons, 1000), (Fighter, 1000)];
        adjust_material_scores(w, aoww_core::sim::economy_rules(), CountryId(0), &mut scores);
        allocate_factories(&scores, 42)
    };
    assert_eq!(allocate(&w), [(InfantryWeapons, 14), (Fighter, 28)]);
    let old_lines = w.production.production_lines[0].clone();
    w.production.production_lines[0] = vec![ProductionLine {
        id: 1,
        equipment_type: InfantryWeapons,
        factories: 14,
        efficiency: 100,
        progress: 0,
        penalty: 500,
        design_id: 0,
        remaining: None,
    }];
    assert_eq!(allocate(&w), [(InfantryWeapons, 11), (Fighter, 31)], "sustained loss with a viable alternative");
    w.commerce.trade.res_need[0][res::RUBBER] = 10;
    w.commerce.trade.res_production[0][res::RUBBER] = 0;
    w.commerce.trade.res_imported[0][res::RUBBER] = 0;
    assert_eq!(allocate(&w), [(InfantryWeapons, 21), (Fighter, 21)], "no unaffected alternative");
    w.countries.line_costs[0][Fighter as usize][res::STEEL] = 1;
    assert_eq!(allocate(&w), [(InfantryWeapons, 21), (Fighter, 21)], "another bottleneck prevents the shift");
    // A fighter factory now uses three times the steel of an infantry one.
    w.countries.line_costs[0][Fighter as usize][res::RUBBER] = 0;
    w.countries.line_costs[0][Fighter as usize][res::STEEL] = 3;
    let infantry_lines = w.production.production_lines[0].clone();
    w.production.production_lines[0][0].equipment_type = Fighter;
    assert_eq!(allocate(&w), [(InfantryWeapons, 24), (Fighter, 18)], "prefer the less steel-intensive line");
    w.production.production_lines[0] = infantry_lines;
    w.countries.line_costs[0][Fighter as usize][res::STEEL] = 0;
    w.countries.line_costs[0][Fighter as usize][res::RUBBER] = 1;
    w.commerce.trade.res_need[0][res::RUBBER] = 0;
    w.production.production_lines[0] = old_lines;
    w.commerce.trade.res_imported[0][res::STEEL] = 10;
    assert_eq!(allocate(&w), [(InfantryWeapons, 18), (Fighter, 24)]);
    w.commerce.trade.res_imported[0][res::STEEL] = 20;
    for line in &mut w.production.production_lines[0] {
        line.penalty = 500;
    }
    let balanced = [(InfantryWeapons, 21), (Fighter, 21)];
    assert_eq!(allocate(&w), balanced, "a recovering penalty does not imply a current shortage");
    // Imports cover manufacturing but a simultaneous project still leaves
    // half the total steel demand unmet. Only the steel line loses weight.
    w.commerce.trade.res_shortage[0][res::STEEL] = 0.5;
    assert_eq!(allocate(&w), [(InfantryWeapons, 18), (Fighter, 24)]);
    w.commerce.trade.res_shortage[0][res::STEEL] = 0.0;
    assert_eq!(allocate(&w), balanced);
    w.commerce.trade.res_imported[0][res::STEEL] = 0;
    w.production.production_manual[0] = true;
    assert_eq!(allocate(&w), balanced);
    w.production.production_manual[0] = false;
    w.session.human_country = Some(0);
    assert_eq!(allocate(&w), balanced);
}

#[test]
fn a_finished_or_finite_order_is_not_an_ai_category_pool() {
    let (mut w, _) = aoww_core::testkit::production_world(aoww_core::sim::WarMode::None);
    w.production.production_manual[0] = false;
    w.session.human_country = None;
    let first = w.production.next_line_id;
    w.production.next_line_id += 2;
    let finite = ProductionLine {
        id: first,
        equipment_type: EquipmentType::InfantryWeapons,
        remaining: Some(3),
        factories: 1,
        efficiency: 220,
        ..Default::default()
    };
    let finished = ProductionLine { id: first + 1, remaining: Some(0), factories: 0, ..finite };
    w.production.production_lines[0] = vec![finite, finished];
    let capacity = aoww_core::sim::cmd_economy::military_factory_counts(&w)[0];
    assert!(capacity > 1);
    aoww_core::testkit::scenarios::rebalance_production(&mut w);
    let lines = &w.production.production_lines[0];
    assert_eq!((lines[0].factories, lines[0].remaining, lines[0].efficiency), (1, Some(3), 220));
    assert_eq!((lines[1].factories, lines[1].remaining), (0, Some(0)));
    assert_eq!(lines.iter().map(|l| l.factories).sum::<u32>(), capacity);
}

#[test]
fn severe_rubber_shortage_favours_a_less_intensive_line_only_without_other_bottlenecks() {
    use EquipmentType::{Cas, Fighter};
    let (mut w, _) = aoww_core::testkit::production_world(aoww_core::sim::WarMode::None);
    w.session.human_country = None;
    w.production.production_manual[0] = false;
    w.commerce.trade.res_shortage[0].fill(0.0);
    w.commerce.trade.res_need[0].fill(0);
    w.commerce.trade.res_shortage[0][res::RUBBER] = 1.0;
    w.production.production_lines[0] =
        vec![ProductionLine { id: 1, equipment_type: Fighter, penalty: 500, factories: 5, efficiency: 500, ..Default::default() }];
    for kind in [Fighter, Cas] {
        w.countries.line_costs[0][kind as usize].fill(0);
    }
    w.countries.line_costs[0][Fighter as usize][res::RUBBER] = 10;
    w.countries.line_costs[0][Cas as usize][res::RUBBER] = 1;
    let score = |w: &World| {
        let mut scores = [(Fighter, 1000), (Cas, 1000)];
        adjust_material_scores(w, aoww_core::sim::economy_rules(), CountryId(0), &mut scores);
        scores.map(|(_, n)| n)
    };
    assert_eq!(score(&w), [375, 500]);
    w.countries.line_costs[0][Cas as usize][res::STEEL] = 1;
    w.commerce.trade.res_shortage[0][res::STEEL] = 0.5;
    assert_eq!(score(&w), [500, 500]);
}

#[test]
fn legacy_evaluation_is_local_even_when_static_data_are_shared() {
    use aoww_types::ai_rules;
    let (mut w, _) = aoww_core::testkit::production_world(aoww_core::sim::WarMode::None);
    let baseline = w.clone();
    aoww_core::sim::set_ai_legacy_rules(&mut w, &[(0, ai_rules::PRODUCTION), (0, ai_rules::NAVAL)]);
    assert_eq!(w.st.ai_legacy[0], ai_rules::PRODUCTION | ai_rules::NAVAL);
    assert_eq!(baseline.st.ai_legacy[0], 0);
}

#[test]
fn ai_new_lines_use_national_start_efficiency_and_keep_it_on_rebalance() {
    let (mut w, _) = aoww_core::testkit::production_world(aoww_core::sim::WarMode::None);
    w.session.human_country = None;
    w.production.production_manual[0] = false;
    w.production.production_lines[0].clear();
    w.countries.country_mods[0].production_start_efficiency = 0.5;
    aoww_sim_economy::production_plan::rebalance(&mut w, aoww_core::sim::economy_rules());
    assert!(!w.production.production_lines[0].is_empty());
    assert!(w.production.production_lines[0].iter().all(|line| line.efficiency == 150));
    w.countries.country_mods[0].production_start_efficiency = 0.0;
    aoww_sim_economy::production_plan::rebalance(&mut w, aoww_core::sim::economy_rules());
    assert!(w.production.production_lines[0].iter().all(|line| line.efficiency == 150));
}

#[test]
fn ai_with_no_army_and_rifles_to_spare_leaves_factories_idle() {
    let (mut w, _) = aoww_core::testkit::production_world(aoww_core::sim::WarMode::None);
    w.session.human_country = None;
    w.production.production_manual[0] = false;
    w.production.production_lines[0].clear();
    w.divisions.retain(|d| d.owner != 0);
    w.training_state.training[0].clear();
    w.equipment.stockpiles[0].fill(1_000_000);
    w.pools.transports[0] = 1_000_000;
    w.logistics.train_need[0] = 0.0;
    aoww_sim_economy::production_plan::rebalance(&mut w, aoww_core::sim::economy_rules());
    assert!(w.production.production_lines[0].iter().all(|line| line.factories == 0));
    // With nothing in store it still makes rifles for a first division.
    w.equipment.stockpiles[0].fill(0);
    aoww_sim_economy::production_plan::rebalance(&mut w, aoww_core::sim::economy_rules());
    assert!(w.production.production_lines[0].iter().any(|line| line.factories > 0));
}

#[test]
fn ai_with_no_gap_stops_building_once_its_stores_are_full() {
    let (mut w, _) = aoww_core::testkit::production_world(aoww_core::sim::WarMode::None);
    w.session.human_country = None;
    w.production.production_manual[0] = false;
    w.logistics.train_need[0] = 0.0;
    w.pools.fighters[0] = 1_000_000;
    w.pools.transports[0] = 1_000_000;
    assert!(w.divisions.iter().any(|d| d.owner == 0));
    // Twice the wanted stock of everything: nothing left to build.
    w.equipment.stockpiles[0].fill(1_000_000);
    aoww_sim_economy::production_plan::rebalance(&mut w, aoww_core::sim::economy_rules());
    assert!(w.production.production_lines[0].iter().filter(|l| l.design_id == 0).all(|l| l.factories == 0));
    w.equipment.stockpiles[0].fill(0);
    aoww_sim_economy::production_plan::rebalance(&mut w, aoww_core::sim::economy_rules());
    assert!(w.production.production_lines[0].iter().any(|l| l.factories > 0));
}

#[test]
fn refining_technologies_raise_each_synthetic_refinery() {
    let (mut w, _) = aoww_core::testkit::production_world(aoww_core::sim::WarMode::None);
    let state = w.state_owner.iter().position(|o| o.index() == 0).unwrap();
    let before = aoww_core::sim::trade::resource_production(&w)[0][res::RUBBER];
    w.buildings.state_refinery[state] = 2;
    assert_eq!(aoww_core::sim::trade::resource_production(&w)[0][res::RUBBER], before + 2);
    let techs = &mut std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut w.st).tech).techs;
    techs[0].refinery_rubber = 1;
    w.research.researched[0][0] = true;
    assert_eq!(aoww_core::sim::trade::resource_production(&w)[0][res::RUBBER], before + 4);
    // A focus or character script raises the country's refineries for good.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &aoww_core::testkit::script("modify_building_resources = { building = synthetic_refinery resource = rubber amount = 2 }"),
        0,
    );
    assert_eq!(aoww_core::sim::trade::resource_production(&w)[0][res::RUBBER], before + 8);
    assert_eq!(aoww_core::testkit::reload(&w).resources.refinery_rubber_bonus[0], 2);
}

#[test]
fn ai_builds_the_equipment_of_the_division_it_will_raise_next() {
    use aoww_core::sim::{EquipmentType, KINDS};
    let (mut w, _) = aoww_core::testkit::production_world(aoww_core::sim::WarMode::None);
    w.session.human_country = None;
    w.production.production_manual[0] = false;
    w.divisions.retain(|d| d.owner != 0);
    w.training_state.training[0].clear();
    w.logistics.train_need[0] = 0.0;
    w.pools.fighters[0] = 1_000_000;
    let factories = |w: &aoww_core::sim::World, kind: EquipmentType| {
        w.production.production_lines[0].iter().filter(|l| l.design_id == 0 && l.equipment_type == kind).map(|l| l.factories).sum::<u32>()
    };
    let mut built = 0;
    for (slot, kind) in EquipmentType::LAND.into_iter().enumerate() {
        w.production.production_lines[0].clear();
        w.equipment.stockpiles[0].fill(1_000_000);
        // Nothing in use and every store full: the factories idle, with or without a plan for
        // equipment that is already in store.
        aoww_sim_economy::production_plan::rebalance_for(&mut w, aoww_core::sim::economy_rules(), &[[10; KINDS]]);
        assert!(EquipmentType::LAND.into_iter().all(|k| factories(&w, k) == 0), "full stores need nothing");
        // The next division needs 500 pieces of this kind and the store has none.
        w.equipment.stockpiles[0][slot] = 0;
        let mut kit = [0; KINDS];
        kit[slot] = 500;
        aoww_sim_economy::production_plan::rebalance_for(&mut w, aoww_core::sim::economy_rules(), &[kit]);
        if factories(&w, kind) > 0 {
            built += 1;
            assert!(EquipmentType::LAND.into_iter().filter(|&k| k != kind).all(|k| factories(&w, k) == 0), "only the missing kind");
        }
    }
    assert!(built > 0, "some kind the country can produce is built for the next division");
}

#[test]
fn a_missing_kit_for_the_next_division_is_not_swallowed_by_the_reserve_for_the_army() {
    use aoww_core::sim::{EquipmentType, KINDS};
    // Germany's real kit: every kind it can produce is a candidate, rifles included.
    let Some((mut w, data)) = aoww_core::testkit::real_world(aoww_core::sim::WarMode::Historical) else { return };
    let ger = data.tag("GER").unwrap() as usize;
    w.session.human_country = None;
    w.production.production_manual[ger] = false;
    w.logistics.train_need[ger] = 0.0;
    w.pools.fighters[ger] = 1_000_000;
    assert!(w.divisions.iter().any(|d| usize::from(d.owner.raw()) == ger), "the fielded army sets a large reserve of rifles");
    let factories = |w: &aoww_core::sim::World, kind: EquipmentType| {
        w.production.production_lines[ger].iter().filter(|l| l.design_id == 0 && l.equipment_type == kind).map(|l| l.factories).sum::<u32>()
    };
    let mut gained = 0;
    for (slot, kind) in EquipmentType::LAND.into_iter().enumerate().skip(1) {
        if slot >= 8 {
            break;
        }
        w.equipment.stockpiles[ger].fill(0);
        w.production.production_lines[ger].clear();
        aoww_sim_economy::production_plan::rebalance_for(&mut w, aoww_core::sim::economy_rules(), &vec![[0; KINDS]; ger + 1]);
        let without = factories(&w, kind);
        w.production.production_lines[ger].clear();
        let mut kit = [0; KINDS];
        kit[slot] = 500;
        aoww_sim_economy::production_plan::rebalance_for(&mut w, aoww_core::sim::economy_rules(), &{
            let mut kits = vec![[0; KINDS]; ger + 1];
            kits[ger] = kit;
            kits
        });
        let with = factories(&w, kind);
        assert!(with >= without, "{kind:?}: a kit that is missing never takes factories away");
        gained += u32::from(with > without);
    }
    assert!(gained > 0, "some kind the next division needs gets factories it would not otherwise get");
}

#[test]
fn the_ai_designs_a_tank_and_builds_it_when_the_next_division_needs_one() {
    use aoww_core::sim::{EquipmentType, KINDS};
    let Some((mut w, data)) = aoww_core::testkit::real_world(aoww_core::sim::WarMode::Historical) else { return };
    let ger = data.tag("GER").unwrap() as usize;
    let host = aoww_core::sim::economy_rules();
    let owner = aoww_types::CountryId(ger as u16);
    w.session.human_country = None;
    w.production.production_manual[ger] = false;
    w.logistics.train_need[ger] = 0.0;
    // A year of Germany's research, enough for a modular chassis, and the army experience to pay for the design.
    for done in w.research.researched[ger].iter_mut() {
        *done = true;
    }
    w.experience.army_experience[ger] = 100_000;
    w.production.production_lines[ger].clear();
    w.equipment.stockpiles[ger].fill(0);
    let designs_before = w.equipment.equipment_designs[ger].len();
    assert!(aoww_sim_economy::ai_tank_design::best_tank_design(&w, host, owner).is_none(), "no tank design to start with");
    let mut kit = vec![[0; KINDS]; ger + 1];
    kit[ger][EquipmentType::Tanks.stock_slot().unwrap()] = 500;
    aoww_sim_economy::production_plan::rebalance_for(&mut w, host, &kit);
    assert!(w.equipment.equipment_designs[ger].len() > designs_before, "the AI made a tank design");
    let design = aoww_sim_economy::ai_tank_design::best_tank_design(&w, host, owner).expect("a ready tank design");
    assert!(design.plan.complete && design.kind == Some(EquipmentType::Tanks));
    let id = design.id;
    let line = w.production.production_lines[ger].iter().find(|l| l.equipment_type == EquipmentType::Tanks).expect("a tank line");
    assert_eq!((line.design_id, line.remaining), (id, None));
    assert!(line.factories > 0, "factories go to the tank the next division needs");
    assert!(w.experience.army_experience[ger] < 100_000, "the design cost army experience");
}

#[test]
fn a_country_with_paratroopers_builds_transports_for_one_operation_and_no_more() {
    use aoww_core::sim::EquipmentType;
    let (mut w, _) = aoww_core::testkit::production_world(aoww_core::sim::WarMode::None);
    w.session.human_country = None;
    w.production.production_manual[0] = false;
    w.production.production_lines[0].clear();
    w.logistics.train_need[0] = 0.0;
    w.pools.fighters[0] = 1_000_000;
    w.equipment.stockpiles[0].fill(1_000_000);
    let wanted = i64::from(w.st.defines.paradrop_min_planes.max(1)) * 3 / 2;
    let transport_factories = |w: &aoww_core::sim::World| {
        w.production.production_lines[0].iter().filter(|l| l.equipment_type == EquipmentType::Transport).map(|l| l.factories).sum::<u32>()
    };
    w.pools.transports[0] = 0;
    aoww_sim_economy::production_plan::rebalance(&mut w, aoww_core::sim::economy_rules());
    assert!(transport_factories(&w) > 0, "no transports: factories go to them");
    w.pools.transports[0] = i32::try_from(wanted).unwrap();
    aoww_sim_economy::production_plan::rebalance(&mut w, aoww_core::sim::economy_rules());
    assert_eq!(transport_factories(&w), 0, "enough for one operation: none more");
}
