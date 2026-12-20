//! Airborne invasion plans (C4b). Values come from `AIR_INVASION_*` in `00_defines.lua`.

use super::AirInvasion;
use super::AirMission;
use super::AirWing;
use super::AirWingType;
use super::Command;
use super::CountryId;
use super::DivisionTemplate;
use super::FULL;
use super::WarMode;
use super::WeatherCondition;
use super::World;
use super::paradrop;
use crate::testkit::scenarios::advance_airborne_flights;
use aoww_core::testkit::scenarios::is_air_base_of;
use aoww_core::testkit::scenarios::tick_paradrops;
use aoww_sim_naval_air::airborne_flight::division_in_airborne_transit;

struct Fixture {
    w: World,
    ger: u16,
    divisions: Vec<u32>,
    target: u32,
}

/// Two German paratrooper divisions (ids in `divisions`) and the German transport wing (80 planes) at its base,
/// whose actual airport province is the target; clear weather/readiness isolate lift capacity.
fn fixture() -> Option<Fixture> {
    let (mut w, data) = crate::testkit::real_world(WarMode::None)?;
    let ger = data.tag("GER").unwrap();
    let mut t = DivisionTemplate { name: "Paras".into(), ..Default::default() };
    t.set_layout_cells(&[(0, 0, "paratrooper"), (0, 1, "paratrooper"), (0, 2, "paratrooper")], &w.st.unit_data).unwrap();
    w.training_state.templates[ger as usize].push(t);
    let template = (w.training_state.templates[ger as usize].len() - 1) as u8;
    let wing = w.air.wings.iter().find(|x| x.owner == ger && x.wing_type == AirWingType::Transport).unwrap();
    let base = wing.base_state;
    let target = crate::sim::raids::setup::air_base_location(&w, base as usize).unwrap().province;
    w.buildings.state_air_base[base as usize] = 10;
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w.pools.fuel[ger as usize] = 100_000;
    w.experience.command_power[ger as usize] = 10_000;
    for wing in w.air.wings.iter_mut().filter(|wing| wing.owner == ger && wing.wing_type == AirWingType::Transport) {
        wing.days_in_zone = 30;
    }
    let mut divisions = Vec::new();
    for d in w.divisions.iter_mut().filter(|d| d.owner == ger && d.loc != target).take(2) {
        d.template_id = template;
        d.strength = FULL;
        divisions.push(d.id);
    }
    assert_eq!(divisions.len(), 2);
    Some(Fixture { w, ger, divisions, target })
}

