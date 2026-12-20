//! SOURCE_ONLY witnesses; the parent owns all compilation and execution.
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::DivisionTemplate;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::FULL;
use aoww_core::sim::NONE;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::sim::equipment_inventory::full_world_batch_properties_valid;
use aoww_core::sim::hub_trucks::hub_trucks_valid;
use aoww_core::testkit::scenarios::country_intel_modifier;
use aoww_core::testkit::scenarios::current_domestic_supply_plan;
use aoww_core::testkit::scenarios::loss_hub_trucks;
use aoww_core::testkit::scenarios::refresh_nuclear_supply;
use aoww_core::testkit::scenarios::refresh_nuclear_supply_at;
use aoww_core::testkit::scenarios::refresh_template_combat;
use aoww_core::testkit::scenarios::refresh_truck_wear_rate_snapshot_at;
use aoww_core::testkit::scenarios::truck_batch_reliability;
use aoww_core::testkit::scenarios::truck_geographic_rate;
use aoww_core::testkit::scenarios::truck_wear_live_inputs_checked;
use aoww_core::testkit::script;
use aoww_core::testkit::steps::declare_war;
use aoww_logistics::lots::BatchModel;
use aoww_logistics::trucks::TruckWearState;
#[cfg(test)]
use aoww_sim_economy::truck_wear::hub_truck_wear_report;
use aoww_sim_economy::truck_wear::settle_truck_natural_wear_at;
use std::collections::BTreeSet;
use std::sync::Arc;
fn state_effect(w: &mut World, state: usize, text: &str) {
    let id = w.st.states[state].id;
    aoww_core::script::effect_dispatch::run_effects(
        w,
        &script(&format!("{id} = {{ add_state_modifier = {{ modifier = {{ {text} }} }} }}")),
        0,
    );
}
fn fixture(native: Option<aoww_core::equipment::EquipmentData>, reliability: f64) -> (World, u32, u32, u32) {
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
    assert!(aoww_core::sim::hub_trucks::live_hub_trucks_at(&w, hub) > 0);
    let report = hub_truck_wear_report(&w, 0, hub).unwrap();
    assert!(report.expected_loss_per_hour > 0.0 || reliability >= 1.0, "actual positive funded last-mile work must be observed");
    assert!(w.logistics.supply_demand[target as usize] > w.supply[target as usize]);
    (w, hub, target, model)
}
fn total(w: &World, hub: u32) -> i64 {
    w.equipment.stockpiles[0][EquipmentType::Motorized as usize] + aoww_core::sim::hub_trucks::live_hub_trucks_at(w, hub)
}
fn origin_total(w: &World, hub: u32, model: u32) -> i64 {
    let reserve = w.equipment.named_inventory.stock[0].1.get(&(model, 1)).copied().unwrap_or(0);
    reserve
        + w.logistics.hub_truck_allocations.iter().find(|r| r.province == hub).and_then(|r| r.lots.1.get(&(model, 1))).copied().unwrap_or(0)
}
fn full_roundtrip(w: &World) -> World {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let path = std::env::temp_dir().join(format!(
        "aoww-truck-wear-{}-{}.save",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    aoww_core::sim::save_state::save_to(w, &path).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let mut loaded = w.clone();
    loaded.logistics.truck_wear = Default::default();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).expect("complete current Header includes work cursor and carries");
    aoww_core::sim::save_state::save_to(&loaded, &path).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    std::fs::remove_file(path).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(w), aoww_core::sim::world_day::checksum(&loaded));
    loaded
}

#[test]
fn funded_named_dispatch_natural_loss_lowers_real_supply_and_returns_only_origin_survivors() {
    let (mut w, hub, target, model) = fixture(None, 0.8);
    let held = aoww_core::sim::hub_trucks::live_hub_trucks_at(&w, hub);
    let reserve = w.equipment.stockpiles[0][EquipmentType::Motorized as usize];
    let supply = w.supply[target as usize];
    let state = aoww_core::sim::world_map_state::state_of_province(&w, target).unwrap();
    state_effect(&mut w, state, "truck_attrition=100");
    assert_eq!(total(&w, hub), 200);
    assert_eq!(origin_total(&w, hub, model), 200);
    aoww_core::testkit::steps::hours(&mut w);
    let survivors = aoww_core::sim::hub_trucks::live_hub_trucks_at(&w, hub);
    let lost = held - survivors;
    assert!(lost > 0 && lost <= held, "actual elapsed work destroys physical dispatched trucks");
    assert!(w.supply[target as usize] < supply, "loss of real motorization lowers funded delivery");
    assert_eq!(w.equipment.stockpiles[0][EquipmentType::Motorized as usize], reserve, "unused reserve never works or wears");
    assert_eq!(total(&w, hub), 200 - lost);
    assert_eq!(origin_total(&w, hub, model), 200 - lost);
    let carry = w.logistics.truck_wear.carry.clone();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::SetHubMotorization { owner: CountryId(0), province: hub, level: 0 })],
    );
    assert_eq!(w.equipment.stockpiles[0][EquipmentType::Motorized as usize], 200 - lost);
    assert_eq!(w.equipment.named_inventory.stock[0].1[&(model, 1)], 200 - lost);
    assert!(w.logistics.hub_truck_allocations.is_empty());
    assert_eq!(w.logistics.truck_wear.carry.len(), carry.len());
    assert!(hub_truck_wear_report(&w, 1, hub).is_none());
    assert!(hub_trucks_valid(&w));
}

