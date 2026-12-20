//! v159 actual transport eligibility, costs, weather and cargo conservation.
//! Synthetic expectations isolate consumed native inputs; AA composition is an estimate.
use aoww_core::save::Bin;
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWingType;
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::Division;
use aoww_core::sim::DivisionKind;
use aoww_core::sim::DivisionTemplate;
use aoww_core::sim::FULL;
use aoww_core::sim::WarMode;
use aoww_core::sim::WeatherCondition;
use aoww_core::sim::World;
use aoww_core::sim::paradrop::ParaDrop;
use aoww_core::testkit::scenarios::advance_air_invasion_preparation;
use aoww_core::testkit::scenarios::advance_airborne_flights;
use aoww_core::testkit::scenarios::apply_paradrop_cargo_damage;
use aoww_core::testkit::scenarios::designate_airborne_transports;
use aoww_core::testkit::scenarios::paradrop_modifiers;
use aoww_core::testkit::scenarios::prospective_airborne_flight;
use aoww_core::testkit::scenarios::state_paradrops;
use aoww_core::testkit::scenarios::step_air;
use aoww_core::testkit::scenarios::tick_paradrops;
use aoww_core::testkit::scenarios::transport_fuel_cost_for;
use aoww_core::testkit::steps::new_wing;
use aoww_sim_naval_air::air_transport;
use aoww_sim_naval_air::paradrop::paradrop_planes_needed;
use aoww_types::ParadropError;
use std::sync::Arc;

fn fixture() -> (World, u32, u32) {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.air.wings.clear();
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.divisions.clear();
    w.equipment.named_inventory.divisions.clear();
    w.equipment.equipment_deficits.clear();
    w.pools.fuel.fill(100_000);
    w.experience.command_power.fill(10_000);
    w.countries.country_mods.fill(Default::default());
    w.state_grid.weather.fill(WeatherCondition::Clear);
    let st = Arc::make_mut(&mut w.st);
    st.num_air_zones = 1;
    st.prov_air_zone.fill(0);
    st.state_air_zone.fill(0);
    let airport_state = st.states[0].id;
    let map = Arc::get_mut(&mut st.map).expect("fresh synthetic map");
    map.air_bases.insert(airport_state, aoww_core::map::AirBaseLocation { province: 2, position: map.centroid[2] });
    Arc::make_mut(&mut st.unit_data).sub_units.insert(
        "paratrooper".into(),
        aoww_core::units_data::SubUnit {
            name: "paratrooper".into(),
            can_be_parachuted: true,
            manpower: 2_000,
            weight: 1.0,
            supply_consumption: 1.0,
            max_strength: 25.0,
            max_organisation: 60.0,
            default_morale: 0.3,
            combat_width: 2.0,
            need: [("infantry_equipment".into(), 100)].into(),
            ..Default::default()
        },
    );
    let mut template = DivisionTemplate { name: "Actual lift".into(), ..Default::default() };
    template.set_layout_cells(&[(0, 0, "paratrooper")], &w.st.unit_data).unwrap();
    w.training_state.templates[0].push(template);
    let tid = (w.training_state.templates[0].len() - 1) as u8;
    let mut div = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), 4, DivisionKind::Infantry, tid);
    div.org = FULL;
    div.strength = FULL;
    let id = div.id;
    w.divisions.push(div);
    aoww_core::testkit::equipment::refresh_template_combat_of(&mut w, aoww_core::sim::CountryId(0));
    w.buildings.state_air_base[0] = 10;
    let mut wing = new_wing(&mut w, CountryId(0), 0, AirWingType::Transport, 100);
    wing.days_in_zone = 30;
    wing.mission_efficiency = 100;
    let transport = wing.id;
    w.air.wings.push(wing);
    w.pools.transports[0] = 150;
    (w, transport, id)
}

