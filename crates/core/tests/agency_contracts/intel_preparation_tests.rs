//! Cost gates, conservation, paused execution, migration and actual coup outcomes.
use aoww_core::country_ai::Project;
use aoww_core::intelligence::IntelData;
use aoww_core::intelligence::OperationDef;
use aoww_core::intelligence::OperativeTraitDef;
use aoww_core::intelligence::operation_costs::CostEquipment;
use aoww_core::intelligence::operation_costs::FactoryCost;
use aoww_core::intelligence::operation_costs::OperationCosts;
use aoww_core::intelligence::operation_costs::OperationPhase;
use aoww_core::intelligence::operation_costs::PhaseOption;
use aoww_core::save::Bin;
use aoww_core::save::Header;
use aoww_core::sim::Agency;
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWingType;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::Operative;
use aoww_core::sim::PeaceBid;
use aoww_core::sim::RunningOperation;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::equipment_designs::activate_equipment_designs;
use aoww_core::sim::equipment_inventory;
use aoww_core::sim::equipment_inventory::full_world_batch_properties_valid;
use aoww_core::sim::intel_operation_effects::accept_coordinated_selection;
use aoww_core::sim::intel_operation_effects::cancel_coordinated_selection;
use aoww_core::sim::intel_operation_effects::grant_cipher_intel;
use aoww_core::sim::intel_preparation::OperationCompletionCount;
use aoww_core::sim::intel_preparation::intel_cost_available;
use aoww_core::sim::intel_preparation::retire_country_intelligence;
use aoww_core::sim::lend_lease::set_game_rule;
use aoww_core::sim::res;
use aoww_core::testkit::diplomacy::check_capitulations;
use aoww_core::testkit::diplomacy::finish_peace_conference;
use aoww_core::testkit::scenarios::assign_operative_mission;
#[cfg(test)]
use aoww_core::testkit::scenarios::construction_budget;
use aoww_core::testkit::scenarios::execute_intelligence_coup;
use aoww_core::testkit::scenarios::free_civs_without_intel;
use aoww_core::testkit::scenarios::full_aircraft_batch_properties_valid;
use aoww_core::testkit::scenarios::inherit_civil_war_loser;
use aoww_core::testkit::scenarios::intel_cost_equipment_lots_valid;
use aoww_core::testkit::scenarios::intel_preparation_factory_use;
use aoww_core::testkit::scenarios::intelligence_coup_parameters;
use aoww_core::testkit::scenarios::run_build_queue;
use aoww_core::testkit::scenarios::state_intel_preparation;
use aoww_core::testkit::scenarios::tick_intel_preparation;
use aoww_core::testkit::script;
#[cfg(test)]
use aoww_core::testkit::steps::country_ai;
use aoww_core::testkit::steps::declare_war;
use aoww_core::testkit::steps::new_wing;
use aoww_sim_economy::lend_lease_aircraft::receive_cargo_aircraft;
use std::sync::Arc;
fn fixture() -> World {
    let mut data = aoww_core::testkit::grid_data(18, 3, &["AAA", "BBB", "CCC"], 0, 10);
    data.intel_data = Arc::new(IntelData::default());
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(18, 3, 0)), &data, WarMode::None, 1.0);
    w.people.agency[0] =
        Some(Agency { created: true, operatives: vec![Operative { slot: 0, ready: true, ..Default::default() }], ..Default::default() });
    w
}
fn define(w: &mut World, id: &str, amount: u32, factories: Vec<FactoryCost>) -> usize {
    let intel = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
    let index = intel.operations.len();
    intel.operations.push(OperationDef {
        id: id.into(),
        operatives: 1,
        days: 2,
        costs: OperationCosts {
            equipment: CostEquipment { equipment: [("infantry_equipment".into(), amount)].into(), factories, ..Default::default() },
            ..Default::default()
        },
        ..Default::default()
    });
    index
}
fn prepare(w: &mut World, def: usize) {
    assert!(aoww_core::sim::cmd_intelligence::can_prepare_operation(w, CountryId(0), def, 1, &[0]).is_ok());
    let _ = aoww_core::sim::world_commands::apply_commands(
        w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
            owner: CountryId(0),
            operation: def,
            target: 1,
            operatives: vec![0],
        })],
    );
}
fn day(w: &mut World) {
    w.day += 1;
    aoww_core::testkit::steps::tick_intel(w);
}
fn restore(w: &mut World, bytes: Vec<u8>) -> Result<(), String> {
    let mut b = Bin::reader(bytes);
    b.header(&mut Header::default());
    state_intel_preparation(w, &mut b);
    b.done().map_err(String::from)
}
fn roundtrip(w: &mut World, _name: &str) {
    let path = aoww_core::testkit::TempSave::new("intel-prep");
    aoww_core::sim::save_state::save_to(w, &path).unwrap();
    let bytes = aoww_core::testkit::world_bytes(w);
    let checksum = aoww_core::sim::world_day::checksum(w);
    let mut restored = w.clone();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    let loaded = aoww_core::testkit::world_bytes(&restored);
    assert_eq!(loaded.len(), bytes.len());
    let first_difference = loaded.iter().zip(&bytes).position(|(left, right)| left != right);
    assert!(first_difference.is_none(), "full saved payload differs at byte {first_difference:?}");
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), checksum);
}
fn lifecycle_state_bytes(w: &World) -> Vec<u8> {
    let mut b = Bin::writer();
    b.header(&mut Header::default());
    b.vec(&mut w.people.agency.clone());
    b.item(&mut w.intel.preparation.clone());
    b.item(&mut w.intel.operative_mission_state.clone());
    b.written().unwrap()
}
/// Give the dying country its own paid outgoing operation, a foreign incoming
/// operation, and an unrelated pair that must survive every retirement route.
fn lifecycle_escrows(w: &mut World, dying: u16) -> usize {
    assert_ne!(dying, 0);
    assert_ne!(dying, 2);
    let def = define(w, "operation_infiltrate_civilian", 10, Vec::new());
    for owner in [0, dying, 2] {
        w.people.agency[owner as usize] = Some(Agency {
            created: true,
            operatives: (0..2).map(|slot| Operative { slot, ready: true, ..Default::default() }).collect(),
            ..Default::default()
        });
    }
    for (owner, stock) in [(0, 40), (dying, 30), (2, 50)] {
        w.equipment.stockpiles[owner as usize][0] = stock;
    }
    for (owner, target) in [(0, dying), (dying, 2), (2, 0)] {
        assert!(aoww_core::sim::cmd_intelligence::can_prepare_operation(w, CountryId(owner), def, target, &[0]).is_ok());
        let _ = aoww_core::sim::world_commands::apply_commands(
            w,
            &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
                owner: CountryId(owner),
                operation: def,
                target,
                operatives: vec![0],
            })],
        );
        let state = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(w, s) == target).unwrap() as u16;
        assign_operative_mission(w, CountryId(owner), 1, 1, target, Some(state)).unwrap();
        w.intel.operative_mission_state.influence.push(aoww_core::sim::operative_missions::BilateralMissionInfluence {
            owner,
            target,
            trade_micro: 1_000_000,
            pressure_group: owner,
            ..Default::default()
        });
        w.intel.preparation.completions.push(OperationCompletionCount { owner, def: def as u16, target, count: 1 });
    }
    w.intel.preparation.completions.sort_by_key(|r| (r.owner, r.def, r.target));
    w.intel.operative_mission_state.influence.sort_by_key(|r| (r.owner, r.target));
    w.intel.operative_mission_state.last_day = Some(w.day);
    seed_extra_effect_lifecycle(w, dying);
    assert_eq!((w.equipment.stockpiles[0][0], w.equipment.stockpiles[dying as usize][0], w.equipment.stockpiles[2][0]), (30, 20, 40));
    assert!(aoww_core::sim::cmd_intelligence::can_prepare_operation(w, CountryId(0), def, 2, &[0]).is_err());
    assert!(aoww_core::sim::operative_missions::operative_mission_busy(w, CountryId(0), 1));
    def
}
fn assert_lifecycle_retired(w: &World, dying: u16, def: usize) {
    assert_eq!(w.intel.effects.rewards.iter().map(|r| (r.owner, r.target)).collect::<Vec<_>>(), vec![(2, 0)]);
    assert_eq!(w.intel.effects.cipher_completions.iter().map(|r| (r.owner, r.target)).collect::<Vec<_>>(), vec![(2, 0)]);
    assert_eq!(w.intel.effects.strikes.iter().map(|r| (r.owner, r.target)).collect::<Vec<_>>(), vec![(2, 0)]);
    assert_eq!(w.intel.preparation.bills.iter().map(|b| (b.owner, b.target)).collect::<Vec<_>>(), vec![(2, 0)]);
    assert_eq!(w.intel.preparation.completions.iter().map(|r| (r.owner, r.target)).collect::<Vec<_>>(), vec![(2, 0)]);
    assert!(w.people.agency[0].as_ref().unwrap().operations.is_empty());
    assert!(w.people.agency[dying as usize].as_ref().unwrap().operations.is_empty());
    assert_eq!(w.people.agency[2].as_ref().unwrap().operations.iter().map(|op| op.target).collect::<Vec<_>>(), vec![0]);
    assert_eq!(w.intel.operative_mission_state.missions.iter().map(|p| (p.owner, p.target)).collect::<Vec<_>>(), vec![(2, 0)]);
    assert_eq!(w.intel.operative_mission_state.influence.iter().map(|p| (p.owner, p.target)).collect::<Vec<_>>(), vec![(2, 0)]);
    assert_eq!(w.intel.operative_mission_state.last_day, Some(w.day));
    assert_eq!(w.equipment.stockpiles[2][0], 40, "unrelated preparation stays paid");
    assert!(!aoww_core::sim::operative_missions::operative_mission_busy(w, CountryId(0), 1));
    assert!(
        aoww_core::sim::cmd_intelligence::can_prepare_operation(w, CountryId(0), def, 2, &[0]).is_ok(),
        "foreign operation slot is released"
    );
    let state = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(w, s) == 2).unwrap() as u16;
    assert!(
        aoww_core::sim::operative_missions::can_assign_operative_mission(w, CountryId(0), 1, 1, 2, Some(state)).is_ok(),
        "foreign mission slot is released"
    );
    assert!(
        aoww_core::sim::cmd_intelligence::can_prepare_operation(w, CountryId(2), def, 0, &[0]).is_err(),
        "unrelated operation remains assigned"
    );
    assert!(aoww_core::sim::operative_missions::operative_mission_busy(w, CountryId(2), 1));
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(w));
}
#[test]
fn intelligence_flow_lifecycle_script_annex_refunds_owner_and_target_before_immediate_save() {
    let mut w = fixture();
    let def = lifecycle_escrows(&mut w, 1);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("annex_country = { target = BBB }"), 0);
    assert!(!w.alive[1]);
    assert_eq!((w.equipment.stockpiles[0][0], w.equipment.stockpiles[1][0]), (40, 30));
    assert_lifecycle_retired(&w, 1, def);
    roundtrip(&mut w, "script-annex-lifecycle");
    let before = aoww_core::testkit::world_bytes(&w);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("annex_country = { target = BBB }"), 0);
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "repeated annex cannot refund again");
}
#[test]
fn intelligence_flow_lifecycle_ai_extinction_refunds_before_capitulation_spoils() {
    let mut w = fixture();
    let def = lifecycle_escrows(&mut w, 1);
    // No equipped divisions contribute additional army spoils in this fixture.
    w.divisions.retain(|d| d.owner != 1);
    w.war.peace_conference = false;
    declare_war(&mut w, CountryId(0), CountryId(1));
    let captured = w.equipment.captured[0][0];
    for controller in &mut w.controller {
        if *controller == 1 {
            *controller = aoww_types::CountryId(0);
        }
    }
    check_capitulations(&mut w);
    assert!(!w.alive[1]);
    assert_eq!((w.equipment.stockpiles[0][0], w.equipment.stockpiles[1][0]), (40, 0));
    assert_eq!(w.equipment.captured[0][0] - captured, 30, "dying owner's escrow is refunded before ordinary stock becomes spoils");
    assert_lifecycle_retired(&w, 1, def);
    roundtrip(&mut w, "ai-extinction-lifecycle");
    let before = aoww_core::testkit::world_bytes(&w);
    check_capitulations(&mut w);
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "dead country is not processed twice");
}
#[test]
fn intelligence_flow_lifecycle_civil_inheritance_refunds_before_stock_transfer_once() {
    let mut data = aoww_core::testkit::grid_data(36, 3, &["AAA", "BBB", "CCC", "D01"], 0, 10);
    for state in &mut data.states {
        if state.owner == Some(3) {
            state.owner = Some(0);
            state.cores = vec![0];
            state.undated_core_order = Some(vec![0]);
        }
    }
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(36, 3, 0)), &data, WarMode::None, 1.0);
    w.alive[3] = false;
    w.divisions.retain(|d| d.owner != 3);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("start_civil_war = { ideology = communism size = 0.5 }"), 0);
    assert_eq!(w.war.conflicts.civil_wars.len(), 1);
    let rebel = w.war.conflicts.civil_wars[0].revolter;
    assert_eq!(rebel, 3);
    let def = lifecycle_escrows(&mut w, rebel);
    assert!(inherit_civil_war_loser(&mut w, 0, rebel));
    assert_eq!(
        (w.equipment.stockpiles[0][0], w.equipment.stockpiles[rebel as usize][0]),
        (70, 0),
        "40 parent and 30 rebel physical stock include both refunds"
    );
    assert_lifecycle_retired(&w, rebel, def);
    assert!(inherit_civil_war_loser(&mut w, 0, rebel));
    assert_eq!(w.equipment.stockpiles[0][0], 70);
    // Annex invokes the same retirement hook again while closing the civil war.
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("annex_country = { target = D01 }"), 0);
    assert!(!w.alive[rebel as usize]);
    assert_eq!(w.equipment.stockpiles[0][0], 70);
    assert_lifecycle_retired(&w, rebel, def);
    roundtrip(&mut w, "civil-inheritance-lifecycle");
}
#[test]
fn intelligence_flow_lifecycle_peace_keeps_surviving_country_and_retires_final_extinction() {
    let mut w = fixture();
    let def = lifecycle_escrows(&mut w, 1);
    declare_war(&mut w, CountryId(0), CountryId(1));
    w.war.peace_conference = true;
    let intel_before = lifecycle_state_bytes(&w);
    assert!(aoww_core::testkit::steps::hold_peace_conference(&mut w, 1));
    assert!(w.alive[1]);
    assert_eq!(lifecycle_state_bytes(&w), intel_before, "temporary capitulation keeps preparation and missions");
    let states = w.war.peace_pending[0].states.clone();
    assert!(states.len() > 1);
    let mut partial = w.clone();
    let taken = *states.last().unwrap();
    partial.war.peace_pending[0].bids = vec![PeaceBid { bidder: 0, recipient: 0, state: taken, settled: true, ..Default::default() }];
    finish_peace_conference(&mut partial, 1);
    assert!(partial.alive[1]);
    assert_eq!(lifecycle_state_bytes(&partial), intel_before, "a country retaining states keeps its outgoing and incoming work");
    assert_eq!((partial.equipment.stockpiles[0][0], partial.equipment.stockpiles[1][0], partial.equipment.stockpiles[2][0]), (30, 20, 40));
    assert!(aoww_core::sim::operative_missions::operative_mission_busy(&partial, CountryId(0), 1));
    roundtrip(&mut partial, "peace-surviving-lifecycle");
    w.war.peace_pending[0].bids =
        states.into_iter().map(|state| PeaceBid { bidder: 0, recipient: 0, state, settled: true, ..Default::default() }).collect();
    finish_peace_conference(&mut w, 1);
    assert!(!w.alive[1]);
    assert_eq!((w.equipment.stockpiles[0][0], w.equipment.stockpiles[1][0]), (40, 30));
    assert_lifecycle_retired(&w, 1, def);
    roundtrip(&mut w, "peace-extinction-lifecycle");
    let before = aoww_core::testkit::world_bytes(&w);
    finish_peace_conference(&mut w, 1);
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "a closed conference cannot refund twice");
}
#[test]
fn intelligence_flow_retirement_refunds_both_sides_once_and_preserves_unrelated_work() {
    let mut w = fixture();
    let def = define(&mut w, "operation_infiltrate_civilian", 10, Vec::new());
    w.people.agency[0].as_mut().unwrap().operatives.push(Operative { slot: 1, ready: true, ..Default::default() });
    w.people.agency[2] = Some(Agency {
        created: true,
        operatives: (0..3).map(|slot| Operative { slot, ready: true, ..Default::default() }).collect(),
        ..Default::default()
    });
    w.equipment.stockpiles[0][0] = 10;
    w.equipment.stockpiles[2][0] = 30;
    prepare(&mut w, def);
    for (target, slot) in [(1, 0), (0, 1)] {
        assert!(aoww_core::sim::cmd_intelligence::can_prepare_operation(&w, CountryId(2), def, target, &[slot]).is_ok());
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
                owner: CountryId(2),
                operation: def,
                target,
                operatives: vec![slot],
            })],
        );
    }
    assert_eq!((w.equipment.stockpiles[0][0], w.equipment.stockpiles[2][0]), (0, 10));
    let state = |target| (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == target).unwrap() as u16;
    let (target_state, other_state) = (state(1), state(0));
    assign_operative_mission(&mut w, CountryId(0), 1, 1, 1, Some(target_state)).unwrap();
    assign_operative_mission(&mut w, CountryId(2), 2, 1, 0, Some(other_state)).unwrap();
    w.intel.operative_mission_state.influence = vec![
        aoww_core::sim::operative_missions::BilateralMissionInfluence {
            owner: 0,
            target: 1,
            trade_micro: 1_000_000,
            pressure_group: 0,
            ..Default::default()
        },
        aoww_core::sim::operative_missions::BilateralMissionInfluence {
            owner: 2,
            target: 0,
            trade_micro: 1_000_000,
            pressure_group: 2,
            ..Default::default()
        },
    ];
    w.intel.operative_mission_state.last_day = Some(w.day);
    w.intel.preparation.completions = vec![
        OperationCompletionCount { owner: 0, def: def as u16, target: 1, count: 1 },
        OperationCompletionCount { owner: 2, def: def as u16, target: 0, count: 1 },
        OperationCompletionCount { owner: 2, def: def as u16, target: 1, count: 1 },
    ];
    let clock = w.intel.operative_mission_state.last_day;
    retire_country_intelligence(&mut w, CountryId(1));
    assert_eq!(
        (w.equipment.stockpiles[0][0], w.equipment.stockpiles[2][0]),
        (10, 20),
        "two cancelled escrows return once; one unrelated escrow stays held"
    );
    assert_eq!(w.intel.preparation.bills.iter().map(|b| (b.owner, b.target)).collect::<Vec<_>>(), vec![(2, 0)]);
    assert_eq!(w.intel.preparation.completions.iter().map(|r| (r.owner, r.target)).collect::<Vec<_>>(), vec![(2, 0)]);
    assert!(w.people.agency[0].as_ref().unwrap().operations.is_empty());
    assert_eq!(w.people.agency[2].as_ref().unwrap().operations.iter().map(|op| op.target).collect::<Vec<_>>(), vec![0]);
    assert_eq!(w.intel.operative_mission_state.missions.iter().map(|p| (p.owner, p.target)).collect::<Vec<_>>(), vec![(2, 0)]);
    assert_eq!(w.intel.operative_mission_state.influence.iter().map(|p| (p.owner, p.target)).collect::<Vec<_>>(), vec![(2, 0)]);
    assert_eq!(w.intel.operative_mission_state.last_day, clock);
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
    roundtrip(&mut w, "retired-country");
    let before = aoww_core::testkit::world_bytes(&w);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    retire_country_intelligence(&mut w, CountryId(1));
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
}
#[test]
fn intelligence_flow_empty_and_equipment_only_preparation_keep_daily_budget_idle() {
    let mut w = fixture();
    let before = aoww_core::testkit::world_bytes(&w);
    let free = aoww_core::sim::trade::free_civ_factories(&w, 0);
    assert_eq!(intel_preparation_factory_use(&w, CountryId(0)), 0);
    tick_intel_preparation(&mut w, CountryId(0));
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    assert_eq!(aoww_core::sim::trade::free_civ_factories(&w, 0), free);
    let def = define(&mut w, "operation_infiltrate_civilian", 20, Vec::new());
    w.equipment.stockpiles[0][0] = 10;
    prepare(&mut w, def);
    assert_eq!(intel_preparation_factory_use(&w, CountryId(0)), 0);
    assert!(!w.intel.preparation.bills[0].started);
    w.equipment.stockpiles[0][0] = 10;
    w.day += 1;
    tick_intel_preparation(&mut w, CountryId(0));
    assert_eq!(w.equipment.stockpiles[0][0], 0);
    assert!(w.intel.preparation.bills[0].started);
    let before = aoww_core::testkit::world_bytes(&w);
    tick_intel_preparation(&mut w, CountryId(0));
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "same-day equipment collection remains idempotent");
    assert_eq!(intel_preparation_factory_use(&w, CountryId(0)), 0);
}

