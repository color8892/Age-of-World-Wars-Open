//! Transport planes (C2): equipment type, start stock and wings, production, save format.
//! Expected values come from `quad_engine_airframe.txt` and the air OOB files, by hand.

use super::AirMission;
use super::AirWing;
use super::AirWingType;
use super::Command;
use super::CountryId;
use super::EquipmentType;
use super::WarMode;
use super::World;
use super::equipment_designs;
use super::res;
#[cfg(test)]
use aoww_core::sim::test_runtime::air_range_px;
use aoww_core::sim::test_runtime::air_wing_capacity;
#[cfg(test)]
use aoww_core::sim::test_runtime::transport_cruise_speed;
use aoww_core::sim::test_runtime::transport_cruise_speed_to;
use aoww_core::testkit::scenarios::aircraft_batch_property;
use aoww_core::testkit::scenarios::is_air_base_of;
use aoww_core::testkit::scenarios::reinforce_wings_and_fleets;
use aoww_core::testkit::scenarios::step_air;
use aoww_core::testkit::scenarios::transport_flight_batches;
use aoww_core::testkit::steps::assign_aircraft_models;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_core::testkit::steps::declare_war;
use aoww_core::testkit::steps::new_wing;
use aoww_core::testkit::steps::service_source;
use std::sync::Arc;

fn world() -> Option<(World, u16)> {
    let (w, data) = crate::testkit::real_world(WarMode::None)?;
    let ger = data.tag("GER").unwrap();
    Some((w, ger))
}