#[test]
fn target_state_modifiers_change_real_lift_and_unknown_gates_freeze_preparation() {
    let (mut w, _, division) = fixture();
    let state = aoww_core::sim::world_map_state::state_of_province(&w, 4).unwrap();
    let script = |text: &str| aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse(text).0, &Default::default());
    w.state_grid.state_dynamic_mods[state].insert("target_drop".into());
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).visibility.dynamic_modifiers.insert(
        "target_drop".into(),
        script("enable = { always = yes } paratrooper_weight_factor = 1 paradrop_organization_factor = 0.5 air_invasion_preparation = 1"),
    );
    let plan = aoww_core::sim::paradrop::paradrop_plan(&w, CountryId(0), division, 4).unwrap();
    assert_eq!(plan.planes_needed, 90, "actual target state doubles native 45 transport weight");
    let id = aoww_core::sim::paradrop::create_air_invasion(&mut w, CountryId(0), 4, &[division]).unwrap();
    advance_air_invasion_preparation(&mut w, 2);
    let progress = w.air.invasions.iter().find(|p| p.id == id).unwrap().clock.work;
    assert_eq!(progress, 1_000_000, "two hours at double preparation time earn one base hour");
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert("target_drop".into(), script("enable = { unknown_drop_gate = yes } paratrooper_weight_factor = 1"));
    let fuel = w.pools.fuel[0];
    let cp = w.experience.command_power[0];
    assert_eq!(
        aoww_core::sim::paradrop::paradrop_plan_reserved(&w, CountryId(0), division, 4, &Default::default()).unwrap_err(),
        ParadropError::UnresolvedTargetModifiers
    );
    advance_air_invasion_preparation(&mut w, 3);
    assert_eq!(w.air.invasions[0].clock.work, progress, "unknown expression freezes new work without repricing history");
    assert_eq!((w.pools.fuel[0], w.experience.command_power[0]), (fuel, cp));
}

#[test]
fn designated_transport_wings_are_saved_and_never_replaced_by_automatic_candidates() {
    let (mut w, _first, division) = fixture();
    let mut second = new_wing(&mut w, CountryId(0), 0, AirWingType::Transport, 100);
    second.days_in_zone = 30;
    let chosen = second.id;
    w.air.wings.push(second);
    let plan = aoww_core::sim::paradrop::create_air_invasion(&mut w, CountryId(0), 4, &[division]).unwrap();
    designate_airborne_transports(&mut w, CountryId(0), plan, &[chosen, chosen]).unwrap();
    assert_eq!(w.air.invasions[0].selected_wings, vec![chosen]);
    w.air.wings.iter_mut().find(|a| a.id == chosen).unwrap().mission = AirMission::AirSupply;
    let mut current = Bin::writer();
    current.header(&mut aoww_core::save::Header::default());
    state_paradrops(&mut w, &mut current);
    let mut loaded = w.clone();
    loaded.air.invasions.clear();
    let mut reader = Bin::reader(current.written().unwrap());
    reader.header(&mut aoww_core::save::Header::default());
    state_paradrops(&mut loaded, &mut reader);
    reader.done().unwrap();
    assert_eq!(loaded.air.invasions, w.air.invasions);
}

fn supply(w: &mut World, id: u32) {
    let wing = w.air.wings.iter_mut().find(|w| w.id == id).unwrap();
    wing.mission = AirMission::AirSupply;
    wing.target_zone = Some(0);
    w.supply.fill(0);
}

// v165 reserves planes and route fuel at launch; cargo lands only after the
// real per-hour flight events. Bound the witness by the actual physical paths,
// not an extra summary day or a long simulation.
fn arrive(w: &mut World, division: u32) -> ParaDrop {
    let flight = w
        .air
        .airborne_runtime
        .flights
        .iter()
        .find(|f| f.division == division)
        .expect("command reserves a physical airborne flight")
        .clone();
    assert!(!flight.arrived);
    assert!(!w.logistics.transit.paradrops.iter().any(|p| p.division == division));
    let hours = flight
        .wings
        .iter()
        .map(|a| {
            let speed = a.batches.iter().map(|b| b.speed_mm_per_hour).min().unwrap();
            a.outbound.length_mm.iter().map(|&d| d.div_ceil(speed)).sum::<u64>() + 1
        })
        .max()
        .unwrap();
    for hour in flight.started_hour + 1..=flight.started_hour + hours {
        w.day = (hour / 24) as u32;
        w.event_queue.script_military_hour = Some(hour);
        advance_airborne_flights(w, hour);
        if let Some(drop) = w.logistics.transit.paradrops.iter().find(|p| p.division == division).copied() {
            assert_eq!(drop.drop_hour, hour as u32);
            return drop;
        }
    }
    panic!("physical path did not deliver cargo within its actual travel budget");
}