#[test]
fn old_sampled_rate_settles_once_before_direct_modifier_new_work_and_same_hour_redraw() {
    let (mut w, hub, target, model) = fixture(None, 0.8);
    let old_rate = hub_truck_wear_report(&w, 0, hub).unwrap().expected_loss_per_hour;
    let held = aoww_core::sim::hub_trucks::live_hub_trucks_at(&w, hub);
    w.event_queue.script_military_hour = Some(6);
    let state = aoww_core::sim::world_map_state::state_of_province(&w, target).unwrap();
    state_effect(&mut w, state, "truck_attrition=100");
    assert_eq!(aoww_core::sim::hub_trucks::live_hub_trucks_at(&w, hub), held, "new high rate must not rewrite six previously earned hours");
    let prior_fraction = hub_truck_wear_report(&w, 0, hub).unwrap().fractional_loss;
    assert!((prior_fraction - old_rate * 6.0).abs() < 1e-8);
    let new_rate = hub_truck_wear_report(&w, 0, hub).unwrap().expected_loss_per_hour;
    assert!(new_rate > old_rate);
    let expected = (prior_fraction + new_rate).floor().min(held as f64) as i64;
    w.event_queue.script_military_hour = Some(7);
    refresh_nuclear_supply_at(&mut w, 7);
    assert_eq!(held - aoww_core::sim::hub_trucks::live_hub_trucks_at(&w, hub), expected);
    let bytes = aoww_core::testkit::world_bytes(&w);
    for _ in 0..5 {
        refresh_nuclear_supply_at(&mut w, 7);
    }
    assert_eq!(aoww_core::testkit::world_bytes(&w), bytes, "same clock snapshot cannot consume a second work interval");
    assert_eq!(origin_total(&w, hub, model), 200 - expected);
}

#[test]
fn unused_reserved_trucks_zero_bounds_and_cas_losses_do_not_generate_or_double_charge_work() {
    let (mut idle, hub, _, model) = fixture(None, 0.8);
    idle.divisions.clear();
    aoww_core::testkit::scenarios::supply(&mut idle);
    let held = aoww_core::sim::hub_trucks::live_hub_trucks_at(&idle, hub);
    aoww_core::testkit::steps::hours(&mut idle);
    assert_eq!(aoww_core::sim::hub_trucks::live_hub_trucks_at(&idle, hub), held);
    assert_eq!(total(&idle, hub), 200);
    assert_eq!(origin_total(&idle, hub, model), 200);
    assert!(idle.logistics.truck_wear.work.is_empty());
    let (mut reliable, hub, _, _) = fixture(None, 1.0);
    let held = aoww_core::sim::hub_trucks::live_hub_trucks_at(&reliable, hub);
    aoww_core::testkit::steps::hours(&mut reliable);
    assert_eq!(aoww_core::sim::hub_trucks::live_hub_trucks_at(&reliable, hub), held);
    let (mut zero, hub, target, _) = fixture(None, 0.8);
    let plan = current_domestic_supply_plan(&zero);
    let node = plan.nodes.iter().find(|n| n.province == hub).unwrap();
    let j = node.reach.iter().position(|r| r.0 == target).unwrap();
    let states = node.truck_paths.as_ref().unwrap()[j]
        .iter()
        .skip(1)
        .map(|&p| aoww_core::sim::world_map_state::state_of_province(&zero, p).unwrap())
        .collect::<BTreeSet<_>>();
    for state in states {
        state_effect(&mut zero, state, "truck_attrition_factor=-2");
    }
    assert_eq!(hub_truck_wear_report(&zero, 0, hub).unwrap().expected_loss_per_hour, 0.0);
    let held = aoww_core::sim::hub_trucks::live_hub_trucks_at(&zero, hub);
    aoww_core::testkit::steps::hours(&mut zero);
    assert_eq!(aoww_core::sim::hub_trucks::live_hub_trucks_at(&zero, hub), held);
    let (mut cas, hub, target, model) = fixture(None, 0.8);
    let before = aoww_core::sim::hub_trucks::live_hub_trucks_at(&cas, hub);
    assert_eq!(loss_hub_trucks(&mut cas, hub, 7), 7);
    let state = aoww_core::sim::world_map_state::state_of_province(&cas, target).unwrap();
    state_effect(&mut cas, state, "truck_attrition=1000");
    aoww_core::testkit::steps::hours(&mut cas);
    let natural = before - 7 - aoww_core::sim::hub_trucks::live_hub_trucks_at(&cas, hub);
    assert!(natural > 0 && natural <= before - 7);
    assert_eq!(total(&cas, hub), 200 - 7 - natural);
    assert_eq!(origin_total(&cas, hub, model), 200 - 7 - natural);
}

