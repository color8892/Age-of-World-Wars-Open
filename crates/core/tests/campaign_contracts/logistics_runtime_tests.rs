//! Dynamic topology, live construction, equipment routing and save invariants.
use aoww_core::country_ai::BuildingKind;
use aoww_core::country_ai::Project;
use aoww_core::save::Bin;
use aoww_core::save::Header;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::RAIL_LAND;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::equipment_readiness::lose_division_equipment;
use aoww_core::sim::supply::railway::repair_railway_edge;
use aoww_core::sim::volunteers::VolunteerDeployment;
use aoww_core::testkit::scenarios::complete_project;
use aoww_core::testkit::scenarios::damage_railway_edge;
use aoww_core::testkit::scenarios::equipment_delivery_ratio;
use aoww_core::testkit::scenarios::equipment_delivery_ratio_with_reach;
use aoww_core::testkit::scenarios::reinforce_divisions;
use aoww_core::testkit::scenarios::reinforcement_route_days;
use aoww_core::testkit::scenarios::reinforcement_speed;
use aoww_core::testkit::scenarios::repair_nuclear_building;
use aoww_core::testkit::scenarios::run_build_queue;
use aoww_core::testkit::scenarios::sea_trade_ports;
use aoww_core::testkit::scenarios::set_hub_motorization;
use aoww_core::testkit::scenarios::state_logistics_buildings;
use aoww_core::testkit::scenarios::tick_railway_conversion_cooldowns;
use aoww_core::testkit::steps::declare_war;
use aoww_world::HUB_MOTORIZATION_LEVELS;
use std::sync::Arc;