fn return_home(w: &mut World, division: u32) {
    let Some(flight) = w.air.airborne_runtime.flights.iter().find(|f| f.division == division).cloned() else {
        // A drop directly onto the actual airport has a zero-length return:
        // its permanent return event can settle in the arrival hour itself.
        let outcome = w.air.airborne_runtime.history.iter().find(|h| h.division == division).unwrap();
        assert_eq!(outcome.result, 0);
        assert_eq!(outcome.delivered, outcome.departed);
        return;
    };
    let hours = flight
        .wings
        .iter()
        .map(|a| {
            let speed = a.batches.iter().map(|b| b.speed_mm_per_hour).min().unwrap();
            a.return_path.length_mm.iter().map(|&d| d.div_ceil(speed)).sum::<u64>() + 1
        })
        .max()
        .unwrap();
    for hour in flight.last_hour + 1..=flight.last_hour + hours {
        w.day = (hour / 24) as u32;
        w.event_queue.script_military_hour = Some(hour);
        advance_airborne_flights(w, hour);
        if !w.air.airborne_runtime.flights.iter().any(|f| f.id == flight.id) {
            let outcome = w.air.airborne_runtime.history.iter().find(|h| h.id == flight.id).unwrap();
            assert_eq!(
                (outcome.result, outcome.departed, outcome.delivered),
                (
                    0,
                    flight.wings.iter().flat_map(|a| &a.batches).map(|b| b.departed).sum(),
                    flight.wings.iter().flat_map(|a| &a.batches).map(|b| b.survived).sum()
                )
            );
            return;
        }
    }
    panic!("physical lift did not return within its actual travel budget");
}

#[test]
fn transport_weather_controls_actual_departures_and_is_not_applied_to_survivors_twice() {
    let (mut w, wing, _) = fixture();
    supply(&mut w, wing);
    w.state_grid.weather.fill(WeatherCondition::MonsoonRain);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).air_rain_efficiency = 0.5;
    let assessment = aoww_core::sim::air_operations::air_mission_assessment(&w, &w.air.wings[0]);
    assert_eq!(assessment.sorties, 50);
    let fuel = w.pools.fuel[0];
    let burn = transport_fuel_cost_for(&w, CountryId(0), 50, air_transport::AIR_SUPPLY_MISSION_INDEX);
    aoww_core::testkit::scenarios::deliver_air_supply(&mut w);
    assert_eq!((w.logistics.transit.transport_sorties[0].sorties, w.logistics.transit.transport_sorties[0].survived), (50, 50));
    assert_eq!(w.pools.fuel[0], fuel - burn);
    assert_eq!(w.air.supply_drops.iter().map(|d| d.supply).sum::<i32>(), 50, "weather halves cargo once");
    // Production always rebuilds ground supply before this step; the fixture's
    // rebuilt baseline is zero. The saved drop is then only reapplied.
    let bytes = aoww_core::testkit::world_bytes(&w);
    w.supply.fill(0);
    aoww_core::testkit::scenarios::deliver_air_supply(&mut w);
    assert_eq!(aoww_core::testkit::world_bytes(&w), bytes, "one saved flight cannot fly or debit again");
}

#[test]
fn zero_weather_efficiency_flies_nothing_and_charges_nothing() {
    let (mut w, wing, _) = fixture();
    supply(&mut w, wing);
    w.state_grid.weather.fill(WeatherCondition::DeepSnow);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).air_blizzard_efficiency = 0.0;
    let fuel = w.pools.fuel[0];
    aoww_core::testkit::scenarios::deliver_air_supply(&mut w);
    assert!(w.logistics.transit.transport_sorties.is_empty() && w.air.supply_drops.is_empty());
    assert_eq!((w.pools.fuel[0], w.pools.transports[0], w.air.wings[0].count), (fuel, 150, 100));
}

