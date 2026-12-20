//! Source-backed deployed-HQ movement and supply-consumption integration.
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWingType;
use aoww_core::sim::ArmyAbilityScope;
use aoww_core::sim::BattlePlan;
use aoww_core::sim::CountryId;
use aoww_core::sim::FULL;
use aoww_core::sim::KINDS;
use aoww_core::sim::LineKind;
use aoww_core::sim::NO_HOP;
use aoww_core::sim::NO_SLOT;
use aoww_core::sim::NONE;
use aoww_core::sim::RAIL_LAND;
use aoww_core::sim::World;
use aoww_core::sim::transport_planes::TransportSortie;
use aoww_core::testkit::scenarios::air_supply_transport_sorties;
#[cfg(test)]
use aoww_core::testkit::scenarios::army_hq_movement_modifiers;
use aoww_core::testkit::scenarios::deliver_persistent_air_supply;
use aoww_core::testkit::scenarios::deploy_army_hq;
use aoww_core::testkit::scenarios::division_supply_need;
use aoww_core::testkit::steps::new_wing;
use aoww_sim_land::combat;
use aoww_world::state::air_transport::AirSupplyDrop;
use std::sync::Arc;

fn fixture() -> (World, ArmyAbilityScope, u8, u32, u64) {
    let (mut w, scope, hq_template, division) = aoww_core::testkit::hq::fixture();
    {
        let units = Arc::make_mut(&mut Arc::make_mut(&mut w.st).unit_data);
        for (name, key, value) in [("hq_military_police", "army_speed_factor", 0.05), ("hq_logistics", "supply_consumption_factor", -0.05)]
        {
            units.sub_units.insert(
                name.into(),
                aoww_core::units_data::SubUnit {
                    name: name.into(),
                    group: "support".into(),
                    is_support: true,
                    allow_in_army_hq: Some(true),
                    allow_in_non_army_hq: Some(false),
                    deployed_leader_modifiers: [(key.into(), value)].into(),
                    ..Default::default()
                },
            );
            w.training_state.templates[0][hq_template as usize].set_extra_support_named(name, true).unwrap();
        }
    }
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, aoww_core::sim::CountryId(0));
    let root = w.capital[0];
    w.army_command.battle_plans.push(BattlePlan {
        id: 77,
        owner: 0,
        kind: LineKind::Front,
        path: vec![root.raw()],
        divisions: vec![division],
        ..Default::default()
    });
    deploy_army_hq(&mut w, CountryId(0), scope, hq_template, root.raw()).unwrap();
    let ready = w.army_command.army_hq_deployments[0].ready_hour;
    w.day = ready.div_ceil(24) as u32;
    w.event_queue.script_military_hour = Some(ready);
    (w, scope, hq_template, division, ready)
}

fn one_hour_march_progress(w: &mut World, division: u32, by_rail: bool) -> i32 {
    let d = *w.divisions.iter().find(|d| d.id == division).unwrap();
    let next =
        w.st.map
            .neighbors(d.loc as usize)
            .iter()
            .copied()
            .find(|&p| w.st.land[p as usize] && w.controller[p as usize] == d.owner)
            .expect("fixture has adjacent friendly land");
    let d = w.divisions.iter_mut().find(|d| d.id == division).unwrap();
    d.next = next;
    d.order = NO_HOP;
    d.order_slot = NO_SLOT;
    d.front = aoww_types::CountryId(NONE);
    d.manual = true;
    d.progress_m = 0;
    d.org = FULL;
    d.strength = FULL;
    if by_rail {
        w.logistics.rail_connected[d.loc as usize] = RAIL_LAND;
        w.logistics.rail_connected[next as usize] = RAIL_LAND;
    }

    aoww_core::testkit::scenarios::land_batch(w, 0, 1);
    w.divisions.iter().find(|d| d.id == division).unwrap().progress_m
}

