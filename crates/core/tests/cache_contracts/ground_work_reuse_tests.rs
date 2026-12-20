//! Independent pre-change ground refresh oracle and synthetic work-shape checks.
use aoww_core::sim::World;
use aoww_rules::supply as distribution;
use aoww_sim_economy::supply::merge_reserved_work;
use std::sync::Arc;

use aoww_core::sim::{Command, CountryId, DivisionTemplate, EquipmentType, NONE, hot_profile};
use aoww_core::sim::{DivisionKind, FULL, WarMode};
use aoww_core::testkit::scenarios::refresh_template_combat;
use aoww_sim_economy::supply::domestic_plan::domestic_supply_plan_for_demand_with_capacities;
use aoww_sim_economy::supply::ground_refresh::try_refresh_ground_supply_at;
use aoww_sim_economy::supply::network::network_nodes;
use aoww_sim_economy::supply::network::supply_network;
use aoww_sim_economy::supply::seeds::rail_capacity_land_with_capacities;
#[cfg(test)]
use aoww_sim_economy::truck_wear::hub_truck_wear_report;
use aoww_sim_economy::truck_wear::sample_truck_wear_work;
use aoww_sim_economy::truck_wear::settle_truck_natural_wear_at;

fn complete_bytes(w: &World) -> Vec<u8> {
    let path = aoww_core::testkit::TempSave::new("ground-work");
    aoww_core::sim::save_state::save_to(w, &path).expect("complete public save succeeds");
    aoww_core::save::read(&path).unwrap()
}

#[test]
fn ground_work_reuse_matches_old_refresh_with_nonempty_sea_projection() {
    // Existing multi-port supply fixture, independent of the production mapping.
    let (mut candidate, _) = aoww_core::testkit::coastal_world(WarMode::None);
    candidate.divisions.clear();
    aoww_core::sim::equipment_inventory::reconcile_named_divisions(&mut candidate);
    aoww_core::sim::equipment_readiness::reconcile_equipment_deficits(&mut candidate);
    candidate.naval.fleet_registry.fleets.clear();
    candidate.air.wings.clear();
    candidate.buildings.local_supply.fill(0);
    candidate.capital[0] = aoww_types::ProvinceId(1);
    candidate.pools.convoys[0] = 100;
    candidate.equipment.train_stockpiles.fill(10000);
    let st = Arc::make_mut(&mut candidate.st);
    st.naval_bases.fill(0);
    st.hub.fill(false);
    st.naval_base_provinces = vec![61, 62, 63, 64];
    for (p, level) in [(61, 1), (62, 1), (63, 5), (64, 5)] {
        st.naval_bases[p] = level;
    }
    let d = Arc::make_mut(&mut st.defines);
    d.supply_base_mult = 0.0;
    d.capital_supply_base = 20.0;
    d.capital_supply_civilian_factories = 0.0;
    d.capital_supply_military_factories = 0.0;
    d.capital_supply_dockyards = 0.0;
    d.railway_base_flow = 20.0;
    d.railway_flow_per_level = 0.0;
    d.supply_convoy_factor = 0.25;
    assert!(aoww_sim_economy::supply::railway::raise_railway_path(&mut candidate, &[1, 13, 25, 37, 49, 61, 62], 1));
    prepare_sea_supply(&mut candidate);
    assert!(!candidate.naval.sea_supply_shipments.is_empty());
    let mut reference = candidate.clone();
    for (round, hour) in [0, 0, 1, 2].into_iter().enumerate() {
        for world in [&mut reference, &mut candidate] {
            world.logistics.supply_demand[61] = 100 + round as i32;
            world.logistics.supply_demand[63] = 500;
            world.logistics.supply_demand[64] = 600;
        }
        let snapshot = candidate.logistics.supply_demand.clone();
        legacy_refresh(&mut reference, hour).unwrap();
        try_refresh_ground_supply_at::<aoww_rules::supply::NoopProfiler>(&mut candidate, aoww_core::sim::economy_rules(), hour).unwrap();
        assert!(!candidate.naval.sea_supply_funded.is_empty(), "exercise actual imported nodes");
        assert_eq!(candidate.logistics.supply_demand, snapshot, "sea projection preserves demand input");
        assert_eq!(candidate.naval.sea_supply_funded, reference.naval.sea_supply_funded);
        assert_eq!(candidate.supply, reference.supply);
        assert_eq!(candidate.logistics.truck_wear, reference.logistics.truck_wear);
        assert_eq!(complete_bytes(&candidate), complete_bytes(&reference), "complete sea save round {round}");
    }
}

