//! Actual-data publication preview and small GUI scenario exporter.
use aoww_core::sim::CountryId;

use crate::query::paradrop::{assessment, cancel_flight_command, catalog, overview, plan_assessment, validate_command};
use crate::view::paradrop::ParadropError;
use aoww_commands::Command;
use aoww_core::sim::{DivisionTemplate, NO_HOP, NONE, WarMode};
use aoww_world::World;
use aoww_world::types::{AirMission, AirWingType};

fn fixture() -> (World, u16, u32, u32, Vec<u32>) {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("real game data required");
    let owner = data.tag("GER").unwrap();
    let mut template = DivisionTemplate { name: "GUI Paratroopers".into(), ..Default::default() };
    template.set_layout_cells(&[(0, 0, "paratrooper")], &w.st.unit_data).unwrap();
    let needed = aoww_core::sim::paradrop::paradrop_planes_required(&w, &template);
    w.training_state.templates[owner as usize].push(template);
    let template_id = (w.training_state.templates[owner as usize].len() - 1) as u8;
    let wing = w.air.wings.iter().find(|a| a.owner == owner && a.wing_type == AirWingType::Transport).unwrap();
    let (wing_id, base) = (wing.id, wing.base_state);
    let target = w.st.states[base as usize].capital;
    // A location outside the transport's base state proves the UI filter adds no rule.
    let source = w
        .divisions
        .iter()
        .find(|d| d.owner == owner && d.loc != target && !w.st.states[base as usize].provinces.contains(&d.loc))
        .unwrap()
        .loc;
    w.air.wings.retain(|a| a.owner != owner || a.wing_type != AirWingType::Transport || a.id == wing_id);
    let a = w.air.wings.iter_mut().find(|a| a.id == wing_id).unwrap();
    a.count = needed;
    a.mission = AirMission::None;
    a.target_zone = None;
    a.days_in_zone = 30;
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    aoww_core::testkit::steps::synchronize_aircraft_service(&mut w).expect("match the single transport wing to its inventory");
    w.buildings.state_air_base[base as usize] = 10;
    w.state_grid.weather.fill(aoww_core::sim::WeatherCondition::Clear);
    w.pools.fuel[owner as usize] = 100_000;
    let ids: Vec<_> = w.divisions.iter().filter(|d| d.owner == owner && d.strength > 0).take(2).map(|d| d.id).collect();
    assert_eq!(ids.len(), 2);
    for army in &mut w.army_command.armies {
        army.divisions.retain(|id| !ids.contains(id));
    }
    for d in &mut w.divisions {
        if ids.contains(&d.id) {
            d.template_id = template_id;
            d.loc = source;
            d.strength = 1000;
            d.org = 1000;
            d.manual = true;
            d.next = NO_HOP;
            d.order = NO_HOP;
            d.front = aoww_types::CountryId(NONE);
            d.army = NONE;
        }
    }
    w.logistics.transit.lifts.clear();
    w.logistics.transit.paradrops.clear();
    w.air.invasions.clear();
    for &id in &ids {
        assert!(aoww_core::sim::paradrop::paradrop_plan(&w, CountryId(owner), id, target).is_ok());
    }
    (w, owner, source, target, ids)
}