#[test]
fn deployed_hq_raw_mobility_and_supply_modifiers_reach_actual_consumers_and_respect_scope() {
    let (mut w, _scope, _hq_template, division, ready) = fixture();
    let modifiers = army_hq_movement_modifiers(&w, ready);
    assert_eq!(modifiers, vec![(division, 0.05)]);
    assert!(army_hq_movement_modifiers(&w, ready - 1).is_empty());

    let d = *w.divisions.iter().find(|d| d.id == division).unwrap();
    let province = vec![(d.loc, 0.25)];
    let unadjusted = aoww_sim_land::combat::supply_need_with_province_modifier(&w.countries.template_combat, &d, &province);
    assert_eq!(unadjusted, 375, "testkit's three paratrooper battalions each consume 1.0 before the state-local +25%");
    assert_eq!(division_supply_need(&w, &d, &province, ready), 356, "HQ -5% applies once after state-local consumption");
    assert_eq!(division_supply_need(&w, &d, &province, ready - 1), unadjusted);
    let mut baseline_world = w.clone();
    baseline_world.army_command.army_hq_deployments.clear();
    let baseline = one_hour_march_progress(&mut baseline_world, division, false);
    let mut with_hq_world = w.clone();
    let with_hq = one_hour_march_progress(&mut with_hq_world, division, false);
    assert!(baseline > 0 && with_hq > baseline, "actual hours_batch march consumer uses the +5% HQ snapshot: {baseline} -> {with_hq}");
    assert_eq!(with_hq, (baseline as f64 * 1.05).round() as i32, "native raw +5% reaches the final ordinary march once");
    let mut baseline_rail = w.clone();
    baseline_rail.army_command.army_hq_deployments.clear();
    let baseline_rail = one_hour_march_progress(&mut baseline_rail, division, true);
    let mut with_hq_rail = w.clone();
    let with_hq_rail = one_hour_march_progress(&mut with_hq_rail, division, true);
    assert_eq!(with_hq_rail, baseline_rail, "rail redeployment bypasses the march-only HQ speed modifier");

    w.army_command.army_hq_deployments[0].withdraw_hour = Some(ready + 1);
    assert!(army_hq_movement_modifiers(&w, ready).is_empty(), "withdrawing HQ is not an active provider");
    w.army_command.army_hq_deployments[0].withdraw_hour = None;
    w.army_command.army_hq_deployments[0].ready_hour = ready + 1;
    assert!(army_hq_movement_modifiers(&w, ready).is_empty(), "unready HQ is not an active provider");
    w.army_command.army_hq_deployments[0].ready_hour = ready;
    let hq_division = w.army_command.army_hq_deployments[0].division;
    w.divisions.iter_mut().find(|d| d.id == hq_division).unwrap().strength = 0;
    assert!(army_hq_movement_modifiers(&w, ready).is_empty(), "destroyed HQ is not an active provider");
    w.divisions.iter_mut().find(|d| d.id == hq_division).unwrap().strength = FULL;
    let mut nonmember = *w.divisions.iter().find(|d| d.id == division).unwrap();
    nonmember.id = w.divisions.iter().map(|d| d.id).max().unwrap_or(0).saturating_add(1);
    w.divisions.push(nonmember);
    assert_eq!(army_hq_movement_modifiers(&w, ready), vec![(division, 0.05)], "same-army nonmember cannot borrow the HQ");
    assert_eq!(division_supply_need(&w, &nonmember, &province, ready), unadjusted);
    let mut foreign = *w.divisions.iter().find(|d| d.id == division).unwrap();
    foreign.id = nonmember.id.saturating_add(1);
    foreign.owner = aoww_types::CountryId(1);
    w.divisions.push(foreign);
    assert_eq!(army_hq_movement_modifiers(&w, ready), vec![(division, 0.05)], "foreign division in the same province cannot borrow the HQ");
    assert_eq!(
        division_supply_need(&w, &foreign, &province, ready),
        combat::supply_need_with_province_modifier(&w.countries.template_combat, &foreign, &province)
    );
    w.army_command.battle_plans[0].divisions.clear();
    assert!(army_hq_movement_modifiers(&w, ready).is_empty(), "same-army division outside bound root is excluded");
    w.army_command.battle_plans[0].divisions.push(division);
    w.army_command.armies.iter_mut().find(|a| a.owner == 0 && a.id == _scope.id()).unwrap().divisions.retain(|&id| id != division);
    assert!(army_hq_movement_modifiers(&w, ready).is_empty(), "a listed root division without actual army membership cannot borrow the HQ");
}