#[test]
fn actual_path_geography_weights_are_one_and_enemy_factor_requires_the_real_hostile_actor() {
    let (mut w, hub, target, _) = fixture(None, 0.8);
    let plan = current_domestic_supply_plan(&w);
    let node = plan.nodes.iter().find(|n| n.province == hub && n.owner == 0).unwrap();
    let link = node.reach.iter().position(|r| r.0 == target).unwrap();
    let path = &node.truck_paths.as_ref().unwrap()[link];
    assert!(path.windows(2).all(|p| w.st.map.neighbors(p[0] as usize).contains(&p[1])));
    let states = path.iter().skip(1).map(|&p| aoww_core::sim::world_map_state::state_of_province(&w, p).unwrap()).collect::<BTreeSet<_>>();
    assert!(states.len() > 1);
    let plain = hub_truck_wear_report(&w, 0, hub).unwrap().expected_loss_per_hour;
    for &state in &states {
        state_effect(&mut w, state, "truck_attrition_factor=1");
    }
    let doubled = hub_truck_wear_report(&w, 0, hub).unwrap().expected_loss_per_hour;
    assert!(
        (doubled / plain - 2.0).abs() < 1e-6,
        "crossing several states is a distance-weighted work average, not repeated full-fleet wear"
    );
    let state = aoww_core::sim::world_map_state::state_of_province(&w, target).unwrap();
    let capital = w.st.states[state].capital as usize;
    assert_ne!(capital, target as usize);
    w.controller[capital] = aoww_types::CountryId(1);
    // This is a divided state: trucks still travel their owner's controlled
    // road provinces, while the state's current holder is the other country.
    assert_eq!(w.controller[target as usize], 0);
    assert_eq!(aoww_core::sim::world_map_state::state_holder(&w, state), 1);
    state_effect(&mut w, state, "enemy_truck_attrition_factor=3");
    refresh_nuclear_supply(&mut w);
    let neutral = truck_geographic_rate(&w, CountryId(0), state).unwrap();
    let neutral_work = hub_truck_wear_report(&w, 0, hub).unwrap().expected_loss_per_hour;
    declare_war(&mut w, CountryId(0), CountryId(1));
    refresh_nuclear_supply(&mut w);
    let hostile = truck_geographic_rate(&w, CountryId(0), state).unwrap();
    assert!(hostile > neutral);
    assert!(
        hub_truck_wear_report(&w, 0, hub).unwrap().expected_loss_per_hour > neutral_work,
        "the actual dispatched work snapshot consumes the hostile factor"
    );
    assert_eq!(
        truck_geographic_rate(&w, CountryId(1), state).unwrap(),
        neutral * 2.0,
        "holder's local +1 applies to its own trucks; its enemy modifier does not"
    );
    assert!(hub_truck_wear_report(&w, 1, hub).is_none());
}

#[test]
fn physical_truck_work_header_daily_one_eight_and_saved_continuation_are_identical() {
    let (seed, hub, _, model) = fixture(None, 0.8);
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let mut a = seed.clone();
    let mut b = full_roundtrip(&seed);
    for day in 0..2 {
        one.install(|| aoww_core::sim::world_day::step_day(&mut a));
        eight.install(|| aoww_core::sim::world_day::step_day(&mut b));
        assert_eq!(aoww_core::sim::world_day::checksum(&a), aoww_core::sim::world_day::checksum(&b));
        assert_eq!(aoww_core::testkit::world_bytes(&a), aoww_core::testkit::world_bytes(&b));
        assert_eq!(total(&a, hub), origin_total(&a, hub, model));
        if day == 0 {
            b = full_roundtrip(&b);
        }
    }
}

#[cfg(feature = "real-data-tests")]
#[test]
fn native_truck_rates_and_loaded_named_reliability_accumulate_real_twenty_four_hour_fraction() {
    let (_, native) = aoww_core::testkit::real_world(WarMode::None).expect("installed native equipment/rates REQUIRED");
    assert_eq!(native.defines.truck_natural_attrition, Some(0.003));
    assert_eq!(native.defines.truck_natural_attrition_factor, Some(0.65));
    // Native motorized_1 inherits .65 from parent motorized_0 before the
    // archetype's .8. Resolve the actual catalog chain, do not assume .8.
    let native_reliability = native.equipment.reliability_of("motorized_equipment_1") as f64;
    assert!((native_reliability - 0.65).abs() < 1e-6);
    let (mut w, hub, _, model) = fixture(Some(native.equipment.clone()), native_reliability);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).truck_natural_attrition = native.defines.truck_natural_attrition;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).truck_natural_attrition_factor = native.defines.truck_natural_attrition_factor;
    refresh_nuclear_supply(&mut w);
    let plan = current_domestic_supply_plan(&w);
    let i = plan.nodes.iter().position(|n| n.province == hub && n.owner == 0).unwrap();
    let node = &plan.nodes[i];
    let remote =
        node.reach.iter().enumerate().filter(|(_, r)| r.0 != hub).map(|(j, _)| plan.allocation.link_used[i][j] as u64).sum::<u64>();
    let held = aoww_core::sim::hub_trucks::live_hub_trucks_at(&w, hub);
    let expected = held as f64 * (remote as f64 / node.capacity as f64).clamp(0.0, 1.0) * 0.003 * 0.65 * (1.0 - native_reliability);
    assert!(expected > 0.0 && expected < 1.0);
    let reserve = w.equipment.stockpiles[0][EquipmentType::Motorized as usize];
    aoww_core::testkit::steps::hours(&mut w);
    assert_eq!(aoww_core::sim::hub_trucks::live_hub_trucks_at(&w, hub), held);
    assert_eq!(w.equipment.stockpiles[0][EquipmentType::Motorized as usize], reserve);
    let fraction = hub_truck_wear_report(&w, 0, hub).unwrap().fractional_loss;
    assert!((fraction - expected).abs() < 1e-7, "24 real hourly settlements preserve native-rate fractional wear: {fraction} / {expected}");
    assert_eq!(origin_total(&w, hub, model), 200);
}