#[test]
fn country_fuel_modifier_is_rechecked_by_para_preview_and_debited_by_the_actual_flight() {
    let (mut w, _, division) = fixture();
    let plan = aoww_core::sim::paradrop::paradrop_plan(&w, CountryId(0), division, 4).unwrap();
    let normal = prospective_airborne_flight(&w, CountryId(0), division, 4, &plan).unwrap().fuel_paid;
    w.countries.country_mods[0].air_fuel_consumption_factor = 1.0;
    let doubled = prospective_airborne_flight(&w, CountryId(0), division, 4, &plan).unwrap().fuel_paid;
    assert!(doubled > normal);
    w.pools.fuel[0] = normal;
    let bytes = aoww_core::testkit::world_bytes(&w);
    assert_eq!(aoww_core::sim::paradrop::paradrop_plan(&w, CountryId(0), division, 4).unwrap_err().to_string(), "空降任务燃油不足");
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), bytes, "unfunded lift is atomic");
    w.pools.fuel[0] = doubled;
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    assert_eq!(w.pools.fuel[0], 0);
    assert_eq!(w.air.airborne_runtime.flights[0].wings.iter().flat_map(|a| &a.batches).map(|b| b.departed).sum::<u32>(), 45);
    arrive(&mut w, division);
    return_home(&mut w, division);
    assert!(w.pools.fuel[0] <= doubled, "only unburned prepaid route fuel may return");
    assert_eq!(w.pools.transports[0], 150, "no enemy means all planes return intact");
}

#[test]
fn lost_actual_airport_blocks_para_and_supply_even_while_the_state_capital_is_owned() {
    let (mut w, wing, division) = fixture();
    let airport = aoww_core::sim::raids::setup::air_base_location(&w, 0).unwrap();
    w.controller[airport.province as usize] = aoww_types::CountryId(1);
    assert_eq!(aoww_core::sim::world_map_state::state_holder(&w, 0), 0, "the state capital is still held");
    assert!(!aoww_core::sim::transport_planes::transport_base_available(&w, &w.air.wings[0]));
    let before = aoww_core::testkit::world_bytes(&w);
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    supply(&mut w, wing);
    let fuel = w.pools.fuel[0];
    aoww_core::testkit::scenarios::deliver_air_supply(&mut w);
    assert!(w.logistics.transit.transport_sorties.is_empty() && w.air.supply_drops.is_empty());
    assert_eq!(w.pools.fuel[0], fuel);
}

#[test]
fn para_weather_rejects_atomically_and_lifts_only_each_wings_available_sorties() {
    let (mut w, wing, division) = fixture();
    w.state_grid.weather.fill(WeatherCondition::MonsoonRain);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).air_rain_efficiency = 0.4;
    let before = aoww_core::testkit::world_bytes(&w);
    assert_eq!(aoww_core::sim::paradrop::paradrop_plan(&w, CountryId(0), division, 4).unwrap_err().to_string(), "范围内待命的运输机不足");
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    let mut second = w.air.wings[0];
    second.id = wing + 1;
    w.air.wings.push(second);
    w.pools.transports[0] += 100;
    let plan = aoww_core::sim::paradrop::paradrop_plan(&w, CountryId(0), division, 4).unwrap();
    let expected = prospective_airborne_flight(&w, CountryId(0), division, 4, &plan).unwrap().fuel_paid;
    let fuel = w.pools.fuel[0];
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    assert_eq!(
        w.air.airborne_runtime.flights[0].wings.iter().map(|a| a.batches.iter().map(|b| b.departed).sum::<u32>()).collect::<Vec<_>>(),
        [40, 5]
    );
    assert_eq!(w.pools.fuel[0], fuel - expected);
    assert_eq!(w.pools.transports[0], 250);
    arrive(&mut w, division);
    return_home(&mut w, division);
    assert_eq!(w.pools.transports[0], 250, "weather-qualified lift returns without a second cargo reduction");
}

#[test]
fn busy_lift_cannot_switch_to_supply_and_consume_a_second_flight() {
    let (mut w, wing, division) = fixture();
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    assert_eq!(w.air.airborne_runtime.flights.len(), 1);
    let reserved = w.air.airborne_runtime.clone();
    supply(&mut w, wing);
    let fuel = w.pools.fuel[0];
    aoww_core::testkit::scenarios::deliver_air_supply(&mut w);
    assert_eq!(w.air.airborne_runtime, reserved);
    assert!(w.logistics.transit.transport_sorties.is_empty());
    assert!(w.air.supply_drops.is_empty());
    assert_eq!(w.pools.fuel[0], fuel);
    arrive(&mut w, division);
    return_home(&mut w, division);
}