fn fullsave_roundtrip(w: &World) -> World {
    let raw = aoww_core::testkit::encode_world_with_header(w).unwrap();
    let mut restored = w.clone();
    aoww_core::testkit::decode_world(&mut restored, raw).unwrap();
    restored
}

#[test]
fn deployed_hq_movement_supply_and_persistent_air_drop_survive_full_world_save() {
    let (mut w, _scope, _hq_template, division, ready) = fixture();
    let d = *w.divisions.iter().find(|d| d.id == division).unwrap();
    let province = d.loc as usize;
    let demand: i32 = w
        .divisions
        .iter()
        .filter(|unit| unit.strength > 0 && unit.loc as usize == province)
        .map(|unit| division_supply_need(&w, unit, &[], ready))
        .sum();
    w.air.supply_drops.push(AirSupplyDrop {
        wing: 90,
        owner: 0,
        province: province as u32,
        dropped_hour: ready as u32,
        expires_hour: ready as u32 + 24,
        supply: demand.saturating_mul(3).max(1),
    });
    let checksum = aoww_core::sim::world_day::checksum(&w);
    let mut resumed = fullsave_roundtrip(&w);
    assert_eq!(aoww_core::sim::world_day::checksum(&resumed), checksum);
    assert_eq!(army_hq_movement_modifiers(&resumed, ready), vec![(division, 0.05)]);
    let resumed_division = *resumed.divisions.iter().find(|d| d.id == division).unwrap();
    assert_eq!(division_supply_need(&resumed, &resumed_division, &[], ready), demand);
    resumed.supply[province] = 0;
    deliver_persistent_air_supply(&mut resumed);
    assert_eq!(resumed.supply[province], demand, "reapplied capacity is capped by the restored HQ-adjusted ground demand");
    assert_eq!(one_hour_march_progress(&mut resumed, division, false), one_hour_march_progress(&mut w, division, false));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native game data; set real-data-tests")]
fn native_hq_mobility_and_logistics_fields_are_loaded_for_the_runtime_keys() {
    let game = aoww_core::testkit::game_dir().expect("real-data test requires the native game data");
    let native = aoww_core::units_data::load(&game.join("common/units"));
    assert_eq!(native.get("hq_military_police").and_then(|u| u.deployed_leader_modifiers.get("army_speed_factor")), Some(&0.05));
    assert_eq!(native.get("hq_logistics").and_then(|u| u.deployed_leader_modifiers.get("supply_consumption_factor")), Some(&-0.05));

    let (mut speed, scope, hq_template, division) = aoww_core::testkit::hq::fixture();
    let native_support = native.get("hq_military_police").unwrap().clone();
    Arc::make_mut(&mut Arc::make_mut(&mut speed.st).unit_data).sub_units.insert(native_support.name.clone(), native_support);
    speed.training_state.templates[0][hq_template as usize].set_extra_support_named("hq_military_police", true).unwrap();
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut speed, aoww_core::sim::CountryId(0));
    speed.equipment.stockpiles[0] = [10_000; KINDS];
    let root = speed.capital[0];
    speed.army_command.battle_plans.push(BattlePlan {
        id: 77,
        owner: 0,
        kind: LineKind::Front,
        path: vec![root.raw()],
        divisions: vec![division],
        ..Default::default()
    });
    deploy_army_hq(&mut speed, CountryId(0), scope, hq_template, root.raw()).unwrap();
    let ready = speed.army_command.army_hq_deployments[0].ready_hour;
    speed.day = ready.div_ceil(24) as u32;
    assert_eq!(army_hq_movement_modifiers(&speed, ready), vec![(division, 0.05)]);
    let mut ordinary = speed.clone();
    ordinary.army_command.army_hq_deployments.clear();
    assert!(one_hour_march_progress(&mut speed, division, false) > one_hour_march_progress(&mut ordinary, division, false));

    let (mut logistics, scope, hq_template, division) = aoww_core::testkit::hq::fixture();
    let native_support = native.get("hq_logistics").unwrap().clone();
    Arc::make_mut(&mut Arc::make_mut(&mut logistics.st).unit_data).sub_units.insert(native_support.name.clone(), native_support);
    logistics.equipment.stockpiles[0] = [10_000; KINDS];
    logistics.training_state.templates[0][hq_template as usize].set_extra_support_named("hq_logistics", true).unwrap();
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut logistics, aoww_core::sim::CountryId(0));
    let root = logistics.capital[0];
    logistics.army_command.battle_plans.push(BattlePlan {
        id: 77,
        owner: 0,
        kind: LineKind::Front,
        path: vec![root.raw()],
        divisions: vec![division],
        ..Default::default()
    });
    deploy_army_hq(&mut logistics, CountryId(0), scope, hq_template, root.raw()).unwrap();
    let ready = logistics.army_command.army_hq_deployments[0].ready_hour;
    let d = *logistics.divisions.iter().find(|d| d.id == division).unwrap();
    assert_eq!(
        division_supply_need(&logistics, &d, &[], ready),
        285,
        "native logistics support is consumed by the 300-unit per-division demand"
    );
}