fn construction_preparation_fixture() -> World {
    let mut w = fixture();
    w.buildings.state_civ.fill(0);
    w.buildings.state_mil.fill(0);
    w.buildings.state_dock.fill(0);
    w.buildings.state_civ_damage.fill(0);
    w.buildings.state_mil_damage.fill(0);
    w.resources.state_resources.fill([0; res::N]);
    w.buildings.offsite_buildings.fill([0; 3]);
    w.buildings.offsite_buildings[0] = [20, 0, 0];
    w.countries.country_mods.fill(Default::default());
    w.research.tech_civ_speed.fill(0.0);
    let defines = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    defines.base_country_energy = 0.0;
    defines.base_energy_cost = 1.0;
    defines.energy_scaling_cost = 0.0;
    defines.energy_per_coal = 1.0;
    let state = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 0).unwrap();
    w.production.build_queue[0] =
        vec![Project { state: state as u32, kind: aoww_core::country_ai::BuildingKind::CivilFactory, ..Default::default() }; 2];
    w.people.agency[0].as_mut().unwrap().operatives.push(Operative { slot: 1, ready: true, ..Default::default() });
    w
}

#[test]
fn intelligence_construction_reservations_share_one_budget_with_energy_and_save() {
    for manual in [false, true] {
        for (coal, cp) in [(0, 4), (20, 5)] {
            let mut w = construction_preparation_fixture();
            w.production.build_manual[0] = manual;
            w.commerce.trade.res_imported[0][res::COAL] = coal;
            let first = define(&mut w, "operation_infiltrate_civilian", 0, vec![FactoryCost { amount: 2, days: 2 }]);
            let second = define(&mut w, "operation_infiltrate_armed_forces_army", 0, vec![FactoryCost { amount: 3, days: 2 }]);
            prepare(&mut w, first);
            aoww_core::sim::cmd_intelligence::can_prepare_operation(&w, CountryId(0), second, 1, &[1]).unwrap();
            let _ = aoww_core::sim::world_commands::apply_commands(
                &mut w,
                &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
                    owner: CountryId(0),
                    operation: second,
                    target: 1,
                    operatives: vec![1],
                })],
            );
            let civ = aoww_core::sim::trade::economy(&w)[0].1;
            let before_intel = free_civs_without_intel(&w, 0, civ).max(0);
            assert_eq!(intel_preparation_factory_use(&w, CountryId(0)), 5);
            let allocated = aoww_core::country_ai::build_allocation(&w, 0, civ);
            assert_eq!(allocated.iter().sum::<i64>() + 5, before_intel);
            assert_eq!(construction_budget(&w, 0, civ).0, before_intel - 5);
            assert_eq!(aoww_core::sim::trade::free_civ_factories(&w, 0), before_intel - 5);
            roundtrip(&mut w, "construction-reservation");
            let path = aoww_core::testkit::TempSave::new("intel-construction-resume");
            aoww_core::sim::save_state::save_to(&w, &path).unwrap();
            let mut resumed = w.clone();
            aoww_core::sim::save_state::load_from(&mut resumed, &path).unwrap();
            for world in [&mut w, &mut resumed] {
                world.day += 1;
                // Match the daily phase order: construction, then intelligence work.
                country_ai(world);
                assert_eq!(
                    world.production.build_queue[0].iter().map(|p| p.progress).sum::<i64>(),
                    (before_intel - 5) * cp,
                    "manual={manual} coal={coal}"
                );
                tick_intel_preparation(world, CountryId(0));
                assert_eq!(world.intel.preparation.bills.iter().flat_map(|b| &b.factories).map(|f| f.total - f.remaining).sum::<u64>(), 5);
                let before = aoww_core::testkit::world_bytes(world);
                tick_intel_preparation(world, CountryId(0));
                assert_eq!(aoww_core::testkit::world_bytes(world), before, "factory work retry is idempotent");
            }
            assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&resumed));
        }
    }
}