#[test]
fn standby_efficiency_cache_is_not_a_permanent_para_grounding() {
    let (mut w, _, division) = fixture();
    step_air(&mut w);
    assert_eq!(w.air.wings[0].mission_efficiency, 0, "standby has no active sorties");
    assert_eq!(aoww_core::sim::paradrop::paradrop_plan(&w, CountryId(0), division, 4).unwrap().planes_needed, 45);
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    assert_eq!(w.air.airborne_runtime.flights[0].wings.iter().flat_map(|a| &a.batches).map(|b| b.departed).sum::<u32>(), 45);
    arrive(&mut w, division);
    return_home(&mut w, division);
}

#[test]
fn hostile_state_aa_amplifies_only_disrupted_cargo_without_another_aircraft_loss() {
    let (mut plain, _, division) = fixture();
    let state = plain.st.states.iter().enumerate().find(|(s, _)| aoww_core::sim::world_map_state::state_holder(&plain, *s) == 1).unwrap().0;
    let target = plain.st.states[state].capital;
    let defs = Arc::make_mut(&mut Arc::make_mut(&mut plain.st).defines);
    defs.parachute_penalty_randomness = 0.0;
    defs.parachute_disrupted_aa_penalty = 1.0;
    plain.wars.declare(0, 1);
    plain.buildings.state_anti_air.fill(0);
    let mut aa = plain.clone();
    aa.buildings.state_anti_air[state] = 1;
    apply_paradrop_cargo_damage(&mut plain, division, target, 0.0, 0.1);
    apply_paradrop_cargo_damage(&mut aa, division, target, 0.0, 0.1);
    assert!(aa.divisions[0].strength < plain.divisions[0].strength);
    assert!(
        aoww_core::sim::equipment_readiness::division_equipment_held(&aa, &aa.divisions[0])[0]
            < aoww_core::sim::equipment_readiness::division_equipment_held(&plain, &plain.divisions[0])[0]
    );
    assert_eq!((aa.pools.transports[0], aa.air.wings[0].count), (150, 100), "cargo modifier cannot kill another plane");
    let (mut untouched, _, division) = fixture();
    untouched.buildings.state_anti_air[state] = 5;
    untouched.wars.declare(0, 1);
    let bytes = aoww_core::testkit::world_bytes(&untouched);
    apply_paradrop_cargo_damage(&mut untouched, division, target, 0.0, 0.0);
    assert_eq!(aoww_core::testkit::world_bytes(&untouched), bytes, "no invented AA hit");
}

#[test]
fn friendly_aa_cannot_damage_parachuted_cargo() {
    let (mut plain, _, division) = fixture();
    let mut aa = plain.clone();
    aa.buildings.state_anti_air[0] = 5;
    Arc::make_mut(&mut Arc::make_mut(&mut plain.st).defines).parachute_penalty_randomness = 0.0;
    Arc::make_mut(&mut Arc::make_mut(&mut aa.st).defines).parachute_penalty_randomness = 0.0;
    apply_paradrop_cargo_damage(&mut plain, division, 4, 0.0, 0.1);
    apply_paradrop_cargo_damage(&mut aa, division, 4, 0.0, 0.1);
    assert_eq!(aa.divisions[0].strength, plain.divisions[0].strength);
    assert_eq!(
        aoww_core::sim::equipment_readiness::division_equipment_held(&aa, &aa.divisions[0]),
        aoww_core::sim::equipment_readiness::division_equipment_held(&plain, &plain.divisions[0])
    );
}