fn node(owner: u16, province: u32, reach: &[u32]) -> distribution::Node {
    distribution::Node { owner, province, capacity: 1, reach: reach.iter().map(|&p| (p, 1)).collect(), truck_paths: None }
}

// Independent copy of the old second mapping and full-work formula. In
// particular, BTreeMap collection retains the last duplicate identity/reach.
fn old_full_work(
    domestic: &[distribution::Node],
    combined: &[distribution::Node],
    used: &distribution::Allocation,
    extra: &distribution::Allocation,
) -> (Vec<u32>, Vec<Vec<u32>>) {
    let old_nodes: std::collections::BTreeMap<_, _> = domestic.iter().enumerate().map(|(i, n)| ((n.owner, n.province), i)).collect();
    let mut full_nodes = vec![0; combined.len()];
    let mut full_links = combined.iter().map(|n| vec![0; n.reach.len()]).collect::<Vec<_>>();
    for (i, node) in combined.iter().enumerate() {
        full_nodes[i] = extra.node_used[i];
        full_links[i].clone_from(&extra.link_used[i]);
        if let Some(&old) = old_nodes.get(&(node.owner, node.province)) {
            full_nodes[i] = full_nodes[i].saturating_add(used.node_used[old]);
            let old_links = domestic[old]
                .reach
                .iter()
                .enumerate()
                .map(|(j, r)| (r.0, used.link_used[old][j]))
                .collect::<std::collections::BTreeMap<_, _>>();
            for (j, r) in node.reach.iter().enumerate() {
                full_links[i][j] = full_links[i][j].saturating_add(old_links.get(&r.0).copied().unwrap_or(0));
            }
        }
    }
    (full_nodes, full_links)
}

#[test]
fn reserved_work_reuse_matches_old_mapping_for_reordered_missing_duplicate_and_saturated_work() {
    let domestic = vec![node(0, 7, &[9, 8, 9]), node(1, 7, &[8]), node(0, 7, &[8, 9, 9]), node(0, 3, &[])];
    let used = distribution::Allocation {
        node_used: vec![5, 11, u32::MAX, 0],
        link_used: vec![vec![2, 3, 5], vec![13], vec![17, 19, u32::MAX], vec![]],
        ..Default::default()
    };
    // Include reordered nodes/reaches, a new node, missing reach, repeated
    // combined identity, owner distinction and a valid empty reach list.
    let combined = vec![node(0, 3, &[]), node(1, 7, &[8, 99]), node(0, 7, &[9, 8, 99, 9]), node(0, 99, &[8]), node(0, 7, &[8])];
    for value in [0, 1, u32::MAX] {
        let extra = distribution::Allocation {
            node_used: vec![value; combined.len()],
            link_used: combined.iter().map(|n| vec![value; n.reach.len()]).collect(),
            ..Default::default()
        };
        // Build reservations by independent last-match scans rather than the
        // production BTreeMap formula, then exercise the in-place merge.
        let mut nodes = Vec::new();
        let mut links = Vec::new();
        for n in &combined {
            let old = domestic.iter().rposition(|d| (d.owner, d.province) == (n.owner, n.province));
            nodes.push(old.map_or(0, |i| used.node_used[i]));
            links.push(
                n.reach
                    .iter()
                    .map(|r| {
                        old.and_then(|i| domestic[i].reach.iter().rposition(|p| p.0 == r.0).map(|j| used.link_used[i][j])).unwrap_or(0)
                    })
                    .collect::<Vec<_>>(),
            );
        }
        let node_storage = nodes.as_ptr();
        let link_storage: Vec<_> = links.iter().map(|v| v.as_ptr()).collect();
        merge_reserved_work(&mut nodes, &mut links, &extra);
        assert_eq!((nodes.clone(), links.clone()), old_full_work(&domestic, &combined, &used, &extra));
        assert_eq!(nodes.as_ptr(), node_storage);
        assert_eq!(links.iter().map(|v| v.as_ptr()).collect::<Vec<_>>(), link_storage);
    }
    let mut nodes = vec![];
    let mut links = vec![];
    merge_reserved_work(&mut nodes, &mut links, &Default::default());
    assert_eq!((nodes, links), (vec![], Vec::<Vec<u32>>::new()));
}

