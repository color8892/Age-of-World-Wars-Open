#[cfg(test)]
mod tests {
    use crate::aircraft_service_runtime::{ServiceOriginEntry, ServicePropertyEntry, ServiceSnapshot, StockEntry, WingEntry};
    use crate::sim::CountryId;
    use crate::sim::{AirWingType, EquipmentType, WarMode};
    use crate::testkit::diplomacy::free_dynamic_country;
    use crate::testkit::scenarios::inherit_civil_war_loser;
    use crate::testkit::scenarios::start_civil_war;
    use crate::testkit::steps::new_wing;
    use crate::testkit::steps::service_source;
    use aoww_air_service::{AircraftServiceLedger, ServiceRole};
    #[test]
    fn civil_aircraft_split_keeps_deployed_planes_and_correlated_named_or_anonymous_reserves() {
        for named in [false, true] {
            let (mut w, _) = crate::testkit::evacuation::dynamic_world();
            crate::testkit::evacuation::evacuate_into(&mut w, 2, 0);
            crate::testkit::evacuation::evacuate_into(&mut w, 3, 0);
            assert!(free_dynamic_country(&w).is_some());
            w.air.wings.clear();
            crate::sim::air_wing_names::reconcile_air_wing_names(&mut w);
            w.pools.fighters.fill(0);
            w.pools.cas.fill(0);
            w.pools.bombers.fill(0);
            w.pools.scouts.fill(0);
            w.pools.transports.fill(0);
            w.pools.fighters[0] = 140;
            let states: Vec<_> = (0..w.st.states.len()).filter(|&s| w.state_owner[s] == 0).collect();
            assert!(states.len() > 1);
            let wing = new_wing(&mut w, CountryId(0), states[0] as u16, AirWingType::Fighter, 100);
            let id = wing.id;
            w.air.wings.push(wing);
            let model = if named {
                let id = w.equipment.next_design_id;
                w.equipment.next_design_id += 1;
                let mut d = crate::sim::equipment_designs::EquipmentDesign {
                    id,
                    version: 1,
                    name: "Civil physical fixture".into(),
                    kind: Some(EquipmentType::Fighter),
                    ready: true,
                    ..Default::default()
                };
                d.plan.stats = std::collections::BTreeMap::from([
                    ("air_attack".into(), 20.0),
                    ("air_defence".into(), 15.0),
                    ("air_agility".into(), 50.0),
                    ("maximum_speed".into(), 300.0),
                ]);
                w.equipment.equipment_designs[0].push(d);
                Some(id)
            } else {
                None
            };
            w.air.air_service.aircraft_service = AircraftServiceLedger::restore(ServiceSnapshot {
                stock: vec![StockEntry { owner: 0, role: ServiceRole::Fighter, model, count: 40 }],
                wings: vec![WingEntry { wing: id, owner: 0, role: ServiceRole::Fighter, batches: vec![(model, 100)] }],
                origins: model
                    .map(|model| vec![ServiceOriginEntry { owner: 0, wing: None, model, sender: 1, count: 40 }])
                    .unwrap_or_default(),
                properties: vec![ServicePropertyEntry {
                    owner: 0,
                    role: ServiceRole::Fighter,
                    wing: None,
                    model,
                    sender: model.map(|_| 1),
                    reliability_delta_ppm: -40_000,
                    count: 40,
                }],
            })
            .unwrap();
            let script = crate::pdx::Script::from_block(
                &crate::pdx::parse(&format!("ideology=communism size=0.5 states={{{}}}", w.st.states[states[1]].id)).0,
                &Default::default(),
            );
            let rebel = start_civil_war(&mut w, 0, &script).expect("physical civil split");
            assert_eq!((w.pools.fighters[0], w.pools.fighters[rebel as usize]), (120, 20));
            assert_eq!(w.air.wings.iter().find(|a| a.id == id).unwrap().owner, 0);
            assert!(w.air.air_service.aircraft_service.check_invariants(&service_source(&w)).is_ok());
            let snap = w.air.air_service.aircraft_service.snapshot();
            assert_eq!(snap.stock.iter().filter(|e| e.owner == 0).map(|e| e.count).sum::<u32>(), 20);
            assert_eq!(snap.stock.iter().filter(|e| e.owner == rebel).map(|e| e.count).sum::<u32>(), 20);
            assert_eq!(snap.properties.iter().map(|e| e.count).sum::<u32>(), 40);
            assert!(snap.properties.iter().all(|e| e.reliability_delta_ppm == -40_000 && e.model == model));
            if named {
                assert_eq!(snap.origins.iter().map(|e| e.count).sum::<u32>(), 40);
                assert!(snap.origins.iter().all(|e| e.sender == 1));
            }
            assert!(inherit_civil_war_loser(&mut w, 0, rebel));
            assert_eq!((w.pools.fighters[0], w.pools.fighters[rebel as usize]), (140, 0));
            let returned = w.air.air_service.aircraft_service.snapshot();
            assert!(returned.stock.iter().all(|e| e.owner == 0));
            assert_eq!(returned.stock.iter().map(|e| e.count).sum::<u32>(), 40);
            assert_eq!(returned.properties.iter().map(|e| e.count).sum::<u32>(), 40);
            assert!(returned.properties.iter().all(|e| e.owner == 0 && e.reliability_delta_ppm == -40_000));
            if named {
                assert_eq!(returned.origins.iter().map(|e| e.count).sum::<u32>(), 40);
                assert!(returned.origins.iter().all(|e| e.owner == 0 && e.sender == 1));
            }
        }
    }
    #[test]
    fn civil_aircraft_invalid_physical_ledger_refuses_without_partial_country_creation() {
        let data = crate::testkit::grid_data(12, 6, &["GER", "POL", "D01"], 2, 2);
        let mut w = crate::sim::new_world(std::sync::Arc::new(crate::testkit::grid_map(12, 6, 0)), &data, WarMode::None, 1.0);
        w.pools.fighters[0] = 1;
        w.air.wings.clear();
        crate::sim::air_wing_names::reconcile_air_wing_names(&mut w);
        w.air.air_service.aircraft_service = AircraftServiceLedger::restore(ServiceSnapshot {
            stock: vec![StockEntry { owner: 0, role: ServiceRole::Fighter, model: None, count: 2 }],
            ..Default::default()
        })
        .unwrap();
        let before = crate::sim::world_day::checksum(&w);
        let s = crate::pdx::Script::from_block(&crate::pdx::parse("ideology=communism size=0.5").0, &Default::default());
        assert!(start_civil_war(&mut w, 0, &s).is_none());
        assert_eq!(before, crate::sim::world_day::checksum(&w));
        assert!(w.war.conflicts.civil_wars.is_empty());
    }
}