fn wing_planes(w: &World, owner: u16) -> u32 {
    w.air.wings.iter().filter(|x| x.owner == owner && x.wing_type == AirWingType::Transport).map(|x| x.count).sum()
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn transport_researched_native_range_and_speed_change_actual_reach_without_inventing_a_model() {
    let Some((mut w, ger)) = world() else { return };
    w.research.researched[ger as usize].fill(false);
    w.countries.country_mods[ger as usize].air_range_factor = 0.0;
    let imported = *w.air.wings.iter().find(|w| w.owner == ger && w.wing_type == AirWingType::Transport).unwrap();
    let imported_assignment = w.air.air_service.aircraft_service.wing_assignment(imported.id).unwrap().clone();
    assert_eq!(imported_assignment.anonymous, 0, "the original OOB identifies its transport model");
    // This witness is specifically about anonymous stock's researched representative.
    // Add actual anonymous stock and explicitly assign it to a separate wing;
    // do not erase the original imported model or invent an identity for these planes.
    let wing = new_wing(&mut w, CountryId(ger), imported.base_state, AirWingType::Transport, 20);
    w.pools.transports[ger as usize] += wing.count as i32;
    w.air.wings.push(wing);
    assign_aircraft_models(&mut w, CountryId(ger), wing.id, &[(None, wing.count)]).unwrap();
    assert!(w.air.air_service.aircraft_service.wing_assignment(wing.id).unwrap().named.is_empty());
    let early = w.st.tech.id_to_index["early_transport_plane"] as usize;
    let improved = w.st.tech.id_to_index["improved_transport_plane"] as usize;
    let strategic = w.st.tech.id_to_index["strategic_airlifter"] as usize;
    w.research.researched[ger as usize][early] = true;
    assert_eq!((aircraft_batch_property(&w, &wing, None, "air_range"), transport_cruise_speed(&w, &wing)), (Some(1000.0), Some(400.0)));
    let target = (0..w.controller.len())
        .find(|&p| {
            w.st.is_land(p) && crate::sim::paradrop::paradrop_km(&w, wing.base_state, p).is_some_and(|km| (1020.0..1250.0).contains(&km))
        })
        .expect("map has land between the two researched ranges");
    assert_eq!(crate::sim::transport_planes::transport_planes_in_range(&w, &wing, target), 0);
    w.research.researched[ger as usize][improved] = true;
    assert_eq!((aircraft_batch_property(&w, &wing, None, "air_range"), transport_cruise_speed(&w, &wing)), (Some(1300.0), Some(450.0)));
    assert_eq!(crate::sim::transport_planes::transport_planes_in_range(&w, &wing, target), wing.count);
    w.countries.country_mods[ger as usize].air_range_factor = -0.3;
    assert_eq!(crate::sim::transport_planes::transport_planes_in_range(&w, &wing, target), 0, "live country range modifies actual reach");
    w.research.researched[ger as usize][strategic] = true;
    assert_eq!((aircraft_batch_property(&w, &wing, None, "air_range"), transport_cruise_speed(&w, &wing)), (Some(1800.0), Some(480.0)));
    assert_eq!(crate::sim::transport_planes::transport_planes_in_range(&w, &wing, target), wing.count);
    let assignment = w.air.air_service.aircraft_service.wing_assignment(wing.id).unwrap();
    assert!(
        assignment.named.is_empty() && assignment.anonymous == wing.count,
        "research changes representative performance, never anonymous model identity"
    );
    assert_eq!(
        w.air.air_service.aircraft_service.wing_assignment(imported.id),
        Some(&imported_assignment),
        "the real OOB batch retains its original physical model"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn transport_named_real_equipment_batches_reach_only_their_actual_destination() {
    let Some((mut w, ger)) = world() else { return };
    let physical = *w.air.wings.iter().find(|a| a.owner == ger && a.wing_type == AirWingType::Transport).unwrap();
    assert_eq!(physical.count, 80);
    let mut ids = Vec::new();
    for (number, range, speed) in [(1, 1000.0, 400.0), (2, 1300.0, 450.0), (3, 1800.0, 480.0)] {
        let equipment = format!("transport_plane_equipment_{number}");
        let mut plan = w.st.equipment.resolve_design(&equipment, None, &Default::default(), &Default::default()).unwrap();
        assert_eq!(
            (plan.stats["air_range"], plan.stats["maximum_speed"], plan.stats["air_defence"], plan.stats["air_agility"]),
            (range, speed, 20.0, 10.0),
            "original equipment {equipment}"
        );
        if number == 3 {
            continue;
        }
        plan.complete = true;
        let id = w.equipment.next_design_id;
        w.equipment.next_design_id += 1;
        w.equipment.equipment_designs[ger as usize].push(equipment_designs::EquipmentDesign {
            id,
            version: id,
            name: equipment,
            kind: Some(EquipmentType::Transport),
            ready: true,
            plan,
            ..Default::default()
        });
        change_named_aircraft_stock(&mut w, CountryId(ger), id, EquipmentType::Transport, 40).unwrap();
        ids.push(id);
    }
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(crate::sim::AirNavyCommand::AssignAircraftModels {
            owner: CountryId(ger),
            wing_id: physical.id,
            batches: vec![(Some(ids[0]), 40), (Some(ids[1]), 40)],
        })],
    );
    let wing = *w.air.wings.iter().find(|a| a.id == physical.id).unwrap();
    let target = (0..w.controller.len())
        .find(|&p| {
            w.st.is_land(p) && crate::sim::paradrop::paradrop_km(&w, wing.base_state, p).is_some_and(|km| (1020.0..1250.0).contains(&km))
        })
        .unwrap();
    assert_eq!(crate::sim::transport_planes::transport_planes_in_range(&w, &wing, target), 40);
    assert_eq!(transport_cruise_speed_to(&w, &wing, target), Some(450.0));
    let flight = transport_flight_batches(&w, &wing, 80, &[target]).unwrap();
    assert_eq!(flight.iter().map(|b| (b.model, b.planes)).collect::<Vec<_>>(), vec![(Some(ids[1]), 40)]);
    assert_eq!(
        w.air.air_service.aircraft_service.wing_assignment(wing.id).unwrap().batch_of(Some(ids[0])),
        Some(40),
        "the short-range player batch remains assigned without flying"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn transport_planes_equipment_data_comes_from_the_games_files() {
    let Some((w, _)) = world() else { return };
    let t = EquipmentType::Transport;
    assert_eq!((t as u8, t.id(), t.name()), (9, "transport_plane", "運輸機"));
    assert_eq!(EquipmentType::from_u8(9), Some(t));
    for id in ["transport", "transport_plane", "transport_plane_equipment", "transport_plane_equipment_2"] {
        assert_eq!(EquipmentType::from_id(id), Some(t), "{id}");
    }
    assert_eq!(t.stock_slot(), None, "transports are aircraft, not a division stockpile slot");
    // build_cost_ic = 38 (hundredths in the engine); aluminium 3 and rubber 2 from the archetype.
    assert_eq!(t.ic_cost(), 3800);
    let cost = aoww_sim_economy::equipment_types::resource_cost(t, &w.st.equipment);
    assert_eq!((cost[res::ALUMINIUM], cost[res::RUBBER]), (3, 2), "{cost:?}");
    assert_eq!(cost.iter().sum::<i32>(), 5, "no other resource");
    assert_eq!(w.st.equipment.kind_of("transport_plane_equipment_1"), Some(t));
    assert_eq!(w.st.equipment.kind_of("transport_plane_equipment_3"), Some(t));
    // Not a fighter, a CAS plane or a bomber, and not a combat wing.
    let wing = AirWing { wing_type: AirWingType::Transport, mission: AirMission::StrategicBombing, ..Default::default() };
    assert_eq!((wing.combat_role(), wing.is_raiding_bomber()), (None, false));
    assert_eq!(AirWingType::Transport.default_mission(), AirMission::None);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn transport_planes_start_from_the_air_oob_files_and_form_idle_wings() {
    let Some((w, ger)) = world() else { return };
    let (_, data) = crate::testkit::real_world(WarMode::None).unwrap();
    // The OOB lists 80 transports for Germany; every country's stock is its file's total.
    assert_eq!(data.oob.transports["GER"], 80);
    for (c, tag) in data.countries.iter().map(|c| &c.tag).enumerate() {
        assert_eq!(w.pools.transports[c], data.oob.transports.get(tag).copied().unwrap_or(0), "{tag}");
    }
    assert_eq!(w.pools.transports[ger as usize], 80);
    // They are deployed in idle wings at the country's own air bases and are not in the reserve.
    assert_eq!(wing_planes(&w, ger), 80);
    assert_eq!(crate::sim::air_navy::reserves(&w)[ger as usize].transports, 0);
    for x in w.air.wings.iter().filter(|x| x.wing_type == AirWingType::Transport) {
        assert_eq!(x.mission, AirMission::None);
        assert!(is_air_base_of(&w, x.base_state as usize, CountryId(x.owner)));
        assert!(x.count <= w.st.defines.wing_size as u32);
    }
    // Original fitted models classify tactical bombers as ground-support aircraft.
    // The OOB's 152 CAS plus 480 tactical bombers occupy the same CAS aggregate.
    assert_eq!((w.pools.fighters[ger as usize], w.pools.cas[ger as usize]), (280, 152 + 480));
    for wing in w.air.wings.iter().filter(|wing| wing.owner == ger && wing.wing_type == AirWingType::Transport) {
        let assignment = w.air.air_service.aircraft_service.wing_assignment(wing.id).expect("original OOB model is materialized");
        assert_eq!((assignment.total(), assignment.anonymous), (wing.count, 0));
        assert!(assignment.named.keys().all(|&id| {
            crate::sim::equipment_inventory::equipment_design_any(&w, id)
                .is_some_and(|design| design.plan.equipment == "transport_plane_equipment_1")
        }));
    }
    // Data without OOB files starts with none.
    let mut synthetic = crate::testkit::grid_data(12, 6, &["GER", "POL"], 2, 2);
    synthetic.defines.air_zone_px = 30.0;
    let s = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 6, 0)), &synthetic, WarMode::None, 1.0);
    assert!(s.pools.transports.iter().all(|&t| t == 0) && s.air.wings.iter().all(|x| x.wing_type != AirWingType::Transport));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn transport_planes_are_built_on_lines_and_never_become_other_aircraft() {
    let Some((mut w, ger)) = world() else { return };
    let c = ger as usize;
    w.production.production_lines[c].clear();
    let (f0, cas0, b0, t0) = (w.pools.fighters[c], w.pools.cas[c], w.pools.bombers[c], w.pools.transports[c]);
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::AddProductionLine {
            owner: CountryId(ger),
            equipment_type: EquipmentType::Transport,
            factories: 5,
        })],
    );
    for _ in 0..120 {
        aoww_core::testkit::scenarios::production(&mut w);
    }
    let t = w.pools.transports[c] - t0;
    assert!(t > 0, "the line produced transports");
    assert_eq!((w.pools.fighters[c], w.pools.cas[c], w.pools.bombers[c]), (f0, cas0, b0), "a transport line adds no other aircraft");
    // Each plane costs 38 IC: the IC five factories can make in 120 days bounds the output from above,
    // and the efficiency ramp and resource penalty cannot take it below a fifth of that.
    let tech_mult = 1.0 + (w.research.tech_factory_output[c] + w.countries.country_mods[c].factory_output) as f64;
    let bound = 5.0 * w.st.defines.mil_ic_per_factory_day() as f64 * 120.0 * tech_mult / 3800.0;
    assert!((t as f64) <= bound + 1.0 && (t as f64) >= bound * 0.2, "{t} transports, at most {bound:.1}");
    // Anonymous line output is physical reserve stock, not permission to
    // mix unidentified aircraft into a wing with a verified native model.
    assert_eq!(crate::sim::air_navy::reserves(&w)[c].transports, t);
    assert_eq!(
        w.production.production_lines[c].iter().find(|line| line.equipment_type == EquipmentType::Transport).unwrap().design_id,
        0,
        "this line intentionally produces anonymous aircraft"
    );
    let deployed = wing_planes(&w, ger);
    let imported = w.air.wings.iter().find(|wing| wing.owner == ger && wing.wing_type == AirWingType::Transport).unwrap().id;
    let model = *w.air.air_service.aircraft_service.wing_assignment(imported).unwrap().named.keys().next().unwrap();
    reinforce_wings_and_fleets(&mut w);
    assert_eq!(
        (wing_planes(&w, ger), crate::sim::air_navy::reserves(&w)[c].transports),
        (deployed, t),
        "anonymous stock cannot prove compatibility with the imported native unit"
    );

    // An identified delivery of the actual historical model does have the
    // compatibility needed for refill. Historical base snapshots are retired
    // physical identities, so do not pretend they are selectable designs.
    let before = w.pools.transports[c];
    let named_delivery = 5;
    change_named_aircraft_stock(&mut w, CountryId(ger), model, EquipmentType::Transport, named_delivery).unwrap();
    assert_eq!(w.air.air_service.aircraft_service.named_stock(ger, model), named_delivery as u32);
    let room: u32 = w
        .air
        .wings
        .iter()
        .filter(|wing| wing.owner == ger && wing.wing_type == AirWingType::Transport)
        .map(|wing| air_wing_capacity(&w, wing).unwrap().saturating_sub(wing.count).min(5))
        .sum();
    let expected = room.min(named_delivery as u32);
    assert!(expected > 0, "the native transport unit has actual room");
    reinforce_wings_and_fleets(&mut w);
    assert_eq!(wing_planes(&w, ger), deployed + expected);
    assert_eq!(w.pools.transports[c], before + named_delivery as i32, "reinforcement only moves stock");
    assert_eq!(crate::sim::air_navy::reserves(&w)[c].transports, t + named_delivery as i32 - expected as i32);
    assert_eq!(
        w.air.air_service.aircraft_service.anonymous_stock(ger, crate::aircraft_service_runtime::ServiceRole::Transport),
        t as u32,
        "compatible named refill does not silently consume anonymous production"
    );
    assert_eq!(w.air.air_service.aircraft_service.named_stock(ger, model), named_delivery as u32 - expected);
    w.air.air_service.aircraft_service.check_invariants(&service_source(&w)).unwrap();
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn transport_planes_wings_deploy_rebase_disband_and_stay_out_of_air_combat() {
    let Some((mut w, ger)) = world() else { return };
    let c = ger as usize;
    let bases: Vec<u16> = (0..w.st.states.len()).filter(|&s| is_air_base_of(&w, s, CountryId(ger))).map(|s| s as u16).collect();
    assert!(bases.len() >= 2);
    w.pools.transports[c] += 40;
    assert_eq!(crate::sim::air_navy::reserves(&w)[c].transports, 40);
    let before = w.air.wings.len();
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(crate::sim::AirNavyCommand::DeployAirWing {
            owner: CountryId(ger),
            base_state: bases[0],
            wing_type: AirWingType::Transport,
            count: 41,
        })],
    );
    assert_eq!(w.air.wings.len(), before, "more than the reserve holds is refused");
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(crate::sim::AirNavyCommand::DeployAirWing {
            owner: CountryId(ger),
            base_state: bases[0],
            wing_type: AirWingType::Transport,
            count: 40,
        })],
    );
    let wing = *w.air.wings.last().unwrap();
    assert_eq!((wing.wing_type, wing.count, wing.mission), (AirWingType::Transport, 40, AirMission::None));
    assert_eq!(crate::sim::air_navy::reserves(&w)[c].transports, 0);
    // Rebase to another own base, refused for a base that is not ours.
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(crate::sim::AirNavyCommand::RebaseAirWing {
            owner: CountryId(ger),
            wing_id: wing.id,
            new_base_state: bases[1],
        })],
    );
    assert_eq!(w.air.wings.last().unwrap().base_state, bases[1]);
    let foreign = (0..w.st.states.len()).find(|&s| w.state_owner[s] != ger && w.buildings.state_air_base[s] > 0).unwrap() as u16;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(crate::sim::AirNavyCommand::RebaseAirWing { owner: CountryId(ger), wing_id: wing.id, new_base_state: foreign })],
    );
    assert_eq!(w.air.wings.last().unwrap().base_state, bases[1]);
    // The range is the airframe's 1000 km (`transport_plane_equipment_1`), as for a strategic bomber.
    assert_eq!(air_range_px(&w, AirWingType::Transport), air_range_px(&w, AirWingType::StrategicBomber));
    // Over a zone with enemy fighters nothing happens to them: no combat role, no losses.
    let pol = w.st.tags.iter().position(|t| t == "POL").unwrap() as u16;
    declare_war(&mut w, CountryId(ger), CountryId(pol));
    let zone = w.air.wings.last().unwrap().target_zone.unwrap();
    let hoisted = (0..w.st.states.len()).find(|&s| is_air_base_of(&w, s, CountryId(pol))).unwrap() as u16;
    let mut fighters = new_wing(&mut w, CountryId(pol), hoisted, AirWingType::Fighter, 100);
    fighters.target_zone = Some(zone);
    w.air.wings.push(fighters);
    w.pools.fighters[pol as usize] += 100;
    let held = wing_planes(&w, ger);
    for day in 0..5 {
        w.day = day;
        step_air(&mut w);
        aoww_core::testkit::scenarios::air_combat(&mut w);
    }
    assert_eq!((wing_planes(&w, ger), w.pools.transports[c]), (held, 120));
    // Disbanding returns the planes to the reserve.
    let id = w.air.wings.iter().rev().find(|x| x.owner == ger && x.wing_type == AirWingType::Transport).unwrap().id;
    let size = w.air.wings.iter().find(|x| x.id == id).unwrap().count as i32;
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(crate::sim::AirNavyCommand::DisbandAirWing { owner: CountryId(ger), wing_id: id })],
    );
    assert_eq!(crate::sim::air_navy::reserves(&w)[c].transports, size);
    assert_eq!(w.pools.transports[c], 120);
}

