//! Transport interception: real flights, physical conservation and saved outcomes.
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWing;
use aoww_core::sim::AirWingType;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::DivisionTemplate;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::FULL;
use aoww_core::sim::WarMode;
use aoww_core::sim::Wars;
use aoww_core::sim::WeatherCondition;
use aoww_core::sim::World;
use aoww_core::sim::equipment_designs;
use aoww_core::sim::lend_lease;
use aoww_core::sim::lend_lease::ship_cargo;
use aoww_core::testkit::scenarios::commit_transport_flight;
use aoww_core::testkit::scenarios::intercept_air_supply_transports;
use aoww_core::testkit::scenarios::transport_flight_batches;
#[cfg(test)]
use aoww_core::testkit::scenarios::transport_interception;
use aoww_core::testkit::scenarios::transport_interception_batches;
use aoww_core::testkit::steps::assign_aircraft_models;
use aoww_sim_economy::lend_lease_experience::note_lend_lease_origins;
use aoww_sim_naval_air::air_transport;
use std::sync::Arc;

fn fixture() -> (World, u32, u32, u32) {
    let data = aoww_core::testkit::grid_data(12, 6, &["GER", "POL"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 6, 0)), &data, WarMode::None, 1.0);
    w.air.wings.clear();
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.divisions.clear();
    w.equipment.named_inventory.divisions.clear();
    w.equipment.equipment_deficits.clear();
    w.pools.fuel.fill(1_000_000);
    w.state_grid.weather.fill(WeatherCondition::Clear);
    let st = Arc::make_mut(&mut w.st);
    st.num_air_zones = 1;
    st.prov_air_zone.fill(0);
    st.state_air_zone.fill(0);
    Arc::make_mut(&mut st.defines).air_damage_scale = 100.0;
    Arc::make_mut(&mut st.defines).air_supply_scale = 0.01;
    let mut wing = new_wing(&mut w, CountryId(0), 0, AirWingType::Transport, 100);
    let transport = wing.id;
    wing.mission = AirMission::AirSupply;
    wing.target_zone = Some(0);
    wing.days_in_zone = 30;
    wing.mission_efficiency = 100;
    w.air.wings.push(wing);
    w.pools.transports[0] = 150;
    let enemy_base =
        w.st.states.iter().enumerate().find(|(s, _)| aoww_core::sim::world_map_state::state_holder(&w, *s) == 1).unwrap().0 as u16;
    // Interception uses real funded fighter sorties, not raw wing counts.
    // Keep this fixture uncrowded and supply its two actual owned airports.
    for (owner, base) in [(0u16, 0u16), (1, enemy_base)] {
        w.buildings.state_air_base[base as usize] = 10;
        let province = aoww_core::sim::raids::setup::air_base_location(&w, base as usize).unwrap().province;
        w.logistics.airport_fuel_buffers.push(aoww_logistics::fuel::AirportFuelBuffer {
            owner,
            province,
            capacity_micro: 1_000_000_000_000,
            stored_micro: 1_000_000_000_000,
            transferred_micro: 1_000_000_000_000,
            last_refill_day: Some(w.day),
            ..Default::default()
        });
    }
    w.logistics.airport_fuel_buffers.sort_by_key(|r| (r.owner, r.province));
    let mut wing = new_wing(&mut w, CountryId(1), enemy_base, AirWingType::Fighter, 100);
    let fighter = wing.id;
    wing.mission = AirMission::Interception;
    wing.target_zone = Some(0);
    wing.days_in_zone = 30;
    wing.mission_efficiency = 100;
    w.air.wings.push(wing);
    w.pools.fighters[1] = 100;
    let division = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 4, DivisionKind::Infantry, 0);
    let id = division.id;
    w.divisions.push(division);
    w.wars.declare(0, 1);
    assert!(aoww_core::sim::air_operations::air_mission_assessment(&w, &w.air.wings[0]).sorties > 0);
    assert!(aoww_core::sim::air_operations::air_mission_assessment(&w, &w.air.wings[1]).sorties > 0);
    (w, transport, fighter, id)
}

use aoww_core::testkit::decode_world as decode;
use aoww_core::testkit::encode_world as encode;
use aoww_core::testkit::scenarios::advance_airborne_flights;
use aoww_core::testkit::scenarios::aircraft_batch_reaches;
use aoww_core::testkit::scenarios::aircraft_coverage_fraction;
use aoww_core::testkit::scenarios::paradrop_air_route_provinces;
use aoww_core::testkit::scenarios::paradrop_air_route_zones;
use aoww_core::testkit::scenarios::reconcile_carrier_air_wings;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_core::testkit::steps::new_wing;
use aoww_core::testkit::steps::service_source;
use aoww_core::testkit::steps::synchronize_aircraft_service;

fn synthetic_aircraft_equipment() -> Arc<aoww_core::equipment::EquipmentData> {
    static DATA: std::sync::OnceLock<Arc<aoww_core::equipment::EquipmentData>> = std::sync::OnceLock::new();
    DATA.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("aoww-transport-ledger-fixture-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("aircraft.txt");
        std::fs::write(
            &path,
            r#"
equipments = {
    transport_plane_equipment = { is_archetype = yes type = air_transport build_cost_ic = 38
        air_defence = 20 air_agility = 10 maximum_speed = 400 air_range = 10000 reliability = 0.8 }
    synthetic_transport_weak = { archetype = transport_plane_equipment air_defence = 1 }
    synthetic_transport_tough = { archetype = transport_plane_equipment air_defence = 10000 }
    synthetic_transport_short = { archetype = transport_plane_equipment air_range = 0 }
    synthetic_transport_long = { archetype = transport_plane_equipment }
    small_plane_airframe = { is_archetype = yes type = fighter build_cost_ic = 2
        air_attack = 1 air_defence = 10 air_agility = 20 maximum_speed = 500 air_range = 10000
        fuel_consumption = 0.1 }
    synthetic_fighter = { archetype = small_plane_airframe }
}
"#,
        )
        .unwrap();
        let data = Arc::new(aoww_core::equipment::load(&dir).unwrap());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
        data
    })
    .clone()
}

