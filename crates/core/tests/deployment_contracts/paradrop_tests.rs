//! Paradrops (C3). Expected values are derived by hand from `00_defines.lua` and `common/units`.

use aoww_core::save::Bin;
use aoww_core::sim::{
    AirMission, AirWingType, Command, CountryId, DivisionTemplate, FULL, NO_HOP, NONE, ParaDrop, WarMode, WeatherCondition, World,
};
use aoww_core::testkit::scenarios::advance_airborne_flights;
#[cfg(test)]
use aoww_core::testkit::scenarios::air_zone_in_range;
use aoww_core::testkit::scenarios::is_air_base_of;
use aoww_core::testkit::scenarios::state_paradrops;
use aoww_core::testkit::scenarios::tick_paradrops;
use aoww_core::testkit::steps::new_wing;
use aoww_sim_land::combat::{self, BattleView, index_divisions};
use aoww_sim_naval_air::airborne_flight::cancel_airborne_flight;
use aoww_sim_naval_air::airborne_flight::division_in_airborne_transit;
use aoww_sim_naval_air::airborne_flight::validate_airborne_runtime_actual;
#[cfg(test)]
use aoww_sim_naval_air::aircraft_designs::air_range_px;
use aoww_sim_naval_air::paradrop::apply_airborne_route_aa;
use aoww_sim_naval_air::paradrop::cancel_airborne_flight_command;
use aoww_sim_naval_air::paradrop::drop_division;
use aoww_sim_naval_air::paradrop::paradrop_planes_needed;

fn world() -> Option<(World, u16)> {
    let (w, data) = aoww_core::testkit::real_world(WarMode::None)?;
    let ger = data.tag("GER").unwrap();
    Some((w, ger))
}

fn paratroopers(w: &World, n: usize) -> DivisionTemplate {
    let mut t = DivisionTemplate { name: "Paras".into(), ..Default::default() };
    let cells: Vec<(usize, usize, &str)> = (0..n).map(|i| (0, i, "paratrooper")).collect();
    t.set_layout_cells(&cells, &w.st.unit_data).unwrap();
    t
}

/// A German division with the given template, a province of its own land to drop onto at
/// the base of a transport wing, and that wing's id.
struct Fixture {
    w: World,
    ger: u16,
    division: u32,
    target: u32,
    template: usize,
}