#[test]
fn capture_pending_pauses_actual_work_and_recapture_return_preserves_fraction_and_origin() {
    let (mut w, hub, _, model) = fixture(None, 0.8);
    let held = aoww_core::sim::hub_trucks::live_hub_trucks_at(&w, hub);
    w.event_queue.script_military_hour = Some(6);
    refresh_nuclear_supply_at(&mut w, 6);
    let fraction = hub_truck_wear_report(&w, 0, hub).unwrap().fractional_loss;
    assert!(fraction > 0.0 && fraction < 1.0);
    w.controller[hub as usize] = aoww_types::CountryId(1);
    w.logistics.hub_motorization[hub as usize] = 0;
    w.logistics.hub_motorization_owner[hub as usize] = NONE;
    w.event_queue.script_military_hour = Some(24);
    refresh_nuclear_supply_at(&mut w, 24);
    assert_eq!(w.logistics.hub_truck_allocations[0].held, held);
    assert_eq!(origin_total(&w, hub, model), 200);
    assert!(!w.logistics.truck_wear_active());
    assert!(aoww_core::sim::hub_trucks::hub_motorization_check(&w, CountryId(1), hub, 1).is_err());
    let mut loaded = full_roundtrip(&w);
    for state in [&mut w, &mut loaded] {
        state.event_queue.script_military_hour = Some(24);
        state.controller[hub as usize] = aoww_types::CountryId(0);
        let _ = aoww_core::sim::world_commands::apply_commands(
            state,
            &[Command::Economy(aoww_core::sim::EconomyCommand::SetHubMotorization { owner: CountryId(0), province: hub, level: 0 })],
        );
        assert_eq!(state.equipment.stockpiles[0][EquipmentType::Motorized as usize], 200);
        assert_eq!(state.equipment.named_inventory.stock[0].1[&(model, 1)], 200);
        assert!((state.logistics.truck_wear.carry.iter().map(|c| c.fraction).sum::<f64>() - fraction).abs() < 1e-10);
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&loaded));
}

#[test]
fn true_hourly_hub_capture_settles_old_work_before_existing_capture_disposal() {
    let (mut w, hub, target, model) = fixture(None, 0.8);
    let held = aoww_core::sim::hub_trucks::live_hub_trucks_at(&w, hub);
    let plan = current_domestic_supply_plan(&w);
    let node = plan.nodes.iter().find(|n| n.province == hub).unwrap();
    let j = node.reach.iter().position(|r| r.0 == target).unwrap();
    let states = node.truck_paths.as_ref().unwrap()[j]
        .iter()
        .skip(1)
        .map(|&p| aoww_core::sim::world_map_state::state_of_province(&w, p).unwrap())
        .collect::<BTreeSet<_>>();
    for state in states {
        state_effect(&mut w, state, "truck_attrition=1000000");
    }
    assert!(w.logistics.truck_wear.work.iter().all(|b| b.rate_per_truck_hour == 1.0));
    let from = hub + 1;
    w.controller[from as usize] = aoww_types::CountryId(1);
    {
        let map = Arc::make_mut(&mut Arc::make_mut(&mut w.st).map);
        for (a, b) in [(hub, from), (from, hub)] {
            let index = map.neighbors(a as usize).binary_search(&b).unwrap();
            let offset = map.adj_start[a as usize] as usize + index;
            map.adj_len_m[offset] = 1;
        }
    }
    let mut attacker = aoww_core::testkit::equipment::new_division(&mut w, CountryId(1), from, DivisionKind::Infantry, 0);
    attacker.org = FULL;
    attacker.manual = true;
    let id = attacker.id;
    w.divisions.push(attacker);
    declare_war(&mut w, CountryId(1), CountryId(0));
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_core::sim::ArmyCommand::Move { owner: CountryId(1), divisions: vec![id], target: hub })],
    );
    aoww_core::testkit::steps::rebuild_front(&mut w);
    aoww_core::testkit::scenarios::supply(&mut w);
    let mut no_wear = w.clone();
    Arc::make_mut(&mut Arc::make_mut(&mut no_wear.st).defines).truck_natural_attrition_factor = Some(0.0);
    refresh_nuclear_supply(&mut no_wear);
    let reserve = w.equipment.stockpiles[0][EquipmentType::Motorized as usize];
    aoww_core::testkit::steps::hours(&mut w);
    aoww_core::testkit::steps::hours(&mut no_wear);
    assert_eq!(w.controller[hub as usize], 1);
    assert_eq!(no_wear.controller[hub as usize], 1);
    assert_eq!(
        w.equipment.captured[1][EquipmentType::Motorized as usize],
        0,
        "all working old-owner pieces wear out before capture disposal"
    );
    let seized = (held as f64 * no_wear.st.defines.hub_truck_capture_share as f64).floor() as i64;
    assert_eq!(
        no_wear.equipment.captured[1][EquipmentType::Motorized as usize],
        seized,
        "the existing capture share still applies to unworn survivors"
    );
    assert_eq!(w.equipment.stockpiles[0][EquipmentType::Motorized as usize], reserve);
    assert_eq!(origin_total(&w, hub, model), reserve);
    assert!(w.logistics.hub_truck_allocations.is_empty());
    assert_eq!(w.logistics.truck_wear.last_hour, Some(24));
}