fn named_aircraft(w: &mut World, owner: u16, name: &str, equipment: &str, kind: EquipmentType, count: i64) -> u32 {
    if w.st.equipment.is_empty() {
        Arc::make_mut(&mut w.st).equipment = synthetic_aircraft_equipment();
    }
    let plan = w.st.equipment.resolve_design(equipment, None, &Default::default(), &Default::default()).unwrap();
    assert!(plan.complete && plan.ic_cost > 0);
    assert_eq!(w.st.equipment.kind_of(equipment), Some(kind));
    let id = w.equipment.next_design_id;
    w.equipment.next_design_id += 1;
    let d = equipment_designs::EquipmentDesign {
        id,
        version: id,
        name: name.into(),
        kind: Some(kind),
        ready: true,
        allow_without_tech: true,
        plan,
        ..Default::default()
    };
    w.equipment.equipment_designs[owner as usize].push(d);
    change_named_aircraft_stock(w, CountryId(owner), id, kind, count).unwrap();
    id
}

fn named_transport(w: &mut World, name: &str, equipment: &str) -> u32 {
    named_aircraft(w, 0, name, equipment, EquipmentType::Transport, 50)
}

#[test]
fn transport_named_player_assignment_uses_actual_batches_and_atomic_losses() {
    let (mut w, wing, fighter, _) = fixture();
    let weak = named_transport(&mut w, "Weak transport", "synthetic_transport_weak");
    let tough = named_transport(&mut w, "Armored transport", "synthetic_transport_tough");
    let interceptor = named_aircraft(&mut w, 1, "Funded interceptor", "synthetic_fighter", EquipmentType::Fighter, 100);
    assign_aircraft_models(&mut w, CountryId(1), fighter, &[(Some(interceptor), 100)]).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::AssignAircraftModels {
            owner: CountryId(0),
            wing_id: wing,
            batches: vec![(Some(weak), 50), (Some(tough), 50)],
        })],
    );
    let physical = *w.air.wings.iter().find(|a| a.id == wing).unwrap();
    let assignment = w.air.air_service.aircraft_service.wing_assignment(wing).unwrap();
    assert_eq!((assignment.batch_of(Some(weak)), assignment.batch_of(Some(tough))), (Some(50), Some(50)));
    assert!(
        !aoww_core::sim::aircraft_service::operations::aircraft_model_choices(&w, CountryId(0), wing).iter().any(|choice| choice.0 == weak),
        "the one-model GUI choice requires enough of that model to fill the whole wing"
    );
    change_named_aircraft_stock(&mut w, CountryId(0), weak, EquipmentType::Transport, 50).unwrap();
    assert!(
        aoww_core::sim::aircraft_service::operations::aircraft_model_choices(&w, CountryId(0), wing).iter().any(|choice| choice.0 == weak),
        "the same mixed wing can be fully re-equipped once the missing stock arrives"
    );
    let batches = transport_flight_batches(&w, &physical, 100, &[4]).unwrap();
    assert_eq!(batches.iter().map(|b| b.planes).sum::<u32>(), 100);
    assert_eq!(batches.iter().map(|b| b.stats.defence).collect::<Vec<_>>(), vec![1.0, 10_000.0]);
    assert!(aoww_core::sim::air_operations::air_mission_assessment(&w, w.air.wings.iter().find(|a| a.id == fighter).unwrap()).sorties > 0);
    assert_eq!(aoww_core::sim::aircraft_designs::aircraft_model_stat(&w, interceptor, AirMission::Interception, "air_agility"), Some(20.0));
    let flight = transport_interception_batches(&w, &physical, batches, &[0, 4], &[0], 100.0);
    let vulnerable = flight.batches.iter().find(|b| b.model == Some(weak)).unwrap().fighter_lost;
    let protected = flight.batches.iter().find(|b| b.model == Some(tough)).unwrap().fighter_lost;
    assert!(vulnerable > protected, "interception uses each flown model's defence");
    let lost = flight.outcome.sorties - flight.outcome.survived;
    let before = w.pools.transports[0];
    commit_transport_flight(&mut w, flight, air_transport::AIR_SUPPLY_MISSION_INDEX).unwrap();
    assert_eq!(w.pools.transports[0], before - lost as i32);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing).unwrap().batch_of(Some(tough)), Some(50 - protected));
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing).unwrap().batch_of(Some(weak)).unwrap_or(0), 50 - vulnerable);
    assert_eq!(aoww_core::sim::air_navy::reserves(&w)[0].transports, 200, "unused reserve never joins the flight");
    w.air.air_service.aircraft_service.check_invariants(&service_source(&w)).unwrap();
    let before = aoww_core::testkit::world_bytes(&w);
    let current = *w.air.wings.iter().find(|a| a.id == wing).unwrap();
    let repeat_batches = transport_flight_batches(&w, &current, 1, &[4]).unwrap();
    let repeat = transport_interception_batches(&w, &current, repeat_batches, &[0, 4], &[0], 100.0);
    assert!(
        commit_transport_flight(&mut w, repeat, air_transport::AIR_SUPPLY_MISSION_INDEX).is_err(),
        "a second same-day flight is refused as one transaction"
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "refusal leaves ledger, wing, national stock, fuel and sortie cache untouched");
}

