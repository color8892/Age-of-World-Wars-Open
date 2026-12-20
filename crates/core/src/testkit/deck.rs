use crate::naval_ship_catalog::ShipRole;
use crate::naval_ship_combat::CombatShip;
use crate::naval_ship_runtime::ShipDraft;
use crate::naval_ship_runtime::ShipId;
use crate::sim::air_navy::new_wing;
use crate::sim::aircraft_service::operations::change_named_aircraft_stock;
use crate::sim::aircraft_service::transfers::assign_aircraft_models;
use crate::sim::carrier_battle::set_carrier_offensive_stance;
use crate::sim::carrier_battle::tick_carrier_battle_air;
use crate::sim::carrier_recovery::tick_carrier_recoveries;
use crate::sim::carrier_recovery::tick_carrier_sortie_phases;
use crate::sim::naval_engagement_policy::set_fleet_aggression;
use crate::sim::naval_navigation::naval_order_zone;
use crate::sim::{AirWingType, BTreeMap, BTreeSet, EquipmentType, NavalMission, World, raids};
use crate::sim::{Arc, CountryId};
use crate::testkit::scenarios::advance_naval_navigation;
use crate::testkit::scenarios::tick_naval_search;
pub fn fixture() -> (World, u32, u32, u64, u64) {
    let (mut w, wing, model, carrier) = crate::testkit::carrier::fixture();
    let st = Arc::make_mut(&mut w.st);
    st.sea_zone_air_zone = vec![0];
    let hull = Arc::make_mut(&mut st.naval_catalog).hulls.get_mut("test_carrier").unwrap();
    hull.stats.insert("surface_visibility".into(), 25.0);
    hull.stats.insert("surface_detection".into(), 100.0);
    let d = Arc::make_mut(&mut st.defines);
    d.naval_carrier_activate_hours = 0;
    d.carrier_sortie_efficiency = 1.0;
    d.air_accident_chance_base = 0.0;
    d.air_mission_fuel_costs.fill(1.0);
    d.air_fuel_cost_mult = 1.0;
    crate::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), wing, carrier).unwrap();
    settle(&mut w, wing);
    set_carrier_offensive_stance(&mut w, CountryId(0), carrier, 4).unwrap();
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 1).unwrap();
    // The coastal grid has no historical naval bases; the enemy deck needs a real home port.
    Arc::make_mut(&mut w.st).naval_bases[port as usize] = 1;
    assert!(crate::sim::air_navy::is_port_of(&w, port as usize, CountryId(1)));
    let enemy = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 1,
            class: "carrier".into(),
            role: ShipRole::Capital,
            hull: "test_carrier".into(),
            variant: None,
            name: "Opposing deck".into(),
            fleet: None,
            home_port: Some(port),
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.ships[1] = 1;
    for (owner, ship) in [(0, carrier), (1, enemy)] {
        let port = w.naval.runtime.ship(ShipId(ship)).unwrap().home_port.unwrap();
        let id = crate::sim::naval_ships::create_named_fleet(&mut w, CountryId(owner), port, &[ship]).unwrap();
        let f = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == id).unwrap();
        f.mission = NavalMission::Patrol;
        f.target_zone = Some(0);
        f.mission_efficiency = 100;
        set_fleet_aggression(&mut w, CountryId(owner), id, 4).unwrap();
    }
    w.wars.declare(0, 1);
    // Carrier-cycle component fixtures require a real physical base record;
    // the separate naval driver tests own travelling and contact admission.
    crate::sim::unit_fuel::prepare::prepare_navy_fuel_buffers(&mut w, 0);
    advance_naval_navigation(&mut w, 0);
    advance_naval_navigation(&mut w, 24);
    assert!(w.naval.fleet_registry.fleets.iter().all(|f| naval_order_zone(&w, f) == Some(0)));
    w.day = 1;
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).naval_search.base = 10_000.0;
    tick_naval_search(&mut w, 24);
    (w, wing, model, carrier, enemy)
}

pub fn bomber(w: &mut World, carrier: u64) -> (u32, u32) {
    // Bombs plus torpedo exceed the base engine's per-mission weight limit; the
    // stronger engine makes the same naval loadout a legal design.
    let modules = BTreeMap::from([
        ("fixed_main_weapon_slot".into(), "bombs".into()),
        ("fixed_auxiliary_weapon_slot_1".into(), "torpedo".into()),
        ("engine_type_slot".into(), "engine_2".into()),
    ]);
    let (model, _) =
        crate::sim::aircraft_designs::create_aircraft_design(w, CountryId(0), "test_plane", "Deck torpedo aircraft", &modules).unwrap();
    change_named_aircraft_stock(w, CountryId(0), model, EquipmentType::Cas, 10).unwrap();
    let base = w.air.wings[0].base_state;
    let wing = new_wing(w, CountryId(0), base, AirWingType::CAS, 10);
    let id = wing.id;
    w.air.wings.push(wing);
    assign_aircraft_models(w, CountryId(0), id, &[(Some(model), 10)]).unwrap();
    crate::sim::carrier_aircraft::embark_air_wing(w, CountryId(0), id, carrier).unwrap();
    settle(w, id);
    (id, model)
}

/// Embarking is a region change; these witnesses fly settled deck wings with
/// regular (level 2) pilots. Green pilots' night penalty would otherwise drive
/// the native 0.1 CAS night factor to zero for these hour-0 strikes.
pub fn settle(w: &mut World, wing: u32) {
    let a = w.air.wings.iter_mut().find(|a| a.id == wing).unwrap();
    a.days_in_zone = 90;
    a.mission_efficiency = 100;
    let xp = (w.st.defines.air_wing_xp_levels[1] as f64 / w.st.defines.air_wing_xp_max as f64 * 10_000.0).ceil() as u16;
    w.air.wing_experience.retain(|r| r.wing != wing);
    w.air.wing_experience.push(raids::WingExperience { wing, xp });
    w.air.wing_experience.sort_by_key(|r| r.wing);
    assert_eq!(crate::sim::air_training::air_wing_level(w, wing), 2);
}

pub fn sides(w: &World, a: u64, b: u64) -> [Vec<CombatShip>; 2] {
    [a, b].map(|id| {
        let ship = w.naval.runtime.ship(ShipId(id)).unwrap();
        vec![CombatShip::from_design(
            ship,
            &w.st.naval_catalog,
            crate::sim::naval_construction::designs::resolve_naval_service_design(w, ship).unwrap(),
        )]
    })
}

/// Offsets are relative to this fixture's actual arrival/battle start at 24h.
pub fn cycle(w: &mut World, a: u64, b: u64, offset: u64, detected: bool) {
    let hour = 24 + offset;
    w.day = (hour / 24) as u32;
    w.event_queue.script_military_hour = Some(hour);
    tick_carrier_recoveries(w, hour);
    tick_carrier_sortie_phases(w, hour);
    let s = sides(w, a, b);
    let observed = if detected { BTreeSet::from([ShipId(b)]) } else { BTreeSet::new() };
    let empty = BTreeSet::new();
    tick_carrier_battle_air(w, 0, hour, 24, [&s[0], &s[1]], [&observed, &empty]);
}
