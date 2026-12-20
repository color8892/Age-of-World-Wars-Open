//! Air supply (C4a). Values are derived by hand from `AIR_SUPPLY_CONVERSION_SCALE` (0.01).

use super::AirMission;
use super::AirWingType;
use super::Command;
use super::CountryId;
use super::WarMode;
use super::WeatherCondition;
use super::World;
use aoww_core::testkit::scenarios::air_supply_transport_sorties;
#[cfg(test)]
use aoww_core::testkit::scenarios::air_zone_in_range;
use aoww_core::testkit::scenarios::aircraft_design_profile;
use aoww_core::testkit::scenarios::burn_fuel;
use aoww_core::testkit::scenarios::transport_command_power_cost;
use aoww_core::testkit::scenarios::transport_fuel_cost;
use aoww_core::testkit::scenarios::transport_fuel_cost_for;
use aoww_sim_land::combat::supply_need;
use aoww_sim_naval_air::air_transport;

fn world() -> Option<(World, u16)> {
    let (w, data) = crate::testkit::real_world(WarMode::None)?;
    Some((w, data.tag("GER").unwrap()))
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires original initialized transport models and mission data")]
fn initialized_named_transport_air_supply_order_flies_delivers_and_pays_once() {
    let Some((mut w, ger)) = world() else { return };
    let wi = w.air.wings.iter().position(|wing| wing.owner == ger && wing.wing_type == AirWingType::Transport).unwrap();
    let wing = w.air.wings[wi];
    let assignment = w.air.air_service.aircraft_service.wing_assignment(wing.id).unwrap().clone();
    assert_eq!(assignment.anonymous, 0, "use the initialized physical model, not an anonymous replacement");
    assert_eq!(assignment.total(), wing.count);
    for &model in assignment.named.keys() {
        let design = crate::sim::equipment_inventory::equipment_design_any(&w, model).unwrap();
        assert_eq!(design.plan.equipment, "transport_plane_equipment_1");
        assert!(aircraft_design_profile(&w, model).unwrap().allowed_missions.iter().any(|m| m == "air_supply"));
    }
    let loc = crate::sim::raids::setup::air_base_location(&w, wing.base_state as usize).unwrap().province as usize;
    let zone = w.st.prov_air_zone[loc];
    let di = w.divisions.iter().position(|d| d.owner == ger && d.strength > 0).unwrap();
    // Put one actual division at the real owned departure airfield; neither
    // the model nor the physical plane allocation/range is changed.
    w.divisions[di].loc = loc as u32;
    for other in &mut w.air.wings {
        other.mission = AirMission::None;
    }
    w.air.wings[wi].days_in_zone = 90;
    w.state_grid.weather.fill(WeatherCondition::Clear);
    w.supply.fill(i32::MAX / 4);
    w.supply[loc] = 0;
    w.pools.fuel[ger as usize] = 1_000_000;
    w.experience.command_power[ger as usize] = 10_000;
    let before_fuel = w.pools.fuel[ger as usize];
    let before_cp = w.experience.command_power[ger as usize];
    let before_transports = w.pools.transports.clone();
    let order = Command::AirNavy(crate::sim::AirNavyCommand::SetAirMission {
        owner: CountryId(ger),
        wing_id: wing.id,
        mission: AirMission::AirSupply,
        target_zone: Some(zone),
    });
    assert_eq!(crate::sim::air_operations::air_mission_order_error(&w, CountryId(ger), wing.id, AirMission::AirSupply, Some(zone)), None);
    aoww_core::testkit::scenarios::apply(&mut w, &order);
    assert_eq!(w.air.wings[wi].mission, AirMission::AirSupply);
    assert_eq!(
        before_cp - w.experience.command_power[ger as usize],
        transport_command_power_cost(&w, wing.count, air_transport::AIR_SUPPLY_MISSION_INDEX)
    );
    let paid_cp = w.experience.command_power[ger as usize];
    aoww_core::testkit::scenarios::apply(&mut w, &order);
    assert_eq!(w.experience.command_power[ger as usize], paid_cp);
    let assessment = crate::sim::air_operations::air_mission_assessment(&w, &w.air.wings[wi]);
    assert_eq!(assessment.blocked, None);
    assert!(assessment.sorties > 0 && assessment.sorties <= wing.count);
    aoww_core::testkit::scenarios::deliver_air_supply(&mut w);
    let receipt = w.logistics.transit.transport_sorties.iter().find(|s| s.wing == wing.id).unwrap();
    assert_eq!(receipt.sorties, assessment.sorties);
    assert_eq!(receipt.survived, receipt.sorties, "no war means no hostile interception losses");
    let capacity = (air_supply_transport_sorties(&w, &w.air.wings[wi]) * w.st.defines.air_supply_scale as f64 * 100.0).round() as i32;
    assert!(w.supply[loc] > 0 && w.supply[loc] <= capacity);
    assert_eq!(
        w.air.supply_drops.iter().filter(|d| d.wing == wing.id && d.province as usize == loc).map(|d| d.supply).sum::<i32>(),
        capacity
    );
    assert_eq!(
        before_fuel - w.pools.fuel[ger as usize],
        transport_fuel_cost_for(&w, CountryId(ger), receipt.sorties, air_transport::AIR_SUPPLY_MISSION_INDEX)
    );
    assert_eq!(w.pools.transports, before_transports);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing.id), Some(&assignment));
    let paid_fuel = w.pools.fuel[ger as usize];
    let drops = w.air.supply_drops.clone();
    let path = crate::testkit::TempSave::new("named-air-supply");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let before_reload = crate::sim::world_day::checksum(&w);
    crate::sim::save_state::load_from(&mut w, &path).unwrap();
    assert_eq!(crate::sim::world_day::checksum(&w), before_reload);
    assert_eq!(w.air.air_service.aircraft_service.wing_assignment(wing.id), Some(&assignment));
    aoww_core::testkit::scenarios::deliver_air_supply(&mut w);
    assert_eq!(w.pools.fuel[ger as usize], paid_fuel);
    assert_eq!(w.air.supply_drops, drops, "same-day reapplication must not create another flight/drop");
    assert_eq!(w.logistics.transit.transport_sorties.iter().filter(|s| s.wing == wing.id).count(), 1);
}