#[test]
fn air_supply_interception_destroys_planes_and_reduces_delivery_once() {
    let (mut w, transport, _, _) = fixture();
    w.supply[4] = 0;
    aoww_core::testkit::scenarios::deliver_air_supply(&mut w);
    let s = w.logistics.transit.transport_sorties[0];
    assert_eq!((s.wing, s.sorties), (transport, 100));
    assert!(s.survived < s.sorties && s.disruption > 0);
    let lost = s.sorties - s.survived;
    assert_eq!(w.pools.transports[0], 150 - lost as i32);
    assert_eq!(w.air.wings.iter().find(|w| w.id == transport).unwrap().count, 100 - lost);
    assert_eq!(aoww_core::sim::air_navy::reserves(&w)[0].transports, 50, "reserve planes never fly or die");
    assert!(w.supply[4] > 0 && w.supply[4] < s.survived as i32, "disruption reduces the delivery of survivors, not only physical strength");
    let planes = w.pools.transports[0];
    w.supply[4] = 0;
    aoww_core::testkit::scenarios::deliver_air_supply(&mut w);
    assert_eq!(w.pools.transports[0], planes, "a repeated same-day supply calculation cannot shoot the flight twice");
    assert_eq!(w.logistics.transit.transport_sorties, vec![s]);
    assert_eq!(w.pools.fighters[1], 100, "unarmed transports do not retaliate or get counted in ordinary air combat");
}

#[test]
fn air_interception_requires_hostile_live_reachable_fighter_missions() {
    for mode in 0..7 {
        let (mut w, _, fighter, _) = fixture();
        let i = w.air.wings.iter().position(|w| w.id == fighter).unwrap();
        match mode {
            0 => w.wars = Wars::new(w.st.n_countries),
            1 => w.alive[1] = false,
            2 => w.air.wings[i].mission = AirMission::None,
            3 => w.air.wings[i].target_zone = Some(u16::MAX),
            4 => w.air.wings[i].base_state = u16::MAX,
            5 => w.air.wings[i].count = 0,
            _ => {
                // The fighter can cover its own end of a shared region, but
                // cannot reach any cell of the short German transport route.
                Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).naval_range_to_ingame_distance = 0.032;
            }
        }
        intercept_air_supply_transports(&mut w);
        assert_eq!(w.pools.transports[0], 150, "blocked hostile mode {mode}");
        assert!(w.logistics.transit.transport_sorties.iter().all(|s| s.survived == s.sorties && s.disruption == 0));
    }
}

#[test]
fn air_inactive_invalid_or_unreachable_transports_never_fly() {
    for mode in 0..5 {
        let (mut w, transport, _, _) = fixture();
        let i = w.air.wings.iter().position(|w| w.id == transport).unwrap();
        match mode {
            0 => w.air.wings[i].mission = AirMission::None,
            1 => w.air.wings[i].base_state = u16::MAX,
            2 => w.air.wings[i].target_zone = Some(u16::MAX),
            3 => w.air.wings[i].target_zone = None,
            _ => w.divisions.clear(),
        }
        let before = w.pools.transports.clone();
        intercept_air_supply_transports(&mut w);
        assert_eq!(w.pools.transports, before);
        assert!(w.logistics.transit.transport_sorties.is_empty());
    }
}

#[test]
fn air_supply_escorts_reduce_disruption_without_refunding_shootdowns() {
    let (mut w, transport, _, _) = fixture();
    let mut escort = new_wing(&mut w, CountryId(0), 0, AirWingType::Fighter, 500);
    escort.mission = AirMission::AirSuperiority;
    escort.target_zone = Some(0);
    escort.days_in_zone = 30;
    escort.mission_efficiency = 100;
    w.air.wings.push(escort);
    w.pools.fighters[0] = 500;
    intercept_air_supply_transports(&mut w);
    assert!(w.pools.transports[0] < 150, "cover cannot refund independently settled permanent aircraft losses");
    assert_eq!(w.logistics.transit.transport_sorties[0].disruption, 0);
    let (mut low, _, _, _) = fixture();
    low.air.wings.iter_mut().find(|w| w.id == transport).unwrap().mission_efficiency = 20;
    intercept_air_supply_transports(&mut low);
    let s = low.logistics.transit.transport_sorties[0];
    assert_eq!(s.sorties, 20);
    assert!(s.sorties - s.survived <= 20);
    assert!(low.pools.transports[0] >= 130, "nonflying planes cannot be lost");
}

#[test]
fn air_transport_disruption_detection_factor_changes_survivor_disruption_only() {
    let (mut normal, _, _, _) = fixture();
    let (mut no_detection, _, _, _) = fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut no_detection.st).defines).air_disruption_detection_factor = 0.0;
    intercept_air_supply_transports(&mut normal);
    intercept_air_supply_transports(&mut no_detection);
    let normal_sortie = normal.logistics.transit.transport_sorties[0];
    let no_detection_sortie = no_detection.logistics.transit.transport_sorties[0];
    assert!(normal_sortie.disruption > 0);
    assert!(
        no_detection_sortie.disruption <= normal_sortie.disruption,
        "zero detection multiplier removes the detection bonus, not native base disruption"
    );
    assert_eq!(normal_sortie.survived, no_detection_sortie.survived);
}