#[test]
fn ground_work_reuse_matches_old_refresh_saved_fairness_and_nonzero_truck_work() {
    // Reuse the existing truck-wear fixture's exact native-consumer setup,
    // with wholly synthetic model data and no proprietary-data requirement.
    let (mut candidate, hub, target, _) = truck_fixture(None, 0.75);
    assert!(!candidate.logistics.truck_wear.work.is_empty(), "exercise funded physical last-mile work");
    let mut reference = candidate.clone();
    for (round, hour) in [0, 0, 1, 2, 3].into_iter().enumerate() {
        for world in [&mut reference, &mut candidate] {
            // Include negative, zero and saturated demand slots while retaining
            // a positive actual truck consumer at the target.
            for (p, n) in world.logistics.supply_demand.iter_mut().enumerate() {
                *n = match (p + round) % 4 {
                    0 => -1,
                    1 => 0,
                    2 => 100,
                    _ => i32::MAX,
                };
            }
            world.logistics.supply_demand[target as usize] = 100_000;
            if round == 2 {
                state_effect(world, 0, "supply_consumption_factor=0.25");
            }
        }
        legacy_refresh(&mut reference, hour).unwrap();
        try_refresh_ground_supply_at::<aoww_rules::supply::NoopProfiler>(&mut candidate, aoww_core::sim::economy_rules(), hour).unwrap();
        assert_eq!(candidate.supply, reference.supply, "round {round}");
        assert_eq!(candidate.logistics.truck_wear, reference.logistics.truck_wear, "sample_work round {round}");
        let report = |world: &World| {
            hub_truck_wear_report(world, 0, hub)
                .map(|r| (r.held, r.expected_loss_per_hour.to_bits(), r.fractional_loss.to_bits(), r.settled_hour))
        };
        assert_eq!(report(&candidate), report(&reference));
        assert_eq!(
            candidate.logistics.supply_fairness_runtime.needs_hourly_settlement(),
            reference.logistics.supply_fairness_runtime.needs_hourly_settlement()
        );
        // Full bytes include fairness hour/baseline/carry, physical equipment,
        // supply projection and wear state, not merely a visible summary.
        assert_eq!(complete_bytes(&candidate), complete_bytes(&reference), "full saved state round {round}");
    }
}