#[test]
fn air_supply_candidate_does_not_launch_when_the_hq_adjusted_province_need_is_already_met() {
    let (mut w, _scope, _hq_template, _division, ready) = fixture();
    w.air.wings.clear();
    // Isolate the established synthetic anonymous-transport fallback. Native
    // aircraft assembly/interception is covered by its own transport tests.
    Arc::make_mut(&mut w.st).equipment = Arc::new(aoww_core::equipment::EquipmentData::default());
    let loc = w.divisions.iter().find(|d| d.owner == 0 && d.strength > 0).unwrap().loc as usize;
    let demand: i32 =
        w.divisions.iter().filter(|d| d.strength > 0 && d.loc as usize == loc).map(|d| division_supply_need(&w, d, &[], ready)).sum();
    w.supply.fill(i32::MAX / 4);
    w.supply[loc] = demand;

    let mut wing = new_wing(&mut w, CountryId(0), 0, AirWingType::Transport, 100);
    wing.mission = AirMission::AirSupply;
    wing.target_zone = Some(w.st.prov_air_zone[loc]);
    let id = wing.id;
    w.air.wings.push(wing);
    w.pools.transports[0] = 100;
    w.logistics.transit.transport_sorties.push(TransportSortie {
        wing: id,
        owner: 0,
        day: w.day,
        sorties: 100,
        survived: 100,
        ..Default::default()
    });
    assert_eq!(
        aoww_core::sim::air_operations::air_mission_assessment(&w, &wing).blocked,
        None,
        "fixture has a valid same-day transport sortie"
    );
    assert!(air_supply_transport_sorties(&w, &wing) > 0.0);
    deliver_persistent_air_supply(&mut w);
    assert!(w.air.supply_drops.is_empty(), "a fully supplied province creates no new candidate delivery");
    assert_eq!(w.supply[loc], demand);

    let mut without_hq = w.clone();
    without_hq.army_command.army_hq_deployments.clear();
    deliver_persistent_air_supply(&mut without_hq);
    assert_eq!(without_hq.air.supply_drops.len(), 1, "the same stock falls short when the native HQ logistics modifier is removed");
    assert!(without_hq.air.supply_drops[0].supply > 0);
}

#[test]
fn deployed_hq_logistics_changes_actual_ground_supply_demand_before_province_aggregation() {
    let (mut with_hq, _, _, division, _) = fixture();
    let province = with_hq.divisions.iter().find(|d| d.id == division).unwrap().loc as usize;
    let mut without_hq = with_hq.clone();
    without_hq.army_command.army_hq_deployments.clear();
    aoww_core::testkit::scenarios::supply(&mut with_hq);
    aoww_core::testkit::scenarios::supply(&mut without_hq);
    assert_eq!(
        without_hq.logistics.supply_demand[province] - with_hq.logistics.supply_demand[province],
        15,
        "three 1.0-supply battalions consume 300 hundredths; native HQ -5% saves 15 in the real ground caller"
    );
    assert!(with_hq.logistics.supply_demand[province] > 0);
}