#[test]
fn air_transport_allied_escort_must_fight_the_interceptor() {
    let data = aoww_core::testkit::grid_data(12, 6, &["GER", "POL", "FRA"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 6, 0)), &data, WarMode::None, 1.0);
    w.air.wings.clear();
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.pools.fuel.fill(1_000_000);
    w.state_grid.weather.fill(WeatherCondition::Clear);
    let st = Arc::make_mut(&mut w.st);
    st.num_air_zones = 1;
    st.prov_air_zone.fill(0);
    st.state_air_zone.fill(0);
    Arc::make_mut(&mut st.defines).air_damage_scale = 100.0;
    let mut bases = Vec::new();
    for owner in 0..3u16 {
        let base =
            w.st.states
                .iter()
                .enumerate()
                .find(|(s, _)| aoww_core::sim::world_map_state::state_holder(&w, *s) == owner)
                .expect("each country owns a state")
                .0 as u16;
        w.buildings.state_air_base[base as usize] = 10;
        let province = aoww_core::sim::raids::setup::air_base_location(&w, base as usize).unwrap().province;
        w.logistics.airport_fuel_buffers.push(aoww_logistics::fuel::AirportFuelBuffer {
            owner,
            province,
            capacity_micro: 1_000_000_000_000,
            stored_micro: 1_000_000_000_000,
            transferred_micro: 1_000_000_000_000,
            ..Default::default()
        });
        bases.push(base);
    }
    w.logistics.airport_fuel_buffers.sort_by_key(|r| (r.owner, r.province));
    let mut transport = new_wing(&mut w, CountryId(0), bases[0], AirWingType::Transport, 100);
    transport.mission = AirMission::AirSupply;
    transport.target_zone = Some(0);
    transport.days_in_zone = 30;
    transport.mission_efficiency = 100;
    w.air.wings.push(transport);
    let mut interceptor = new_wing(&mut w, CountryId(1), bases[1], AirWingType::Fighter, 100);
    interceptor.mission = AirMission::Interception;
    interceptor.target_zone = Some(0);
    interceptor.days_in_zone = 30;
    interceptor.mission_efficiency = 100;
    w.air.wings.push(interceptor);
    let mut escort = new_wing(&mut w, CountryId(2), bases[2], AirWingType::Fighter, 500);
    w.pools.fighters[2] = 500;
    escort.mission = AirMission::AirSuperiority;
    escort.target_zone = Some(0);
    escort.days_in_zone = 30;
    escort.mission_efficiency = 100;
    w.air.wings.push(escort);
    w.wars.declare(0, 1);
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[2] = Some(0);
    assert!(w.air.wings.iter().all(|wing| aoww_core::sim::air_operations::air_mission_assessment(&w, wing).sorties > 0));
    let uncommitted = transport_interception(&w, &transport, 100, &[0, 4], &[0], 100.0);
    assert!(uncommitted.survived < 100 && uncommitted.disruption > 0);
    w.wars.declare(2, 1);
    let committed = transport_interception(&w, &transport, 100, &[0, 4], &[0], 100.0);
    assert_eq!(committed.survived, uncommitted.survived, "escort suppression does not refund a shoot-down");
    assert_eq!(committed.disruption, 0);
}

#[test]
fn air_transport_outcomes_are_independent_of_wing_input_order() {
    let (mut a, _, _, _) = fixture();
    let mut b = a.clone();
    b.air.wings.reverse();
    intercept_air_supply_transports(&mut a);
    intercept_air_supply_transports(&mut b);
    assert_eq!(a.pools.transports, b.pools.transports);
    assert_eq!(a.logistics.transit.transport_sorties, b.logistics.transit.transport_sorties);
}

fn drop_fixture() -> (World, u32, u32) {
    let (mut w, transport, fighter, division) = fixture();
    let units = Arc::make_mut(&mut Arc::make_mut(&mut w.st).unit_data);
    units.sub_units.insert(
        "paratrooper".into(),
        aoww_core::units_data::SubUnit {
            name: "paratrooper".into(),
            manpower: 10_000,
            weight: 1.0,
            can_be_parachuted: true,
            need: [("infantry_equipment".into(), 100)].into(),
            ..Default::default()
        },
    );
    let mut template = DivisionTemplate { name: "Cargo paras".into(), ..Default::default() };
    template.set_layout_cells(&[(0, 0, "paratrooper")], &w.st.unit_data).unwrap();
    w.training_state.templates[0].push(template);
    let tid = (w.training_state.templates[0].len() - 1) as u8;
    let d = w.divisions.iter_mut().find(|d| d.id == division).unwrap();
    d.template_id = tid;
    d.loc = 1;
    d.strength = FULL;
    let t = w.air.wings.iter_mut().find(|w| w.id == transport).unwrap();
    t.count = 300;
    t.mission = AirMission::None;
    t.target_zone = None;
    w.pools.transports[0] = 400;
    let e = w.air.wings.iter_mut().find(|w| w.id == fighter).unwrap();
    e.count = 30;
    e.mission = AirMission::AirSuperiority;
    w.pools.fighters[1] = 30;
    let mut escort = new_wing(&mut w, CountryId(0), 0, AirWingType::Fighter, 70);
    escort.mission = AirMission::AirSuperiority;
    escort.target_zone = Some(0);
    escort.days_in_zone = 30;
    escort.mission_efficiency = 100;
    w.air.wings.push(escort);
    w.pools.fighters[0] = 70;
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.paradrop_air_superiority_ratio = 0.7;
    d.parachute_penalty_randomness = 0.0;
    // A modded 223 planes a division (vanilla 45) leaves lifts the 70 escorts cannot cover.
    d.paradrop_plane_weight = 223.0;
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, aoww_core::sim::CountryId(0));
    assert!(
        aoww_core::sim::paradrop::paradrop_plan(&w, CountryId(0), division, 4).is_ok(),
        "the required superiority exists but not every lift is escorted"
    );
    (w, transport, division)
}

