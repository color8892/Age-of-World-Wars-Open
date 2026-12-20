use crate::sim::AirWingType;
use crate::sim::CountryId;
use crate::sim::WarMode;
use aoww_core::sim::test_runtime::set_air_wing_name;
use aoww_core::testkit::scenarios::aircraft_wing_batches;
use aoww_core::testkit::scenarios::inherit_civil_war_loser;
use aoww_core::testkit::scenarios::reconcile_carrier_air_wings;
use aoww_core::testkit::scenarios::start_civil_war;
use aoww_core::testkit::steps::make_dynamic_country;
use aoww_core::testkit::steps::new_wing;
use std::collections::BTreeMap;
#[test]
fn air_wing_names_carrier_sinking_and_country_slot_reuse_remove_actual_units_only() {
    let (mut w, id, _, ship) = aoww_core::sim::test_runtime::carrier_test_world();
    set_air_wing_name(&mut w, id, "Deck identity").unwrap();
    crate::sim::carrier_aircraft::embark_air_wing(&mut w, CountryId(0), id, ship).unwrap();
    w.naval.runtime.apply_combat_outcomes(&[(crate::naval_ship_runtime::ShipId(ship), 0.0)], w.day).unwrap();
    reconcile_carrier_air_wings(&mut w);
    assert!(w.air.wings.iter().all(|a| a.id != id));
    assert!(w.air.wing_names.is_empty());
    let data = crate::testkit::grid_data(12, 6, &["GER", "POL", "D01"], 2, 2);
    let mut w = crate::sim::new_world(std::sync::Arc::new(crate::testkit::grid_map(12, 6, 0)), &data, WarMode::None, 1.0);
    make_dynamic_country(&mut w, 2, 0, None);
    let wing = new_wing(&mut w, CountryId(2), 0, AirWingType::Fighter, 10);
    let id = wing.id;
    w.air.wings.push(wing);
    w.pools.fighters[2] += 10;
    set_air_wing_name(&mut w, id, "Old country identity").unwrap();
    make_dynamic_country(&mut w, 2, 1, None);
    assert_eq!(crate::sim::air_wing_names::air_wing_name(&w, id), None);
    assert!(w.air.wing_names.iter().all(|r| r.wing != id));
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires current native air OOB identities")]
fn native_air_wing_source_rows_names_and_physical_counts_match_without_merging_same_model_rows() {
    let (w, data) = crate::testkit::real_world(WarMode::None).expect("native source required");
    type Key = (u16, String, String, String, String, u32, Option<String>);
    let mut expected = BTreeMap::<Key, u32>::new();
    let mut named = 0;
    for (country, c) in data.countries.iter().enumerate() {
        if !w.alive[country] {
            continue;
        }
        let mut records = Vec::new();
        if let Some(rows) = data.oob.land_air.get(&c.tag) {
            records.extend(rows.iter().map(|r| (format!("state:{}", r.state), &r.aircraft)));
        }
        if let Some(rows) = data.oob.carrier_air.get(&c.tag) {
            records.extend(rows.iter().map(|r| (format!("ship:{}", r.ship), r)));
        }
        for (location, row) in records {
            let base =
                if location.starts_with("ship:") { crate::units_data::AirWingBase::Carrier } else { crate::units_data::AirWingBase::Land };
            let types = data.equipment.equipment_types(&row.equipment).into_iter().collect::<Vec<_>>();
            let cap = data
                .unit_data
                .air_wings
                .capacity(&data.equipment, &row.equipment, &types, base)
                .expect("native raw unit declaration")
                .expect("native sizing catalog required");
            let model_name = row.version_name.clone().unwrap_or_else(|| format!("{} (historical base)", row.equipment));
            if row.wing_name.is_some() {
                assert!(row.count <= cap, "oversized named native source needs separate evidence");
                named += 1;
            }
            let mut left = row.count;
            while left > 0 {
                let n = left.min(cap);
                left -= n;
                *expected
                    .entry((
                        country as u16,
                        location.clone(),
                        row.creator.clone(),
                        row.equipment.clone(),
                        model_name.clone(),
                        n,
                        row.wing_name.clone(),
                    ))
                    .or_default() += 1;
            }
        }
    }
    let mut actual = BTreeMap::<Key, u32>::new();
    for wing in w.air.wings.iter().filter(|a| w.alive[a.owner as usize]) {
        let location = crate::sim::carrier_aircraft::carrier_air_wing_ship(&w, wing.id)
            .map(|ship| format!("ship:{}", w.naval.runtime.ship(crate::naval_ship_runtime::ShipId(ship)).unwrap().name))
            .unwrap_or_else(|| format!("state:{}", w.st.states[wing.base_state as usize].id));
        let batches = aircraft_wing_batches(&w, wing);
        assert_eq!(batches.len(), 1);
        let model = batches[0].0.expect("source model required");
        assert_eq!(batches[0].1, wing.count);
        let (creator, d) =
            w.equipment.equipment_designs.iter().enumerate().find_map(|(c, ds)| ds.iter().find(|d| d.id == model).map(|d| (c, d))).unwrap();
        *actual
            .entry((
                wing.owner,
                location,
                w.st.tags[creator].clone(),
                d.plan.equipment.clone(),
                d.name.clone(),
                wing.count,
                crate::sim::air_wing_names::air_wing_name(&w, wing.id).map(str::to_owned),
            ))
            .or_default() += 1;
    }
    assert_eq!(actual, expected);
    assert!(named > 0);
    assert_eq!(w.air.wing_names.len(), named);
    assert_eq!(w.air.wings.iter().map(|a| a.count as u64).sum::<u64>(), 8777);
    if let Ok(path) = std::env::var("AOWW_AIR_WING_NAMES_EVIDENCE") {
        std::fs::write(path,serde_json::to_vec_pretty(&serde_json::json!({"state":"PASS","raw_groups_after_native_sizes":expected.values().sum::<u32>(),"runtime_wings":w.air.wings.len(),"named_wings":named,"planes":8777,"checksum":format!("{:016x}",crate::sim::world_day::checksum(&w)),"names":w.air.wing_names.iter().map(|r|serde_json::json!({"wing":r.wing,"name":r.name})).collect::<Vec<_>>()})).unwrap()).unwrap();
    }
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native wing names and civil lifecycle")]
fn native_air_wing_names_follow_whole_wing_civil_transfer_inheritance_and_complete_restore() {
    let (mut w, data) = crate::testkit::real_world(WarMode::None).expect("native data required");
    let row = w.air.wing_names[0].clone();
    let wing = *w.air.wings.iter().find(|a| a.id == row.wing).unwrap();
    let owner = wing.owner;
    let state = w.st.states[wing.base_state as usize].id;
    let order = crate::pdx::Script::from_block(
        &crate::pdx::parse(&format!("ideology=communism size=0.25 states={{{state}}}")).0,
        &Default::default(),
    );
    let rebel = start_civil_war(&mut w, owner, &order).unwrap();
    assert_eq!(w.air.wings.iter().find(|a| a.id == row.wing).unwrap().owner, rebel);
    assert_eq!(crate::sim::air_wing_names::air_wing_name(&w, row.wing), Some(row.name.as_str()));
    assert!(inherit_civil_war_loser(&mut w, owner, rebel));
    assert_eq!(w.air.wings.iter().find(|a| a.id == row.wing).unwrap().owner, owner);
    assert_eq!(crate::sim::air_wing_names::air_wing_name(&w, row.wing), Some(row.name.as_str()));
    let file = crate::testkit::TempSave::new("air-name-civil");
    crate::sim::save_state::save_to(&w, &file).unwrap();
    let mut fresh = crate::sim::new_world(w.st.map.clone(), data, WarMode::None, 1.0);
    crate::sim::save_state::load_from(&mut fresh, &file).unwrap();
    assert_eq!(crate::sim::world_day::checksum(&fresh), crate::sim::world_day::checksum(&w));
    assert_eq!(crate::sim::air_wing_names::air_wing_name(&fresh, row.wing), Some(row.name.as_str()));
}