#[test]
fn intelligence_construction_completion_cancel_and_agency_pause_release_only_eligible_work() {
    let mut w = construction_preparation_fixture();
    w.production.build_manual[0] = true;
    let def = define(&mut w, "operation_infiltrate_civilian", 0, vec![FactoryCost { amount: 3, days: 1 }]);
    let civ = aoww_core::sim::trade::economy(&w)[0].1;
    let free = free_civs_without_intel(&w, 0, civ).max(0);
    prepare(&mut w, def);
    assert_eq!(construction_budget(&w, 0, civ).0, free - 3);
    aoww_core::testkit::assert_intelligence_matches_preview(
        &w,
        &Command::Intelligence(aoww_core::sim::IntelligenceCommand::CancelOperation { owner: CountryId(0), operation: def, target: 1 }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::CancelOperation { owner: CountryId(0), operation: def, target: 1 })],
    );
    assert_eq!(construction_budget(&w, 0, civ).0, free);
    assert!(w.intel.preparation.bills.is_empty());
    prepare(&mut w, def);
    w.people.agency[0].as_mut().unwrap().created = false;
    assert_eq!(intel_preparation_factory_use(&w, CountryId(0)), 0, "an agency creation job pauses operation factory work");
    assert_eq!(construction_budget(&w, 0, civ).0, free_civs_without_intel(&w, 0, civ).max(0));
    w.people.agency[0].as_mut().unwrap().created = true;
    assert_eq!(construction_budget(&w, 0, civ).0, free - 3);
    w.day += 1;
    run_build_queue(&mut w, 0, civ);
    tick_intel_preparation(&mut w, CountryId(0));
    assert_eq!(w.intel.preparation.bills[0].factories[0].remaining, 0);
    assert!(w.intel.preparation.bills[0].started);
    // Completed work releases the next daily allocation; already added CP is untouched.
    let progress = w.production.build_queue[0].iter().map(|p| p.progress).sum::<i64>();
    assert_eq!(progress, (free - 3) * 4);
    assert_eq!(construction_budget(&w, 0, civ).0, free);
    roundtrip(&mut w, "construction-completed");
    w.day += 1;
    run_build_queue(&mut w, 0, civ);
    assert_eq!(w.production.build_queue[0].iter().map(|p| p.progress).sum::<i64>() - progress, free * 4);
    aoww_core::testkit::assert_intelligence_matches_preview(
        &w,
        &Command::Intelligence(aoww_core::sim::IntelligenceCommand::CancelOperation { owner: CountryId(0), operation: def, target: 1 }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::CancelOperation { owner: CountryId(0), operation: def, target: 1 })],
    );
    assert_eq!(construction_budget(&w, 0, civ).0, free, "cancelling funded work cannot create extra factories");
}

