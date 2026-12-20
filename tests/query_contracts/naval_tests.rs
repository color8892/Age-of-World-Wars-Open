//! Query/view-asserting tests extracted from `aoww-core` naval test files.

use aoww_commands::{AirNavyCommand, Command, NavalInvasionCommand};
use aoww_core::naval_ship_runtime::{FleetId, ShipDraft, ShipRole};
use aoww_core::sim::{AirWing, CountryId, Fleet, WarMode};
use aoww_core::testkit::{grid_data, grid_map, world};
use aoww_world::types::{AirMission, AirWingType};
use std::sync::Arc;

#[test]
fn carrier_air_bases_and_wing_orders_project_embark_capacity_stance_and_foreign_isolation() {
    let (mut w, wing, _, ship) = aoww_core::testkit::submarine_carrier_world();
    aoww_core::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), wing, ship).unwrap();
    let bases = crate::query::presentation::carrier_air_bases(&aoww::query::RULES, &w, 0);
    assert!(bases.iter().any(|r| r.ship == ship && r.planes > 0));
    assert!(!crate::query::presentation::carrier_air_bases(&aoww::query::RULES, &w, 1).iter().any(|r| r.ship == ship));
    let orders = crate::query::presentation::air_wing_orders(&aoww::query::RULES, &w, 0, wing).unwrap();
    assert_eq!(orders.id, wing);
    assert_eq!(orders.carrier.as_ref().map(|c| c.ship), Some(ship));
}