#[test]
fn dispatched_production_reliability_properties_survive_loss_header_and_return() {
    use aoww_core::sim::equipment_inventory::EquipmentBatchKey;
    let (mut w, hub, target, model) = fixture(None, 0.8);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::SetHubMotorization { owner: CountryId(0), province: hub, level: 0 })],
    );
    // Typed physical production/delivery fixture: 180 of the already counted
    // 200 donor pieces carry a frozen +.1 reliability increment, not extra trucks.
    let key = EquipmentBatchKey { model: BatchModel::Named(model), origin: Some(1), reliability_delta_ppm: 100_000 };
    w.equipment.named_inventory.stock[0].2.insert(key, 180);
    // Delivery takes twenty implicit baseline pieces first, then forty improved
    // pieces: both real reliability batches must dispatch.
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::SetHubMotorization { owner: CountryId(0), province: hub, level: 2 })],
    );
    let default_rate = w.logistics.truck_wear.work.iter().find(|b| b.delta == 0).unwrap().rate_per_truck_hour;
    let improved = w.logistics.truck_wear.work.iter().find(|b| b.delta == 100_000).unwrap().rate_per_truck_hour;
    assert!(improved > 0.0 && improved < default_rate);
    let state = aoww_core::sim::world_map_state::state_of_province(&w, target).unwrap();
    state_effect(&mut w, state, "truck_attrition=100");
    aoww_core::testkit::steps::hours(&mut w);
    let total_after = total(&w, hub);
    assert!(total_after < 200);
    assert_eq!(origin_total(&w, hub, model), total_after);
    let mut loaded = full_roundtrip(&w);
    for state in [&mut w, &mut loaded] {
        state.event_queue.script_military_hour = Some(24);
        let _ = aoww_core::sim::world_commands::apply_commands(
            state,
            &[Command::Economy(aoww_core::sim::EconomyCommand::SetHubMotorization { owner: CountryId(0), province: hub, level: 0 })],
        );
        assert_eq!(state.equipment.stockpiles[0][EquipmentType::Motorized as usize], total_after);
        assert!(state.equipment.named_inventory.stock[0].2.get(&key).copied().unwrap_or(0) > 0);
        assert!(full_world_batch_properties_valid(state));
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&loaded));
}

#[test]
fn active_unknown_truck_sources_refuse_prospective_dispatch_and_state_effect_without_half_debit() {
    let (mut w, hub, target, _) = fixture(None, 0.8);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::SetHubMotorization { owner: CountryId(0), province: hub, level: 0 })],
    );
    let state = aoww_core::sim::world_map_state::state_of_province(&w, target).unwrap();
    let id = "unknown_truck_work";
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert(id.into(), script("truck_attrition_factor = no_such_work_rate"));
    w.state_grid.state_dynamic_mods[state].insert(id.into());
    let stock = w.equipment.stockpiles.clone();
    let lots = w.equipment.named_inventory.stock.clone();
    let book = w.state_grid.state_recruitment.clone();
    let direct = w.state_grid.direct_state_modifiers[state].0.clone();
    assert!(aoww_core::sim::hub_trucks::hub_motorization_check(&w, CountryId(0), hub, 2).is_err());
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::SetHubMotorization { owner: CountryId(0), province: hub, level: 2 })],
    );
    assert_eq!(w.equipment.stockpiles, stock);
    assert_eq!(w.equipment.named_inventory.stock, lots);
    assert!(w.logistics.hub_truck_allocations.is_empty());
    // No working dispatch means a malformed wear source is not an invented demand.
    assert!(truck_wear_live_inputs_checked(&w).is_ok());
    w.state_grid.state_dynamic_mods[state].clear();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::SetHubMotorization { owner: CountryId(0), province: hub, level: 2 })],
    );
    w.state_grid.state_dynamic_mods[state].insert(id.into());
    let held = aoww_core::sim::hub_trucks::live_hub_trucks_at(&w, hub);
    let clock = w.logistics.truck_wear.last_hour;
    assert!(truck_wear_live_inputs_checked(&w).is_err());
    state_effect(&mut w, state, "truck_attrition=1");
    assert_eq!(w.state_grid.direct_state_modifiers[state].0, direct);
    assert_eq!(w.state_grid.state_recruitment, book);
    assert_eq!(aoww_core::sim::hub_trucks::live_hub_trucks_at(&w, hub), held);
    assert_eq!(w.logistics.truck_wear.last_hour, clock);
    assert!(
        aoww_core::sim::world_day::try_step_day(&mut w).is_err(),
        "active malformed work returns an error before the normal day starts"
    );
}