#[test]
fn transport_planes_script_effects_and_triggers_count_them() {
    let _backdrop = crate::testkit::synthetic_backdrop();
    let Some((mut w, ger)) = world() else { return };
    let c = ger as usize;
    let before = w.pools.transports[c];
    let effect = crate::pdx::parse("add_equipment = { type = transport_plane_equipment_1 amount = 30 }").0;
    crate::script::effect_dispatch::run_effects(&mut w, &crate::pdx::Script::from_block(&effect, &Default::default()), ger);
    assert_eq!(w.pools.transports[c], before + 30);
    assert_eq!(w.equipment.stockpiles[c][0], 15000, "the rifle stockpile is untouched");
    let (enough, too_many) = (
        format!("has_equipment = {{ type = transport amount = {} }}", before + 30),
        format!("has_equipment = {{ type = transport amount = {} }}", before + 31),
    );
    let check = crate::pdx::parse(&enough).0;
    assert_eq!(crate::script::conditions::trigger(&w, &crate::pdx::Script::from_block(&check, &Default::default()), ger), Some(true));
    let check = crate::pdx::parse(&too_many).0;
    assert_eq!(crate::script::conditions::trigger(&w, &crate::pdx::Script::from_block(&check, &Default::default()), ger), Some(false));
}

fn production_run(threads: usize, days: usize) -> Option<(u64, i32, Vec<i32>)> {
    let (mut w, ger) = world()?;
    let c = ger as usize;
    w.production.production_lines[c].clear(); // Reserve a real factory pool for transports.
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::AddProductionLine {
            owner: CountryId(ger),
            equipment_type: EquipmentType::Transport,
            factories: 6,
        })],
    );
    Some(rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
        let mut log = Vec::new();
        for _ in 0..days {
            crate::sim::world_day::step_day(&mut w);
            log.push(w.pools.transports[c]);
        }
        (crate::sim::world_day::checksum(&w), w.pools.transports[c], log)
    }))
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn transport_planes_real_map_production_is_identical_on_one_and_eight_threads() {
    // The one-worker and eight-worker runs each use their own pool.
    let [one, eight] = crate::testkit::per_thread_count([1, 8], |threads| production_run(threads, 25));
    let Some(one) = one else { return };
    assert_eq!(one, eight.unwrap());
    assert!(one.1 > 80, "the line really made transports: {}", one.1);
}