#[test]
fn actual_template_weight_country_and_assigned_leader_scope_control_flights_and_landing_org() {
    let (mut w, _, division) = fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).unit_data).sub_units.insert(
        "engineer".into(),
        aoww_core::units_data::SubUnit {
            name: "engineer".into(),
            is_support: true,
            can_be_parachuted: true,
            weight: 0.1,
            ..Default::default()
        },
    );
    let tid = w.divisions[0].template_id as usize;
    w.training_state.templates[0][tid].set_layout_cells(&[(0, 1, "paratrooper")], &w.st.unit_data).unwrap();
    w.training_state.templates[0][tid].engineer = true;
    assert_eq!(paradrop_planes_needed(&w, &w.training_state.templates[0][tid]), 95, "two 1.0 battalions and a .1 support company");
    w.countries.country_mods[0].paratrooper_weight_factor = -0.1;
    w.countries.country_mods[0].extra_paratrooper_supply_grace = 24.0;
    let chars = Arc::make_mut(&mut w.people.character_data);
    for (name, rank) in [("para_general", "corps_commander"), ("para_marshal", "field_marshal")] {
        let ch = chars.characters.len() as u32;
        chars.by_id.insert(name.into(), ch);
        chars.characters.push(aoww_core::characters::Character {
            id: name.into(),
            leader: Some(aoww_core::characters::Leader { rank: rank.into(), traits: vec!["para_scoped".into()], ..Default::default() }),
            ..Default::default()
        });
        w.people.characters[0].insert(name.into());
    }
    let general = w.people.character_data.by_id["para_general"];
    let marshal = w.people.character_data.by_id["para_marshal"];
    let trait_def = Arc::make_mut(&mut Arc::make_mut(&mut w.st).border_war_traits).traits.entry("para_scoped".into()).or_default();
    trait_def.modifiers = [
        ("paratrooper_weight_factor".into(), -0.2),
        ("extra_paratrooper_supply_grace".into(), 48.0),
        ("paradrop_organization_factor".into(), 1.0),
    ]
    .into();
    trait_def.shared_modifiers = [("paratrooper_weight_factor".into(), -0.2), ("extra_paratrooper_supply_grace".into(), 24.0)].into();
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(aoww_core::sim::ArmyCommand::CreateArmy { owner: CountryId(0), name: "Actual para command".into() }),
    );
    let army = w.army_command.armies.iter().find(|a| a.name == "Actual para command").unwrap().id;
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(aoww_core::sim::ArmyCommand::AddToArmy { owner: CountryId(0), army_id: army, divisions: vec![division] }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(aoww_core::sim::ArmyCommand::SetArmyGeneral { owner: CountryId(0), army_id: army, general: Some(general) }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(aoww_core::sim::ArmyCommand::CreateArmyGroup { owner: CountryId(0), name: "Actual para group".into() }),
    );
    let group = w.army_command.army_groups.iter().find(|g| g.name == "Actual para group").unwrap().id;
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(aoww_core::sim::ArmyCommand::SetGroupMarshal { owner: CountryId(0), group_id: group, marshal: Some(marshal) }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(aoww_core::sim::ArmyCommand::AddArmiesToGroup { owner: CountryId(0), group_id: group, armies: vec![army] }),
    );
    let d = &w.divisions[0];
    let modifiers = paradrop_modifiers(&w, d);
    assert!((modifiers.paratrooper_weight_factor + 0.4).abs() < 1e-6);
    assert_eq!(modifiers.extra_paratrooper_supply_grace, 84.0);
    assert_eq!(aoww_core::sim::paradrop::paradrop_planes_needed_for(&w, d, &w.training_state.templates[0][tid]), 57);
    w.day = 7;
    w.divisions[0].supply_lack = 600;
    let base = w.divisions[0].supply_grace_left;
    let fuel = w.pools.fuel[0];
    let plan = aoww_core::sim::paradrop::paradrop_plan(&w, CountryId(0), division, 4).unwrap();
    let burn = prospective_airborne_flight(&w, CountryId(0), division, 4, &plan).unwrap().fuel_paid;
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    assert_eq!(w.air.airborne_runtime.flights[0].wings.iter().flat_map(|a| &a.batches).map(|b| b.departed).sum::<u32>(), 57);
    assert_eq!(w.pools.fuel[0], fuel - burn);
    let drop = arrive(&mut w, division);
    assert_eq!((w.divisions[0].org, w.divisions[0].supply_lack, w.divisions[0].supply_grace_left), (800, 0, base));
    assert_eq!(drop.supply_grace_until_hour, drop.drop_hour + 84);
    w.countries.country_mods[0].extra_paratrooper_supply_grace = 1000.0;
    assert_eq!(
        w.logistics.transit.paradrops[0].supply_grace_until_hour,
        drop.drop_hour + 84,
        "past arrivals cannot acquire a new grace window"
    );
    return_home(&mut w, division);
    w.people.characters[0].remove("para_general");
    w.people.characters[0].remove("para_marshal");
    let m = paradrop_modifiers(&w, &w.divisions[0]);
    assert!((m.paratrooper_weight_factor + 0.1).abs() < 1e-6, "transferred/unheld commanders no longer contribute");
}

