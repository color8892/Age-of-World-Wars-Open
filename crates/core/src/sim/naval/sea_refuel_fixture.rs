//! One shared legal-data fixture for core command/codec and App player routing.
use super::{CountryId, RAIL_LAND, WarMode, WeatherCondition, World};
use crate::sim::naval_navigation::naval_order_zone;
use crate::sim::sea_refuel::sea_refuel_quote;
use crate::sim::supply::ground_refresh::refresh_airport_ground_supply;
use crate::sim::supply::seeds::supply_seeds;
use crate::testkit::scenarios::advance_naval_navigation;
use crate::testkit::{game_dir, grid_data, grid_map};
use std::collections::BTreeMap;
use std::sync::Arc;
/// Synthetic stock/catalog hulls are explicit fixture inputs. Convoy scalar
/// definitions are read from the installed native file; no transport ShipId.
pub fn sea_refuel_world() -> (World, u32, u64, u32, u32) {
    use crate::naval_ship_catalog::{HullDef, ShipCatalog, ShipRole};
    use crate::naval_ship_runtime::{ShipDraft, ShipRuntime};
    let mut data = grid_data(12, 6, &["GER", "POL", "D01", "D02"], 2, 2);
    // The declared Dxx tags own nothing at construction, rather than inventing
    // an identity or hand-extending any live World's parallel country arrays.
    for state in &mut data.states {
        if state.owner.is_some_and(|c| c >= 2) {
            let to = state.owner.unwrap() - 2;
            state.owner = Some(to);
            state.cores = vec![to];
            state.undated_core_order = Some(vec![to]);
        }
    }
    let dir = game_dir().expect("native convoy definition required");
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let temp = std::env::temp_dir().join(format!("aoww-refuel-convoy-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&temp).unwrap();
    let file = temp.join("convoys.txt");
    std::fs::copy(dir.join("common/units/equipment/convoys.txt"), &file).unwrap();
    data.defines = crate::defines::load(&dir.join("common/defines")).unwrap();
    data.equipment = crate::equipment::load(&temp).unwrap();
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(temp).unwrap();
    // A declared synthetic raid enables mixed-reservation contract tests;
    // it creates no active raid or guessed unit identity in ordinary fixtures.
    let mut raids=crate::raids::RaidData::from_texts(&["refuel_fixture_category={intel_source=army}"],&["refuel_fixture_raid={category=refuel_fixture_category command_power=1 days_to_prepare=1 target_type={province=any} starting_point={building_types={naval_base}} unit_requirements={battalion_types={infantry={min=1}}} additional_equipment={convoy=10} success_factors={success={base=1}}}"]).unwrap();
    raids.types[0].arrow = "naval".into();
    data.raids = Arc::new(raids);
    let mut w = crate::sim::new_world(Arc::new(grid_map(12, 7, 1)), &data, WarMode::None, 1.0);
    assert!(!w.alive[2] && !w.alive[3], "actual constructor must leave unowned Dxx tags free");
    w.air.wings.clear();
    crate::sim::air_wing_names::reconcile_air_wing_names(&mut w);
    w.pools.fighters.fill(0);
    w.pools.cas.fill(0);
    w.pools.bombers.fill(0);
    w.pools.scouts.fill(0);
    w.pools.transports.fill(0);
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    w.naval.navigation_runtime.fleets.clear();
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    w.pools.convoys.fill(0);
    w.pools.fuel.fill(0);
    w.air.fuel_carry.fill(0);
    w.pools.max_fuel.fill(200_000);
    for c in 0..w.st.n_countries {
        if w.alive[c] {
            w.pools.convoys[c] = 2000;
            w.pools.fuel[c] = 100_000;
        }
    }
    w.state_grid.weather.fill(WeatherCondition::Clear);
    let ports: Vec<_> = (0..w.controller.len()).filter(|&p| w.controller[p] == 0 && w.st.map.defs[p].coastal).map(|p| p as u32).collect();
    let source = ports[0];
    let far = *ports.last().unwrap();
    assert_ne!(source, far);
    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "refuel_fixture_screen".into(),
        HullDef {
            name: "refuel_fixture_screen".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([
                ("max_strength".into(), 1000.0),
                ("fuel_consumption".into(), 10.0),
                ("naval_speed".into(), 6.0),
                ("naval_range".into(), 10_000.0),
            ]),
            ..Default::default()
        },
    );
    let st = Arc::make_mut(&mut w.st);
    st.naval_catalog = Arc::new(catalog);
    st.num_sea_zones = 1;
    Arc::make_mut(&mut st.map).adj_len_m.fill(100_000);
    for (p, z) in st.prov_sea_zone.iter_mut().enumerate() {
        *z = if st.map.defs[p].kind == crate::map::ProvKind::Sea { 0 } else { super::NONE };
    }
    for &port in &ports {
        st.naval_bases[port as usize] = 2;
        if !st.naval_base_provinces.contains(&port) {
            st.naval_base_provinces.push(port);
        }
    }
    st.naval_base_provinces.sort_unstable();
    // Construct a real capital-to-source rail supply path on this explicit grid.
    assert_eq!((w.capital[0].raw(), source), (1, 61));
    for c in 0..w.st.n_countries {
        if w.alive[c] {
            crate::sim::train_inventory::add_train_stock(&mut w, CountryId(c as u16), None, 10_000).expect("real anonymous train stock");
        }
    }
    assert!(crate::sim::supply::railway::raise_railway_path(&mut w, &[1, 13, 25, 37, 49, 61], 1));
    // Refresh the actual rail/node budgets after adding rails; scalar supply
    // values alone cannot establish a funded port source or physical reach.
    refresh_airport_ground_supply(&mut w);
    assert!(crate::sim::train_inventory::train_inventory_valid(&w));
    assert_eq!(w.logistics.rail_connected[source as usize], RAIL_LAND);
    assert!(w.logistics.hub_supply[source as usize] > 0.0);
    assert!(supply_seeds(&w).iter().any(|&(p, flow)| p == source && flow.value() > 0));
    assert!(crate::sim::airport_fuel::airport_fuel_reach(&w)[source as usize]);
    assert!(crate::sim::unit_fuel::buffers::supply_fuel_ratio(&w, source as usize) > 0.0);
    let ship = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "refuel_fixture_screen".into(),
            role: ShipRole::Screen,
            hull: "refuel_fixture_screen".into(),
            variant: None,
            name: "Fuel recipient".into(),
            fleet: None,
            home_port: Some(source),
            hp: 1000.0,
            hp_max: 1000.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.ships[0] += 1;
    let fleet = crate::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), source, &[ship]).unwrap();
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::SetFleetMission {
            owner: CountryId(0),
            fleet_id: fleet,
            mission: crate::sim::NavalMission::Patrol,
            target_zone: Some(0),
        })],
    );
    for h in 0..=72 {
        w.day = (h / 24) as u32;
        w.event_queue.script_military_hour = Some(h);
        let reach = crate::sim::airport_fuel::airport_fuel_reach(&w);
        crate::sim::unit_fuel::prepare::prepare_unit_fuel_hour_with_reach(&mut w, h, &reach);
        advance_naval_navigation(&mut w, h);
    }
    assert_eq!(naval_order_zone(&w, w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).unwrap()), Some(0));
    w.event_queue.script_military_hour = None;
    w.session.human_country = Some(0);
    assert!(
        sea_refuel_quote(&w, CountryId(0), fleet, source, 10).is_ok(),
        "shared fixture must admit real supply/fuel/convoy/route quote before any case mutates it"
    );
    (w, fleet, ship, source, far)
}