#[test]
fn intelligence_flow_costs_wait_for_physical_equipment_and_factory_work_cancel_refunds_and_replay() {
    let mut w = fixture();
    let def = define(&mut w, "operation_infiltrate_civilian", 100, vec![FactoryCost { amount: 2, days: 2 }]);
    w.equipment.stockpiles[0][0] = 20;
    let free = aoww_core::sim::trade::free_civ_factories(&w, 0);
    let before = aoww_core::testkit::world_bytes(&w);
    let preview = aoww_core::sim::intel_preparation::intel_preparation_preview(&w, CountryId(0), def as u16, 1, &[0]).unwrap();
    assert_eq!(preview.equipment[0], ("infantry_equipment".into(), 100, 0, 20, false));
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    prepare(&mut w, def);
    assert_eq!(w.equipment.stockpiles[0][0], 0);
    assert_eq!(aoww_core::sim::trade::free_civ_factories(&w, 0), free - 2);
    roundtrip(&mut w, "paused");
    day(&mut w);
    assert_eq!(w.people.agency[0].as_ref().unwrap().operations[0].days_left, 2, "missing equipment pauses execution");
    let work = w.intel.preparation.bills[0].factories[0].remaining;
    tick_intel_preparation(&mut w, CountryId(0));
    assert_eq!(w.intel.preparation.bills[0].factories[0].remaining, work, "same-day work is not charged twice");
    aoww_core::testkit::assert_intelligence_matches_preview(
        &w,
        &Command::Intelligence(aoww_core::sim::IntelligenceCommand::CancelOperation { owner: CountryId(0), operation: def, target: 1 }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::CancelOperation { owner: CountryId(0), operation: def, target: 1 })],
    );
    assert_eq!(w.equipment.stockpiles[0][0], 20);
    assert_eq!(aoww_core::sim::trade::free_civ_factories(&w, 0), free);
    assert!(w.intel.preparation.bills.is_empty());
    roundtrip(&mut w, "cancel");
    w.equipment.stockpiles[0][0] = 100;
    prepare(&mut w, def);
    day(&mut w);
    assert_eq!(w.people.agency[0].as_ref().unwrap().operations[0].days_left, 2);
    day(&mut w);
    assert_eq!(w.people.agency[0].as_ref().unwrap().operations[0].days_left, 1);
    assert!(aoww_core::sim::intel_preparation::intel_operation_is_prepared(&w, CountryId(0), def as u16, 1));
    roundtrip(&mut w, "funded");
    aoww_core::testkit::assert_intelligence_matches_preview(
        &w,
        &Command::Intelligence(aoww_core::sim::IntelligenceCommand::RetireOperative { owner: CountryId(0), slot: 0 }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::RetireOperative { owner: CountryId(0), slot: 0 })],
    );
    assert_eq!(w.equipment.stockpiles[0][0], 100, "retirement atomically refunds an unattempted funded operation");
    assert!(w.intel.preparation.bills.is_empty());
}
#[test]
fn intelligence_flow_cost_traits_reduce_sabotage_and_rescue_phase_bills_and_attempts_consume_once() {
    let mut w = fixture();
    let def = define(&mut w, "operation_targeted_sabotage_industry", 100, Vec::new());
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).on_actions).actions.insert(
        "on_operative_detected_during_operation".into(),
        aoww_core::on_actions::OnActionDef {
            effects: vec![script("capture_operative = { captured_by = FROM ignore_death_chance = yes }")],
            events: Vec::new(),
            state_events: Vec::new(),
            leader_events: Vec::new(),
            random_events: Vec::new(),
        },
    );
    let state = (0..w.st.states.len()).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == 1).unwrap();
    w.occupation.state_resistance[state] = 1000;
    let intel = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
    intel.operations[def].costs.modifiers = vec!["target_sabotage_cost".into()];
    intel.operations[def].costs.multiplier = Some(0.25);
    intel.operations[def].risk_chance = 1.0;
    intel.operative_traits.insert(
        "discount".into(),
        OperativeTraitDef {
            modifiers: [("target_sabotage_cost".into(), -0.5), ("operation_rescue_operative_cost".into(), -0.1)].into(),
            ..Default::default()
        },
    );
    w.people.agency[0].as_mut().unwrap().operatives.clear();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_operative_leader = { name = Discount traits = { discount } bypass_recruitment = yes }"),
        0,
    );
    w.equipment.stockpiles[0][0] = 200;
    prepare(&mut w, def);
    assert_eq!(w.equipment.stockpiles[0][0], 150);
    day(&mut w);
    day(&mut w);
    assert!(w.people.agency[0].as_ref().unwrap().operatives[0].captured.is_some());
    assert_eq!(w.equipment.stockpiles[0][0], 150, "failed attempts consume equipment too");
    assert_eq!(w.intel.preparation.completions[0].count, 1);
    assert!(w.intel.preparation.bills.is_empty());
    let repeat = aoww_core::sim::intel_preparation::intel_preparation_preview(&w, CountryId(0), def as u16, 1, &[0]).unwrap();
    assert_eq!(repeat.equipment[0].1, 63, "repeat multiplier uses attempted operation count");
    let rescue = define(&mut w, "operation_rescue_operative", 100, Vec::new());
    {
        let intel = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
        intel.operations[rescue].costs.multiplier = Some(0.0);
        intel.operations[rescue].costs.phases = vec![vec![PhaseOption { id: "rescue".into(), weight: script("base = 1") }]];
        intel.phase_defs.insert(
            "rescue".into(),
            OperationPhase {
                equipment: CostEquipment {
                    equipment: [("support_equipment".into(), 50)].into(),
                    return_on_complete: true,
                    ..Default::default()
                },
                ..Default::default()
            },
        );
    }
    let preview = aoww_core::sim::intel_preparation::intel_preparation_preview(&w, CountryId(0), rescue as u16, 1, &[0]).unwrap();
    assert_eq!(preview.equipment[0].1, 90);
    assert_eq!(preview.equipment[1].1, 45);
    assert!(preview.equipment[1].4);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_operative_leader = { name = Rescuer traits = { discount } bypass_recruitment = yes }"),
        0,
    );
    w.equipment.stockpiles[0][1] = 50;
    assert!(aoww_core::sim::cmd_intelligence::can_prepare_operation(&w, CountryId(0), rescue, 1, &[1]).is_ok());
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
            owner: CountryId(0),
            operation: rescue,
            target: 1,
            operatives: vec![1],
        })],
    );
    assert_eq!((w.equipment.stockpiles[0][0], w.equipment.stockpiles[0][1]), (60, 5));
    day(&mut w);
    day(&mut w);
    assert!(w.people.agency[0].as_ref().unwrap().operatives.iter().all(|o| o.captured.is_none()));
    assert_eq!((w.equipment.stockpiles[0][0], w.equipment.stockpiles[0][1]), (60, 50));
    assert_eq!(
        aoww_core::sim::intel_preparation::intel_preparation_preview(&w, CountryId(0), rescue as u16, 1, &[1]).unwrap().equipment[0].1,
        90,
        "native rescue repeat multiplier zero stays zero"
    );
}
#[test]
fn intelligence_flow_cost_phase_refunds_preserve_transport_reserves_and_consumables() {
    let mut w = fixture();
    let def = define(&mut w, "operation_infiltrate_civilian", 5, Vec::new());
    {
        let intel = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
        intel.operations[def].costs.phases = vec![vec![PhaseOption { id: "air".into(), weight: script("base = 1") }]];
        intel.phase_defs.insert(
            "air".into(),
            OperationPhase {
                equipment: CostEquipment {
                    equipment: [("transport_plane_equipment".into(), 1)].into(),
                    return_on_complete: true,
                    ..Default::default()
                },
                requirements: Some(script("ROOT = { has_equipment = { transport_plane_equipment > 0 } }")),
            },
        );
    }
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(aoww_core::sim::cmd_intelligence::can_prepare_operation(&w, CountryId(0), def, 1, &[0]).is_err());
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
            owner: CountryId(0),
            operation: def,
            target: 1,
            operatives: vec![0],
        })],
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    w.pools.transports[0] = 1;
    w.equipment.stockpiles[0][0] = 5;
    prepare(&mut w, def);
    assert_eq!(w.pools.transports[0], 0);
    assert_eq!(w.equipment.stockpiles[0][0], 0);
    roundtrip(&mut w, "transport");
    day(&mut w);
    day(&mut w);
    assert_eq!(w.pools.transports[0], 1);
    assert_eq!(w.equipment.stockpiles[0][0], 0);
    roundtrip(&mut w, "transport-return");
    assert!(w.intel.preparation.bills.is_empty());
    assert_eq!(w.intel.preparation.completions[0].count, 1);
}
#[test]
fn intelligence_flow_cost_busy_mission_cannot_be_stolen_and_retirement_releases_it() {
    let mut w = fixture();
    let def = define(&mut w, "operation_infiltrate_civilian", 1, Vec::new());
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::OperativeMission(aoww_core::sim::OperativeMissionCommand::AssignOperativeMission {
            owner: CountryId(0),
            slot: 0,
            mission: 0,
            target: 0,
            state: None,
        })],
    );
    assert!(aoww_core::sim::operative_missions::operative_mission_busy(&w, CountryId(0), 0));
    assert!(aoww_core::sim::cmd_intelligence::can_prepare_operation(&w, CountryId(0), def, 1, &[0]).is_err());
    aoww_core::testkit::assert_intelligence_matches_preview(
        &w,
        &Command::Intelligence(aoww_core::sim::IntelligenceCommand::RetireOperative { owner: CountryId(0), slot: 0 }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::RetireOperative { owner: CountryId(0), slot: 0 })],
    );
    assert!(!aoww_core::sim::operative_missions::operative_mission_busy(&w, CountryId(0), 0));
    assert!(w.intel.operative_mission_state.missions.is_empty());
}