fn move_grace_hour(w: &World, d: &mut Division, drops: &[ParaDrop], hour: u32) {
    aoww_core::testkit::scenarios::move_one_with_airborne_modifiers(
        &w.st,
        &w.buildings.infra_eff,
        &w.controller,
        &w.supply,
        &w.combat.incoming,
        &w.logistics.supply_ratio,
        &w.combat.field,
        &w.combat.order_fields,
        &w.logistics.rail_connected,
        &w.wars,
        &w.pools.fighters,
        &w.pools.fuel,
        &w.state_grid.weather,
        &w.training_state.templates,
        &[],
        (0, 0),
        false,
        d,
        None,
        &[],
        drops,
        hour,
    );
}

#[test]
fn frozen_airborne_grace_clears_shortage_protects_base_stock_and_expires_at_the_real_hour() {
    let (mut w, _, division) = fixture();
    w.day = 5;
    w.countries.country_mods[0].extra_paratrooper_supply_grace = 24.0;
    w.divisions[0].supply_lack = 500;
    w.divisions[0].supply_grace_left = 10;
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    let drop = arrive(&mut w, division);
    assert_eq!(drop.supply_grace_until_hour, drop.drop_hour + 24);
    let expiry = drop.supply_grace_until_hour;
    assert!(!drop.supply_grace_active_at_hour(drop.drop_hour - 1));
    assert!(drop.supply_grace_active_at_hour(expiry - 1));
    assert!(!drop.supply_grace_active_at_hour(expiry));
    return_home(&mut w, division);
    w.countries.country_mods[0].extra_paratrooper_supply_grace = 0.0;
    w.logistics.supply_ratio.fill(0);
    w.supply.fill(0);
    let mut carried = w.divisions[0];
    carried.supply_lack = 500;
    move_grace_hour(&w, &mut carried, &[drop], expiry - 1);
    assert_eq!((carried.supply_lack, carried.supply_grace_left), (0, 10));
    move_grace_hour(&w, &mut carried, &[drop], expiry);
    assert_eq!((carried.supply_lack, carried.supply_grace_left), (0, 9), "base grace starts being consumed only after extra clock expires");
    let mut exhausted = w.divisions[0];
    exhausted.supply_grace_left = 0;
    move_grace_hour(&w, &mut exhausted, &[drop], expiry);
    assert!(exhausted.supply_lack > 0, "no grace source remains after the exact expiry");
}