fn set_define(w: &mut World, f: impl FnOnce(&mut crate::defines::Defines)) {
    let st = std::sync::Arc::get_mut(&mut w.st).expect("the test world owns its static data");
    f(std::sync::Arc::make_mut(&mut st.defines));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_plan_needs_parachutable_own_divisions_a_legal_target_and_respects_the_caps() {
    let Some(mut f) = fixture() else { return };
    let (ger, target) = (f.ger, f.target);
    let d = &f.w.st.defines;
    assert_eq!((d.air_invasion_prepare_days, d.air_invasion_plan_cap, d.air_invasion_division_cap), (7, 1000, 1000));
    // An ordinary division, an unknown one, an empty plan, a sea province, a neutral province.
    let infantry = f.w.divisions.iter().find(|d| d.owner == ger && !f.divisions.contains(&d.id)).unwrap().id;
    assert!(crate::sim::paradrop::create_air_invasion(&mut f.w, CountryId(ger), target, &[infantry]).is_err());
    assert!(crate::sim::paradrop::create_air_invasion(&mut f.w, CountryId(ger), target, &[u32::MAX]).is_err());
    assert!(crate::sim::paradrop::create_air_invasion(&mut f.w, CountryId(ger), target, &[]).is_err());
    let sea = (0..f.w.controller.len()).find(|&p| !f.w.st.is_land(p)).unwrap() as u32;
    assert!(crate::sim::paradrop::create_air_invasion(&mut f.w, CountryId(ger), sea, &f.divisions).is_err());
    let neutral = (0..f.w.controller.len())
        .find(|&p| f.w.st.is_land(p) && f.w.controller[p] != ger && !f.w.wars.at_war(ger, f.w.controller[p].raw()))
        .unwrap() as u32;
    assert!(crate::sim::paradrop::create_air_invasion(&mut f.w, CountryId(ger), neutral, &f.divisions).is_err());
    assert!(f.w.air.invasions.is_empty());
    // A legal plan (a duplicated id counts once) takes the 7 days of preparation.
    let id = crate::sim::paradrop::create_air_invasion(&mut f.w, CountryId(ger), target, &[f.divisions[0], f.divisions[0]]).unwrap();
    assert_eq!(
        f.w.air.invasions,
        vec![AirInvasion {
            id,
            owner: ger,
            target,
            divisions: vec![f.divisions[0]],
            days_left: 7,
            clock: paradrop::AirPreparationClock { last_hour: 0, work: 0 },
            selected_wings: Vec::new(),
        }]
    );
    // A division is in one plan only.
    assert!(crate::sim::paradrop::create_air_invasion(&mut f.w, CountryId(ger), target, &[f.divisions[0]]).is_err());
    // The caps: one plan per country, one division per plan.
    set_define(&mut f.w, |d| d.air_invasion_plan_cap = 1);
    assert!(crate::sim::paradrop::create_air_invasion(&mut f.w, CountryId(ger), target, &[f.divisions[1]]).is_err(), "plan cap");
    set_define(&mut f.w, |d| {
        d.air_invasion_plan_cap = 1000;
        d.air_invasion_division_cap = 1;
    });
    assert!(crate::sim::paradrop::create_air_invasion(&mut f.w, CountryId(ger), target, &f.divisions).is_err(), "division cap");
    assert!(crate::sim::paradrop::create_air_invasion(&mut f.w, CountryId(ger), target, &[f.divisions[1]]).is_ok());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
#[cfg_attr(
    all(feature = "real-data-tests", not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn a_plan_launches_only_when_prepared_and_drops_what_the_wings_can_lift() {
    let Some(mut f) = fixture() else { return };
    let (ger, target) = (f.ger, f.target);
    let id = crate::sim::paradrop::create_air_invasion(&mut f.w, CountryId(ger), target, &f.divisions).unwrap();
    for day in 0..7 {
        assert!(crate::sim::paradrop::execute_air_invasion(&mut f.w, CountryId(ger), id).is_err(), "day {day}: still preparing");
        tick_paradrops(&mut f.w);
        f.w.day += 1;
    }
    assert_eq!(f.w.air.invasions[0].days_left, 0);
    // One wing of 80 planes lifts one 1.5-weight division requiring 68 planes: the other stays behind.
    // A launch starts an actual flight; the division reaches the target when the flight lands.
    let before = f.w.clone();
    assert_eq!(crate::sim::paradrop::execute_air_invasion(&mut f.w, CountryId(ger), id), Ok((1, 1)));
    let at = |w: &World, d: u32| w.divisions.iter().find(|x| x.id == d).unwrap().loc;
    assert!(division_in_airborne_transit(&f.w, f.divisions[0]), "the launched division is in flight");
    assert_eq!(f.w.air.airborne_runtime.flights.iter().map(|x| (x.division, x.plan)).collect::<Vec<_>>(), vec![(f.divisions[0], Some(id))]);
    assert_eq!(at(&f.w, f.divisions[1]), at(&before, f.divisions[1]));
    assert_eq!(
        f.w.air.invasions,
        vec![AirInvasion {
            id,
            owner: ger,
            target,
            divisions: vec![f.divisions[1]],
            days_left: 0,
            clock: paradrop::AirPreparationClock { last_hour: 168, work: 168_000_000 },
            selected_wings: Vec::new(),
        }],
        "only the division that did not launch remains ready for retry"
    );
    // Retrying while the only transport wing is in flight leaves the pending division untouched.
    let divisions_after_first_launch =
        f.w.divisions.iter().map(|d| (d.id, d.loc, d.strength, d.org, d.manual, d.order)).collect::<Vec<_>>();
    let flights_after_first_launch = f.w.air.airborne_runtime.flights.clone();
    assert_eq!(crate::sim::paradrop::execute_air_invasion(&mut f.w, CountryId(ger), id), Ok((0, 1)));
    assert_eq!(f.w.air.invasions[0].divisions, vec![f.divisions[1]]);
    assert_eq!(
        f.w.divisions.iter().map(|d| (d.id, d.loc, d.strength, d.org, d.manual, d.order)).collect::<Vec<_>>(),
        divisions_after_first_launch
    );
    assert_eq!(f.w.air.airborne_runtime.flights, flights_after_first_launch, "a retry cannot launch an already launched member again");
    // The flight lands; the returned wing lifts the preserved member and the plan then completes.
    let land = |w: &mut World| {
        let hour = crate::sim::nuclear_strikes::military_hour(w) + 1;
        advance_airborne_flights(w, hour);
    };
    land(&mut f.w);
    assert_eq!(at(&f.w, f.divisions[0]), target);
    assert_eq!(f.w.logistics.transit.paradrops.iter().map(|p| p.division).collect::<Vec<_>>(), vec![f.divisions[0]]);
    assert_eq!(crate::sim::paradrop::execute_air_invasion(&mut f.w, CountryId(ger), id), Ok((1, 0)));
    assert!(f.w.air.invasions.is_empty());
    land(&mut f.w);
    assert_eq!((at(&f.w, f.divisions[0]), at(&f.w, f.divisions[1])), (target, target));
    assert_eq!(f.w.logistics.transit.paradrops.iter().map(|p| p.division).collect::<Vec<_>>(), f.divisions);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_plan_with_no_legal_air_route_keeps_every_live_member_ready_for_retry() {
    let Some(mut f) = fixture() else { return };
    let enemy = crate::testkit::real_world(WarMode::None).unwrap().1.tag("POL").unwrap();
    let (ger, target) = (f.ger, f.target);
    std::sync::Arc::get_mut(&mut f.w.st).expect("the test world owns its static data").prov_air_zone.fill(0);
    f.w.wars.declare(ger, enemy);
    f.w.air.wings.retain(|wing| wing.wing_type != AirWingType::Fighter);
    let enemy_base = f.w.st.states.iter().enumerate().find(|(s, _)| is_air_base_of(&f.w, *s, CountryId(enemy))).unwrap().0 as u16;
    let enemy_airport = crate::sim::raids::setup::air_base_location(&f.w, enemy_base as usize).unwrap().province;
    f.w.buildings.state_air_base[enemy_base as usize] = 10;
    f.w.countries.country_mods[enemy as usize].air_range_factor = 1_000.0;
    f.w.logistics.airport_fuel_buffers.retain(|r| r.owner != enemy || r.province != enemy_airport);
    f.w.logistics.airport_fuel_buffers.push(aoww_logistics::fuel::AirportFuelBuffer {
        owner: enemy,
        province: enemy_airport,
        capacity_micro: 1_000_000_000_000,
        stored_micro: 1_000_000_000_000,
        transferred_micro: 1_000_000_000_000,
        ..Default::default()
    });
    f.w.logistics.airport_fuel_buffers.sort_by_key(|r| (r.owner, r.province));
    f.w.air.wings.push(AirWing {
        id: f.w.air.wings.iter().map(|wing| wing.id).max().unwrap_or(0) + 1,
        owner: enemy,
        base_state: enemy_base,
        wing_type: AirWingType::Fighter,
        count: 100,
        target_zone: Some(0),
        mission: AirMission::AirSuperiority,
        mission_efficiency: 100,
        days_in_zone: 30,
    });
    let id = crate::sim::paradrop::create_air_invasion(&mut f.w, CountryId(ger), target, &f.divisions).unwrap();
    for _ in 0..7 {
        tick_paradrops(&mut f.w);
        f.w.day += 1;
    }
    let locations_before = f.w.divisions.iter().map(|d| (d.id, d.loc)).collect::<Vec<_>>();
    assert_eq!(crate::sim::paradrop::execute_air_invasion(&mut f.w, CountryId(ger), id), Ok((0, 2)));
    assert_eq!(
        f.w.air.invasions,
        vec![AirInvasion {
            id,
            owner: ger,
            target,
            divisions: f.divisions.clone(),
            days_left: 0,
            clock: paradrop::AirPreparationClock { last_hour: 168, work: 168_000_000 },
            selected_wings: Vec::new(),
        }]
    );
    assert_eq!(f.w.divisions.iter().map(|d| (d.id, d.loc)).collect::<Vec<_>>(), locations_before);
    assert!(f.w.logistics.transit.paradrops.is_empty());
    assert!(f.w.logistics.transit.lifts.is_empty());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn plans_forget_dead_divisions_and_can_be_cancelled() {
    let Some(mut f) = fixture() else { return };
    let (ger, target) = (f.ger, f.target);
    let id = crate::sim::paradrop::create_air_invasion(&mut f.w, CountryId(ger), target, &f.divisions).unwrap();
    f.w.divisions.iter_mut().find(|d| d.id == f.divisions[0]).unwrap().strength = 0;
    tick_paradrops(&mut f.w);
    f.w.day += 1;
    assert_eq!(f.w.air.invasions[0].divisions, vec![f.divisions[1]]);
    f.w.divisions.iter_mut().find(|d| d.id == f.divisions[1]).unwrap().strength = 0;
    tick_paradrops(&mut f.w);
    assert!(f.w.air.invasions.is_empty(), "a plan without divisions is gone");
    let (mut g, _) = (fixture().unwrap().w, ());
    let id2 = crate::sim::paradrop::create_air_invasion(&mut g, CountryId(ger), target, &f.divisions).unwrap();
    crate::testkit::assert_statecraft_matches_preview(
        &g,
        &Command::Paradrop(crate::sim::ParadropCommand::CancelAirInvasion { owner: CountryId(ger ^ 1), plan: id2 }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut g,
        &Command::Paradrop(crate::sim::ParadropCommand::CancelAirInvasion { owner: CountryId(ger ^ 1), plan: id2 }),
    );
    assert_eq!(g.air.invasions.len(), 1, "only the owner can cancel");
    crate::testkit::assert_statecraft_matches_preview(
        &g,
        &Command::Paradrop(crate::sim::ParadropCommand::CancelAirInvasion { owner: CountryId(ger), plan: id2 }),
    );
    aoww_core::testkit::scenarios::apply(
        &mut g,
        &Command::Paradrop(crate::sim::ParadropCommand::CancelAirInvasion { owner: CountryId(ger), plan: id2 }),
    );
    assert!(g.air.invasions.is_empty());
    let _ = id;
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn air_invasions_are_the_same_for_any_thread_count() {
    let Some(_) = fixture() else { return };
    let run = |threads: usize| {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            let mut f = fixture().unwrap();
            let (ger, target) = (f.ger, f.target);
            let id = crate::sim::paradrop::create_air_invasion(&mut f.w, CountryId(ger), target, &f.divisions).unwrap();
            for _ in 0..7 {
                crate::sim::world_day::step_day(&mut f.w);
            }
            crate::sim::paradrop::execute_air_invasion(&mut f.w, CountryId(ger), id).unwrap();
            for _ in 0..8 {
                crate::sim::world_day::step_day(&mut f.w);
            }
            (
                crate::sim::world_day::checksum(&f.w),
                f.w.air.invasions.clone(),
                f.w.logistics.transit.paradrops.clone(),
                f.w.logistics.transit.lifts.clone(),
            )
        })
    };
    let one = run(1);
    assert_eq!(one, run(8));
}