fn cancel_and_remove_transports(w: &mut World, owner: u16, plan: u32) {
    let cmd = Command::Paradrop(aoww_commands::ParadropCommand::CancelAirInvasion { owner: CountryId(owner), plan });
    aoww_core::testkit::assert_statecraft_matches_preview(w, &cmd);
    let result = aoww_core::sim::world_commands::apply_commands(w, &[cmd]);
    assert!(result.rejected.is_empty(), "{:?}", result.rejected);
    // Cancelling before departure releases the reserved aircraft. Only now
    // can the fixture return the wing to stock without orphaning a flight.
    let after = overview(&aoww::query::RULES, w, owner);
    assert!(after.plans.is_empty() && after.flights.is_empty());
    assert!(after.outcomes.iter().any(|h| h.result == "cancelled" && h.delivered == 0));
    w.air.wings.retain(|a| a.owner != owner || a.wing_type != AirWingType::Transport);
    aoww_core::sim::air_wing_names::reconcile_air_wing_names(w);
    aoww_core::testkit::steps::synchronize_aircraft_service(w).expect("return the cancelled lift to stock");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn paradrop_query_matches_partial_launch_and_keeps_preparation_creation_separate() {
    let (mut w, owner, source, target, ids) = fixture();
    let before = aoww_core::sim::world_day::checksum(&w);
    let draft = assessment(&aoww::query::RULES, &w, owner, target, &ids);
    assert_eq!(draft.create_error, None);
    assert_eq!((draft.launchable, draft.remaining), (1, 1));
    assert_eq!(draft.members[1].error, Some(ParadropError::InsufficientTransport));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(catalog(&aoww::query::RULES, &w, owner).sources.contains(&source));
    let plan = aoww_core::sim::paradrop::create_air_invasion(&mut w, CountryId(owner), target, &ids).unwrap();
    w.air.invasions.iter_mut().find(|p| p.id == plan).unwrap().days_left = 1;
    w.air.invasions.iter_mut().find(|p| p.id == plan).unwrap().clock.work =
        (w.st.defines.air_invasion_prepare_days as u64 - 1) * 24_000_000;
    assert_eq!(plan_assessment(&aoww::query::RULES, &w, owner, plan).execute_error, Some(ParadropError::Preparing));
    aoww_core::sim::world_day::step_day(&mut w);
    // step_day draws the next day's weather; these witnesses launch in clear weather.
    w.state_grid.weather.fill(aoww_core::sim::WeatherCondition::Clear);
    let preview = plan_assessment(&aoww::query::RULES, &w, owner, plan);
    assert_eq!(preview.execute_error, None);
    let expected = (preview.launchable, preview.remaining);
    assert_eq!(aoww_core::sim::paradrop::execute_air_invasion(&mut w, CountryId(owner), plan).unwrap(), expected);
    let progress = overview(&aoww::query::RULES, &w, owner);
    assert_eq!((progress.plans.len(), progress.drops.len(), progress.lifts.len(), progress.flights.len()), (1, 0, 0, 1));
    assert_eq!(progress.plans[0].divisions, vec![draft.members[1].division]);
    assert_eq!(progress.plans[0].assessment.launchable, 0);
    assert!(
        validate_command(
            &aoww::query::RULES,
            &w,
            &Command::Paradrop(aoww_commands::ParadropCommand::ExecuteAirInvasion { owner: CountryId(owner), plan })
        )
        .is_ok()
    );
    cancel_and_remove_transports(&mut w, owner, plan);
    let no_planes = assessment(&aoww::query::RULES, &w, owner, target, &[draft.members[1].division]);
    assert_eq!(no_planes.create_error, None);
    assert_eq!(no_planes.launch_error_after_prepare, Some(ParadropError::InsufficientTransport));
    assert_eq!(assessment(&aoww::query::RULES, &w, owner, u32::MAX, &ids).create_error, Some(ParadropError::TargetNotLand));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native actual transport flight")]
fn launched_flight_query_and_cancellation_survive_consumed_original_plan() {
    let (mut w, owner, source, target, ids) = fixture();
    let division = ids[0];
    let plan = aoww_core::sim::paradrop::create_air_invasion(&mut w, CountryId(owner), target, &[division]).unwrap();
    let preparation = w.st.defines.air_invasion_prepare_days as u64 * 24_000_000;
    let p = w.air.invasions.iter_mut().find(|p| p.id == plan).unwrap();
    p.days_left = 0;
    p.clock.work = preparation;
    assert_eq!(aoww_core::sim::paradrop::execute_air_invasion(&mut w, CountryId(owner), plan).unwrap(), (1, 0));
    let live = overview(&aoww::query::RULES, &w, owner);
    assert!(live.plans.is_empty());
    assert!(live.drops.is_empty());
    assert_eq!(live.flights.len(), 1);
    let flight = &live.flights[0];
    assert_eq!((flight.plan, flight.division, flight.source, flight.target), (Some(plan), division, source, target));
    assert_eq!(flight.departed, flight.survived);
    assert!(!flight.arrived);
    assert!(flight.cancel_available);
    assert!(overview(&aoww::query::RULES, &w, if owner == 0 { 1 } else { 0 }).flights.is_empty());
    assert!(cancel_flight_command(&w, if owner == 0 { 1 } else { 0 }, flight.id).is_err());
    let id = flight.id;
    let command = cancel_flight_command(&w, owner, id).unwrap();
    assert!(validate_command(&aoww::query::RULES, &w, &command).is_ok());
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    let after = overview(&aoww::query::RULES, &w, owner);
    assert!(after.flights.is_empty());
    assert!(after.outcomes.iter().any(|h| h.id == id && h.result == "cancelled" && h.delivered == 0));
    assert!(cancel_flight_command(&w, owner, id).is_err());
    assert_eq!(w.divisions.iter().find(|d| d.id == division).unwrap().loc, source);
}

#[test]
#[ignore = "writes opt-in GUI evidence saves"]
fn paradrop_write_gui_scenarios() {
    let Some(out) = std::env::var_os("AOWW_PARADROP_GUI_OUT") else {
        return;
    };
    let out = std::path::PathBuf::from(out);
    std::fs::create_dir_all(&out).unwrap();
    let (mut w, owner, source, target, ids) = fixture();
    let draft = out.join("draft.aoww");
    aoww_core::sim::save_state::save_to(&w, &draft).unwrap();
    let plan = aoww_core::sim::paradrop::create_air_invasion(&mut w, CountryId(owner), target, &ids).unwrap();
    w.air.invasions.iter_mut().find(|p| p.id == plan).unwrap().days_left = 1;
    w.air.invasions.iter_mut().find(|p| p.id == plan).unwrap().clock.work =
        (w.st.defines.air_invasion_prepare_days as u64 - 1) * 24_000_000;
    let ready = out.join("ready_in_1.aoww");
    aoww_core::sim::save_state::save_to(&w, &ready).unwrap();
    aoww_core::sim::world_day::step_day(&mut w);
    // step_day draws the next day's weather; these witnesses launch in clear weather.
    w.state_grid.weather.fill(aoww_core::sim::WeatherCondition::Clear);
    let preview = plan_assessment(&aoww::query::RULES, &w, owner, plan);
    assert_eq!(preview.days_left, 0);
    assert_eq!((preview.launchable, preview.remaining), (1, 1));
    assert_eq!(aoww_core::sim::paradrop::execute_air_invasion(&mut w, CountryId(owner), plan).unwrap(), (1, 1));
    let partial = out.join("partial.aoww");
    aoww_core::sim::save_state::save_to(&w, &partial).unwrap();
    let progress = overview(&aoww::query::RULES, &w, owner);
    assert_eq!(progress.plans[0].divisions.len(), 1);
    let remaining = progress.plans[0].divisions[0];
    cancel_and_remove_transports(&mut w, owner, plan);
    assert_eq!(assessment(&aoww::query::RULES, &w, owner, target, &[remaining]).create_error, None);
    let no_planes_plan = aoww_core::sim::paradrop::create_air_invasion(&mut w, CountryId(owner), target, &[remaining]).unwrap();
    w.air.invasions.iter_mut().find(|p| p.id == no_planes_plan).unwrap().days_left = 0;
    w.air.invasions.iter_mut().find(|p| p.id == no_planes_plan).unwrap().clock.work =
        w.st.defines.air_invasion_prepare_days as u64 * 24_000_000;
    assert_eq!(
        plan_assessment(&aoww::query::RULES, &w, owner, no_planes_plan).launch_error_after_prepare,
        Some(ParadropError::InsufficientTransport)
    );
    let no_planes = out.join("no_planes.aoww");
    aoww_core::sim::save_state::save_to(&w, &no_planes).unwrap();
    let target_state_id = w.st.states.iter().find(|s| s.provinces.contains(&target)).unwrap().id;
    let meta = format!(
        "{{\"country\":\"GER\",\"owner\":{owner},\"source\":{source},\"target\":{target},\"target_state_id\":{target_state_id},\"division\":{},\"divisions\":[{},{}],\"remaining_division\":{remaining},\"plan\":{plan},\"no_planes_plan\":{no_planes_plan},\"prepare_days\":{},\"invalid_target\":4294967295,\"fixtures\":{{\"draft\":\"draft.aoww\",\"ready_in_1\":\"ready_in_1.aoww\",\"partial\":\"partial.aoww\",\"no_planes\":\"no_planes.aoww\"}}}}",
        ids[0], ids[0], ids[1], w.st.defines.air_invasion_prepare_days
    );
    std::fs::write(out.join("metadata.json"), meta).unwrap();
}