#[test]
fn expired_grace_is_retained_beyond_org_penalties_only_until_its_own_expiry_and_invalid_clocks_refuse() {
    let (mut w, _, division) = fixture();
    w.countries.country_mods[0].extra_paratrooper_supply_grace = 240.0;
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(0), division, target: 4 }),
    );
    let drop = arrive(&mut w, division);
    return_home(&mut w, division);
    w.day = 5;
    tick_paradrops(&mut w);
    assert_eq!(w.logistics.transit.paradrops.len(), 1, "120h org window ending cannot discard a 240h supply window");
    let mut malformed = w.clone();
    malformed.logistics.transit.paradrops[0].supply_grace_until_hour = malformed.logistics.transit.paradrops[0].drop_hour;
    // Zero is the explicit absent value, so forge a positive nonfuture clock.
    malformed.logistics.transit.paradrops[0].drop_day = 1;
    malformed.logistics.transit.paradrops[0].drop_hour = 24;
    malformed.logistics.transit.paradrops[0].supply_grace_until_hour = 24;
    let mut writer = Bin::writer();
    writer.header(&mut aoww_core::save::Header::default());
    state_paradrops(&mut malformed, &mut writer);
    let mut reader = Bin::reader(writer.written().unwrap());
    reader.header(&mut aoww_core::save::Header::default());
    let mut rejected = w.clone();
    state_paradrops(&mut rejected, &mut reader);
    assert!(reader.done().unwrap_err().to_string().contains("invalid paradrop"), "a nonfuture frozen clock is invalid saved state");
    w.day = drop.supply_grace_until_hour.div_ceil(24) - 1;
    tick_paradrops(&mut w);
    assert!(
        w.logistics.transit.paradrops.is_empty(),
        "the first summary boundary after actual arrival's frozen grace removes the expired window"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn native_paratrooper_commander_trait_freezes_its_240_hour_supply_grace_without_activating_gliders() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let owner = data.tag("GER").unwrap();
    assert_eq!(w.st.border_war_traits.traits["paratrooper"].modifiers["extra_paratrooper_supply_grace"], 240.0);
    let ch = w
        .people
        .character_data
        .characters
        .iter()
        .enumerate()
        .find(|(i, c)| {
            c.leader.as_ref().is_some_and(|l| l.rank == "corps_commander")
                && w.people.characters[owner as usize].contains(&c.id)
                && !aoww_core::testkit::scenarios::unit_leader_has_trait(&w, *i as u32, "paratrooper")
        })
        .unwrap()
        .0 as u32;
    let name = w.people.character_data.characters[ch as usize].id.clone();
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(aoww_core::sim::ArmyCommand::CreateArmy { owner: CountryId(owner), name: "Native para grace".into() }),
    );
    let army = w.army_command.armies.iter().find(|a| a.name == "Native para grace").unwrap().id;
    let index = w.divisions.iter().position(|d| d.owner == owner && d.strength > 0).unwrap();
    let division = w.divisions[index].id;
    let mut template = DivisionTemplate { name: "Native grace paras".into(), ..Default::default() };
    template.set_layout_cells(&[(0, 0, "paratrooper"), (0, 1, "paratrooper"), (0, 2, "paratrooper")], &w.st.unit_data).unwrap();
    w.training_state.templates[owner as usize].push(template);
    w.divisions[index].template_id = (w.training_state.templates[owner as usize].len() - 1) as u8;
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(aoww_core::sim::ArmyCommand::AddToArmy { owner: CountryId(owner), army_id: army, divisions: vec![division] }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Army(aoww_core::sim::ArmyCommand::SetArmyGeneral { owner: CountryId(owner), army_id: army, general: Some(ch) }),
    );
    let before = paradrop_modifiers(&w, &w.divisions[index]);
    let effect = aoww_core::pdx::Script::from_block(
        &aoww_core::pdx::parse(&format!("{name}={{add_unit_leader_trait=paratrooper}}")).0,
        &Default::default(),
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &effect, owner);
    let after = paradrop_modifiers(&w, &w.divisions[index]);
    assert_eq!(after.extra_paratrooper_supply_grace - before.extra_paratrooper_supply_grace, 240.0);
    assert_eq!(
        after.paratrooper_weight_factor, before.paratrooper_weight_factor,
        "unlocking gliders is not activating an unmodeled ability"
    );
    let wing = *w.air.wings.iter().find(|a| a.owner == owner && a.wing_type == AirWingType::Transport).unwrap();
    let target = aoww_core::sim::raids::setup::air_base_location(&w, wing.base_state as usize).unwrap().province;
    w.day = 2;
    w.pools.fuel[owner as usize] = 100_000;
    w.experience.command_power[owner as usize] = 10_000;
    w.divisions[index].org = FULL;
    w.divisions[index].strength = FULL;
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w.buildings.state_air_base[wing.base_state as usize] = 10;
    let grace = after.extra_paratrooper_supply_grace.ceil() as u32;
    aoww_core::sim::paradrop::paradrop_plan(&w, CountryId(owner), division, target)
        .expect("funded, fully organised native paras are eligible before the actual command");
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(owner), division, target }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(owner), division, target }),
    );
    let drop = arrive(&mut w, division);
    assert_eq!(drop.supply_grace_until_hour, drop.drop_hour + grace);
    return_home(&mut w, division);
}
