//! Current schema and integrated hourly invariants for the three concurrent feature lines.
use super::Agency;
use super::Command;
use super::CountryId;
use super::DivisionKind;
use super::Fleet;
use super::NavalMission;
use super::Operative;
use super::WarMode;
use super::World;
use aoww_core::testkit::scenarios::complete_project;
use std::collections::BTreeMap;
use std::sync::Arc;

#[test]
fn parallel_projects_live_design_buildings_costs_missions_fuel_save_and_thread_replay() {
    use crate::country_ai::BuildingKind;
    use crate::country_ai::Project;
    use crate::intelligence::IntelData;
    use crate::intelligence::OperationDef;
    use crate::intelligence::operation_costs::CostEquipment;
    use crate::intelligence::operation_costs::FactoryCost;
    use crate::intelligence::operation_costs::OperationCosts;
    use crate::naval_ship_catalog::HullDef;
    use crate::naval_ship_catalog::ShipCatalog;
    let (mut world, _) = crate::testkit::coastal_world(WarMode::None);
    world.divisions.clear();
    world.air.wings.clear();
    world.naval.fleet_registry.fleets.clear();
    world.naval.fleets.clear();
    crate::sim::equipment_inventory::reconcile_named_divisions(&mut world);
    crate::sim::equipment_readiness::reconcile_equipment_deficits(&mut world);
    world.focus.manual.fill(true);
    world.research.tech_manual.fill(true);
    world.production.production_manual.fill(true);
    world.production.build_manual.fill(true);
    world.commerce.trade.trade_manual.fill(true);
    world.capital[0] = aoww_types::ProvinceId(61);
    world.pools.fuel.fill(10_000);
    world.pools.max_fuel.fill(100_000);
    world.equipment.train_stockpiles.fill(10_000);
    world.buildings.offsite_buildings[0][0] = 30;
    world.equipment.stockpiles[0][0] = 1_000;
    world.experience.navy_experience[0] = world.st.defines.branch_experience_caps[0];
    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "parallel_hull".into(),
        HullDef {
            name: "parallel_hull".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([
                ("build_cost_ic".into(), 20.0),
                ("max_strength".into(), 50.0),
                ("fuel_consumption".into(), 3.0),
                ("naval_speed".into(), 10.0),
            ]),
            ..Default::default()
        },
    );
    let mut intel = IntelData::default();
    intel.operations.push(OperationDef {
        id: "operation_infiltrate_civilian".into(),
        operatives: 1,
        days: 2,
        costs: OperationCosts {
            equipment: CostEquipment {
                equipment: BTreeMap::from([("infantry_equipment".into(), 40)]),
                factories: vec![FactoryCost { amount: 2, days: 2 }],
                ..Default::default()
            },
            ..Default::default()
        },
        ..Default::default()
    });
    {
        let st = Arc::make_mut(&mut world.st);
        st.naval_catalog = Arc::new(catalog);
        st.intel_data = Arc::new(intel);
        st.naval_bases.fill(0);
        st.naval_base_provinces.clear();
        st.hub.fill(false);
        let tech = Arc::make_mut(&mut st.tech);
        let index = tech.techs.len() as u16;
        tech.id_to_index.insert("parallel_naval_tech".into(), index);
        tech.techs.push(crate::tech::Technology {
            id: "parallel_naval_tech".into(),
            enables: vec!["parallel_hull".into()],
            ..Default::default()
        });
    }
    for (owner, researched) in world.research.researched.iter_mut().enumerate() {
        researched.push(owner == 0);
    }
    for (province, kind) in [(61, BuildingKind::NavalBase), (49, BuildingKind::SupplyHub)] {
        let state = world.st.state_for_province[province].raw();
        assert!(complete_project(&mut world, 0, Project { state, province: province as u32, kind, ..Default::default() }));
    }
    assert!(crate::sim::supply::railway::raise_railway_path(&mut world, &[49, 61], 1));
    let mut division = aoww_core::testkit::equipment::new_division(&mut world, CountryId(0), 61, DivisionKind::Armor, 2);
    division.manual = true;
    division.order = 49;
    division.next = 49;
    world.divisions.push(division);
    let fleet = world.naval.fleet_registry.next_fleet_id;
    world.naval.fleet_registry.next_fleet_id += 1;
    world.pools.ships[0] = 4;
    world.naval.fleet_registry.fleets.push(Fleet {
        id: fleet,
        owner: 0,
        base_prov: 61,
        screens: 4,
        target_zone: Some(0),
        mission: NavalMission::Patrol,
        ..Default::default()
    });
    world.people.agency[0] = Some(Agency {
        created: true,
        operatives: (0..2).map(|slot| Operative { slot, ready: true, ..Default::default() }).collect(),
        ..Default::default()
    });
    let _ = crate::sim::world_commands::apply_commands(
        &mut world,
        &[
            Command::AirNavy(crate::sim::AirNavyCommand::CreateNavalDesign {
                owner: CountryId(0),
                hull: "parallel_hull".into(),
                name: "Parallel ship".into(),
                source: None,
                modules: BTreeMap::new(),
                upgrades: BTreeMap::new(),
                mio: None,
            }),
            Command::Intelligence(crate::sim::IntelligenceCommand::PrepareOperation {
                owner: CountryId(0),
                operation: 0,
                target: 1,
                operatives: vec![0],
            }),
            Command::OperativeMission(crate::sim::OperativeMissionCommand::AssignOperativeMission {
                owner: CountryId(0),
                slot: 1,
                mission: 0,
                target: 0,
                state: None,
            }),
        ],
    );
    assert_eq!(world.naval.designs[0].len(), 1);
    assert_eq!(world.intel.preparation.bills.len(), 1);
    assert_eq!(world.intel.operative_mission_state.missions.len(), 1);
    aoww_core::testkit::scenarios::supply(&mut world);
    aoww_core::testkit::scenarios::prepare_unit_fuel_hour(&mut world, 0);
    assert_eq!(world.logistics.unit_fuel_buffers.len(), 2);
    let dir = std::path::Path::new("target/validation/parallel-projects/tmp");
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(format!("merged-replay-{}.aoww", std::process::id()));
    crate::sim::save_state::save_to(&world, &path).unwrap();
    let mut restored = world.clone();
    crate::sim::save_state::load_from(&mut restored, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(crate::sim::world_day::checksum(&world), crate::sim::world_day::checksum(&restored));
    let run = |mut w: World, threads| {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            for _ in 0..6 {
                crate::sim::world_day::step_day(&mut w);
            }
            assert!(w.intel.preparation.bills.is_empty());
            assert_eq!(w.intel.preparation.completions[0].count, 1);
            assert_eq!(crate::sim::logistics_runtime::built_naval_base_level(&w, 61), 1);
            assert!(w.logistics.unit_fuel_buffers.iter().any(|b| b.consumed_micro > 0));
            for b in &w.logistics.unit_fuel_buffers {
                assert_eq!(
                    b.transferred_micro as u128 + b.transferred_in_micro as u128,
                    b.stored_micro as u128
                        + b.consumed_micro as u128
                        + b.lost_micro as u128
                        + b.transferred_out_micro as u128
                        + b.returned_micro as u128
                );
            }
            crate::testkit::world_bytes(&w)
        })
    };
    assert_eq!(run(world, 1), run(restored, 8));
}