#[cfg(test)]
mod native_tests {
    use crate::sim::CountryId;
    use crate::sim::{AirWingType, EquipmentType, WarMode};
    use crate::testkit::scenarios::aircraft_wing_batches;
    use crate::testkit::scenarios::inherit_civil_war_loser;
    use crate::testkit::scenarios::start_civil_war;
    use crate::testkit::steps::change_named_aircraft_stock;
    use aoww_air_service::ServiceRole;
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native physical aircraft and civil country slots")]
    fn native_civil_aircraft_named_reserves_keep_donor_property_through_split_inheritance_and_fresh_save() {
        let (mut w, data) = crate::testkit::real_world(WarMode::None).expect("native source required");
        let owner = data.tag("GER").unwrap();
        let donor = data.tag("USA").unwrap();
        let model = w
            .air
            .wings
            .iter()
            .filter(|a| a.owner == owner && a.wing_type == AirWingType::Fighter)
            .flat_map(|a| aircraft_wing_batches(&w, a))
            .find_map(|(id, _)| id)
            .unwrap();
        let before = w.pools.fighters[owner as usize];
        assert_eq!(w.air.air_service.aircraft_service.named_stock(owner, model), 0);
        change_named_aircraft_stock(&mut w, CountryId(owner), model, EquipmentType::Fighter, 40).unwrap();
        let mut batches =
            w.air.air_service.aircraft_service.take_stock_physical_batches(owner, ServiceRole::Fighter, Some(model), 40, 40).unwrap();
        for row in &mut batches {
            row.sender = Some(donor);
            row.reliability_delta_ppm = -25_000;
        }
        w.air.air_service.aircraft_service.receive_stock_physical_batches(&batches).unwrap();
        let order = crate::pdx::Script::from_block(&crate::pdx::parse("ideology=communism size=0.5").0, &Default::default());
        let rebel = start_civil_war(&mut w, owner, &order).expect("native physical civil split");
        assert_eq!(w.air.air_service.aircraft_service.named_stock(owner, model), 20);
        assert_eq!(w.air.air_service.aircraft_service.named_stock(rebel, model), 20);
        assert_eq!(w.pools.fighters[owner as usize] + w.pools.fighters[rebel as usize], before + 40);
        assert!(inherit_civil_war_loser(&mut w, owner, rebel));
        assert_eq!(w.air.air_service.aircraft_service.named_stock(owner, model), 40);
        assert_eq!(w.pools.fighters[owner as usize], before + 40);
        let snap = w.air.air_service.aircraft_service.snapshot();
        assert!(snap.stock.iter().all(|e| e.owner != rebel));
        let properties: Vec<_> = snap
            .properties
            .iter()
            .filter(|e| e.model == Some(model) && e.sender == Some(donor) && e.reliability_delta_ppm == -25_000)
            .collect();
        assert_eq!(properties.iter().map(|e| e.count).sum::<u32>(), 40);
        assert!(properties.iter().all(|e| e.owner == owner && e.wing.is_none()));
        let file = crate::testkit::TempSave::new("native-civil-air-reserves");
        crate::sim::save_state::save_to(&w, &file).unwrap();
        let mut fresh = crate::sim::new_world(w.st.map.clone(), data, WarMode::None, 1.0);
        crate::sim::save_state::load_from(&mut fresh, &file).unwrap();
        assert_eq!(crate::sim::world_day::checksum(&fresh), crate::sim::world_day::checksum(&w));
        assert_eq!(fresh.air.air_service.aircraft_service.snapshot(), snap);
    }
}

#[cfg(test)]
mod overflow_tests {
    use crate::sim::CivilWar;
    use crate::testkit::scenarios::inherit_civil_war_loser;
    #[test]
    fn civil_aircraft_inheritance_overflow_keeps_intelligence_and_country_state_atomic() {
        let (mut w, _) = crate::testkit::evacuation::dynamic_world();
        w.war.conflicts.civil_wars.push(CivilWar { parent: 0, revolter: 1, start_day: 0 });
        w.pools.fighters[0] = i32::MAX;
        w.pools.fighters[1] = 1;
        let hash = crate::sim::world_day::checksum(&w);
        assert!(!inherit_civil_war_loser(&mut w, 0, 1));
        assert_eq!(crate::sim::world_day::checksum(&w), hash);
    }
}