#[test]
fn air_panels_keep_owner_boundaries_and_fractional_fuel() {
    let (mut w, wing, _, _) = aoww_core::testkit::submarine_carrier_world();
    w.pools.fuel[0] = 7;
    w.air.fuel_carry[0] = 123;
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(crate::query::air_recovery::wing(&w, 0, wing).is_some());
    assert!(crate::query::air_recovery::wing(&w, 1, wing).is_none());
    assert_eq!(crate::query::airport_fuel::panel(&aoww::query::RULES, &w, 0).national_available_micro, 6_999_877);
    let invalid = crate::query::airport_fuel::panel(&aoww::query::RULES, &w, u16::MAX);
    assert!(invalid.bases.is_empty());
    assert_eq!(invalid.national_available_micro, 0);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

#[test]
fn naval_policy_excludes_dead_owners_and_preserves_revision() {
    let (mut w, _) = world(WarMode::None);
    w.alive[0] = false;
    w.session.player_command_journal.revision = 42;
    let panel = crate::query::naval_policy::panel(&aoww::query::RULES, &w, 0);
    assert_eq!(panel.revision, 42);
    assert!(panel.fleets.is_empty() && panel.ports.is_empty() && panel.scuttle_refits.is_empty());
}

#[test]
fn naval_organization_panel_is_readonly_and_exposes_hierarchy_flag() {
    let (w, _) = world(WarMode::None);
    let before = aoww_core::sim::world_day::checksum(&w);
    let panel = crate::query::naval_organization::panel(&aoww::query::RULES, &w, 0);
    assert_eq!(panel.hierarchy_known, aoww_core::sim::naval_organization::naval_parent_hierarchy_known(&w, CountryId(0)));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

#[test]
fn naval_air_recon_rows_and_patrol_menu_project_ship_contacts() {
    let (mut w, _) = world(WarMode::None);
    w.wars.declare(0, 1);
    w.air.wings.clear();
    let wing = 951u32;
    w.air.wings.push(AirWing { id: wing, owner: 0, base_state: 0, wing_type: AirWingType::Scout, count: 10, ..Default::default() });
    assert!(crate::query::presentation::air_wing_missions(&aoww::query::RULES, &w, wing).contains(&(11, AirMission::NavalPatrol)));

    let sub = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 1,
            class: "submarine".into(),
            role: ShipRole::Submarine,
            hull: "submarine_1".into(),
            variant: None,
            name: "U-1".into(),
            fleet: None,
            home_port: Some(w.capital[1].raw()),
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    w.naval.fleet_registry.fleets.push(Fleet { id: 2, owner: 1, base_prov: w.capital[1].raw(), ..Default::default() });
    w.naval.air_recon_spots.resize_with(1, Default::default);
    w.naval.air_recon_spots[0].observer = 0;
    w.naval.air_recon_spots[0].target = 1;
    w.naval.air_recon_spots[0].ship = sub;
    w.naval.air_recon_spots[0].fleet = 2;
    w.naval.air_recon_spots[0].observed_hour = 0;
    w.naval.air_recon_spots[0].quality_micro = 1_000_000;
    let rows = crate::query::government::air_recon_rows(&aoww::query::RULES, &w, 0);
    assert!(rows.is_empty());
}

#[test]
fn naval_validate_command_and_fleet_target_map_unit_command() {
    let data = grid_data(12, 4, &["GER", "POL"], 1, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(grid_map(12, 4, 1)), &data, WarMode::None, 1.0);
    let sea = (0..w.controller.len()).find(|&p| !w.st.is_land(p)).unwrap() as u32;
    w.naval.fleet_registry.fleets.push(Fleet { id: 1, owner: 0, base_prov: w.capital[0].raw(), ..Default::default() });
    w.naval.fleets.insert(1, FleetId(1));
    w.naval.navigation_runtime.fleets.resize_with(1, Default::default);
    w.naval.navigation_runtime.fleets[0].fleet = 1;
    w.naval.navigation_runtime.fleets[0].route = vec![sea, sea];
    w.naval.navigation_runtime.fleets[0].progress_mm = 1;
    let cmd = Command::AirNavy(AirNavyCommand::SetFleetMission {
        owner: CountryId(0),
        fleet_id: 1,
        mission: aoww_world::types::NavalMission::Hold,
        target_zone: None,
    });
    crate::query::client::naval_validate_command(&aoww::query::RULES, &w, &cmd).unwrap();
    let snap = crate::query::take_snapshot(&aoww::query::RULES, &w);
    let _ = crate::query::client::map_unit_command(
        &aoww::query::RULES,
        &w,
        &snap,
        0,
        crate::view::client::MapUnitOrder::FleetTarget(1),
        sea as usize,
        0,
        &[],
    );
}

#[test]
fn naval_invasion_preflight_empty_selection_and_overview_are_readonly() {
    let (w, _) = world(WarMode::None);
    let target = w.capital[1].raw();
    let invalid = Command::NavalInvasion(NavalInvasionCommand::CreateNavalInvasion { owner: CountryId(0), target, divisions: vec![] });
    let preflight = crate::query::naval_invasion::validate_command(&aoww::query::RULES, &w, &invalid);
    assert_eq!(preflight, Err(crate::view::naval_invasion::NavalInvasionError::EmptySelection.command_message().into()));
    let _ = crate::query::naval_invasion::catalog(&aoww::query::RULES, &w, 0);
    let _ = crate::query::naval_invasion::overview(&aoww::query::RULES, &w, 0);
}

#[test]
fn naval_yard_projects_ship_experience_and_owner_filter() {
    let (mut w, _) = world(WarMode::None);
    w.naval.runtime = Default::default();
    let own = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "destroyer".into(),
            role: ShipRole::Screen,
            hull: "destroyer_1".into(),
            variant: None,
            name: "Z1".into(),
            fleet: None,
            home_port: Some(w.capital[0].raw()),
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap();
    let foreign = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 1,
            class: "destroyer".into(),
            role: ShipRole::Screen,
            hull: "destroyer_1".into(),
            variant: None,
            name: "F1".into(),
            fleet: None,
            home_port: Some(w.capital[1].raw()),
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap();
    w.naval.runtime.gain_ship_experience(own, 0.75, 1.0).unwrap();
    w.naval.runtime.gain_ship_experience(foreign, 0.1, 1.0).unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    let yard = crate::query::presentation::naval_yard(&aoww::query::RULES, &w, 0);
    assert_eq!(yard.ships.len(), 1);
    let row = &yard.ships[0];
    assert_eq!((row.id, row.experience, row.experience_level), (own.0, 0.75, 3));
    assert_ne!(row.id, foreign.0);
    assert_eq!(before, aoww_core::sim::world_day::checksum(&w));
    let _ = crate::query::naval_designer::NavalDesignerQueries::new(&w, 0).hulls();
}