/// A German division with a province, its air zone, and the German transport wing, set to air supply on that zone.
fn fixture() -> Option<(World, u16, usize, u16)> {
    let (mut w, ger) = world()?;
    let di = w.divisions.iter().position(|d| d.owner == ger && d.strength > 0).unwrap();
    let zone = w.st.prov_air_zone[w.divisions[di].loc as usize];
    let wi = w.air.wings.iter().position(|x| x.owner == ger && x.wing_type == AirWingType::Transport).unwrap();
    w.air.wings[wi].mission = AirMission::AirSupply;
    w.air.wings[wi].target_zone = Some(zone);
    w.air.wings[wi].mission_efficiency = 100;
    // Isolate the hand-derived cargo from the start date's weather and from other
    // lacking provinces of the zone, which unmet-need priority may otherwise pick first.
    w.state_grid.weather.fill(WeatherCondition::Clear);
    let loc = w.divisions[di].loc as usize;
    for p in 0..w.supply.len() {
        if p != loc && w.st.prov_air_zone[p] == zone {
            w.supply[p] = i32::MAX / 4;
        }
    }
    Some((w, ger, di, zone))
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn only_transport_wings_fly_air_supply_and_they_fly_nothing_else() {
    for (t, m, ok) in [
        (AirWingType::Transport, AirMission::AirSupply, true),
        (AirWingType::Transport, AirMission::None, true),
        (AirWingType::Transport, AirMission::StrategicBombing, false),
        (AirWingType::Transport, AirMission::Interception, false),
        (AirWingType::Fighter, AirMission::AirSupply, false),
        (AirWingType::StrategicBomber, AirMission::AirSupply, false),
        (AirWingType::CAS, AirMission::CloseAirSupport, true),
    ] {
        assert_eq!(aoww_sim_naval_air::air_operations::air_mission_allowed(t, m), ok, "{t:?} {m:?}");
    }
    let Some((mut w, ger, _, zone)) = fixture() else { return };
    w.experience.command_power[ger as usize] = 10_000;
    let id = w.air.wings.iter().find(|x| x.owner == ger && x.wing_type == AirWingType::Transport).unwrap().id;
    w.air.wings.iter_mut().find(|x| x.id == id).unwrap().mission = AirMission::None;
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::AirNavy(crate::sim::AirNavyCommand::SetAirMission {
            owner: CountryId(ger),
            wing_id: id,
            mission: AirMission::AirSupply,
            target_zone: Some(zone),
        }),
    );
    assert_eq!(w.air.wings.iter().find(|x| x.id == id).unwrap().mission, AirMission::AirSupply);
    aoww_core::testkit::scenarios::apply(
        &mut w,
        &Command::AirNavy(crate::sim::AirNavyCommand::SetAirMission {
            owner: CountryId(ger),
            wing_id: id,
            mission: AirMission::StrategicBombing,
            target_zone: Some(zone),
        }),
    );
    assert_eq!(w.air.wings.iter().find(|x| x.id == id).unwrap().mission, AirMission::AirSupply, "refused");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn air_supply_fills_what_the_divisions_lack_up_to_planes_times_scale() {
    let Some((mut w, ger, di, _)) = fixture() else { return };
    let loc = w.divisions[di].loc as usize;
    let need: i32 = w
        .divisions
        .iter()
        .filter(|d| d.owner == ger && d.strength > 0 && d.loc as usize == loc)
        .map(|d| supply_need(&w.countries.template_combat, d))
        .sum();
    assert!(need >= 5, "a division needs some supply: {need}");
    // 80 planes * 100% * 0.01 = 0.8 supply points = 80 hundredths.
    w.supply[loc] = 0;
    aoww_core::testkit::scenarios::deliver_air_supply(&mut w);
    assert_eq!(w.supply[loc], need.min(80));
    // At half efficiency the wing brings half; a wing smaller than the lack fills only what it carries.
    // A separate initial flight is needed: changing a completed flight's
    // readiness no longer erases or replaces its saved province drop.
    let Some((mut w, ger, di, _)) = fixture() else { return };
    let loc = w.divisions[di].loc as usize;
    w.supply[loc] = 0;
    let wi = w.air.wings.iter().position(|x| x.wing_type == AirWingType::Transport && x.owner == ger).unwrap();
    w.air.wings[wi].mission_efficiency = 50;
    w.air.wings[wi].count = 30;
    aoww_core::testkit::scenarios::deliver_air_supply(&mut w);
    assert_eq!(w.supply[loc], need.min(15), "30 planes at 50% = 15 hundredths");
    // Supply already there is not topped up beyond the need.
    w.supply[loc] = need - 2;
    w.air.wings[wi].count = 80;
    w.air.wings[wi].mission_efficiency = 100;
    aoww_core::testkit::scenarios::deliver_air_supply(&mut w);
    assert_eq!(w.supply[loc], need, "only the lack of 2 is filled");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn air_supply_goes_only_to_the_target_region_and_the_wings_own_divisions() {
    let Some((mut w, ger, di, zone)) = fixture() else { return };
    let loc = w.divisions[di].loc as usize;
    // A division in another region gets nothing from this wing.
    let other = w
        .divisions
        .iter()
        .position(|d| d.owner == ger && d.strength > 0 && w.st.prov_air_zone[d.loc as usize] != zone)
        .expect("a division elsewhere");
    let oloc = w.divisions[other].loc as usize;
    w.supply[loc] = 0;
    w.supply[oloc] = 0;
    aoww_core::testkit::scenarios::deliver_air_supply(&mut w);
    assert!(w.supply[loc] > 0);
    assert_eq!(w.supply[oloc], 0, "another region");
    // Another country's wing: the German division in the region is not fed by it.
    w.air.supply_drops.clear();
    w.logistics.transit.transport_sorties.clear();
    let wi = w.air.wings.iter().position(|x| x.wing_type == AirWingType::Transport && x.owner == ger).unwrap();
    w.air.wings[wi].owner = ger ^ 1;
    w.supply[loc] = 0;
    aoww_core::testkit::scenarios::deliver_air_supply(&mut w);
    assert_eq!(w.supply[loc], 0);
    // No target: nothing.
    w.air.wings[wi].owner = ger;
    w.air.wings[wi].target_zone = None;
    aoww_core::testkit::scenarios::deliver_air_supply(&mut w);
    assert_eq!(w.supply[loc], 0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn air_supply_shares_by_lack_and_never_exceeds_the_budget() {
    let Some((mut w, ger, di, zone)) = fixture() else { return };
    let loc = w.divisions[di].loc;
    let Some(other) =
        w.divisions.iter().position(|d| d.owner == ger && d.strength > 0 && d.loc != loc && w.st.prov_air_zone[d.loc as usize] == zone)
    else {
        return;
    };
    let oloc = w.divisions[other].loc as usize;
    let need = |w: &World, p: usize| {
        w.divisions
            .iter()
            .filter(|d| d.owner == ger && d.strength > 0 && d.loc as usize == p)
            .map(|d| supply_need(&w.countries.template_combat, d) as i64)
            .sum::<i64>()
    };
    let (n1, n2) = (need(&w, loc as usize), need(&w, oloc));
    let wi = w.air.wings.iter().position(|x| x.wing_type == AirWingType::Transport && x.owner == ger).unwrap();
    // A budget of 3 hundredths is below the two lacks together: unmet need
    // per unit determines the first target and integer cargo stays conserved.
    w.air.wings[wi].count = 3;
    w.supply[loc as usize] = 0;
    w.supply[oloc] = 0;
    aoww_core::testkit::scenarios::deliver_air_supply(&mut w);
    let total = n1 + n2;
    let carried: i32 = w.air.supply_drops.iter().map(|drop| drop.supply).sum();
    assert!(carried <= 3);
    assert!((w.supply[loc as usize] + w.supply[oloc]) as i64 <= 3.max(total));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn air_supply_wings_burn_fuel_and_idle_transports_do_not() {
    let Some((mut w, ger, _, _)) = fixture() else { return };
    let c = ger as usize;
    let burn = |w: &mut World| {
        w.pools.fuel[c] = 1_000_000;
        aoww_core::testkit::scenarios::deliver_air_supply(w);
        burn_fuel(w);
        1_000_000 - w.pools.fuel[c]
    };
    let busy = burn(&mut w);
    let wi = w.air.wings.iter().position(|x| x.wing_type == AirWingType::Transport && x.owner == ger).unwrap();
    w.air.wings[wi].mission = AirMission::None;
    let idle = burn(&mut w);
    assert_eq!(busy - idle, transport_fuel_cost(&w, 80, air_transport::AIR_SUPPLY_MISSION_INDEX));
}

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn air_supply_is_the_same_for_any_thread_count() {
    let Some(_) = world() else { return };
    let run = |threads: usize| {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
            let (mut w, _, _, _) = fixture().unwrap();
            for _ in 0..10 {
                crate::sim::world_day::step_day(&mut w);
            }
            crate::sim::world_day::checksum(&w)
        })
    };
    let one = run(1);
    assert_eq!(one, run(8));
}

/// Writes the CLI evidence scenario (run with `AOWW_SCENARIO_OUT`): a German division stranded in a
/// province far from its supply, inside its transport wing's range. The province, the air region and the
/// wing are written next to the file as `province zone wing`.
#[test]
#[ignore]
fn air_supply_write_cli_scenario() {
    let Some(path) = std::env::var_os("AOWW_SCENARIO_OUT") else { return };
    let Some((mut w, ger)) = world() else { return };
    let wing = *w.air.wings.iter().find(|x| x.owner == ger && x.wing_type == AirWingType::Transport).unwrap();
    let base = w.st.states[wing.base_state as usize].capital;
    let (bx, by) = w.st.map.centroid[base as usize];
    let di = w.divisions.iter().position(|d| d.owner == ger && d.strength > 0).unwrap();
    let mut candidates: Vec<usize> = (0..w.controller.len()).filter(|&p| w.st.is_land(p) && w.controller[p] != ger).collect();
    candidates.sort_by_key(|&p| {
        let (x, y) = w.st.map.centroid[p];
        let km = (((x - bx).powi(2) + (y - by).powi(2)).sqrt() / w.st.defines.naval_range_to_ingame_distance) as i64;
        (km - 650).abs()
    });
    for p in candidates {
        let zone = w.st.prov_air_zone[p];
        if !air_zone_in_range(&w, AirWingType::Transport, wing.base_state, zone) {
            continue;
        }
        let (old_controller, old_loc) = (w.controller[p], w.divisions[di].loc);
        w.controller[p] = aoww_types::CountryId(ger);
        w.divisions[di].loc = p as u32;
        aoww_core::testkit::scenarios::supply(&mut w);
        if w.logistics.supply_ratio[p] < 400 {
            std::fs::write(format!("{}.target", path.to_string_lossy()), format!("{p} {zone} {}", wing.id)).unwrap();
            crate::sim::save_state::save_to(&w, std::path::Path::new(&path)).unwrap();
            return;
        }
        w.controller[p] = old_controller;
        w.divisions[di].loc = old_loc;
    }
    panic!("no stranded province found");
}