#[test]
fn intelligence_flow_costs_consume_actual_counter_intelligence_defense_and_frozen_bills_stay_paid() {
    let mut w = fixture();
    let def = define(&mut w, "operation_infiltrate_civilian", 100, Vec::new());
    w.equipment.stockpiles[0][0] = 500;
    w.people.agency[1] = Some(Agency { created: true, ..Default::default() });
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).operative_traits.insert(
        "defense".into(),
        OperativeTraitDef { modifiers: [("intelligence_agency_defense".into(), 0.2)].into(), ..Default::default() },
    );
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_operative_leader = { name = Defender traits = { defense } bypass_recruitment = yes }"),
        1,
    );
    let before = aoww_core::sim::intel_preparation::intel_preparation_preview(&w, CountryId(0), def as u16, 1, &[0]).unwrap();
    assert_eq!(before.equipment[0].1, 100);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::OperativeMission(aoww_core::sim::OperativeMissionCommand::AssignOperativeMission {
            owner: CountryId(1),
            slot: 0,
            mission: 0,
            target: 1,
            state: None,
        })],
    );
    let defended = aoww_core::sim::intel_preparation::intel_preparation_preview(&w, CountryId(0), def as u16, 1, &[0]).unwrap();
    assert_eq!(defended.equipment[0].1, 124, "actual 1.2 defense increases hostile cost by native .2");
    prepare(&mut w, def);
    assert_eq!(w.equipment.stockpiles[0][0], 376);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::OperativeMission(aoww_core::sim::OperativeMissionCommand::RecallOperativeMission { owner: CountryId(1), slot: 0 })],
    );
    assert_eq!(
        aoww_core::sim::intel_preparation::intel_preparation_preview(&w, CountryId(0), def as u16, 1, &[0]).unwrap().equipment[0].1,
        124
    );
    aoww_core::testkit::assert_intelligence_matches_preview(
        &w,
        &Command::Intelligence(aoww_core::sim::IntelligenceCommand::CancelOperation { owner: CountryId(0), operation: def, target: 1 }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::CancelOperation { owner: CountryId(0), operation: def, target: 1 })],
    );
    assert_eq!(w.equipment.stockpiles[0][0], 500);
}
#[test]
fn intelligence_flow_coup_applies_cost_and_risk_traits_freezes_ideology_and_starts_actual_civil_war() {
    let mut data = aoww_core::testkit::grid_data(27, 3, &["AAA", "BBB", "D01"], 0, 10);
    for state in &mut data.states {
        if state.owner == Some(2) {
            state.owner = Some(1);
            state.cores = vec![1];
            state.undated_core_order = Some(vec![1]);
        }
    }
    data.game_rules = Arc::new(aoww_core::game_rules::from_texts(
        &["allow_coups = { default = { name = FREE } option = { name = BLOCKED } option = { name = AI_ONLY } }".into()],
        &[],
    ));
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(27, 3, 0)), &data, WarMode::None, 1.0);
    w.alive[2] = false;
    w.divisions.retain(|d| d.owner != 2);
    w.people.agency[0] = Some(Agency { created: true, ..Default::default() });
    let def = define(&mut w, "operation_coup_government", 120, Vec::new());
    {
        let intel = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
        intel.operations[def].risk_chance = 1.0;
        intel.operative_traits.insert(
            "coup".into(),
            OperativeTraitDef {
                modifiers: [("operation_coup_government_cost".into(), -0.5), ("operation_coup_government_risk".into(), -1.0)].into(),
                ..Default::default()
            },
        );
    }
    w.politics.ideology[0] = aoww_core::country_ai::Ideology::Fascism;
    w.politics.ideology[1] = aoww_core::country_ai::Ideology::Neutrality;
    w.politics.stability[1] = 200;
    w.politics.popularity[1] = [0.1, 0.3, 0.1, 0.5];
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_operative_leader = { name = Coup traits = { coup } bypass_recruitment = yes }"),
        0,
    );
    w.equipment.stockpiles[0][0] = 120;
    let (party, state) = intelligence_coup_parameters(&w, CountryId(0), 1).unwrap();
    assert_eq!(party, "fascism");
    assert_ne!(Some(state as usize), aoww_core::sim::world_map_state::state_of_province(&w, w.capital[1].raw()));
    prepare(&mut w, def);
    assert_eq!(w.equipment.stockpiles[0][0], 60);
    assert_eq!(w.intel.preparation.bills[0].coup_ideology.as_deref(), Some("fascism"));
    w.politics.ideology[0] = aoww_core::country_ai::Ideology::Democratic;
    let mut retargeted = w.clone();
    retargeted.politics.ideology[1] = aoww_core::country_ai::Ideology::Fascism;
    let op = retargeted.people.agency[0].as_ref().unwrap().operations[0].clone();
    assert_eq!(execute_intelligence_coup(&mut retargeted, CountryId(0), &op), Some(2));
    assert_eq!(
        retargeted.politics.ideology[2],
        aoww_core::country_ai::Ideology::Democratic,
        "native exploit prevention replaces a coup party already governing the target"
    );
    assert_eq!(w.intel.preparation.bills[0].coup_ideology.as_deref(), Some("fascism"));
    day(&mut w);
    day(&mut w);
    assert_eq!(w.war.conflicts.civil_wars.len(), 1);
    assert_eq!(w.war.conflicts.civil_wars[0].parent, 1);
    assert_eq!(w.war.conflicts.civil_wars[0].revolter, 2);
    assert_eq!(w.politics.ideology[2], aoww_core::country_ai::Ideology::Fascism);
    assert_eq!(w.state_owner[state as usize], 2);
    assert_eq!(w.script_vars.country_vars[0]["total_coups"], 1.0);
    assert_eq!(w.equipment.stockpiles[0][0], 60);
    assert!(w.intel.preparation.bills.is_empty());
    assert!(w.people.agency[0].as_ref().unwrap().operatives[0].captured.is_none());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary operation and phase data")]