#[test]
fn air_paradrop_interception_resolves_before_landing_and_never_repeats() {
    let (mut w, transport, division) = drop_fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).air_damage_scale = 100_000.0;
    let plan = aoww_core::sim::paradrop::paradrop_plan(&w, CountryId(0), division, 4).unwrap();
    assert_eq!(plan.planes_needed, 223);
    let xp = w.air.experience[0];
    w.experience.branch_experience_carry[0][1] = 0;
    w.countries.country_mods[0].air_experience_factor = 0.25;
    let original = *w.divisions.iter().find(|d| d.id == division).unwrap();
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    let flight = w.air.airborne_runtime.flights[0].clone();
    assert_eq!(flight.wings.iter().flat_map(|w| &w.batches).map(|b| b.departed).sum::<u32>(), 223);
    assert!(flight.wings.iter().all(|w| w.phase == 0));
    assert_eq!(w.air.experience[0], xp, "reservation alone is not takeoff");
    assert_eq!(w.air.wings.iter().find(|w| w.id == transport).unwrap().count, 300);
    assert_eq!(w.divisions.iter().find(|d| d.id == division).unwrap().loc, original.loc);
    let reserved = aoww_core::sim::world_day::checksum(&w);
    advance_airborne_flights(&mut w, flight.started_hour);
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), reserved, "a reserved lift cannot depart early or be submitted twice");
    let mut finished_hour = None;
    for hour in flight.started_hour + 1..=flight.started_hour + 64 {
        w.day = (hour / 24) as u32;
        advance_airborne_flights(&mut w, hour);
        if w.air.airborne_runtime.history.iter().any(|h| h.id == flight.id) {
            finished_hour = Some(hour);
            break;
        }
        assert_eq!(w.divisions.iter().find(|d| d.id == division).unwrap().loc, original.loc);
    }
    let hour = finished_hour.expect("the fixture's physical flight must resolve within 64 hours");
    let outcome = w.air.airborne_runtime.history.iter().find(|h| h.id == flight.id).unwrap();
    assert_eq!((outcome.departed, outcome.delivered, outcome.result), (223, 0, 1));
    assert_eq!(outcome.finished_hour, hour);
    assert!(hour > flight.started_hour);
    assert!(w.logistics.transit.paradrops.iter().all(|p| p.division != division), "destroyed cargo never produces a landing");
    assert_eq!(
        w.air.experience[0] - xp,
        200,
        "accepted needed takeoffs retain country XP despite complete losses, capped by native daily field XP"
    );
    assert_eq!(w.experience.branch_experience_carry[0][1], 0);
    assert_eq!(w.air.wings.iter().find(|w| w.id == transport).unwrap().count, 77, "only the planes carrying this division are risked");
    assert_eq!(w.pools.transports[0], 177);
    assert_eq!(aoww_core::sim::air_navy::reserves(&w)[0].transports, 100);
    let d = *w.divisions.iter().find(|d| d.id == division).unwrap();
    assert_eq!(
        (d.loc, d.org, d.strength),
        (original.loc, original.org, 10),
        "destroyed cargo is charged at the source without a fictitious landing"
    );
    assert!(aoww_core::sim::equipment_readiness::division_equipment_held(&w, &d)[0] < 100);
    let checksum = aoww_core::sim::world_day::checksum(&w);
    advance_airborne_flights(&mut w, hour);
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum, "the busy lift cannot be rerun");
}

#[test]
fn air_paradrop_disruption_hurts_cargo_even_without_integer_plane_loss() {
    let (mut w, _, division) = drop_fixture();
    let defines = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    defines.air_damage_scale = 0.001;
    defines.air_disruption_factor = 1_000_000_000.0;
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    let flight = w.air.airborne_runtime.flights[0].clone();
    assert!(flight.wings.iter().all(|w| w.phase == 0 && w.disruption == 0));
    let source = w.divisions.iter().find(|d| d.id == division).unwrap().loc;
    assert_eq!(w.divisions.iter().find(|d| d.id == division).unwrap().strength, FULL);
    advance_airborne_flights(&mut w, flight.started_hour);
    assert_eq!(w.divisions.iter().find(|d| d.id == division).unwrap().loc, source);
    let mut arrival_hour = None;
    for hour in flight.started_hour + 1..=flight.started_hour + 64 {
        w.day = (hour / 24) as u32;
        advance_airborne_flights(&mut w, hour);
        let current = w
            .air
            .airborne_runtime
            .flights
            .iter()
            .find(|f| f.id == flight.id)
            .expect("surviving transports remain physical actors until their return");
        assert!(
            current.wings.iter().flat_map(|w| &w.batches).all(|b| b.survived == b.departed),
            "fractional hits need not destroy a whole plane"
        );
        if current.arrived {
            assert_eq!(current.arrival_hour, hour);
            assert!(current.wings.iter().all(|w| w.disruption == 1_000_000));
            assert_eq!(current.delivered, 0);
            arrival_hour = Some(hour);
            break;
        }
        assert_eq!(w.divisions.iter().find(|d| d.id == division).unwrap().loc, source);
    }
    let hour = arrival_hour.expect("the fixture's physical cargo must arrive within 64 hours");
    assert!(hour > flight.started_hour);
    let d = w.divisions.iter().find(|d| d.id == division).unwrap();
    assert_eq!(d.loc, 4);
    assert_eq!(d.strength, (FULL as f64 / 2.2).round() as i32);
    assert_eq!(w.logistics.transit.paradrops.iter().find(|p| p.division == division).unwrap().drop_hour as u64, hour);
    let landed = aoww_core::sim::world_day::checksum(&w);
    advance_airborne_flights(&mut w, hour);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), landed, "the same arrival hour cannot apply disruption twice");
}

