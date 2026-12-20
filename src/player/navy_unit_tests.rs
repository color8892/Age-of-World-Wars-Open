use super::*;
use crate::naval_ship_catalog::{HullDef, ModuleDef, NamedVariant, ShipCatalog, ShipRole, SlotDef, VariantCondition};
use crate::naval_ship_runtime::{ShipDraft, ShipRuntime};
use crate::sim::{NavalMission, WarMode};
use std::collections::BTreeMap;
use std::sync::Arc;

#[test]
fn navy_refit_json_projects_public_docked_voyage_without_mutation_and_locks_temp_fleet() {
    let (mut w, _) = crate::testkit::coastal_world(WarMode::None);
    w.naval.fleet_registry.fleets.clear();
    w.naval.fleets.clear();
    w.naval.runtime = ShipRuntime::default();
    w.pools.ships.fill(0);
    w.pools.submarines.fill(0);
    let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 0).unwrap();
    let mut catalog = ShipCatalog::default();
    catalog.hulls.insert(
        "json_refit_hull".into(),
        HullDef {
            name: "json_refit_hull".into(),
            ship_kind: Some("screen_ship".into()),
            stats: BTreeMap::from([("build_cost_ic".into(), 20.0), ("max_strength".into(), 100.0), ("naval_speed".into(), 10.0)]),
            default_modules: BTreeMap::from([("gun".into(), "gun1".into())]),
            slots: Some(BTreeMap::from([("gun".into(), SlotDef { categories: vec!["gun".into()], required: true, ..Default::default() })])),
            ..Default::default()
        },
    );
    for (name, cost) in [("gun1", 1.0), ("gun2", 4.0)] {
        catalog.modules.insert(
            name.into(),
            ModuleDef {
                name: name.into(),
                category: Some("gun".into()),
                add_stats: BTreeMap::from([("build_cost_ic".into(), cost)]),
                ..Default::default()
            },
        );
    }
    let tag = w.st.tags[0].clone();
    catalog.variants.insert(
        (tag.clone(), "json_refit_hull".into(), "New gun".into()),
        vec![NamedVariant {
            owner: tag,
            hull: "json_refit_hull".into(),
            name: "New gun".into(),
            modules: BTreeMap::from([("gun".into(), "gun2".into())]),
            condition: VariantCondition::ALWAYS,
            ..Default::default()
        }],
    );
    let st = Arc::make_mut(&mut w.st);
    st.naval_catalog = Arc::new(catalog);
    st.naval_bases[port as usize] = 2;
    crate::testkit::set_offsite_dockyards(&mut w, 0, 4);
    let ship = w
        .naval
        .runtime
        .register(ShipDraft {
            owner: 0,
            class: "destroyer".into(),
            role: ShipRole::Screen,
            hull: "json_refit_hull".into(),
            variant: None,
            name: "JSON refit".into(),
            fleet: None,
            home_port: Some(port),
            hp: 100.0,
            hp_max: 100.0,
            experience: 0.0,
            pride: false,
        })
        .unwrap()
        .0;
    w.pools.ships[0] = 1;
    let origin = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[ship]).unwrap();
    assert_eq!(w.naval.fleet_registry.fleets.iter().find(|f| f.id == origin).map(|f| f.mission), Some(NavalMission::Hold));
    let work = aoww_core::sim::naval_construction::work_orders::queue_ship_refit(
        &mut w,
        CountryId(0),
        ship,
        "json_refit_hull",
        Some("New gun"),
        1,
    )
    .unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    let rows = query(&w, 0);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "query stays read-only");
    let row = rows.iter().find(|r| r["kind"] == "refit_voyage").unwrap();
    assert_eq!(row["ship"], json!(ship));
    assert_eq!(row["work"], json!(work));
    assert_eq!(row["phase"], "docked_refit");
    assert_eq!(row["origin_fleet"], json!(origin));
    assert_eq!(row["position"], json!(port));
    assert_eq!(row["physical_port"], json!(port));
    assert_eq!(row["progress_mm"], json!(0));
    assert!(query(&w, 1).iter().all(|r| r["kind"] != "refit_voyage"));
    let temp = row["fleet_id"].as_u64().unwrap() as u32;
    assert_ne!(temp, origin);
    assert!(crate::query::client::naval_refit_fleet_locked(&w, temp));
    for command in [
        Command::AirNavy(crate::sim::AirNavyCommand::SetFleetMission {
            owner: CountryId(0),
            fleet_id: temp,
            mission: NavalMission::Patrol,
            target_zone: Some(0),
        }),
        Command::AirNavy(crate::sim::AirNavyCommand::RebaseFleet { owner: CountryId(0), fleet_id: temp, new_base_prov: port }),
        Command::AirNavy(crate::sim::AirNavyCommand::DisbandFleet { owner: CountryId(0), fleet_id: temp }),
        Command::AirNavy(crate::sim::AirNavyCommand::SetFleetRepairPolicy {
            owner: CountryId(0),
            fleet_id: temp,
            priority: 1,
            split: true,
        }),
        Command::AirNavy(crate::sim::AirNavyCommand::SetFleetAggression { owner: CountryId(0), fleet_id: temp, level: 4 }),
    ] {
        assert!(crate::query::client::naval_validate_command(&crate::query::RULES, &w, &command).is_err());
    }
    assert_eq!(query(&w, 0), rows);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}