#[test]
fn truck_current_header_reader_rejects_bad_model_delta_rate_geometry_and_clock_payloads() {
    let (mut w, _, _, _) = fixture(None, 0.8);
    aoww_core::testkit::steps::hours(&mut w);
    let path = std::env::temp_dir().join(format!("aoww-truck-invalid-header-{}.save", std::process::id()));
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let valid = aoww_core::testkit::scenarios::unseal(std::fs::read(&path).unwrap());
    std::fs::remove_file(path).unwrap();
    let encode = |state: &TruckWearState| {
        let mut b = aoww_core::save::Bin::writer();
        b.item(&mut state.clone());
        b.written().unwrap()
    };
    let needle = encode(&w.logistics.truck_wear);
    let offsets = valid.windows(needle.len()).enumerate().filter_map(|(i, b)| (b == needle.as_slice()).then_some(i)).collect::<Vec<_>>();
    assert_eq!(offsets.len(), 1);
    assert!(!w.logistics.truck_wear.work.is_empty() && !w.logistics.truck_wear.carry.is_empty());
    for case in 0..10 {
        let mut bad = w.logistics.truck_wear.clone();
        match case {
            0 => bad.work[0].model = u32::MAX,
            1 => bad.carry[0].model = u32::MAX,
            2 => bad.work[0].delta = -1_000_001,
            3 => bad.work[0].rate_per_truck_hour = f64::MAX,
            4 => bad.work[0].utilization = 1.01,
            5 => bad.work[0].geography[0].1 = 2.0,
            6 => bad.work[0].road_provinces.clear(),
            7 => bad.last_hour = None,
            8 => bad.carry[0].fraction = f64::NAN,
            _ => bad.last_hour = Some(u64::MAX),
        }
        let mut bytes = valid.clone();
        bytes.splice(offsets[0]..offsets[0] + needle.len(), encode(&bad));
        let mut loaded = w.clone();
        assert!(
            aoww_core::testkit::load_complete(&mut loaded, bytes).is_err(),
            "case {case}: malformed truck work cannot pass the complete current reader"
        );
        assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    }
}

#[test]
fn no_dispatched_work_refreshes_do_not_create_a_persistent_truck_clock() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    assert!(w.logistics.hub_truck_allocations.is_empty());
    assert_eq!(w.logistics.truck_wear, TruckWearState::default());
    let before = aoww_core::testkit::world_bytes(&w);
    for hour in [0, 0, 3, 24] {
        assert!(!settle_truck_natural_wear_at(&mut w, hour));
        refresh_truck_wear_rate_snapshot_at(&mut w, hour).unwrap();
    }
    assert_eq!(w.logistics.truck_wear, TruckWearState::default());
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
}

/// Pre-optimization reference: clone then evaluate every batch without memoization.
fn legacy_truck_rate_refresh(w: &mut World, hour: u64) -> Result<bool, String> {
    if w.logistics.truck_wear.last_hour.is_some_and(|last| hour < last) {
        return Ok(false);
    }
    let mut work = w.logistics.truck_wear.work.clone();
    let mut invalidated = false;
    for batch in &mut work {
        if batch.road_provinces.iter().any(|&p| w.controller.get(p as usize) != Some(&aoww_types::CountryId(batch.owner))) {
            invalidated = true;
            continue;
        }
        let daily = batch.geography.iter().try_fold(0.0, |sum, &(state, weight)| {
            truck_geographic_rate(w, CountryId(batch.owner), state as usize).map(|rate| sum + rate * weight)
        })?;
        let reliability = truck_batch_reliability(w, CountryId(batch.owner), batch.model, batch.delta)?;
        let rate = daily * batch.utilization * (1.0 - reliability) / 24.0;
        if !rate.is_finite() {
            return Err("truck batch live rate overflow".into());
        }
        batch.rate_per_truck_hour = rate.clamp(0.0, 1.0);
    }
    w.logistics.truck_wear.work = work;
    w.logistics.truck_wear.source_error = None;
    Ok(invalidated)
}