#[test]
fn air_corrupt_saved_sorties_are_rejected() {
    let (mut w, _, _, _) = fixture();
    intercept_air_supply_transports(&mut w);
    for mode in 0..3 {
        let mut malformed = w.clone();
        match mode {
            0 => malformed.logistics.transit.transport_sorties.push(malformed.logistics.transit.transport_sorties[0]),
            1 => malformed.logistics.transit.transport_sorties[0].survived = 101,
            _ => malformed.logistics.transit.transport_sorties[0].disruption = 1_000_001,
        }
        let bytes = encode(&malformed).unwrap();
        let (mut loaded, _, _, _) = fixture();
        assert!(decode(&mut loaded, bytes).unwrap_err().contains("transport sortie"));
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn air_real_data_transport_stats_and_interception_parameters() {
    let Some((w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let d = &w.st.defines;
    assert_eq!(d.air_interception_distance_scale, 50.0);
    assert!((d.air_interception_damage_scale - 0.3).abs() < 1e-6);
    assert_eq!(d.air_disruption_factor, 4.0);
    assert_eq!(
        (d.air_combat_final_damage_scale, d.air_combat_final_damage_planes, d.air_combat_final_damage_planes_factor),
        (0.015, 50.0, 0.1)
    );
    assert_eq!((d.air_escort_speed_factor, d.air_escort_agility_factor, d.air_escort_attack_factor), (1.0, 1.0, 1.0));
    assert_eq!(
        (
            d.air_disruption_factor_carrier,
            d.air_disruption_speed_factor,
            d.air_disruption_agility_factor,
            d.air_disruption_attack_factor,
            d.air_disruption_detection_factor
        ),
        (6.0, 1.0, 0.0, 0.0, 1.0)
    );
    assert_eq!(
        (d.air_disruption_defence_defence_factor, d.air_disruption_defence_speed_factor, d.air_disruption_defence_attack_factor),
        (0.5, 1.0, 0.5)
    );
    assert_eq!((d.parachute_failed_equipment_div, d.parachute_failed_manpower_div, d.parachute_failed_strength_div), (50.0, 100.0, 10.0));
    assert_eq!(
        (d.parachute_disrupted_equipment_div, d.parachute_disrupted_manpower_div, d.parachute_disrupted_strength_div),
        (1.5, 1.9, 2.2)
    );
    assert!((d.parachute_penalty_randomness - 0.1).abs() < 1e-6);
    assert_eq!(d.parachute_disrupted_aa_penalty, 1.0);
    let ger = data.tag("GER").unwrap();
    let (name, stats) =
        w.st.equipment.aircraft.representative_model(&w.st.tech, &w.research.researched[ger as usize], AirWingType::Transport).unwrap();
    assert!(name.starts_with("transport_plane_equipment_"));
    assert_eq!((stats.attack, stats.defence, stats.agility), (0.0, 20.0, 10.0));
    assert!(stats.speed >= 400.0 && stats.speed <= 480.0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn air_real_data_actual_transport_flight_and_saved_loss_continuation() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    let transport = *w.air.wings.iter().find(|w| w.owner == ger && w.wing_type == AirWingType::Transport).unwrap();
    let original_assignment =
        w.air.air_service.aircraft_service.wing_assignment(transport.id).expect("the OOB's actual model is already materialized").clone();
    assert_eq!((original_assignment.total(), original_assignment.anonymous), (transport.count, 0));
    assert_eq!(original_assignment.named.len(), 1, "the original transport wing is homogeneous");
    let model = *original_assignment.named.keys().next().unwrap();
    assert_eq!(aoww_core::sim::equipment_inventory::equipment_design_any(&w, model).unwrap().plan.equipment, "transport_plane_equipment_1");
    let opponent = *w
        .air
        .wings
        .iter()
        .find(|wing| {
            wing.owner == pol
                && wing.wing_type == AirWingType::Fighter
                && w.air.air_service.aircraft_service.wing_assignment(wing.id).is_some_and(|row| !row.named.is_empty())
        })
        .unwrap();
    let fighter_model = *w.air.air_service.aircraft_service.wing_assignment(opponent.id).unwrap().named.keys().next().unwrap();
    let base = transport.base_state;
    let (enemy_base, target) =
        w.st.states
            .iter()
            .enumerate()
            .filter(|(s, _)| aoww_core::sim::world_map_state::state_holder(&w, *s) == pol && w.buildings.state_air_base[*s] > 0)
            .find_map(|(s, _)| {
                (0..w.controller.len())
                    .find(|&p| {
                        w.controller[p] == ger
                            && w.st.is_land(p)
                            && aircraft_batch_reaches(&w, &transport, Some(model), p)
                            && aircraft_batch_reaches(&w, &AirWing { base_state: s as u16, ..opponent }, Some(fighter_model), p)
                            && aoww_core::sim::paradrop::paradrop_km(&w, base, p).is_some_and(|km| km > 100.0)
                    })
                    .map(|p| (s as u16, p as u32))
            })
            .expect("a real German transport destination within Polish fighter range");
    let zone = w.st.prov_air_zone[target as usize];
    w.air.wings.clear();
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    // Removing historical wings also retires their deck bindings before a full save.
    reconcile_carrier_air_wings(&mut w);
    w.divisions.clear();
    w.equipment.named_inventory.divisions.clear();
    w.equipment.equipment_deficits.clear();
    let mut transport = transport;
    transport.mission = AirMission::AirSupply;
    transport.target_zone = Some(zone);
    transport.days_in_zone = 30;
    transport.mission_efficiency = 100;
    let count = transport.count;
    let id = transport.id;
    w.air.wings.push(transport);
    // One native-size fighter wing, funded by a known original physical
    // model rather than an oversized anonymous unit or representative fit.
    change_named_aircraft_stock(&mut w, CountryId(pol), fighter_model, EquipmentType::Fighter, 100).unwrap();
    let mut fighter = new_wing(&mut w, CountryId(pol), enemy_base, AirWingType::Fighter, 100);
    fighter.mission = AirMission::Interception;
    fighter.target_zone = Some(zone);
    fighter.days_in_zone = 90;
    fighter.mission_efficiency = 100;
    let fighter_id = fighter.id;
    w.air.wings.push(fighter);
    assign_aircraft_models(&mut w, CountryId(pol), fighter_id, &[(Some(fighter_model), 100)]).unwrap();
    w.pools.transports[ger as usize] = count as i32 + 20;
    w.pools.fuel[ger as usize] = 1_000_000;
    w.pools.fuel[pol as usize] = 1_000_000;
    // This interception witness starts with a funded operational enemy
    // airport. Transfer fixture fuel into its actual local store; national
    // fuel alone cannot fund sorties from a land base.
    let province = aoww_core::sim::raids::setup::air_base_location(&w, enemy_base as usize).unwrap().province;
    let deposit = 100_000_000_000u64;
    w.pools.fuel[pol as usize] -= (deposit / 1_000_000) as i64;
    if let Some(buffer) = w.logistics.airport_fuel_buffers.iter_mut().find(|r| r.owner == pol && r.province == province) {
        buffer.stored_micro += deposit;
        buffer.transferred_micro += deposit;
        buffer.capacity_micro = buffer.capacity_micro.max(buffer.stored_micro);
        buffer.last_refill_day = Some(w.day);
    } else {
        w.logistics.airport_fuel_buffers.push(aoww_logistics::fuel::AirportFuelBuffer {
            owner: pol,
            province,
            capacity_micro: deposit,
            stored_micro: deposit,
            transferred_micro: deposit,
            last_refill_day: Some(w.day),
            ..Default::default()
        });
    }
    w.logistics.airport_fuel_buffers.sort_by_key(|r| (r.owner, r.province));
    synchronize_aircraft_service(&mut w).unwrap();
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w.wars.declare(ger, pol);
    let div = aoww_core::testkit::equipment::new_division(&mut w, CountryId(ger), target, DivisionKind::Infantry, 0);
    w.divisions.push(div);
    // Two actual fighter sorties produce E[loss]=0.0012825*scale here.
    // The test accelerator (the aircraft attack stats are already multiplied by AIR_ATTACK_FACTOR) gives 1 or 2 losses, leaving the original flight alive.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).air_damage_scale = 10.0;
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(id), Some(&original_assignment));
    let fighter = w.air.wings.iter().find(|wing| wing.id == fighter_id).unwrap();
    let fighter_assessment = aoww_core::sim::air_operations::air_mission_assessment(&w, fighter);
    assert!(fighter_assessment.sorties > 0, "the actual fighter flight is funded and reachable: {fighter_assessment:?}");
    let fighter_batches = w
        .air
        .air_service
        .aircraft_service
        .wing_sortie_batches(&service_source(&w), pol, fighter_id, fighter_assessment.sorties, fighter_assessment.efficiency)
        .expect("the actual interception sortie count must resolve into original model batches");
    assert!(
        fighter_batches.iter().any(|b| b.planes > 0 && b.stats.attack > 0.0),
        "the original interception batches must be armed: {fighter_batches:?}"
    );
    let transport = w.air.wings.iter().find(|wing| wing.id == id).unwrap();
    let transport_assessment = aoww_core::sim::air_operations::air_mission_assessment(&w, transport);
    let route = paradrop_air_route_provinces(&w, base, target as usize).unwrap();
    let zones = paradrop_air_route_zones(&w, base, target as usize).unwrap();
    assert!(
        route.iter().any(|&p| w.st.prov_air_zone[p] == zone && aircraft_coverage_fraction(&w, fighter, p) > 0.0),
        "the actual fighter must cover the transport route in its assigned zone"
    );
    let transport_batches = transport_flight_batches(&w, transport, transport_assessment.sorties, &[target as usize]).unwrap();
    let transport_stats: Vec<_> = transport_batches.iter().map(|b| (b.model, b.planes, b.stats)).collect();
    let distance = aoww_core::sim::paradrop::paradrop_km(&w, base, target as usize).unwrap() as f64
        * w.st.defines.naval_range_to_ingame_distance as f64;
    let witness = format!(
        "base={base}, enemy_base={enemy_base}, target={target}, zone={zone}, route_zones={zones:?}, distance={distance}, fighter={fighter_assessment:?}, fighter_batches={fighter_batches:?}, transport={transport_assessment:?}, transport_batches={transport_stats:?}"
    );
    assert!(transport_assessment.sorties > 1, "the flight must permit a partial-loss witness: {witness}");
    intercept_air_supply_transports(&mut w);
    let s = *w.logistics.transit.transport_sorties.iter().find(|s| s.wing == id).unwrap();
    assert!(s.survived < s.sorties, "the actual flight must lose aircraft: outcome={s:?}; {witness}");
    assert!(s.survived > 0, "the loss witness must leave aircraft for disruption and continuation: outcome={s:?}; {witness}");
    assert!(s.disruption > 0, "the surviving flight must be disrupted: outcome={s:?}; {witness}");
    assert_eq!(w.pools.transports[ger as usize], count as i32 + 20 - (s.sorties - s.survived) as i32);
    assert_eq!(aoww_core::sim::air_navy::reserves(&w)[ger as usize].transports, 20);
    let assigned = w.air.air_service.aircraft_service.wing_assignment(id).unwrap().clone();
    let surviving = w.air.wings.iter().find(|a| a.id == id).unwrap().count;
    assert_eq!((assigned.total(), assigned.anonymous), (surviving, 0));
    assert_eq!(
        assigned.batch_of(Some(model)),
        Some(surviving),
        "interception removes planes from their original named model, not an invented anonymous pool"
    );
    assert_eq!(assigned.named.len(), 1);
    let bytes = encode(&w).unwrap();
    let mut loaded = w.clone();
    decode(&mut loaded, bytes).unwrap();
    assert_eq!(
        loaded.air.air_service.aircraft_service.wing_assignment(id),
        Some(&assigned),
        "current-format reload preserves original aircraft model identity"
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&loaded));
    intercept_air_supply_transports(&mut loaded);
    assert_eq!(w.pools.transports, loaded.pools.transports, "save reload cannot charge the flight again");
    w.day += 1;
    loaded.day += 1;
    intercept_air_supply_transports(&mut w);
    intercept_air_supply_transports(&mut loaded);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&loaded));
}

fn lease_fighter_fixture() -> (World, u32) {
    let (mut w, _, enemy, _) = fixture();
    let mut own = new_wing(&mut w, CountryId(0), 0, AirWingType::Fighter, 100);
    own.mission = AirMission::AirSuperiority;
    own.target_zone = Some(0);
    own.days_in_zone = 30;
    own.mission_efficiency = 100;
    w.air.wings.push(own);
    w.pools.fighters[0] = 100;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).air_damage_scale = 1.0;
    note_lend_lease_origins(&mut w, CountryId(0), CountryId(1), &[(EquipmentType::Fighter as u8, 100)]);
    (w, enemy)
}

