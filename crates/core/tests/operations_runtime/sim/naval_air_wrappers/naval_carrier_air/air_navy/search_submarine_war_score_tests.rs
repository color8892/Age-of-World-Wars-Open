//! Consumer witnesses: real per-ShipId aviation contacts permit a separately
//! attributed physical casualty. The observer does not receive somebody else's kill.
use crate::naval_ship_catalog::HullDef;
use crate::naval_ship_catalog::ShipCatalog;
use crate::naval_ship_catalog::ShipRole;
use crate::naval_ship_runtime::ShipDraft;
use crate::naval_ship_runtime::ShipId;
use crate::naval_ship_runtime::ShipRuntime;
use crate::naval_ship_runtime::ShipStatus;
use crate::sim::CountryId;
use crate::sim::WarMode;
use crate::sim::WeatherCondition;
use crate::testkit::scenarios::advance_naval_navigation;
use aoww_core::sim::NONE;
use aoww_core::sim::NavalMission;
use aoww_core::sim::World;
use aoww_core::sim::test_runtime::sink_search_visible_submarines;
use aoww_core::testkit::scenarios::naval_recon_ship_zone;
use aoww_core::testkit::scenarios::naval_search_identity;
use aoww_core::testkit::scenarios::naval_search_ship_allowed;
use aoww_core::testkit::scenarios::search_rules_from_defines;
use aoww_data::map::ProvKind;
use aoww_sim_naval_air::naval_mines::validate_naval_mine_runtime;
use aoww_sim_naval_air::naval_search_runtime::ContactQuality;
use aoww_sim_naval_air::naval_search_runtime::SearchHourInput;
use aoww_sim_naval_air::naval_search_runtime::SearchTarget;
use std::collections::BTreeMap;
use std::sync::Arc;

fn score(w: &World, actor: u16, enemy: u16) -> f64 {
    w.war.war_contribution.iter().find(|r| r.actor == actor && r.enemy == enemy).map_or(0.0, |r| r.score)
}
fn fixture() -> (World, u64) {
    let data = crate::testkit::grid_data(12, 6, &["GER", "POL", "FRA"], 0, 0);
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 7, 1)), &data, WarMode::None, 1.0);
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    w.pools.fuel.fill(100_000);
    w.state_grid.weather.fill(WeatherCondition::Clear);
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 2).unwrap();
    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "score_sub".into(),
        HullDef {
            name: "score_sub".into(),
            ship_kind: Some("submarine".into()),
            stats: BTreeMap::from([
                ("max_strength".into(), 1000.0),
                ("naval_speed".into(), 30.0),
                ("sub_visibility".into(), 5.0),
                ("build_cost_ic".into(), 200.0),
                ("manpower".into(), 500.0),
            ]),
            ..Default::default()
        },
    );
    let st = Arc::make_mut(&mut w.st);
    st.naval_catalog = Arc::new(catalog);
    st.naval_bases[port as usize] = 1;
    st.num_sea_zones = 1;
    for (p, z) in st.prov_sea_zone.iter_mut().enumerate() {
        *z = if st.map.defs[p].kind == ProvKind::Sea { 0 } else { NONE };
    }
    let id = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 2,
            class: "score_sub".into(),
            role: ShipRole::Submarine,
            hull: "score_sub".into(),
            variant: None,
            name: "Identified submarine".into(),
            fleet: None,
            home_port: Some(port),
            hp: 1000.0,
            hp_max: 1000.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap();
    w.pools.submarines[2] = 1;
    let fleet = crate::sim::naval_ships::create_named_fleet(&mut w, CountryId(2), port, &[id.0]).unwrap();
    let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == fleet).unwrap();
    f.mission = NavalMission::Patrol;
    f.target_zone = Some(0);
    f.mission_efficiency = 100;
    aoww_core::testkit::scenarios::prepare_navy_fuel_buffers(&mut w, 0);
    advance_naval_navigation(&mut w, 0);
    advance_naval_navigation(&mut w, 24);
    w.day = 1;
    assert_eq!(naval_recon_ship_zone(&w, id.0), Some(0));
    w.wars.declare(0, 2);
    w.wars.declare(1, 2);
    (w, id.0)
}
fn observe(w: &mut World, sub: u64, observers: &[u16]) {
    let boat = naval_search_identity(w, SearchTarget::Submarine(sub)).unwrap();
    let runtime = w.naval.runtime.ship(ShipId(sub)).unwrap().fleet.unwrap();
    let fleet = *w.naval.fleets.iter().find(|(_, id)| **id == runtime).unwrap().0;
    let group = naval_search_identity(w, SearchTarget::SurfaceFleet(fleet)).unwrap();
    let identities = [boat, group];
    // Passing the fleet gate does not identify a hidden submarine, and a boat
    // sighting alone does not authorize a fresh attack on its whole task force.
    let inputs: Vec<_> = observers
        .iter()
        .flat_map(|&observer| {
            identities.iter().cloned().map(move |identity| SearchHourInput {
                observer,
                identity,
                hourly_progress_percent: 100.0,
                observations: [None, Some(ContactQuality::Exact)],
            })
        })
        .collect();
    let wars = w.wars.clone();
    w.naval
        .search_runtime
        .advance_hour(
            24,
            &search_rules_from_defines(&w.st.defines),
            &inputs,
            |target| identities.iter().find(|identity| identity.target == target).cloned(),
            |a, b| wars.at_war(a, b),
        )
        .unwrap();
    for &observer in observers {
        assert!(naval_search_ship_allowed(w, observer, sub, 24, aoww_sim_naval_air::naval_search_runtime::SearchAccess::NewNavalBattle));
    }
}
fn expected(w: &World) -> f64 {
    200.0 * w.st.peace_rules.value("WAR_SCORE_GAIN_FOR_SUNK_SHIP_PRODUCTION_COST_FACTOR")
        + 500.0 * w.st.peace_rules.value("WAR_SCORE_GAIN_FOR_SUNK_SHIP_MANPOWER_FACTOR")
}