/// Explicit sampled snapshots, not a settlement fixture: repeat real model/rate
/// inputs across distinct hub/model/delta keys to exercise both memo tables.
fn repeated_truck_rate_fixture() -> (World, u32, usize) {
    let (mut w, hub, target, model) = fixture(None, 0.8);
    let state = aoww_core::sim::world_map_state::state_of_province(&w, target).unwrap();
    let template = w.logistics.truck_wear.work.first().expect("funded fixture has sampled work").clone();
    assert!(template.geography.iter().any(|&(s, weight)| s as usize == state && weight > 0.0));
    let other_hub = *template.road_provinces.iter().find(|&&p| p != hub).expect("fixture has a multi-province road");
    let mut work = Vec::new();
    for at in [hub, other_hub] {
        for (identity, delta) in [(0, 0), (model, 0), (model, 100_000)] {
            let mut batch = template.clone();
            batch.hub = at;
            batch.model = identity;
            batch.delta = delta;
            batch.rate_per_truck_hour = 0.125;
            work.push(batch);
        }
    }
    work.sort_by_key(|b| (b.hub, b.owner, b.model, b.delta));
    w.logistics.truck_wear.work = work;
    (w, model, state)
}

#[test]
fn truck_rate_snapshot_memo_preserves_legacy_rate_bits_and_saved_bytes() {
    let (mut actual, _, _) = repeated_truck_rate_fixture();
    let mut expected = actual.clone();
    let hour = actual.logistics.truck_wear.last_hour.unwrap();
    assert_eq!(refresh_truck_wear_rate_snapshot_at(&mut actual, hour), legacy_truck_rate_refresh(&mut expected, hour));
    for (a, b) in actual.logistics.truck_wear.work.iter().zip(&expected.logistics.truck_wear.work) {
        assert_eq!(a.rate_per_truck_hour.to_bits(), b.rate_per_truck_hour.to_bits());
        assert_ne!(a.rate_per_truck_hour.to_bits(), 0.125f64.to_bits());
    }
    assert_eq!(actual.logistics.truck_wear, expected.logistics.truck_wear);
    assert_eq!(aoww_core::testkit::world_bytes(&actual), aoww_core::testkit::world_bytes(&expected));
}

#[test]
fn truck_rate_snapshot_late_error_keeps_all_prior_rates_and_error_state() {
    let (mut w, _, _) = repeated_truck_rate_fixture();
    let hour = w.logistics.truck_wear.last_hour.unwrap();
    assert_ne!(
        truck_batch_reliability(&w, CountryId(0), w.logistics.truck_wear.work[0].model, w.logistics.truck_wear.work[0].delta).unwrap(),
        1.0
    );
    w.logistics.truck_wear.work.last_mut().unwrap().model = u32::MAX;
    w.logistics.truck_wear.source_error = Some("previous source failure".into());
    let before = w.logistics.truck_wear.clone();
    let mut expected = w.clone();
    let error = legacy_truck_rate_refresh(&mut expected, hour).unwrap_err();
    assert_eq!(refresh_truck_wear_rate_snapshot_at(&mut w, hour).unwrap_err(), error);
    assert!(error.contains("unknown or non-truck dispatched model"));
    assert_eq!(w.logistics.truck_wear, before, "a later failure must not commit earlier successful rates");
    assert_eq!(expected.logistics.truck_wear, before);
    w.logistics.truck_wear.last_hour = Some(hour + 1);
    let obsolete = w.logistics.truck_wear.clone();
    assert_eq!(refresh_truck_wear_rate_snapshot_at(&mut w, hour), Ok(false));
    assert_eq!(w.logistics.truck_wear, obsolete, "obsolete-hour reentry must not inspect bad sources or clear the old error");
}

#[test]
fn truck_rate_snapshot_invalid_road_skips_invalid_rate_sources() {
    let (mut w, _, _) = repeated_truck_rate_fixture();
    let hour = w.logistics.truck_wear.last_hour.unwrap();
    let batch = w.logistics.truck_wear.work.last_mut().unwrap();
    batch.road_provinces = vec![u32::MAX];
    batch.geography = vec![(u16::MAX, 1.0)];
    batch.model = u32::MAX;
    let old_rate = batch.rate_per_truck_hour.to_bits();
    w.logistics.truck_wear.source_error = Some("old failure".into());
    let mut expected = w.clone();
    assert_eq!(refresh_truck_wear_rate_snapshot_at(&mut w, hour), Ok(true));
    assert_eq!(legacy_truck_rate_refresh(&mut expected, hour), Ok(true));
    assert_eq!(w.logistics.truck_wear, expected.logistics.truck_wear);
    assert_eq!(w.logistics.truck_wear.work.last().unwrap().rate_per_truck_hour.to_bits(), old_rate);
    assert_eq!(w.logistics.truck_wear.source_error, None);
}