fn fixture(battalions: usize) -> Option<Fixture> {
    let (mut w, ger) = world()?;
    let t = paratroopers(&w, battalions);
    w.training_state.templates[ger as usize].push(t);
    let template = w.training_state.templates[ger as usize].len() - 1;
    let wing = w.air.wings.iter().find(|x| x.owner == ger && x.wing_type == AirWingType::Transport).expect("German transport wing");
    let target = aoww_core::sim::raids::setup::air_base_location(&w, wing.base_state as usize).unwrap().province;
    let di = w.divisions.iter().position(|d| d.owner == ger && d.loc != target).unwrap();
    w.divisions[di].template_id = template as u8;
    w.divisions[di].strength = FULL;
    let division = w.divisions[di].id;
    // Departures consume the provincial weather; isolate the hand-derived lift from the start date's.
    w.state_grid.weather.fill(WeatherCondition::Clear);
    Some(Fixture { w, ger, division, target, template })
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn physical_paradrop_launch_reserves_once_freezes_source_and_predeparture_cancel_refunds() {
    let Some(mut f) = fixture(1) else {
        return;
    };
    f.w.pools.fuel[f.ger as usize] = 1_000_000;
    let source = f.w.divisions.iter().find(|d| d.id == f.division).unwrap().loc;
    let before_fuel = f.w.pools.fuel[f.ger as usize];
    let before_cp = f.w.experience.command_power[f.ger as usize];
    let plan = aoww_core::sim::paradrop::paradrop_plan(&f.w, CountryId(f.ger), f.division, f.target).unwrap();
    assert!(drop_division(&mut f.w, aoww_core::sim::naval_air_rules(), CountryId(f.ger), f.division, f.target, &plan));
    let flight = f.w.air.airborne_runtime.flights[0].clone();
    assert_eq!(f.w.divisions.iter().find(|d| d.id == f.division).unwrap().loc, source);
    assert!(division_in_airborne_transit(&f.w, f.division));
    assert_eq!(f.w.pools.fuel[f.ger as usize], before_fuel - flight.fuel_paid);
    assert!(validate_airborne_runtime_actual(&f.w));
    assert!(aoww_core::sim::paradrop::paradrop_plan(&f.w, CountryId(f.ger), f.division, f.target).is_err());
    let planes = f.w.pools.transports[f.ger as usize];
    let hoisted = aoww_core::sim::nuclear_strikes::military_hour(&f.w);
    assert!(cancel_airborne_flight(&mut f.w, flight.id, hoisted).unwrap());
    assert_eq!(f.w.pools.fuel[f.ger as usize], before_fuel);
    assert_eq!(f.w.experience.command_power[f.ger as usize], before_cp);
    assert_eq!(f.w.pools.transports[f.ger as usize], planes);
    assert!(!division_in_airborne_transit(&f.w, f.division));
    assert_eq!(f.w.air.airborne_runtime.history.len(), 1);
    let hoisted = aoww_core::sim::nuclear_strikes::military_hour(&f.w);
    assert!(cancel_airborne_flight(&mut f.w, flight.id, hoisted).is_err());
    assert_eq!(f.w.pools.fuel[f.ger as usize], before_fuel);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn physical_airborne_cancel_checks_owner_and_route_aa_reuses_window_identity() {
    let Some(mut f) = fixture(1) else {
        return;
    };
    f.w.pools.fuel[f.ger as usize] = 1_000_000;
    let plan = aoww_core::sim::paradrop::paradrop_plan(&f.w, CountryId(f.ger), f.division, f.target).unwrap();
    assert!(drop_division(&mut f.w, aoww_core::sim::naval_air_rules(), CountryId(f.ger), f.division, f.target, &plan));
    let id = f.w.air.airborne_runtime.flights[0].id;
    let other = (f.ger + 1) % f.w.st.n_countries as u16;
    let before = aoww_core::sim::world_day::checksum(&f.w);
    assert!(!aoww_core::sim::paradrop::airborne_flight_cancel_available(&f.w, CountryId(other), id));
    assert!(cancel_airborne_flight_command(&mut f.w, aoww_core::sim::naval_air_rules(), CountryId(other), id).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&f.w), before);
    let hour = aoww_core::sim::nuclear_strikes::military_hour(&f.w);
    apply_airborne_route_aa(&mut f.w, aoww_core::sim::naval_air_rules(), id, None, &[f.target, f.target], hour);
    let first = f.w.air.airborne_runtime.flights[0].wings[0].aa_encounters.clone();
    assert_eq!(first.len(), 1);
    apply_airborne_route_aa(&mut f.w, aoww_core::sim::naval_air_rules(), id, None, &[f.target], hour);
    assert_eq!(f.w.air.airborne_runtime.flights[0].wings[0].aa_encounters, first);
    assert!(aoww_core::sim::paradrop::airborne_flight_cancel_available(&f.w, CountryId(f.ger), id));
    cancel_airborne_flight_command(&mut f.w, aoww_core::sim::naval_air_rules(), CountryId(f.ger), id).unwrap();
    assert!(!aoww_core::sim::paradrop::airborne_flight_cancel_available(&f.w, CountryId(f.ger), id));
}

fn tag(name: &str) -> u16 {
    aoww_core::testkit::real_world(WarMode::None).unwrap().1.tag(name).unwrap()
}

fn set_define(w: &mut World, f: impl FnOnce(&mut aoww_core::defines::Defines)) {
    let st = std::sync::Arc::get_mut(&mut w.st).expect("the test world owns its static data");
    f(std::sync::Arc::make_mut(&mut st.defines));
}

fn put_all_provinces_in_zone(w: &mut World, zone: u16) {
    let st = std::sync::Arc::get_mut(&mut w.st).expect("the test world owns its static data");
    st.prov_air_zone.fill(zone);
}

fn set_province_zone(w: &mut World, province: u32, zone: u16) {
    let st = std::sync::Arc::get_mut(&mut w.st).expect("the test world owns its static data");
    st.prov_air_zone[province as usize] = zone;
}

fn fighter(w: &mut World, owner: u16, zone: u16, count: u32) -> u32 {
    // Ratio tests use legal owned airports and ample physical range/fuel.
    // They must not count foreign aircraft staged at a German-only airfield.
    let base_state =
        w.st.states
            .iter()
            .enumerate()
            .find(|(s, _)| is_air_base_of(w, *s, CountryId(owner)))
            .map(|(s, _)| s as u16)
            .expect("country has an owned airport");
    w.buildings.state_air_base[base_state as usize] = 10;
    let province = aoww_core::sim::raids::setup::air_base_location(w, base_state as usize).unwrap().province;
    w.countries.country_mods[owner as usize].air_range_factor = 1_000.0;
    w.countries.country_mods[owner as usize].air_superiority_efficiency = 0.0;
    w.countries.country_mods[owner as usize].air_intercept_efficiency = 0.0;
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w.logistics.airport_fuel_buffers.retain(|r| r.owner != owner || r.province != province);
    w.logistics.airport_fuel_buffers.push(aoww_logistics::fuel::AirportFuelBuffer {
        owner,
        province,
        capacity_micro: 1_000_000_000_000,
        stored_micro: 1_000_000_000_000,
        transferred_micro: 1_000_000_000_000,
        ..Default::default()
    });
    w.logistics.airport_fuel_buffers.sort_by_key(|r| (r.owner, r.province));
    // The remaining transport IDs do not bound all previously allocated IDs.
    // Reusing max(remaining)+1 could attach an old historical service batch to
    // this anonymous ratio probe (including another owner's/model's planes).
    let mut wing = new_wing(w, CountryId(owner), base_state, AirWingType::Fighter, count);
    let id = wing.id;
    assert!(w.air.air_service.aircraft_service.wing_assignment(id).is_none());
    wing.target_zone = Some(zone);
    wing.mission = AirMission::AirSuperiority;
    wing.mission_efficiency = 100;
    wing.days_in_zone = 30;
    w.air.wings.push(wing);
    id
}

fn only_manual_fighters(f: &mut Fixture) {
    let removed: Vec<_> =
        f.w.air.wings.iter().filter(|wing| wing.wing_type != AirWingType::Transport).map(|wing| (wing.owner, wing.id)).collect();
    for (owner, wing_id) in removed {
        aoww_core::testkit::scenarios::apply(
            &mut f.w,
            &Command::AirNavy(aoww_core::sim::AirNavyCommand::DisbandAirWing { owner: CountryId(owner), wing_id }),
        );
        assert!(!f.w.air.wings.iter().any(|wing| wing.id == wing_id));
        assert!(f.w.air.air_service.aircraft_service.wing_assignment(wing_id).is_none(), "disband returns historical batches to stock");
    }
    f.w.air.wing_flights.clear();
    f.w.logistics.airport_fuel_buffers.clear();
    put_all_provinces_in_zone(&mut f.w, 0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn only_templates_of_parachutable_sub_units_can_drop() {
    let Some(f) = fixture(3) else { return };
    let units = &f.w.st.unit_data;
    assert!(f.w.training_state.templates[f.ger as usize][f.template].can_paradrop(units));
    // Engineers and the like may jump along, infantry and artillery may not.
    let mut with_engineers = paratroopers(&f.w, 3);
    with_engineers.engineer = true;
    assert!(with_engineers.can_paradrop(units), "engineer: can_be_parachuted = yes");
    let mut with_artillery = paratroopers(&f.w, 3);
    with_artillery.support_artillery = true;
    assert!(!with_artillery.can_paradrop(units), "support artillery: can_be_parachuted = no");
    let infantry = DivisionTemplate { name: "Inf".into(), infantry_battalions: 3, ..Default::default() };
    assert!(!infantry.can_paradrop(units));
    assert!(!DivisionTemplate::default().can_paradrop(units), "an empty template drops nothing");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_drop_needs_enough_idle_wings_in_range_and_a_free_target() {
    let Some(mut f) = fixture(3) else { return };
    let (ger, division, target) = (f.ger, f.division, f.target);
    // Three actual paratrooper battalions weigh 1.5: ceil(45*1.5)=68.
    // The independent 50-ready minimum stays in force; this template needs more.
    let needed = 68;
    let plan = aoww_core::sim::paradrop::paradrop_plan(&f.w, CountryId(ger), division, target).expect("a legal drop");
    assert_eq!((plan.planes_needed, plan.wings.len()), (needed, 1), "actual battalion weight consumes the native 45-plane coefficient");
    assert_eq!(plan.wings[0].1, 1, "base to target: one day out and back");
    // Wrong owner, unknown division, a sea province, a province held by a neutral.
    assert!(aoww_core::sim::paradrop::paradrop_plan(&f.w, CountryId(ger ^ 1), division, target).is_err());
    assert!(aoww_core::sim::paradrop::paradrop_plan(&f.w, CountryId(ger), u32::MAX, target).is_err());
    let sea = (0..f.w.controller.len()).find(|&p| !f.w.st.is_land(p)).unwrap() as u32;
    assert!(aoww_core::sim::paradrop::paradrop_plan(&f.w, CountryId(ger), division, sea).is_err());
    let neutral = (0..f.w.controller.len())
        .find(|&p| f.w.st.is_land(p) && f.w.controller[p] != ger && !f.w.wars.at_war(ger, f.w.controller[p].raw()))
        .unwrap() as u32;
    assert!(aoww_core::sim::paradrop::paradrop_plan(&f.w, CountryId(ger), division, neutral).is_err(), "only own or enemy land");
    // A smaller, 0.5-weight template needs 23 flights but still 50 ready planes.
    f.w.training_state.templates[ger as usize][f.template]
        .set_layout_cells(&[(0, 1, "empty"), (0, 2, "empty")], &f.w.st.unit_data)
        .unwrap();
    assert_eq!(paradrop_planes_needed(&f.w, &f.w.training_state.templates[ger as usize][f.template]), 23);
    f.w.air.wings.iter_mut().filter(|x| x.owner == ger && x.wing_type == AirWingType::Transport).for_each(|x| x.count = 49);
    assert!(aoww_core::sim::paradrop::paradrop_plan(&f.w, CountryId(ger), division, target).is_err());
    // Not an idle wing (a mission) does not count either.
    f.w.air.wings.iter_mut().filter(|x| x.owner == ger && x.wing_type == AirWingType::Transport).for_each(|x| x.count = 80);
    assert!(aoww_core::sim::paradrop::paradrop_plan(&f.w, CountryId(ger), division, target).is_ok());
    f.w.air
        .wings
        .iter_mut()
        .filter(|x| x.owner == ger && x.wing_type == AirWingType::Transport)
        .for_each(|x| x.mission = AirMission::CloseAirSupport);
    assert!(aoww_core::sim::paradrop::paradrop_plan(&f.w, CountryId(ger), division, target).is_err());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn air_superiority_uses_live_missions_efficiency_and_original_ratio_boundaries() {
    let Some(mut f) = fixture(3) else { return };
    only_manual_fighters(&mut f);
    let enemy = tag("POL");
    f.w.wars.declare(f.ger, enemy);
    let division = f.division;
    let target = f.target;

    for (threshold, friendly, hostile, just_below_friendly, just_below_hostile) in
        [(0.7, 70, 30, 69, 31), (0.8, 80, 20, 79, 21), (0.9, 90, 10, 89, 11)]
    {
        set_define(&mut f.w, |d| d.paradrop_air_superiority_ratio = threshold);
        only_manual_fighters(&mut f);
        let own = fighter(&mut f.w, f.ger, 0, friendly);
        fighter(&mut f.w, enemy, 0, hostile);
        assert!(
            aoww_core::sim::paradrop::paradrop_plan(&f.w, CountryId(f.ger), division, target).is_ok(),
            "{}/{} meets {threshold}",
            friendly,
            friendly + hostile
        );

        f.w.air.wings.iter_mut().find(|wing| wing.id == own).unwrap().count = just_below_friendly;
        f.w.air.wings.iter_mut().find(|wing| wing.owner == enemy).unwrap().count = just_below_hostile;
        assert!(
            aoww_core::sim::paradrop::paradrop_plan(&f.w, CountryId(f.ger), division, target).is_err(),
            "{}/{} is below {threshold}",
            just_below_friendly,
            just_below_friendly + just_below_hostile
        );
    }

    // Planning reads a wing's current mission and efficiency without waiting for an air-phase cache.
    set_define(&mut f.w, |d| d.paradrop_air_superiority_ratio = 0.7);
    only_manual_fighters(&mut f);
    let own = fighter(&mut f.w, f.ger, 0, 70);
    fighter(&mut f.w, enemy, 0, 30);
    assert!(aoww_core::sim::paradrop::paradrop_plan(&f.w, CountryId(f.ger), division, target).is_ok());
    f.w.air.wings.iter_mut().find(|wing| wing.id == own).unwrap().mission = AirMission::None;
    assert!(
        aoww_core::sim::paradrop::paradrop_plan(&f.w, CountryId(f.ger), division, target).is_err(),
        "a wing switched off its mission stops contributing immediately"
    );
    f.w.air.wings.iter_mut().find(|wing| wing.id == own).unwrap().mission = AirMission::AirSuperiority;
    f.w.air.wings.iter_mut().find(|wing| wing.id == own).unwrap().mission_efficiency = 99;
    assert!(
        aoww_core::sim::paradrop::paradrop_plan(&f.w, CountryId(f.ger), division, target).is_err(),
        "lower efficiency reduces its current sorties immediately"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn enemy_air_strength_is_combined_and_neutral_wings_do_not_change_the_result() {
    let Some(mut f) = fixture(3) else { return };
    only_manual_fighters(&mut f);
    let pol = tag("POL");
    let fra = tag("FRA");
    let ita = tag("ITA");
    f.w.wars.declare(f.ger, pol);
    f.w.wars.declare(f.ger, fra);
    let own_fighter = fighter(&mut f.w, f.ger, 0, 70);
    let pol_fighter = fighter(&mut f.w, pol, 0, 15);
    let fra_fighter = fighter(&mut f.w, fra, 0, 15);
    assert!(
        aoww_core::sim::paradrop::paradrop_plan(&f.w, CountryId(f.ger), f.division, f.target).is_ok(),
        "separate enemies sum to the 70% threshold"
    );

    f.w.air.wings.iter_mut().find(|wing| wing.id == own_fighter).unwrap().count = 68;
    f.w.air.wings.iter_mut().find(|wing| wing.id == pol_fighter).unwrap().count = 16;
    f.w.air.wings.iter_mut().find(|wing| wing.id == fra_fighter).unwrap().count = 16;
    fighter(&mut f.w, ita, 0, 1_000);
    assert!(
        aoww_core::sim::paradrop::paradrop_plan(&f.w, CountryId(f.ger), f.division, f.target).is_err(),
        "a neutral country's fighters cannot turn the 68/100 ratio into a pass"
    );

    f.w.air.wings.iter_mut().find(|wing| wing.id == own_fighter).unwrap().count = 70;
    f.w.air.wings.iter_mut().find(|wing| wing.id == pol_fighter).unwrap().count = 15;
    f.w.air.wings.iter_mut().find(|wing| wing.id == fra_fighter).unwrap().count = 15;
    assert!(
        aoww_core::sim::paradrop::paradrop_plan(&f.w, CountryId(f.ger), f.division, f.target).is_ok(),
        "the same neutral wing cannot drag a passing 70/100 ratio below the threshold"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn only_an_ally_fighting_one_of_the_owners_enemies_contributes_and_no_enemy_is_enough_to_launch() {
    let Some(mut f) = fixture(3) else { return };
    only_manual_fighters(&mut f);
    let enemy = tag("POL");
    let ally = tag("ITA");
    f.w.wars.declare(f.ger, enemy);
    f.w.diplomacy.factions.leader[f.ger as usize] = Some(f.ger);
    f.w.diplomacy.factions.leader[ally as usize] = Some(f.ger);
    fighter(&mut f.w, ally, 0, 70);
    fighter(&mut f.w, enemy, 0, 30);
    f.w.wars.declare(ally, enemy);
    assert!(
        aoww_core::sim::paradrop::paradrop_plan(&f.w, CountryId(f.ger), f.division, f.target).is_ok(),
        "a faction member engaged against the same enemy contributes"
    );

    f.w.wars.end(ally, enemy);
    assert!(
        aoww_core::sim::paradrop::paradrop_plan(&f.w, CountryId(f.ger), f.division, f.target).is_err(),
        "a faction member not yet at war contributes nothing"
    );

    only_manual_fighters(&mut f);
    assert!(
        aoww_core::sim::paradrop::paradrop_plan(&f.w, CountryId(f.ger), f.division, f.target).is_ok(),
        "zero hostile fighters allows departure even with zero friendly fighters"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn air_superiority_is_required_in_the_base_target_and_each_crossed_route_zone() {
    let Some(mut f) = fixture(3) else { return };
    only_manual_fighters(&mut f);
    let enemy = tag("POL");
    f.w.wars.declare(f.ger, enemy);
    let base_state = f.w.air.wings.iter().find(|wing| wing.owner == f.ger && wing.wing_type == AirWingType::Transport).unwrap().base_state;
    let airport = aoww_core::sim::raids::setup::air_base_location(&f.w, base_state as usize).unwrap();
    let base = airport.province;
    let from = airport.position;
    let max_range = air_range_px(&f.w.st, AirWingType::Transport);
    let target_and_crossing = (0..f.w.controller.len())
        .filter(|&p| p as u32 != base && f.w.st.is_land(p) && f.w.controller[p] == f.ger)
        .filter_map(|target| {
            let to = *f.w.st.map.centroid.get(target)?;
            if (to.0 - from.0).hypot(to.1 - from.1) > max_range {
                return None;
            }
            let pixels = aoww_sim_naval_air::paradrop::paradrop_route_pixels(f.w.st.map.width, f.w.st.map.height, from, to)?;
            let crossing = pixels
                .into_iter()
                .map(|px| f.w.st.map.pixels[px] as u32)
                .find(|&province| province != base && province != target as u32)?;
            Some((target as u32, crossing))
        })
        .next()
        .expect("a reachable route with a distinct crossed province");
    f.target = target_and_crossing.0;
    let crossed = target_and_crossing.1;
    fighter(&mut f.w, enemy, 1, 100);
    assert!(
        aoww_core::sim::paradrop::paradrop_plan(&f.w, CountryId(f.ger), f.division, f.target).is_ok(),
        "hostile strength in an unrelated zone does not block the route"
    );

    for province in [base, f.target, crossed] {
        put_all_provinces_in_zone(&mut f.w, 0);
        set_province_zone(&mut f.w, province, 1);
        assert!(
            aoww_core::sim::paradrop::paradrop_plan(&f.w, CountryId(f.ger), f.division, f.target).is_err(),
            "province {province} adds a hostile zone to the route"
        );
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_rejected_paradrop_command_has_no_world_side_effects() {
    let Some(mut f) = fixture(3) else { return };
    only_manual_fighters(&mut f);
    let enemy = tag("POL");
    f.w.wars.declare(f.ger, enemy);
    fighter(&mut f.w, enemy, 0, 100);
    let before = aoww_core::sim::world_day::checksum(&f.w);
    aoww_core::testkit::scenarios::apply(
        &mut f.w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(f.ger), division: f.division, target: f.target }),
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&f.w), before, "a rejected order leaves the world untouched");
    assert!(f.w.logistics.transit.paradrops.is_empty());
    assert!(f.w.logistics.transit.lifts.is_empty());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_drop_moves_the_division_sets_organisation_and_keeps_the_wings_busy() {
    let Some(mut f) = fixture(3) else { return };
    let (ger, division, target) = (f.ger, f.division, f.target);
    aoww_core::testkit::scenarios::apply(
        &mut f.w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(ger), division, target }),
    );
    assert!(division_in_airborne_transit(&f.w, division), "reservation freezes cargo before arrival");
    assert!(f.w.logistics.transit.paradrops.is_empty());
    let hoisted = aoww_core::sim::nuclear_strikes::military_hour(&f.w) + 1;
    advance_airborne_flights(&mut f.w, hoisted);
    let d = f.w.divisions.iter().find(|d| d.id == division).unwrap();
    assert_eq!((d.loc, d.org, d.next, d.manual), (target, 400, NO_HOP, true), "PARACHUTE_COMPLETE_ORG 0.4");
    assert_eq!(
        f.w.logistics.transit.paradrops,
        vec![ParaDrop {
            division,
            drop_day: f.w.day,
            org_mark: 400,
            drop_hour: f.w.day * 24 + 1,
            target: NO_HOP,
            supply_grace_until_hour: 0,
        }]
    );
    assert!(f.w.logistics.transit.lifts.is_empty(), "actual flights replace legacy whole-day lifts");
    // A zero-length fixture route returns immediately; a real route keeps its
    // assigned physical planes busy until their actual return.
    let other = f.w.divisions.iter().position(|d| d.owner == ger && d.id != division && d.loc != target).unwrap();
    f.w.divisions[other].template_id = f.template as u8;
    let other_id = f.w.divisions[other].id;
    assert!(f.w.air.airborne_runtime.flights.is_empty());
    assert!(aoww_core::sim::paradrop::paradrop_plan(&f.w, CountryId(ger), other_id, target).is_ok());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_dropped_division_regains_organisation_slowly_for_five_days() {
    let Some(mut f) = fixture(3) else { return };
    let (ger, division, target) = (f.ger, f.division, f.target);
    aoww_core::testkit::scenarios::apply(
        &mut f.w,
        &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(ger), division, target }),
    );
    let hoisted = aoww_core::sim::nuclear_strikes::military_hour(&f.w) + 1;
    advance_airborne_flights(&mut f.w, hoisted);
    let org = |w: &World| w.divisions.iter().find(|d| d.id == division).unwrap().org;
    // Hourly movement applies the penalty before capping; daily cleanup must
    // never cut an already recorded gain a second time.
    let di = f.w.divisions.iter().position(|d| d.id == division).unwrap();
    f.w.divisions[di].org = 500;
    tick_paradrops(&mut f.w);
    assert_eq!(org(&f.w), 500);
    assert_eq!(f.w.logistics.transit.paradrops[0].org_mark, 500);
    assert!((f.w.logistics.transit.paradrops[0].regain_multiplier(120, &f.w.st.defines) - 0.2).abs() < 1e-6);
    assert_eq!(f.w.logistics.transit.paradrops[0].regain_multiplier(121, &f.w.st.defines), 1.0);
    // Losses are not softened.
    f.w.divisions[di].org = 300;
    tick_paradrops(&mut f.w);
    assert_eq!(org(&f.w), 300);
    // After the five days the record is gone and regain is normal again.
    f.w.day += 5;
    f.w.divisions[di].org = 900;
    tick_paradrops(&mut f.w);
    assert_eq!((org(&f.w), f.w.logistics.transit.paradrops.len()), (900, 0));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_dropped_division_fights_30_percent_worse_for_48_hours() {
    let Some(mut f) = fixture(3) else { return };
    let d = &f.w.st.defines;
    assert_eq!((d.paradrop_penalty, d.paradrop_hours), (-0.3, 48));
    let p = ParaDrop { division: 1, drop_day: 10, org_mark: 0, drop_hour: 240, target: NO_HOP, supply_grace_until_hour: 0 };
    assert!(p.combat_penalty_active(10, d) && p.combat_penalty_active(11, d));
    assert!(!p.combat_penalty_active(12, d), "48 hours = two days");
    // Through the battle code: the penalised division's numbers are 0.7 of the others'.
    let n = f.w.st.map.num_provinces();
    let (mut start, mut list, mut fill) = (vec![0u32; n + 1], vec![0u32; f.w.divisions.len()], vec![0u32; n + 1]);
    index_divisions(&f.w.divisions, &mut start, &mut list, &mut fill);
    let named = aoww_core::testkit::equipment::named_division_combat(&f.w);
    let (mut dmg_org, mut dmg_str) = (vec![0i32; f.w.divisions.len()], vec![0i32; f.w.divisions.len()]);
    let id = f.w.divisions[0].id;
    let mut profile = |paradrops: &[ParaDrop], day: u32| {
        let bt = BattleView {
            peace_credit: None,
            intel_credit: None,
            targeted_combat: &[],
            extras: Default::default(),
            active_ciphers: &[],
            paradrops,
            day,
            landings: &[],
            hour: day * 24,
            divisions: &f.w.divisions,
            div_start: &start,
            div_list: &list,
            tc: &f.w.countries.template_combat,
            named_combat: &named,
            orders: &f.w.combat.order_fields,
            dmg_org: aoww_core::testkit::scenarios::atomic_i32(&mut dmg_org),
            dmg_str: aoww_core::testkit::scenarios::atomic_i32(&mut dmg_str),
            reserve: None,
        };
        let side = combat::Side::new(&bt, &f.w.st.defines, &[(0, 1.0, 1.0)], 1000.0, &[], &Default::default());
        side.front[0].1
    };
    let plain = profile(&[], 10);
    let dropped =
        profile(&[ParaDrop { division: id, drop_day: 10, org_mark: 0, drop_hour: 240, target: NO_HOP, supply_grace_until_hour: 0 }], 11);
    let expired =
        profile(&[ParaDrop { division: id, drop_day: 10, org_mark: 0, drop_hour: 240, target: NO_HOP, supply_grace_until_hour: 0 }], 12);
    assert!(plain.soft_attack > 0.0 && plain.defense > 0.0);
    for (a, b) in [
        (dropped.soft_attack, plain.soft_attack),
        (dropped.hard_attack, plain.hard_attack),
        (dropped.defense, plain.defense),
        (dropped.breakthrough, plain.breakthrough),
    ] {
        assert!((a - 0.7 * b).abs() <= 1e-4 * b.abs().max(1.0), "{a} vs 0.7 * {b}");
    }
    assert_eq!((expired.soft_attack, expired.defense), (plain.soft_attack, plain.defense));
    f.w.day = 0;
}

#[test]
fn paradrop_saved_hour_boundaries_accept_in_day_arrivals_and_reject_future_dates() {
    fn roundtrip(w: &World, drop: ParaDrop) -> Result<Vec<ParaDrop>, String> {
        let mut source = w.clone();
        source.logistics.transit.paradrops = vec![drop];
        source.logistics.transit.lifts.clear();
        source.air.invasions.clear();
        let header = aoww_core::testkit::steps::save_header(&source);
        let mut writer = Bin::writer();
        writer.header(&mut header.clone());
        state_paradrops(&mut source, &mut writer);
        let mut loaded = w.clone();
        loaded.logistics.transit.paradrops.clear();
        loaded.logistics.transit.lifts.clear();
        loaded.air.invasions.clear();
        let mut reader = Bin::reader(writer.written()?);
        reader.header(&mut header.clone());
        state_paradrops(&mut loaded, &mut reader);
        reader.done()?;
        Ok(loaded.logistics.transit.paradrops)
    }

    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    w.day = 7;
    let division = w.divisions[0].id;
    for (drop_day, drop_hour) in [(7, 168), (7, 169), (7, 191), (6, 167)] {
        let drop = ParaDrop { division, drop_day, drop_hour, org_mark: FULL, ..Default::default() };
        let restored = roundtrip(&w, drop).unwrap_or_else(|error| panic!("current format, day {drop_day}, hour {drop_hour}: {error}"));
        assert_eq!(restored, vec![drop], "current format must retain the actual valid arrival hour");
    }
    for (drop_day, drop_hour) in [(8, 192), (7, 167), (7, 192)] {
        let drop = ParaDrop { division, drop_day, drop_hour, org_mark: FULL, ..Default::default() };
        let error = roundtrip(&w, drop).expect_err("future days and inconsistent day/hour pairs must be rejected");
        assert!(error.contains("invalid paradrop hourly state"), "current format, day {drop_day}, hour {drop_hour}: {error}");
    }
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn paradrops_are_the_same_for_any_thread_count() {
    use rayon::ThreadPoolBuilder;
    let run = |threads: usize| {
        let pool = ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
        pool.install(|| {
            let mut f = fixture(3).expect("real data");
            let (ger, division, target) = (f.ger, f.division, f.target);
            aoww_core::testkit::scenarios::apply(
                &mut f.w,
                &Command::Paradrop(aoww_core::sim::ParadropCommand::Paradrop { owner: CountryId(ger), division, target }),
            );
            for _ in 0..12 {
                aoww_core::sim::world_day::step_day(&mut f.w);
            }
            aoww_core::sim::world_day::checksum(&f.w)
        })
    };
    let Some(_) = world() else { return };
    let one = run(1);
    assert_eq!(one, run(8));
}

/// Writes a scenario for the CLI evidence (run with `AOWW_SCENARIO_OUT`): Germany owns the
/// paratrooper technology, and the province to drop onto is written next to the file.
#[test]
#[ignore]
fn paradrop_write_cli_scenario() {
    let Some(path) = std::env::var_os("AOWW_SCENARIO_OUT") else {
        return;
    };
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let c = data.tag("GER").unwrap();
    for (i, tech) in w.st.tech.techs.iter().enumerate() {
        if tech.enables_subunits.iter().any(|u| u == "paratrooper") {
            w.research.researched[c as usize][i] = true;
        }
    }
    w.experience.army_experience[c as usize] = 50_000;
    w.pools.manpower[c as usize] = 5_000_000;
    w.training_state.recruit_manual[c as usize] = true;
    let wing = w.air.wings.iter().find(|x| x.owner == c && x.wing_type == AirWingType::Transport).unwrap();
    let base = w.st.states[wing.base_state as usize].capital;
    let (bx, by) = w.st.map.centroid[base as usize];
    let target = (0..w.controller.len())
        .filter(|&p| p as u32 != base && w.controller[p] == c && w.st.is_land(p))
        .min_by_key(|&p| {
            let (x, y) = w.st.map.centroid[p];
            (((x - bx).powi(2) + (y - by).powi(2)).sqrt() * 100.0) as i64
        })
        .unwrap();
    std::fs::write(format!("{}.target", path.to_string_lossy()), target.to_string()).unwrap();
    aoww_core::sim::save_state::save_to(&w, std::path::Path::new(&path)).unwrap();
}

/// Builds an actual-map blocked-airspace scenario and a CLI input script. Run the ignored test
/// with `AOWW_C5_SCENARIO_OUT=<path>` to write the save, `.cli`, and `.meta` files. The script
/// first proves a prepared plan waits through hostile superiority, then issues live CLI air
/// missions, makes one direct drop, saves/reloads the partial plan, waits for the lift to return,
/// and retries the exact remaining member.
#[test]
#[ignore]
fn paradrop_write_cli_superiority_retry_scenario() {
    use aoww_sim_naval_air::paradrop::{paradrop_air_route_provinces, paradrop_air_route_zones};
    use std::path::{Path, PathBuf};

    let Some(raw_path) = std::env::var_os("AOWW_C5_SCENARIO_OUT") else {
        return;
    };
    let path = PathBuf::from(raw_path);
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        panic!("real game data is required to build the C5 CLI scenario");
    };
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();

    let mut template = DivisionTemplate { name: "C5 CLI Paratroopers".into(), ..Default::default() };
    template.set_layout_cells(&[(0, 0, "paratrooper"), (0, 1, "paratrooper"), (0, 2, "paratrooper")], &w.st.unit_data).unwrap();
    for (i, tech) in w.st.tech.techs.iter().enumerate() {
        if tech.enables_subunits.iter().any(|u| u == "paratrooper") {
            w.research.researched[ger as usize][i] = true;
        }
    }
    w.training_state.templates[ger as usize].push(template);
    let template_id = (w.training_state.templates[ger as usize].len() - 1) as u8;

    aoww_core::testkit::refresh_fixture_technology_totals(&mut w, ger);
    let transport_index = w
        .air
        .wings
        .iter()
        .position(|wing| wing.owner == ger && wing.wing_type == AirWingType::Transport)
        .expect("the real 1936 scenario has a German transport wing");
    let transport_id = w.air.wings[transport_index].id;
    let base_state = w.air.wings[transport_index].base_state;
    let start = aoww_core::sim::raids::setup::air_base_location(&w, base_state as usize).unwrap().province;
    // Keep only one usable lift so both the first drop and the retry have a stable round trip.
    w.air.wings.retain(|wing| wing.owner != ger || wing.wing_type != AirWingType::Transport || wing.id == transport_id);
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    let transport_index =
        w.air.wings.iter().position(|wing| wing.id == transport_id).expect("the selected transport wing remains in the fixture");
    w.logistics.transit.lifts.clear();
    w.logistics.transit.paradrops.clear();
    w.air.invasions.clear();

    let mut divisions: Vec<u32> =
        w.divisions.iter().filter(|division| division.owner == ger && division.strength > 0).map(|division| division.id).take(2).collect();
    divisions.sort_unstable();
    assert_eq!(divisions.len(), 2, "Germany needs two existing divisions");
    for army in &mut w.army_command.armies {
        army.divisions.retain(|id| !divisions.contains(id));
    }
    for division in &mut w.divisions {
        if divisions.contains(&division.id) && division.owner == ger {
            division.template_id = template_id;
            division.loc = start;
            division.strength = FULL;
            division.org = FULL;
            division.manual = true;
            division.next = NO_HOP;
            division.progress_m = 0;
            division.order = NO_HOP;
            division.order_slot = u16::MAX;
            division.front = aoww_types::CountryId(NONE);
            division.army = NONE;
        }
    }

    let reachable_base = |world: &World, owner: u16, zone: u16| {
        (0..world.st.states.len()).find(|&state| {
            world.state_owner[state] == owner
                && is_air_base_of(world, state, CountryId(owner))
                && air_zone_in_range(world, AirWingType::Fighter, state as u16, zone)
        })
    };

    // Use one unoccupied, own-land target which is reachable by the real transport and for
    // which the real route zones can receive actual German and Polish wings.
    let needed = aoww_core::sim::paradrop::paradrop_planes_required(&w, &w.training_state.templates[ger as usize][template_id as usize]);
    // One wing handles one member, including on the snowy day after reload.
    // The next day's 70% weather factor still needs to cover the 68-plane lift.
    w.air.wings[transport_index].count = needed.max(100);
    w.air.wings[transport_index].days_in_zone = 90;
    w.air.wings[transport_index].mission = AirMission::None;
    w.air.wings[transport_index].target_zone = None;
    w.buildings.state_air_base[base_state as usize] = 10;
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w.pools.transports[ger as usize] = w.pools.transports[ger as usize].max(w.air.wings[transport_index].count as i32);
    aoww_core::testkit::steps::synchronize_aircraft_service(&mut w).expect("synchronize transport batches before checking coverage");
    let (sx, sy) = w.st.map.centroid[start as usize];
    let (_, _, target, zones) = (0..w.controller.len())
        .filter(|&province| {
            province as u32 != start
                && w.st.is_land(province)
                && w.controller[province] == ger
                && !w.divisions.iter().any(|division| division.loc == province as u32 && division.strength > 0)
        })
        .filter_map(|province| {
            let zones = paradrop_air_route_zones(&w, base_state, province)?;
            if zones.iter().any(|&zone| reachable_base(&w, ger, zone).is_none() || reachable_base(&w, pol, zone).is_none()) {
                return None;
            }
            aoww_core::sim::paradrop::paradrop_plan(&w, CountryId(ger), divisions[0], province as u32).ok()?;
            let (x, y) = w.st.map.centroid[province];
            let distance = ((x - sx).powi(2) + (y - sy).powi(2)).sqrt();
            Some((zones.len(), (distance * 100.0) as u32, province as u32, zones))
        })
        .min_by_key(|(zone_count, distance, province, _)| (*zone_count, *distance, *province))
        .expect("find a reachable real-map target whose route zones both countries can cover");

    let launch_plan = aoww_core::sim::paradrop::paradrop_plan(&w, CountryId(ger), divisions[1], target)
        .expect("fixture is legal before hostile air is added");
    let flight_days = launch_plan.wings.iter().map(|(_, days)| *days).max().unwrap_or(1);
    assert!(flight_days > 0);

    // Provision both sides before standing down the friendly wing. An idle
    // wing alone would not request its base's fuel for the first live order.
    w.air.wings.retain(|wing| (wing.owner != ger && wing.owner != pol) || wing.wing_type != AirWingType::Fighter);
    let mut friendly = Vec::new();
    let first_fighter = w.air.wings.len();
    for &zone in &zones {
        for (owner, count) in [(ger, 500_u32), (pol, 100_u32)] {
            let state = reachable_base(&w, owner, zone).expect("selected route zone has an airbase");
            let mut wing = new_wing(&mut w, CountryId(owner), state as u16, AirWingType::Fighter, count);
            wing.target_zone = Some(zone);
            wing.mission = AirMission::AirSuperiority;
            wing.days_in_zone = 90;
            let id = wing.id;
            w.air.wings.push(wing);
            if owner == ger {
                friendly.push((id, zone));
            }
        }
    }
    w.pools.fighters[ger as usize] = w.pools.fighters[ger as usize].max((zones.len() * 500) as i32);
    w.pools.fighters[pol as usize] = w.pools.fighters[pol as usize].max((zones.len() * 100) as i32);
    w.pools.fuel[ger as usize] = w.pools.max_fuel[ger as usize].max(1_000_000);
    w.pools.max_fuel[ger as usize] = w.pools.fuel[ger as usize];
    w.pools.fuel[pol as usize] = w.pools.max_fuel[pol as usize].max(1_000_000);
    w.pools.max_fuel[pol as usize] = w.pools.fuel[pol as usize];
    aoww_core::testkit::scenarios::reconcile_carrier_air_wings(&mut w);
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    aoww_core::testkit::steps::synchronize_aircraft_service(&mut w).expect("match the fixture fighter wings to their inventories");
    // A region can be very large. The first in-range base may reach only a
    // remote corner, leaving the actual route with no sorties. Use the real
    // model batches at each owned base, just as the route check does.
    let route = paradrop_air_route_provinces(&w, base_state, target as usize).unwrap();
    for i in first_fighter..w.air.wings.len() {
        let wing = w.air.wings[i];
        let zone = wing.target_zone.unwrap();
        let (sorties, state) = (0..w.st.states.len())
            .filter(|&state| w.state_owner[state] == wing.owner && is_air_base_of(&w, state, CountryId(wing.owner)))
            .map(|state| {
                let mut wing = wing;
                wing.base_state = state as u16;
                let projected = aoww_core::testkit::scenarios::air_mission_base_assessment(&w, &wing);
                wing.mission_efficiency = projected.efficiency;
                let reachable = route
                    .iter()
                    .copied()
                    .filter(|&p| w.st.prov_air_zone[p] == zone)
                    .map(|p| aoww_sim_naval_air::aircraft_designs::aircraft_sorties_at(&w, aoww_core::sim::naval_air_rules(), &wing, p))
                    .max()
                    .unwrap_or(0);
                (projected.sorties.min(reachable), state)
            })
            .max()
            .expect("at least one owned base");
        assert!(sorties > 0, "no coverage on route for country {} in zone {zone}", wing.owner);
        w.air.wings[i].base_state = state as u16;
        w.buildings.state_air_base[state] = w.buildings.state_air_base[state].max(10);
    }
    aoww_core::testkit::fuel_fixture_airports(&mut w);
    w.wars.declare(ger, pol);
    let owner = CountryId(ger);
    aoww_core::sim::paradrop::paradrop_plan(&w, owner, divisions[0], target).expect("the live mission must open the route");
    for &(id, _) in &friendly {
        w.air.wings.iter_mut().find(|wing| wing.id == id).unwrap().mission = AirMission::None;
        aoww_sim_naval_air::air_operations::refresh_air_wing_efficiency(&mut w, aoww_core::sim::naval_air_rules(), id);
    }
    assert!(!aoww_core::sim::paradrop::paradrop_air_route_allowed(&w, CountryId(ger), base_state, target as usize));
    // Isolate the retry from AI retasking during preparation. The waiting
    // clock is covered separately. Both executions use the real launch rules.
    let plan = aoww_core::sim::paradrop::create_air_invasion(&mut w, owner, target, &divisions).unwrap();
    let pending = w.air.invasions.iter_mut().find(|p| p.id == plan).unwrap();
    pending.days_left = 0;
    pending.clock.work = w.st.defines.air_invasion_prepare_days as u64 * 24_000_000;
    assert_eq!(aoww_core::sim::paradrop::execute_air_invasion(&mut w, owner, plan).unwrap(), (0, 2));

    let script_path = PathBuf::from(format!("{}.cli", path.display()));
    let partial_save = PathBuf::from(format!("{}.partial.aoww", path.display()));
    let mut commands = vec![
        "auto-events on".to_owned(),
        "query airborne".to_owned(),
        "query divisions".to_owned(),
        format!("air_invasion_execute plan={plan}"),
        "query airborne".to_owned(),
    ];
    for (wing, zone) in &friendly {
        commands.push(format!("air_mission wing_id={wing} mission=air_superiority zone={zone}"));
    }
    commands.extend([
        format!("air_invasion_execute plan={plan}"),
        "query airborne".to_owned(),
        "query divisions".to_owned(),
        format!("save \"{}\"", partial_save.display()),
        format!("load \"{}\"", partial_save.display()),
        "query airborne".to_owned(),
        format!("step {flight_days}"),
        format!("air_invasion_execute plan={plan}"),
        "query airborne".to_owned(),
        "query divisions".to_owned(),
    ]);
    if let Some(parent) = script_path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(&script_path, commands.join("\n") + "\n").unwrap();
    let meta = format!(
        "start={start}\ntarget={target}\nfirst_division={}\nsecond_division={}\nplan={plan}\nflight_days={flight_days}\nzones={}\nfriendly_wings={}\n",
        divisions[0],
        divisions[1],
        zones.iter().map(u16::to_string).collect::<Vec<_>>().join(","),
        friendly.iter().map(|(id, zone)| format!("{id}@{zone}")).collect::<Vec<_>>().join(","),
    );
    std::fs::write(format!("{}.meta", path.display()), meta).unwrap();
    aoww_core::sim::save_state::save_to(&w, Path::new(&path)).unwrap();
}