fn intelligence_flow_real_eighteen_operation_bills_have_supported_equipment_and_no_dormant_numeric_trait_keys() {
    let dir = aoww_core::testkit::game_dir().expect("native intelligence data");
    let intel = aoww_core::intelligence::load(&dir).unwrap();
    for (id, def) in &intel.operative_traits {
        assert!(def.unsupported.is_empty(), "numeric trait consumers missing for {id}: {:?}", def.unsupported);
    }
    let mut data = aoww_core::testkit::grid_data(27, 3, &["AAA", "BBB", "D01"], 0, 100);
    for state in &mut data.states {
        if state.owner == Some(2) {
            state.owner = Some(1);
            state.cores = vec![1];
            state.undated_core_order = Some(vec![1]);
        }
    }
    data.intel_data = Arc::new(intel);
    data.game_rules = Arc::new(aoww_core::game_rules::load(&dir));
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(27, 3, 0)), &data, WarMode::None, 1.0);
    w.alive[2] = false;
    w.divisions.retain(|d| d.owner != 2);
    w.people.agency[0] = Some(Agency {
        created: true,
        operatives: (0..3).map(|slot| Operative { slot, ready: true, ..Default::default() }).collect(),
        ..Default::default()
    });
    w.politics.ideology[0] = aoww_core::country_ai::Ideology::Fascism;
    w.politics.ideology[1] = aoww_core::country_ai::Ideology::Neutrality;
    w.politics.stability[1] = 200;
    w.politics.popularity[1] = [0.1, 0.3, 0.1, 0.5];
    w.pools.transports[0] = 100;
    w.equipment.stockpiles[0][0] = 100_000;
    w.equipment.stockpiles[0][1] = 100_000;
    set_game_rule(&mut w, "allow_coups", "FREE");
    let before = aoww_core::testkit::world_bytes(&w);
    let mut operations = 0;
    for (index, def) in w.st.intel_data.operations.iter().enumerate().filter(|(_, def)| aoww_core::intelligence::supported(&def.id)) {
        let slots = (0..def.operatives).collect::<Vec<_>>();
        let bill = aoww_core::sim::intel_preparation::intel_preparation_preview(&w, CountryId(0), index as u16, 1, &slots)
            .unwrap_or_else(|e| panic!("{} bill: {e}", def.id));
        assert_eq!(bill.phases.len(), def.costs.phases.len());
        assert!(bill.equipment.iter().all(|(id, _, _, _, _)| matches!(
            id.as_str(),
            "infantry_equipment" | "support_equipment" | "transport_plane_equipment" | "small_plane_airframe"
        )));
        operations += 1;
    }
    assert_eq!(operations, 18);
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "all native cost previews are pure");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary aircraft catalogs and native design rules")]
fn intelligence_flow_native_airframe_cost_keeps_named_roles_and_refunds_without_guessing_anonymous_models() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let valid_batches = |w: &World, stage: &str| {
        assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(w), "{stage}: named inventory disagrees with physical holdings");
        assert!(full_aircraft_batch_properties_valid(w), "{stage}: aircraft batch properties disagree with physical holdings");
        assert!(full_world_batch_properties_valid(w), "{stage}: world batch properties disagree with physical holdings");
    };
    valid_batches(&w, "native initial world");
    let owner = data.tag("GER").unwrap();
    let target = data.tag("POL").unwrap();
    let c = owner as usize;
    w.research.researched[c].fill(true);
    activate_equipment_designs(&mut w, CountryId(owner));
    w.air.experience[c] = w.st.defines.branch_experience_caps[1];
    let fighter_config = std::collections::BTreeMap::from([("fixed_main_weapon_slot".into(), "light_mg_2x".into())]);
    let cas_config = std::collections::BTreeMap::from([
        ("fixed_main_weapon_slot".into(), "bomb_locks".into()),
        ("engine_type_slot".into(), "engine_2_1x".into()),
    ]);
    let (fighter, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(
        &mut w,
        CountryId(owner),
        "small_plane_airframe_1",
        "Intel cost fighter",
        &fighter_config,
    )
    .unwrap();
    let (cas, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(
        &mut w,
        CountryId(owner),
        "small_plane_airframe_1",
        "Intel cost CAS",
        &cas_config,
    )
    .unwrap();
    let (carrier, _) = aoww_core::sim::aircraft_designs::create_aircraft_design(
        &mut w,
        CountryId(owner),
        "cv_small_plane_airframe_1",
        "Wrong carrier frame",
        &fighter_config,
    )
    .unwrap();
    valid_batches(&w, "three actual aircraft designs");
    assert_eq!(aoww_core::sim::equipment_inventory::equipment_design_any(&w, fighter).unwrap().kind, Some(EquipmentType::Fighter));
    assert_eq!(aoww_core::sim::equipment_inventory::equipment_design_any(&w, cas).unwrap().kind, Some(EquipmentType::Cas));
    w.pools.fighters[c] += 100; // Legacy role-only stock is physically real, but its frame is unknown.
    valid_batches(&w, "additional anonymous fighter stock");
    let incoming =
        equipment_inventory::EquipmentLots([(fighter, 4), (cas, 6), (carrier, 30)].into(), Default::default(), Default::default());
    let (_, kept) = receive_cargo_aircraft(&mut w, aoww_core::sim::economy_rules(), CountryId(owner), &[34, 6, 0, 0, 0], &incoming);
    assert_eq!(kept, incoming);
    valid_batches(&w, "received named fighter CAS and carrier stock");
    w.people.agency[c] =
        Some(Agency { created: true, operatives: vec![Operative { slot: 0, ready: true, ..Default::default() }], ..Default::default() });
    let def = {
        let intel = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
        intel.cost_rules.hostile_defense_factor = 0.0;
        let def = intel.operations.len();
        intel.operations.push(OperationDef {
            id: "operation_infiltrate_civilian".into(),
            operatives: 1,
            days: 2,
            costs: OperationCosts {
                equipment: CostEquipment { equipment: [("small_plane_airframe".into(), 10)].into(), ..Default::default() },
                ..Default::default()
            },
            ..Default::default()
        });
        def
    };
    let pools = (w.pools.fighters[c], w.pools.cas[c]);
    let physical = w.air.air_service.aircraft_service.snapshot();
    let before = aoww_core::testkit::world_bytes(&w);
    assert_eq!(intel_cost_available(&w, CountryId(owner), "small_plane_airframe"), Ok(10));
    let preview = aoww_core::sim::intel_preparation::intel_preparation_preview(&w, CountryId(owner), def as u16, target, &[0]).unwrap();
    assert_eq!(preview.equipment[0], ("small_plane_airframe".into(), 10, 0, 10, false));
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "preview leaves named and anonymous aircraft untouched");
    let command = Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
        owner: CountryId(owner),
        operation: def,
        target,
        operatives: vec![0],
    });
    let mut replay = w.clone();
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, std::slice::from_ref(&command));
    let _ = aoww_core::sim::world_commands::apply_commands(&mut replay, &[command]);
    valid_batches(&w, "prepared mixed Fighter and CAS small-airframe bill");
    valid_batches(&replay, "replayed mixed Fighter and CAS small-airframe bill");
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&replay));
    assert_eq!((w.pools.fighters[c], w.pools.cas[c]), (pools.0 - 4, pools.1 - 6));
    assert_eq!(intel_cost_available(&w, CountryId(owner), "small_plane_airframe"), Ok(0));
    assert_eq!(w.intel.preparation.bills[0].equipment[0].lots.0, [(fighter, 4), (cas, 6)].into());
    assert!(intel_cost_equipment_lots_valid(&w, "small_plane_airframe", &w.intel.preparation.bills[0].equipment[0].lots, 10));
    let wrong_frame = equipment_inventory::EquipmentLots([(carrier, 10)].into(), Default::default(), Default::default());
    assert!(!intel_cost_equipment_lots_valid(&w, "small_plane_airframe", &wrong_frame, 10));
    assert!(
        !intel_cost_equipment_lots_valid(&w, "small_plane_airframe", &Default::default(), 10),
        "anonymous role stock cannot acquire an airframe identity"
    );
    assert!(!intel_cost_equipment_lots_valid(&w, "unknown_airframe", &Default::default(), 0));
    assert_eq!(w.air.air_service.aircraft_service.named_stock(owner, carrier), 30, "carrier archetype never pays a land small-plane bill");
    roundtrip(&mut w, "native-airframes");
    let original = aoww_core::sim::world_day::checksum(&w);
    let mut bad = w.intel.preparation.clone();
    bad.bills[0].equipment[0].lots.0 = [(carrier, 10)].into();
    let mut b = Bin::writer();
    b.header(&mut Header::default());
    b.item(&mut bad);
    assert!(restore(&mut w, b.written().unwrap()).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), original, "wrong airframe save rejection is atomic");
    aoww_core::testkit::assert_intelligence_matches_preview(
        &w,
        &Command::Intelligence(aoww_core::sim::IntelligenceCommand::CancelOperation { owner: CountryId(owner), operation: def, target }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::CancelOperation { owner: CountryId(owner), operation: def, target })],
    );
    assert_eq!((w.pools.fighters[c], w.pools.cas[c]), pools);
    assert_eq!(w.air.air_service.aircraft_service.snapshot(), physical, "cancellation returns every model to its original pool");
    roundtrip(&mut w, "native-airframes-refund");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Intelligence(aoww_core::sim::IntelligenceCommand::PrepareOperation {
            owner: CountryId(owner),
            operation: def,
            target,
            operatives: vec![0],
        })],
    );
    w.day += 1;
    aoww_core::testkit::steps::tick_intel(&mut w);
    w.day += 1;
    aoww_core::testkit::steps::tick_intel(&mut w);
    assert!(w.intel.preparation.bills.is_empty());
    assert_eq!((w.pools.fighters[c], w.pools.cas[c]), (pools.0 - 4, pools.1 - 6));
    assert_eq!(w.air.air_service.aircraft_service.named_stock(owner, carrier), 30);
    assert_eq!(
        intel_cost_available(&w, CountryId(owner), "small_plane_airframe"),
        Ok(0),
        "anonymous fighters stay anonymous after consumables are spent"
    );
    roundtrip(&mut w, "native-airframes-consumed");
}

fn seed_extra_effect_lifecycle(w: &mut World, dying: u16) {
    let intel = Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data);
    let cipher = intel.operations.len() as u16;
    intel.operations.push(OperationDef { id: "operation_capture_cipher".into(), days: 75, ..Default::default() });
    let strike = intel.operations.len() as u16;
    intel.operations.push(OperationDef { id: "operation_coordinated_strike".into(), covert_attacks: 12, ..Default::default() });
    // Allocate an actual historical wing id; the completed/cancelled receipt
    // legitimately outlives its physical source without fabricating aircraft.
    let wing = new_wing(w, CountryId(0), 0, AirWingType::CAS, 0).id;
    for (owner, target) in [(0, dying), (dying, 2), (2, 0)] {
        let op = RunningOperation { def: cipher, target, days_left: 0, operatives: vec![] };
        grant_cipher_intel(w, CountryId(owner), &op, 0, [10.0; 4]);
        accept_coordinated_selection(w, CountryId(owner), strike, target, 0, wing, AirMission::PortStrike);
        cancel_coordinated_selection(w, CountryId(owner), strike, target);
    }
}