fn legacy_refresh(w: &mut World, hour: u64) -> Result<(), String> {
    settle_truck_natural_wear_at(w, hour);
    let _hot = hot_profile::timed(hot_profile::Hot::GroundSupply);
    w.logistics.fuel_reach_epoch = w.logistics.fuel_reach_epoch.wrapping_add(1);
    // Only this refresh owns the snapshot. Rail, fairness and sea projection
    // below do not change capitals, controllers, factories or native defines.
    let capital_capacity = aoww_sim_economy::supply::domestic_plan::capital_supply_capacities100(w);
    {
        let _hot = hot_profile::timed(hot_profile::Hot::RailCapacity);
        rail_capacity_land_with_capacities(w, aoww_core::sim::economy_rules(), &capital_capacity);
    }
    let mut domestic = domestic_supply_plan_for_demand_with_capacities::<aoww_rules::supply::NoopProfiler>(
        w,
        aoww_core::sim::economy_rules(),
        &w.logistics.supply_demand,
        false,
        &capital_capacity,
    );
    let local_supply = aoww_core::sim::economy_rules().effective_local_supply(w).into_owned();
    let domestic_demand: Vec<_> =
        w.logistics.supply_demand.iter().enumerate().map(|(p, &n)| n.max(0).saturating_sub(local_supply[p].max(0)).max(0) as u32).collect();
    domestic.allocation = w
        .logistics
        .supply_fairness_runtime
        .allocate::<aoww_rules::supply::NoopProfiler>(
            hour,
            0,
            &domestic.graph,
            &domestic.roots,
            &domestic.nodes,
            &domestic_demand,
            &[],
            &[],
            &[],
        )
        .into();
    let sea = funded_sea_supply(w, &domestic);
    deliver_sea_supply_projection(w, aoww_core::sim::naval_air_rules(), &sea.deliveries);
    w.naval.sea_supply_funded.clone_from(&sea.deliveries);
    let mut imported = std::collections::BTreeMap::<(u16, u32), u32>::new();
    for &(owner, port, amount) in &sea.deliveries {
        let n = imported.entry((owner, port)).or_default();
        *n = n.saturating_add(amount);
    }
    let roots: Vec<_> =
        imported.into_iter().map(|((owner, province), capacity)| distribution::Root { owner, province, capacity }).collect();
    let mut all_roots = domestic.roots.clone();
    all_roots.extend(roots.iter().cloned());
    let nodes = network_nodes::<aoww_rules::supply::NoopProfiler>(
        w,
        aoww_core::sim::economy_rules(),
        &supply_network(w, aoww_core::sim::economy_rules(), &capital_capacity),
        &all_roots,
        &capital_capacity,
    );
    let demand: Vec<_> = w
        .logistics
        .supply_demand
        .iter()
        .enumerate()
        .map(|(p, &n)| (n.max(0).saturating_sub(local_supply[p].max(0)).max(0) as u32).saturating_sub(domestic.allocation.delivered[p]))
        .collect();
    let rails: Vec<_> = domestic.allocation.edge_used.iter().zip(&sea.edge_used).map(|(&a, &b)| a.saturating_add(b)).collect();
    let old_nodes: std::collections::BTreeMap<_, _> = domestic.nodes.iter().enumerate().map(|(i, n)| ((n.owner, n.province), i)).collect();
    let node_reserved: Vec<_> =
        nodes.iter().map(|n| old_nodes.get(&(n.owner, n.province)).map_or(0, |&i| domestic.allocation.node_used[i])).collect();
    let link_reserved: Vec<Vec<u32>> = nodes
        .iter()
        .map(|n| {
            let Some(&old) = old_nodes.get(&(n.owner, n.province)) else {
                return vec![0; n.reach.len()];
            };
            let used: std::collections::BTreeMap<_, _> =
                domestic.nodes[old].reach.iter().enumerate().map(|(j, r)| (r.0, domestic.allocation.link_used[old][j])).collect();
            n.reach.iter().map(|r| used.get(&r.0).copied().unwrap_or(0)).collect()
        })
        .collect();
    let extra = w.logistics.supply_fairness_runtime.allocate::<aoww_rules::supply::NoopProfiler>(
        hour,
        1,
        &domestic.graph,
        &roots,
        &nodes,
        &demand,
        &rails,
        &node_reserved,
        &link_reserved,
    );
    // With no consuming unit, retain the existing map/arrival projection.
    // These advertised capacities reserve nothing; positive-demand slots
    // use only the actual shared-budget allocation above.
    let mut potential = vec![0i32; w.supply.len()];
    for node in nodes.iter() {
        for &(p, flow) in &node.reach {
            potential[p as usize] = potential[p as usize].max(flow.min(i32::MAX as u32) as i32);
        }
    }
    for p in 0..w.supply.len() {
        w.supply[p] = if w.st.land[p] && w.controller[p] != NONE {
            let delivered = if w.logistics.supply_demand[p] <= 0 {
                potential[p]
            } else {
                domestic.allocation.delivered[p].saturating_add(extra.delivered[p]).min(i32::MAX as u32) as i32
            };
            local_supply[p].max(0).saturating_add(delivered)
        } else {
            0
        };
    }
    // Last-mile deliveries of both stages share one actual working fleet.
    let worked_nodes = &domestic.allocation.node_used;
    let worked_links = &domestic.allocation.link_used;
    let extra_nodes = nodes.iter().enumerate().collect::<Vec<_>>();
    // Domestic nodes are contained in the combined nodes by stable owner/province identity.
    let mut full_nodes = vec![0; nodes.len()];
    let mut full_links = nodes.iter().map(|n| vec![0; n.reach.len()]).collect::<Vec<_>>();
    for (i, node) in extra_nodes {
        full_nodes[i] = extra.node_used[i];
        full_links[i].clone_from(&extra.link_used[i]);
        if let Some(&old) = old_nodes.get(&(node.owner, node.province)) {
            full_nodes[i] = full_nodes[i].saturating_add(worked_nodes[old]);
            let old_links = domestic.nodes[old]
                .reach
                .iter()
                .enumerate()
                .map(|(j, r)| (r.0, worked_links[old][j]))
                .collect::<std::collections::BTreeMap<_, _>>();
            for (j, r) in node.reach.iter().enumerate() {
                full_links[i][j] = full_links[i][j].saturating_add(old_links.get(&r.0).copied().unwrap_or(0));
            }
        }
    }
    sample_truck_wear_work(w, aoww_core::sim::economy_rules(), hour, &nodes, &full_nodes, &full_links)?;
    Ok(())
}