#[test]
fn air_ll_actual_anonymous_combat_awards_pre_loss_exposure_once() {
    let (mut w, _) = lease_fighter_fixture();
    aoww_core::testkit::scenarios::air_combat(&mut w);
    assert_eq!(w.air.experience[0], 1, "100 fighting planes × .0004 × .7 × .5 award .014 XP; only .01 is whole cents");
    assert_eq!(w.air.experience[1], 0);
    assert_eq!(w.commerce.lend_lease.lend_lease_origins[0].origins[0].carry, 4_000);
    w.day += 1;
    aoww_core::testkit::scenarios::air_combat(&mut w);
    assert_eq!(w.air.experience[0], 2, "the next battle keeps the fractional donor experience");
    assert!(w.commerce.lend_lease.lend_lease_origins[0].origins[0].carry > 0);
}

#[test]
fn air_ll_peace_standby_invalid_flight_and_no_enemy_do_not_award() {
    for mode in 0..5 {
        let (mut w, enemy) = lease_fighter_fixture();
        let i = w.air.wings.iter().position(|w| w.id == enemy).unwrap();
        match mode {
            0 => w.wars = Wars::new(w.st.n_countries),
            1 => w.air.wings[i].mission = AirMission::None,
            2 => w.air.wings[i].base_state = u16::MAX,
            3 => w.air.wings[i].target_zone = None,
            _ => w.air.wings.retain(|w| w.owner != 0 || w.wing_type != AirWingType::Fighter),
        }
        aoww_core::testkit::scenarios::air_combat(&mut w);
        assert_eq!(w.air.experience[0], 0, "no actual bilateral flight in mode {mode}");
    }
}