/// A transport wing on air supply over the zone of the first division of country 0, with the
/// division's province fully supplied so only fuel is wanted. Returns the world, the division id
/// and its fuel buffer index.
fn fuel_airlift_fixture(stored: u64, capacity: u64) -> (World, u32) {
    let (mut w, _scope, _hq_template, _division, _ready) = fixture();
    w.air.wings.clear();
    Arc::make_mut(&mut w.st).equipment = Arc::new(aoww_core::equipment::EquipmentData::default());
    let d = *w.divisions.iter().find(|d| d.owner == 0 && d.strength > 0).unwrap();
    let loc = d.loc as usize;
    w.supply.fill(i32::MAX / 4);
    let mut wing = new_wing(&mut w, CountryId(0), 0, AirWingType::Transport, 100);
    wing.mission = AirMission::AirSupply;
    wing.target_zone = Some(w.st.prov_air_zone[loc]);
    let id = wing.id;
    w.air.wings.push(wing);
    w.pools.transports[0] = 100;
    w.logistics.transit.transport_sorties.push(TransportSortie {
        wing: id,
        owner: 0,
        day: w.day,
        sorties: 100,
        survived: 100,
        ..Default::default()
    });
    w.logistics.unit_fuel_buffers.clear();
    w.logistics.unit_fuel_buffers.push(aoww_logistics::fuel::UnitFuelBuffer {
        branch: 0,
        owner: 0,
        id: d.id,
        capacity_micro: capacity,
        stored_micro: stored,
        ..Default::default()
    });
    w.pools.fuel[0] = 1_000_000;
    (w, d.id)
}

#[test]
fn an_air_supply_flight_tops_up_the_fuel_buffer_from_the_national_stock() {
    const MICRO: u64 = 1_000_000;
    let (mut w, _) = fuel_airlift_fixture(2 * MICRO, 10 * MICRO);
    let stock = w.pools.fuel[0];
    deliver_persistent_air_supply(&mut w);
    let buffer = w.logistics.unit_fuel_buffers[0].clone();
    assert_eq!(buffer.stored_micro, 10 * MICRO, "filled to capacity, no further");
    assert_eq!(buffer.transferred_micro, 8 * MICRO);
    assert_eq!(w.pools.fuel[0], stock - 8, "the national stock paid the eight units");
}

#[test]
fn air_fuel_is_limited_by_the_stock_the_cargo_and_the_buffers_room() {
    const MICRO: u64 = 1_000_000;
    // Stock short of the room: the flight carries what the country has.
    let (mut w, _) = fuel_airlift_fixture(0, 10 * MICRO);
    w.pools.fuel[0] = 3;
    deliver_persistent_air_supply(&mut w);
    assert_eq!(w.logistics.unit_fuel_buffers[0].stored_micro, 3 * MICRO);
    assert_eq!(w.pools.fuel[0], 0);
    // Room for more than the flight carries: five units a sortie, 100 sorties.
    let (mut w, _) = fuel_airlift_fixture(0, 1000 * MICRO);
    let stock = w.pools.fuel[0];
    deliver_persistent_air_supply(&mut w);
    assert_eq!(w.logistics.unit_fuel_buffers[0].stored_micro, 500 * MICRO);
    assert_eq!(w.pools.fuel[0], stock - 500);
    // A full buffer takes nothing and costs nothing.
    let (mut w, _) = fuel_airlift_fixture(10 * MICRO, 10 * MICRO);
    let stock = w.pools.fuel[0];
    deliver_persistent_air_supply(&mut w);
    assert_eq!((w.logistics.unit_fuel_buffers[0].stored_micro, w.pools.fuel[0]), (10 * MICRO, stock));
    // A division of a country the wing's owner is not allied with gets none.
    let (mut w, id) = fuel_airlift_fixture(0, 10 * MICRO);
    w.divisions.iter_mut().find(|d| d.id == id).unwrap().owner = CountryId(1);
    w.logistics.unit_fuel_buffers[0].owner = 1;
    w.wars.declare(0, 1);
    deliver_persistent_air_supply(&mut w);
    assert_eq!(w.logistics.unit_fuel_buffers[0].stored_micro, 0);
}