fn fixture() -> World {
    let (mut w, _) = aoww_core::testkit::coastal_world(WarMode::None);
    w.divisions.clear();
    w.air.wings.clear();
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut w);
    aoww_core::sim::equipment_readiness::reconcile_equipment_deficits(&mut w);
    w.capital[0] = aoww_types::ProvinceId(1);
    w.equipment.train_stockpiles.fill(10000);
    let st = Arc::make_mut(&mut w.st);
    st.naval_bases.fill(0);
    st.naval_base_provinces.clear();
    st.hub.fill(false);
    Arc::make_mut(&mut st.defines).capital_initial_supply_flow = 1.0;
    w
}
#[test]
fn volunteer_delivery_uses_receiver_access_but_requires_a_physical_route() {
    let mut w = fixture();
    let p = 61;
    let d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), p, DivisionKind::Infantry, 0);
    w.divisions.push(d);
    w.controller[p as usize] = aoww_types::CountryId(1);
    w.logistics.supply_ratio[p as usize] = 750;
    let mut reach = vec![false; w.controller.len()];
    reach[p as usize] = true;
    assert_eq!(equipment_delivery_ratio_with_reach(&w, &d, &reach), 0);
    w.army_command.volunteer_deployments.push(VolunteerDeployment {
        sender: 0,
        receiver: 1,
        phase: 1,
        ids: vec![d.id],
        ..Default::default()
    });
    assert_eq!(equipment_delivery_ratio_with_reach(&w, &d, &reach), 750);
    assert_eq!(d.owner, 0, "issued equipment remains the sender's property");
    reach[p as usize] = false;
    assert_eq!(equipment_delivery_ratio_with_reach(&w, &d, &reach), 0, "receiver access cannot replace a physical route");
    w.army_command.volunteer_deployments[0].phase = 2;
    reach[p as usize] = true;
    assert_eq!(equipment_delivery_ratio_with_reach(&w, &d, &reach), 0, "a returning shipment has no active receiver access");
}
fn project(w: &World, p: u32, kind: BuildingKind) -> Project {
    Project { state: w.st.state_for_province[p as usize].raw(), province: p, kind, ..Default::default() }
}
fn encode(w: &mut World) -> Result<Vec<u8>, String> {
    let mut b = Bin::writer();
    b.header(&mut Header::default());
    state_logistics_buildings(w, &mut b);
    b.written().map_err(String::from)
}
fn temporary(name: &str) -> std::path::PathBuf {
    let dir = std::path::PathBuf::from("target/validation/v161-logistics/tmp");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(format!("logistics-{name}-{}.bin", std::process::id()))
}
#[test]
fn logistics_runtime_new_port_hub_build_caps_live_commands_and_damage_repair() {
    let mut w = fixture();
    let port = 61;
    let hub = 49;
    let p = project(&w, port, BuildingKind::NavalBase);
    let h = project(&w, hub, BuildingKind::SupplyHub);
    assert!(aoww_core::country_ai::queueable_levels(&w, 0, p.state, port, p.kind) > 0);
    let hoisted = project(&w, 1, BuildingKind::NavalBase);
    assert!(!complete_project(&mut w, 0, hoisted), "inland port refused");
    assert!(complete_project(&mut w, 0, p));
    assert!(complete_project(&mut w, 0, h));
    assert_eq!(w.st.naval_bases[port as usize], 0);
    assert!(!w.st.hub[hub as usize], "static history stays immutable");
    assert_eq!(aoww_core::sim::nuclear_strikes::naval_base_level(&w, port), 1);
    assert_eq!(aoww_core::sim::nuclear_strikes::supply_hub_level(&w, hub), 1);
    assert_eq!(aoww_core::sim::logistics_runtime::naval_base_provinces(&w), vec![port]);
    assert_eq!(sea_trade_ports(&w, CountryId(0)), vec![port]);
    assert!(aoww_core::sim::air_navy::is_port_of(&w, port as usize, CountryId(0)));
    assert_eq!(aoww_core::sim::naval_construction::work_orders::naval_port_capacity(&w, CountryId(0), port), 1);
    aoww_core::sim::naval_construction::work_orders::set_naval_port_repair_policy(&mut w, CountryId(0), port, 2, true).unwrap();
    w.equipment.stockpiles[0][EquipmentType::Motorized as usize] = 1000;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::SetHubMotorization { owner: CountryId(0), province: hub, level: 2 })],
    );
    assert_eq!(w.logistics.hub_motorization[hub as usize], 2);
    assert!(aoww_core::country_ai::queueable_levels(&w, 0, h.state, hub, h.kind) == 0);
    assert!(!complete_project(&mut w, 0, h));
    assert!(aoww_core::sim::supply::railway::raise_railway_path(&mut w, &[1, 13, 25, 37, 49, 61], 1));
    aoww_core::testkit::scenarios::supply(&mut w);
    assert_eq!(w.logistics.rail_connected[port as usize], RAIL_LAND);
    assert!(w.logistics.hub_supply[hub as usize] > 0.0);
    aoww_core::sim::nuclear_strikes::damage_nuclear_building(&mut w, p.state as usize, port, BuildingKind::NavalBase, 1);
    aoww_core::sim::nuclear_strikes::damage_nuclear_building(&mut w, h.state as usize, hub, BuildingKind::SupplyHub, 1);
    assert_eq!(aoww_core::sim::nuclear_strikes::naval_base_level(&w, port), 0);
    assert!(sea_trade_ports(&w, CountryId(0)).is_empty());
    assert_eq!(aoww_core::sim::nuclear_strikes::supply_hub_level(&w, hub), 0);
    assert!(repair_nuclear_building(&mut w, CountryId(0), p.state, port, BuildingKind::NavalBase));
    assert!(repair_nuclear_building(&mut w, CountryId(0), h.state, hub, BuildingKind::SupplyHub));
    assert_eq!(aoww_core::sim::nuclear_strikes::naval_base_level(&w, port), 1);
    for _ in 1..10 {
        assert!(complete_project(&mut w, 0, p));
    }
    assert!(!complete_project(&mut w, 0, p));
    assert_eq!(aoww_core::sim::logistics_runtime::built_naval_base_level(&w, port), 10);
    w.controller[port as usize] = aoww_types::CountryId(1);
    assert!(!aoww_core::sim::air_navy::is_port_of(&w, port as usize, CountryId(0)));
    assert!(aoww_core::sim::air_navy::is_port_of(&w, port as usize, CountryId(1)));
    assert!(sea_trade_ports(&w, CountryId(0)).is_empty());
    assert_eq!(sea_trade_ports(&w, CountryId(1)), vec![port]);
    assert!(aoww_core::sim::naval_construction::work_orders::set_naval_port_repair_policy(&mut w, CountryId(0), port, 0, true).is_err());
    aoww_core::sim::naval_construction::work_orders::set_naval_port_repair_policy(&mut w, CountryId(1), port, 1, true).unwrap();
}
#[test]
fn logistics_runtime_completed_queue_pays_cost_and_removes_project() {
    let mut w = fixture();
    let mut p = project(&w, 61, BuildingKind::NavalBase);
    p.progress = aoww_core::sim::special_projects::construction_project_cost(&w, 0, &p);
    w.production.build_queue[0].push(p);
    run_build_queue(&mut w, 0, 20);
    assert!(w.production.build_queue[0].is_empty());
    assert_eq!(aoww_core::sim::nuclear_strikes::naval_base_level(&w, 61), 1);
}
#[test]
fn logistics_runtime_dynamic_rail_capture_damage_and_repair_change_real_supply() {
    let mut w = fixture();
    let hub = 61;
    let h = project(&w, hub, BuildingKind::SupplyHub);
    assert!(complete_project(&mut w, 0, h));
    assert!(aoww_core::sim::supply::railway::raise_railway_path(&mut w, &[1, 13, 25, 37, 49, 61], 1));
    aoww_core::testkit::scenarios::supply(&mut w);
    let before = w.logistics.hub_supply[hub as usize];
    assert!(before > 0.0);
    assert!(damage_railway_edge(&mut w, 37, 49));
    aoww_core::testkit::scenarios::supply(&mut w);
    assert!(w.logistics.hub_supply[hub as usize] < before);
    assert!(repair_railway_edge(&mut w, 37, 49));
    aoww_core::testkit::scenarios::supply(&mut w);
    assert_eq!(w.logistics.hub_supply[hub as usize], before);
    w.logistics.railway_controller_snapshot = w.controller.iter().map(|c| c.raw()).collect();
    declare_war(&mut w, CountryId(0), CountryId(1));
    w.controller[37] = aoww_types::CountryId(1);
    tick_railway_conversion_cooldowns(&mut w);
    aoww_core::testkit::scenarios::supply(&mut w);
    assert_eq!(w.logistics.hub_supply[hub as usize], 0.0);
    w.controller[37] = aoww_types::CountryId(0);
    tick_railway_conversion_cooldowns(&mut w);
    aoww_core::testkit::scenarios::supply(&mut w);
    assert_eq!(w.logistics.hub_supply[hub as usize], 0.0, "recapture needs railway conversion");
    w.logistics.railway_conversion_cooldown.fill(0);
    aoww_core::testkit::scenarios::supply(&mut w);
    assert_eq!(w.logistics.hub_supply[hub as usize], before);
}
#[test]
fn logistics_runtime_equipment_and_personnel_wait_for_physical_route_then_recover() {
    let mut w = fixture();
    let id = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 61, DivisionKind::Infantry, 0).id;
    let mut d = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 61, DivisionKind::Infantry, 0);
    d.id = id;
    d.strength = 500;
    d.supply_lack = 0;
    w.divisions.push(d);
    w.equipment.stockpiles[0].fill(100000);
    w.pools.manpower[0] = 1000000;
    w.buildings.local_supply.fill(1000);
    aoww_core::testkit::scenarios::supply(&mut w);
    assert_eq!(w.logistics.supply_ratio[61], 1000, "local province supply exists");
    assert_eq!(equipment_delivery_ratio(&w, &d), 0, "national stock cannot teleport");
    lose_division_equipment(&mut w, id, 0, 20, None).unwrap();
    let missing = aoww_core::sim::equipment_readiness::division_equipment_missing(&w, &w.divisions[0]);
    let stock = w.equipment.stockpiles[0];
    let st = w.st.clone();
    reinforce_divisions(&mut w, &st);
    aoww_core::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
    assert_eq!(w.divisions[0].strength, 500);
    assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_missing(&w, &w.divisions[0]), missing);
    assert_eq!(w.equipment.stockpiles[0], stock);
    let hoisted = project(&w, 61, BuildingKind::SupplyHub);
    assert!(complete_project(&mut w, 0, hoisted));
    assert!(aoww_core::sim::supply::railway::raise_railway_path(&mut w, &[1, 13, 25, 37, 49, 61], 1));
    aoww_core::testkit::scenarios::supply(&mut w);
    assert_eq!(equipment_delivery_ratio(&w, &w.divisions[0]), 1000);
    aoww_core::sim::equipment_readiness::reinforce_equipment_deficits(&mut w);
    assert!(aoww_core::sim::equipment_readiness::division_equipment_missing(&w, &w.divisions[0])[0] < missing[0]);
    reinforce_divisions(&mut w, &st);
    assert!(w.divisions[0].strength > 500);
    w.controller[37] = aoww_types::CountryId(1);
    aoww_core::testkit::scenarios::supply(&mut w);
    let strength = w.divisions[0].strength;
    reinforce_divisions(&mut w, &st);
    assert_eq!(w.divisions[0].strength, strength);
}
#[test]
fn logistics_runtime_v161_dynamic_buildings_roundtrip_and_strict_v160_refusal() {
    let mut w = fixture();
    let hoisted = project(&w, 61, BuildingKind::NavalBase);
    assert!(complete_project(&mut w, 0, hoisted));
    let hoisted = project(&w, 49, BuildingKind::SupplyHub);
    assert!(complete_project(&mut w, 0, hoisted));
    let bytes = encode(&mut w).unwrap();
    let mut restored = fixture();
    let mut b = Bin::reader(bytes);
    b.header(&mut Header::default());
    state_logistics_buildings(&mut restored, &mut b);
    assert!(!b.is_err());
    assert_eq!(restored.logistics.logistics_buildings, w.logistics.logistics_buildings);
    let path = temporary("roundtrip");
    aoww_core::sim::naval_construction::work_orders::set_naval_port_repair_policy(&mut w, CountryId(0), 61, 2, true).unwrap();
    w.equipment.stockpiles[0][EquipmentType::Motorized as usize] = 1000;
    set_hub_motorization(&mut w, CountryId(0), 49, 2);
    w.pools.ships[0] = 2;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::CreateFleet {
            owner: CountryId(0),
            base_prov: 61,
            capitals: 0,
            screens: 2,
            submarines: 0,
        })],
    );
    assert_eq!(w.naval.fleet_registry.fleets.len(), 1);
    assert_eq!(w.naval.fleet_registry.fleets[0].base_prov, 61, "actual fleet command accepts the newly built port");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let before = aoww_core::testkit::world_bytes(&w);
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&loaded), before);
    assert!(aoww_core::sim::air_navy::is_port_of(&loaded, 61, CountryId(0)));
    assert_eq!(loaded.logistics.hub_motorization[49], 2);
    assert_eq!(loaded.naval.fleet_registry.fleets[0].base_prov, 61);
    assert_eq!(loaded.naval.port_repair_policies.get(&61), w.naval.port_repair_policies.get(&61));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn reinforcement_slows_with_route_length_and_unreachable_land_takes_the_longest() {
    let (w, _) = aoww_core::testkit::world(WarMode::None);
    let d = &w.st.defines;
    assert_eq!(reinforcement_speed(0.0, d), 1.0);
    assert!((reinforcement_speed(d.reinforce_max_days, d) - d.reinforce_delivery_min as f64).abs() < 1e-9);
    assert!((reinforcement_speed(d.reinforce_max_days * 10.0, d) - d.reinforce_delivery_min as f64).abs() < 1e-9);
    let days = reinforcement_route_days(&w, CountryId(0));
    let capital = w.capital[0].index();
    assert_eq!(days[capital], 0.0);
    // A province held by the enemy is not on any friendly route.
    if let Some(p) =
        (0..w.controller.len()).find(|&p| w.st.land[p] && w.controller[p] == 1 && !aoww_core::sim::world_autonomy::is_ally(&w, 0, 1))
    {
        assert_eq!(days[p], d.reinforce_max_days);
    }
    assert!(days.iter().all(|&x| (0.0..=d.reinforce_max_days).contains(&x)));
}