use aoww_core::testkit::scenarios::funded_sea_supply;
use aoww_core::testkit::scenarios::prepare_sea_supply;
use aoww_core::testkit::script;
use aoww_sim_naval_air::sea_supply::deliver_sea_supply_projection;
fn state_effect(w: &mut World, state: usize, text: &str) {
    let id = w.st.states[state].id;
    aoww_core::script::effect_dispatch::run_effects(
        w,
        &script(&format!("{id} = {{ add_state_modifier = {{ modifier = {{ {text} }} }} }}")),
        0,
    );
}
fn truck_fixture(native: Option<aoww_core::equipment::EquipmentData>, reliability: f64) -> (World, u32, u32, u32) {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let mut data = aoww_core::testkit::grid_data(24, 6, &["GER", "POL"], 2, 2);
    data.equipment = if let Some(native) = native {
        native
    } else {
        let dir = std::env::temp_dir().join(format!(
            "aoww-truck-wear-model-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("trucks.txt"),format!("equipments={{motorized_equipment={{is_archetype=yes type=motorized build_cost_ic=2.5 reliability={reliability} supply_truck=yes}} motorized_equipment_1={{archetype=motorized_equipment year=1936}}}}")).unwrap();
        let loaded = aoww_core::equipment::load(&dir).unwrap();
        std::fs::remove_file(dir.join("trucks.txt")).unwrap();
        std::fs::remove_dir(dir).unwrap();
        loaded
    };
    data.tech.techs.push(aoww_core::tech::Technology {
        id: "fixture_truck_model".into(),
        enables: vec!["motorized_equipment_1".into()],
        ..Default::default()
    });
    data.tech.id_to_index.insert("fixture_truck_model".into(), 0);
    for h in &mut data.history {
        h.technologies = vec!["fixture_truck_model".into()];
    }
    data.unit_data.sub_units.insert(
        "infantry".into(),
        aoww_core::units_data::SubUnit {
            name: "infantry".into(),
            max_strength: 25.0,
            max_organisation: 60.0,
            combat_width: 2.0,
            supply_consumption: 100.0,
            ..Default::default()
        },
    );
    // Isolate actual last-mile truck capacity from local provisions and the
    // capital's much shorter walking reach, without modifying wear arithmetic.
    data.defines.infra_to_supply = 0.0;
    data.defines.vp_to_supply_base = 0.0;
    data.defines.vp_to_supply_bonus_conversion = 0.0;
    data.defines.capital_initial_supply_flow = 1.0;
    data.defines.capital_starting_penalty_per_province = 1.0;
    data.defines.capital_added_penalty_per_province = 0.0;
    data.defines.node_initial_supply_flow = 3.0;
    data.defines.node_starting_penalty_per_province = 0.5;
    data.defines.node_added_penalty_per_province = 0.0;
    data.defines.supply_hub_full_motorization_bonus = 10.0;
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    w.divisions.clear();
    w.equipment.named_inventory.divisions.clear();
    w.equipment.equipment_deficits.clear();
    w.training_state.recruit_manual.fill(true);
    w.research.tech_manual.fill(true);
    w.training_state.training.iter_mut().for_each(Vec::clear);
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    let hub = 33;
    let target = 108;
    assert_eq!(w.controller[hub as usize], 0);
    assert_eq!(w.controller[target as usize], 0);
    Arc::make_mut(&mut w.st).hub[hub as usize] = true;
    let mut rail = (1..=9).collect::<Vec<u32>>();
    rail.push(hub);
    assert_eq!(w.capital[0], 1);
    assert!(aoww_sim_economy::supply::railway::raise_railway_path(&mut w, &rail, 5));
    w.equipment.train_stockpiles[0] = 10_000;
    w.training_state.templates = vec![vec![DivisionTemplate { infantry_battalions: 1, ..Default::default() }]; w.st.n_countries];
    refresh_template_combat(&mut w);
    let mut consumer = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), target, DivisionKind::Infantry, 0);
    consumer.manual = true;
    consumer.org = FULL;
    w.divisions.push(consumer);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_equipment_variant={name=WearTruck type=motorized_equipment_1}"),
        1,
    );
    let model = w.equipment.equipment_designs[1]
        .iter()
        .find(|d| d.name == "WearTruck")
        .expect("loaded fixed truck model created through the actual effect")
        .id;
    let design = aoww_core::sim::equipment_inventory::equipment_design_any(&w, model).unwrap();
    assert_eq!(design.kind, Some(EquipmentType::Motorized));
    assert!((design.plan.stats["reliability"] - reliability).abs() < 1e-6);
    let kind = EquipmentType::Motorized as usize;
    w.equipment.stockpiles[0][kind] = 0;
    w.equipment.named_inventory.stock[0] = Default::default();
    aoww_core::sim::equipment_inventory::change_named_stock(&mut w, CountryId(0), CountryId(1), "motorized_equipment_1", "WearTruck", 200)
        .unwrap();
    // Explicit fixture delivery from country 1: the physical receipt has an
    // original donor, which dispatch/loss/return must retain rather than invent.
    w.equipment.named_inventory.stock[0].set_first_origin(1);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::SetHubMotorization { owner: CountryId(0), province: hub, level: 2 })],
    );
    aoww_core::testkit::scenarios::supply(&mut w);
    assert!(aoww_sim_economy::hub_trucks::live_hub_trucks_at(&w, hub) > 0);
    let report = hub_truck_wear_report(&w, 0, hub).unwrap();
    assert!(report.expected_loss_per_hour > 0.0 || reliability >= 1.0, "actual positive funded last-mile work must be observed");
    assert!(w.logistics.supply_demand[target as usize] > w.supply[target as usize]);
    (w, hub, target, model)
}