#[test]
fn extended_war_score_aviation_visible_submarine_scores_the_actual_killer_once_after_checkpoint() {
    let (mut w, sub) = fixture();
    observe(&mut w, sub, &[0, 1]);
    let expected = expected(&w);
    sink_search_visible_submarines(&mut w, CountryId(2), 1, 0, 24, 1);
    assert_eq!(w.naval.runtime.ship(ShipId(sub)).unwrap().status, ShipStatus::Sunk);
    assert_eq!(w.pools.submarines[2], 0);
    assert_eq!(score(&w, 0, 2), 0.0);
    assert!((score(&w, 1, 2) - expected).abs() < 1e-9);
    assert!(validate_naval_mine_runtime(&w));
    let path = crate::testkit::TempSave::new("extended-search-sub-score");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    for world in [&mut w, &mut loaded] {
        let before = crate::testkit::world_bytes(world);
        for actor in [0, 1] {
            sink_search_visible_submarines(world, CountryId(2), actor, 0, 24, 1);
        }
        assert_eq!(crate::testkit::world_bytes(world), before);
        assert!((score(world, 1, 2) - expected).abs() < 1e-9);
        assert_eq!(score(world, 0, 2), 0.0);
    }
    assert_eq!(crate::testkit::world_bytes(&w), crate::testkit::world_bytes(&loaded));
}

#[test]
fn extended_war_score_search_submarine_requires_live_hostile_own_zone_contact() {
    for fault in 0..5 {
        let (mut w, sub) = fixture();
        observe(&mut w, sub, &[0]);
        let (mut zone, mut hour, mut actor) = (0, 24, 0);
        match fault {
            0 => w.naval.search_runtime.contacts.clear(),
            1 => zone = 1,
            2 => hour = 24 + search_rules_from_defines(&w.st.defines).drop_hours[1] * 4,
            3 => w.wars.end(0, 2),
            _ => actor = u16::MAX,
        }
        let before = crate::testkit::world_bytes(&w);
        sink_search_visible_submarines(&mut w, CountryId(2), actor, zone, hour, 1);
        assert_eq!(crate::testkit::world_bytes(&w), before, "fault {fault}");
        assert_eq!(w.naval.runtime.ship(ShipId(sub)).unwrap().status, ShipStatus::Available);
        assert_eq!(score(&w, 0, 2), 0.0);
    }
}

#[test]
fn extended_war_score_submarine_aviation_contact_is_permission_not_an_extra_kill() {
    let (mut w, sub) = fixture();
    observe(&mut w, sub, &[0]);
    crate::testkit::assert_world_unchanged!(w, sink_search_visible_submarines(&mut w, CountryId(2), 0, 0, 24, 0));
    assert_eq!(score(&w, 0, 2), 0.0);
    sink_search_visible_submarines(&mut w, CountryId(2), 0, 0, 24, 10);
    assert_eq!(w.pools.submarines[2], 0);
    assert!((score(&w, 0, 2) - expected(&w)).abs() < 1e-9);
}