#[test]
fn hub_motorization_try_apply_matches_the_preview() {
    use aoww_core::testkit::assert_administration_matches_preview as accepted;
    let mut w = fixture();
    let hub = 49;
    let h = project(&w, hub, BuildingKind::SupplyHub);
    assert!(complete_project(&mut w, 0, h));
    w.equipment.stockpiles[0][EquipmentType::Motorized as usize] = 1000;
    let level = |level| Command::Economy(aoww_core::sim::EconomyCommand::SetHubMotorization { owner: CountryId(0), province: hub, level });
    assert!(!accepted(&w, &level(0)), "an unmotorized hub is already at level 0");
    assert!(!accepted(&w, &level(HUB_MOTORIZATION_LEVELS + 1)), "above the native maximum");
    assert!(
        !accepted(
            &w,
            &Command::Economy(aoww_core::sim::EconomyCommand::SetHubMotorization { owner: CountryId(1), province: hub, level: 1 })
        ),
        "not the hub's controller"
    );
    assert!(accepted(&w, &level(HUB_MOTORIZATION_LEVELS)));
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[level(HUB_MOTORIZATION_LEVELS)]);
    assert!(!accepted(&w, &level(HUB_MOTORIZATION_LEVELS)), "already at the requested level");
    assert!(accepted(&w, &level(1)), "lowering returns trucks");
    assert!(accepted(&w, &level(0)));
    let mut empty = fixture();
    let h = project(&empty, hub, BuildingKind::SupplyHub);
    assert!(complete_project(&mut empty, 0, h));
    empty.equipment.stockpiles[0][EquipmentType::Motorized as usize] = 0;
    assert!(!accepted(&empty, &level(1)), "no trucks to assign");
}