#[test]
fn air_ll_model_combat_awards_only_once_and_rejects_invalid_batches() {
    let (mut w, enemy) = lease_fighter_fixture();
    let wing = *w.air.wings.iter().find(|w| w.id == enemy).unwrap();
    w.air.wings.retain(|w| w.id != enemy);
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.pools.fighters[1] = 0;
    w.equipment.equipment_designs[1].push(aoww_core::sim::equipment_designs::EquipmentDesign {
        id: 997,
        name: "Lease fighter".into(),
        kind: Some(EquipmentType::Fighter),
        ready: true,
        plan: aoww_core::equipment::DesignPlan {
            stats: [
                ("air_attack", 10.0),
                ("air_defence", 10.0),
                ("air_agility", 50.0),
                ("maximum_speed", 500.0),
                ("air_range", 10_000.0),
                ("fuel_consumption", 0.0),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect(),
            ..Default::default()
        },
        ..Default::default()
    });
    // A domestic named model must not borrow the older anonymous donor pool.
    // The positive counterfactual sends actual sender-owned planes through the
    // same cargo draw/landing producer used by a lend-lease delivery.
    let mut delivered = w.clone();
    let design = delivered.equipment.equipment_designs[1].pop().unwrap();
    assert_eq!(design.id, 997);
    delivered.equipment.equipment_designs[0].push(design);
    let wars = delivered.wars.clone();
    delivered.wars = Wars::new(delivered.st.n_countries);
    let sender_before = delivered.pools.fighters[0];
    change_named_aircraft_stock(&mut delivered, CountryId(0), 997, EquipmentType::Fighter, 100).unwrap();
    let mut cargo = lend_lease::Cargo::default();
    cargo.planes[0] = 100;
    cargo.aircraft_models.0.insert(997, 100);
    ship_cargo(&mut delivered, 0, 1, cargo, None, 0);
    assert_eq!(delivered.pools.fighters[0], sender_before, "delivery draws the sender's 100 new physical planes");
    assert_eq!(delivered.pools.fighters[1], 100, "the receiver obtains exactly the sent planes");
    delivered.wars = wars;
    delivered.air.wings.push(wing);
    synchronize_aircraft_service(&mut delivered).unwrap();
    assign_aircraft_models(&mut delivered, CountryId(1), enemy, &[(Some(997), 100)]).unwrap();
    assert_eq!(delivered.air.air_service.aircraft_service.wing_origins(enemy), vec![(997, 0, 100)]);
    change_named_aircraft_stock(&mut w, CountryId(1), 997, EquipmentType::Fighter, 100).unwrap();
    w.air.wings.push(wing);
    synchronize_aircraft_service(&mut w).unwrap();
    assign_aircraft_models(&mut w, CountryId(1), enemy, &[(Some(997), 100)]).unwrap();
    let mut invalid = w.clone();
    invalid.equipment.equipment_designs[1][0].plan.stats.remove("air_defence");
    // An additional valid enemy wing could fight the valid German wing in
    // this very same zone. The invalid named batch must still reject the
    // entire model settlement, rather than earning XP via the other pair.
    let enemy_base = invalid.air.wings.iter().find(|w| w.id == enemy).unwrap().base_state;
    let mut sibling = new_wing(&mut invalid, CountryId(1), enemy_base, AirWingType::Fighter, 100);
    sibling.mission = AirMission::Interception;
    sibling.target_zone = Some(0);
    sibling.days_in_zone = 30;
    sibling.mission_efficiency = 100;
    invalid.air.wings.push(sibling);
    invalid.pools.fighters[1] += 100;
    aoww_core::testkit::scenarios::air_combat(&mut invalid);
    assert_eq!(invalid.air.experience[0], 0, "a refused model battle earns no donor XP");
    aoww_core::testkit::scenarios::air_combat(&mut w);
    assert_eq!(w.air.experience[0], 0, "domestic named aircraft do not use an anonymous lend-lease estimate");
    assert_eq!(w.commerce.lend_lease.lend_lease_origins[0].origins[0].carry, 0);
    aoww_core::testkit::scenarios::air_combat(&mut delivered);
    assert_eq!(delivered.air.experience[0], 1, "model and anonymous paths cannot both award this wing");
    assert_eq!(
        delivered
            .commerce
            .lend_lease
            .named_lend_lease_xp_carry
            .iter()
            .find(|r| r.sender == 0 && r.kind == EquipmentType::Fighter as u8)
            .unwrap()
            .carry,
        4_000
    );
    assert_eq!(
        delivered.commerce.lend_lease.lend_lease_origins[0].origins[0].carry, 0,
        "actual named provenance is excluded from the aggregate pool"
    );
}