#[test]
fn truck_rate_snapshot_same_hour_rechecks_changed_local_sources_and_model_reliability() {
    let (mut w, model, state) = repeated_truck_rate_fixture();
    let hour = w.logistics.truck_wear.last_hour.unwrap();
    let modifier = "memo_live_truck_rate";
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert(modifier.into(), script("truck_attrition_factor = memo_truck_factor"));
    w.state_grid.state_dynamic_mods[state].insert(modifier.into());
    w.script_vars.country_vars[0].insert("memo_truck_factor".into(), 0.0);
    refresh_truck_wear_rate_snapshot_at(&mut w, hour).unwrap();
    let original = w.logistics.truck_wear.work.iter().map(|b| b.rate_per_truck_hour.to_bits()).collect::<Vec<_>>();
    w.script_vars.country_vars[0].insert("memo_truck_factor".into(), 1.0);
    let mut expected = w.clone();
    legacy_truck_rate_refresh(&mut expected, hour).unwrap();
    refresh_truck_wear_rate_snapshot_at(&mut w, hour).unwrap();
    assert_eq!(w.logistics.truck_wear, expected.logistics.truck_wear);
    assert!(w.logistics.truck_wear.work.iter().zip(&original).any(|(b, bits)| b.rate_per_truck_hour.to_bits() != *bits));
    let local_rates = w.logistics.truck_wear.work.iter().map(|b| b.rate_per_truck_hour.to_bits()).collect::<Vec<_>>();
    w.equipment.equipment_designs.iter_mut().flatten().find(|d| d.id == model).unwrap().plan.stats.insert("reliability".into(), 0.4);
    let mut expected = w.clone();
    legacy_truck_rate_refresh(&mut expected, hour).unwrap();
    refresh_truck_wear_rate_snapshot_at(&mut w, hour).unwrap();
    assert_eq!(w.logistics.truck_wear, expected.logistics.truck_wear);
    for (batch, previous) in w.logistics.truck_wear.work.iter().zip(local_rates) {
        if batch.model == model {
            assert_ne!(batch.rate_per_truck_hour.to_bits(), previous);
        } else {
            assert_eq!(batch.rate_per_truck_hour.to_bits(), previous);
        }
    }
}
#[test]
fn truck_rate_snapshot_memo_separates_owners_for_shared_geography_and_model() {
    let (mut w, model, state) = repeated_truck_rate_fixture();
    let hour = w.logistics.truck_wear.last_hour.unwrap();
    let own_road = w.st.states[state].capital;
    let other_road = *w.st.states[state].provinces.iter().find(|&&p| p != own_road).unwrap();
    assert_eq!(w.controller[own_road as usize], 0);
    // A divided state has one valid controlled road for each owner, while both
    // sampled batches query the identical state/model/delta combination.
    w.controller[other_road as usize] = aoww_types::CountryId(1);
    let modifier = "memo_owner_truck_rate";
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert(modifier.into(), script("truck_attrition_factor = 1"));
    w.countries.country_dynamic_mods[1].insert(modifier.into());
    // Grant to the current holder of the foreign model, not its creator:
    // this leaves the creator's inherited design snapshot unchanged.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("add_equipment_bonus = { bonus = { motorized_equipment_1 = { reliability = -0.125 instant = yes } } }"),
        0,
    );
    assert_ne!(
        country_intel_modifier(&w, CountryId(0), "truck_attrition_factor"),
        country_intel_modifier(&w, CountryId(1), "truck_attrition_factor")
    );
    assert_ne!(truck_batch_reliability(&w, CountryId(0), model, 0).unwrap(), truck_batch_reliability(&w, CountryId(1), model, 0).unwrap());
    let seed = w.logistics.truck_wear.work.first().unwrap().clone();
    w.logistics.truck_wear.work = [(0, own_road), (1, other_road)]
        .into_iter()
        .map(|(owner, road)| {
            let mut batch = seed.clone();
            batch.hub = road;
            batch.owner = owner;
            batch.model = model;
            batch.delta = 0;
            batch.count = 1;
            batch.utilization = 0.5;
            batch.geography = vec![(state as u16, 1.0)];
            batch.road_provinces = vec![road];
            batch
        })
        .collect();
    w.logistics.truck_wear.work.sort_by_key(|b| (b.hub, b.owner, b.model, b.delta));
    let mut expected = w.clone();
    assert_eq!(refresh_truck_wear_rate_snapshot_at(&mut w, hour), Ok(false));
    assert_eq!(legacy_truck_rate_refresh(&mut expected, hour), Ok(false));
    let bits = w.logistics.truck_wear.work.iter().map(|b| b.rate_per_truck_hour.to_bits()).collect::<Vec<_>>();
    assert_ne!(bits[0], bits[1], "both geographic and reliability memo keys must retain the owner");
    for (actual, legacy) in w.logistics.truck_wear.work.iter().zip(&expected.logistics.truck_wear.work) {
        assert_eq!(actual.rate_per_truck_hour.to_bits(), legacy.rate_per_truck_hour.to_bits());
    }
    assert_eq!(w.logistics.truck_wear, expected.logistics.truck_wear);
    assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&expected));
}
