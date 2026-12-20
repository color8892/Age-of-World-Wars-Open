#[cfg(test)]
mod tests {
    use aoww_core::sim::AirWing;
    use aoww_core::sim::AirWingType;
    use aoww_core::sim::EquipmentType;
    use aoww_core::sim::NONE;
    use aoww_core::sim::WarMode;
    use aoww_core::sim::World;
    use aoww_core::sim::equipment_designs;
    use aoww_core::testkit::scenarios::land_aa_receipts_valid;
    use aoww_core::testkit::scenarios::reconcile_air_wing_pilots;
    use aoww_core::testkit::scenarios::rounded_loss;
    use aoww_core::testkit::scenarios::settle_land_aa_losses;
    use aoww_sim_land::land_anti_air::CasAaExposure;
    use aoww_sim_land::land_anti_air::exposure_totals;
    use aoww_world::state::land_anti_air::LandAaReceipt;
    use std::collections::BTreeMap;
    use std::sync::Arc;
    fn row(planes: f64, expected: f64) -> CasAaExposure {
        CasAaExposure { owner: 0, wing: 7, model: None, hour: 24, defender: NONE, planes, expected }
    }
    fn world() -> World {
        let data = aoww_core::testkit::grid_data(4, 4, &["GER", "POL"], 2, 2);
        let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(4, 4, 0)), &data, WarMode::None, 1.0);
        w.air.wings.clear();
        w.air.air_service.aircraft_service = Default::default();
        w.pools.cas[0] = 10;
        w.air.wings.push(AirWing { id: 7, owner: 0, wing_type: AirWingType::CAS, count: 10, ..Default::default() });
        w.air.air_service.next_wing_id = 8;
        reconcile_air_wing_pilots(&mut w);
        w.day = 1;
        w.event_queue.script_military_hour = Some(24);
        w
    }
    fn named_model(w: &mut World, id: u32, kind: EquipmentType, retired: bool) {
        let mut d = equipment_designs::EquipmentDesign { id, kind: Some(kind), retired, ..Default::default() };
        d.plan.stats = BTreeMap::from([("air_defence".into(), 10.0), ("air_agility".into(), 10.0), ("maximum_speed".into(), 300.0)]);
        w.equipment.equipment_designs[0].push(d);
    }
    fn scoring_world() -> World {
        let data = aoww_core::testkit::grid_data(6, 4, &["GER", "POL", "FRA"], 2, 2);
        let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(6, 4, 0)), &data, WarMode::None, 1.0);
        w.air.wings.clear();
        w.air.air_service.aircraft_service = Default::default();
        w.pools.cas[0] = 10;
        w.air.wings.push(AirWing { id: 7, owner: 0, wing_type: AirWingType::CAS, count: 10, ..Default::default() });
        w.air.air_service.next_wing_id = 8;
        reconcile_air_wing_pilots(&mut w);
        w.day = 1;
        w.event_queue.script_military_hour = Some(24);
        w.wars.declare(0, 1);
        w.wars.declare(0, 2);
        w
    }
    fn score(w: &World, actor: u16) -> f64 {
        w.war.war_contribution.iter().find(|r| r.actor == actor && r.enemy == 0).map_or(0.0, |r| r.score)
    }
    #[test]
    fn gameplay_four_cas_aa_real_losses_split_score_and_survive_checkpoint_without_recredit() {
        let mut w = scoring_world();
        let input = [CasAaExposure { defender: 1, ..row(4.0, 3.0) }, CasAaExposure { defender: 2, ..row(4.0, 1.0) }];
        let mut reversed = w.clone();
        let factor = w.st.peace_rules.value("WAR_SCORE_AIR_IC_LOSS_FACTOR");
        let unit = EquipmentType::Cas.ic_cost() as f64 / 100.0;
        assert!(settle_land_aa_losses(&mut w, &input));
        assert!(settle_land_aa_losses(&mut reversed, &[input[1], input[0]]));
        assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&reversed));
        assert_eq!(w.pools.cas[0], 6);
        assert!((score(&w, 1) - 3.0 * unit * factor).abs() < 1e-9);
        assert!((score(&w, 2) - unit * factor).abs() < 1e-9);
        let path = aoww_core::testkit::TempSave::new("four-gameplay-cas-score");
        aoww_core::sim::save_state::save_to(&w, &path).unwrap();
        let mut loaded = w.clone();
        aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
        for world in [&mut w, &mut loaded] {
            let before = aoww_core::testkit::world_bytes(world);
            assert!(settle_land_aa_losses(world, &input));
            assert_eq!(aoww_core::testkit::world_bytes(world), before, "a saved consumed window cannot earn score twice");
            world.event_queue.script_military_hour = Some(25);
            assert!(settle_land_aa_losses(world, &[CasAaExposure { defender: 1, hour: 25, ..row(6.0, 2.0) }]));
            assert_eq!(world.pools.cas[0], 4);
            assert!((score(world, 1) - 5.0 * unit * factor).abs() < 1e-9);
        }
        assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&loaded));
    }
    #[test]
    fn gameplay_four_cas_aa_unknown_and_neutral_shares_are_not_given_to_known_defenders() {
        let mut w = scoring_world();
        w.wars.end(0, 2);
        let factor = w.st.peace_rules.value("WAR_SCORE_AIR_IC_LOSS_FACTOR");
        let unit = EquipmentType::Cas.ic_cost() as f64 / 100.0;
        assert!(settle_land_aa_losses(
            &mut w,
            &[CasAaExposure { defender: 1, ..row(3.0, 1.0) }, CasAaExposure { defender: 2, ..row(3.0, 1.0) }, row(3.0, 1.0)]
        ));
        assert_eq!(w.pools.cas[0], 7);
        assert!((score(&w, 1) - unit * factor).abs() < 1e-9);
        assert_eq!(score(&w, 2), 0.0);
        let mut invalid = scoring_world();
        aoww_core::testkit::assert_world_unchanged!(
            invalid,
            assert!(!settle_land_aa_losses(&mut invalid, &[CasAaExposure { defender: 3, ..row(10.0, 10.0) }]))
        );
    }
    #[test]
    fn gameplay_four_cas_aa_named_losses_use_the_destroyed_models_frozen_industrial_value() {
        use aoww_core::aircraft_service_runtime::AircraftServiceLedger;
        use aoww_core::aircraft_service_runtime::ServiceRole;
        use aoww_core::aircraft_service_runtime::ServiceSnapshot;
        use aoww_core::aircraft_service_runtime::WingEntry;
        let mut w = scoring_world();
        named_model(&mut w, 91, EquipmentType::Cas, false);
        let design = w.equipment.equipment_designs[0].last_mut().unwrap();
        design.plan.ic_cost = 700;
        design.mio_equipment_bonus.insert("build_cost_ic".into(), 0.5);
        w.equipment.next_design_id = w.equipment.next_design_id.max(92);
        w.air.air_service.aircraft_service = AircraftServiceLedger::restore(ServiceSnapshot {
            wings: vec![WingEntry { wing: 7, owner: 0, role: ServiceRole::Cas, batches: vec![(Some(91), 10)] }],
            ..Default::default()
        })
        .unwrap();
        let factor = w.st.peace_rules.value("WAR_SCORE_AIR_IC_LOSS_FACTOR");
        let unit = aoww_core::sim::equipment_inventory::equipment_design_any(&w, 91).unwrap().effective_ic_cost() as f64 / 100.0;
        assert!(settle_land_aa_losses(&mut w, &[CasAaExposure { defender: 1, model: Some(91), ..row(10.0, 2.0) }]));
        assert_eq!(w.air.air_service.aircraft_service.wing_assignment(7).unwrap().batch_of(Some(91)), Some(8));
        assert!((score(&w, 1) - 2.0 * unit * factor).abs() < 1e-9);
    }
    #[test]
    fn cas_aa_exposure_aggregation_is_order_independent_and_rejects_whole_invalid_input() {
        let a = row(1.5, 0.4);
        let b = row(2.5, 0.6);
        assert_eq!(exposure_totals(&[a, b], 2, 24), exposure_totals(&[b, a], 2, 24));
        assert_eq!(exposure_totals(&[a, b], 2, 24).unwrap()[&(0, 7, None, 24)], (4.0, 1.0));
        for bad in [row(f64::NAN, 0.0), row(1.0, f64::INFINITY), row(-1.0, 0.0), row(1.0, -1.0)] {
            assert!(exposure_totals(&[a, bad], 2, 24).is_none());
        }
        assert!(exposure_totals(&[a], 2, 23).is_none());
    }
    #[test]
    fn cas_aa_rounding_is_deterministic_and_caps_actual_allocated_batch() {
        let key = (0, 7, None, 24);
        assert_eq!(rounded_loss(key, 4.9, 100.0, 20), 5);
        assert_eq!(rounded_loss(key, 20.0, 100.0, 3), 3);
        assert_eq!(rounded_loss(key, 0.9, 100.0, 20), 1);
        assert_eq!(rounded_loss(key, 20.0, 2.7, 20), rounded_loss(key, 20.0, 2.7, 20));
        assert!([2, 3].contains(&rounded_loss(key, 20.0, 2.7, 20)));
    }
    #[test]
    fn cas_aa_physical_loss_and_zero_receipts_prevent_window_retries() {
        let mut w = world();
        assert!(settle_land_aa_losses(&mut w, &[row(4.0, 1.0), row(6.0, 2.0)]));
        assert_eq!(w.pools.cas[0], 7);
        assert_eq!(w.air.wings[0].count, 7);
        assert_eq!(w.air.air_service.aircraft_service.wing_assignment(7).unwrap().batch_of(None), Some(7));
        assert_eq!(w.combat.land_aa_receipts[0].lost, 3);
        assert!(settle_land_aa_losses(&mut w, &[row(10.0, 10.0)]));
        assert_eq!(w.pools.cas[0], 7);
        assert_eq!(w.combat.land_aa_receipts.len(), 1);
        let mut zero = world();
        assert!(settle_land_aa_losses(&mut zero, &[row(0.5, 0.0)]));
        assert!(zero.air.air_service.aircraft_service.wing_assignment(7).is_none(), "zero loss keeps legacy ledger lazy");
        assert!(settle_land_aa_losses(&mut zero, &[row(10.0, 10.0)]));
        assert_eq!(zero.pools.cas[0], 10);
        assert_eq!(zero.combat.land_aa_receipts[0].lost, 0);
        let mut extinct = world();
        assert!(settle_land_aa_losses(&mut extinct, &[row(10.0, 10.0)]));
        assert!(extinct.air.wings.is_empty());
        assert!(settle_land_aa_losses(&mut extinct, &[row(10.0, 10.0)]));
        assert_eq!(extinct.pools.cas[0], 0);
        assert_eq!(extinct.combat.land_aa_receipts.len(), 1);
    }
    #[test]
    fn cas_aa_invalid_later_input_rejects_before_any_physical_or_receipt_commit() {
        let mut w = world();
        let mut bad = row(1.0, 1.0);
        bad.wing = 999;
        assert!(!settle_land_aa_losses(&mut w, &[row(10.0, 3.0), bad]));
        assert_eq!(w.pools.cas[0], 10);
        assert_eq!(w.air.wings[0].count, 10);
        assert!(w.air.air_service.aircraft_service.wing_assignment(7).is_none());
        assert!(w.combat.land_aa_receipts.is_empty());
        assert!(!settle_land_aa_losses(&mut w, &[row(10.0, 3.0), row(f64::NAN, 1.0)]));
        assert_eq!(w.pools.cas[0], 10);
        assert!(w.combat.land_aa_receipts.is_empty());
        let mut impossible = world();
        impossible.pools.cas[0] = 0;
        assert!(!settle_land_aa_losses(&mut impossible, &[row(10.0, 3.0)]));
        assert_eq!(impossible.air.wings[0].count, 10);
        assert!(impossible.air.air_service.aircraft_service.wing_assignment(7).is_none());
        assert!(impossible.combat.land_aa_receipts.is_empty());
    }
    #[test]
    fn cas_aa_latest_receipt_bounds_history_and_consumes_multiple_new_hours_once() {
        let mut w = world();
        w.event_queue.script_military_hour = Some(26);
        let mut next = row(10.0, 2.0);
        next.hour = 25;
        assert!(settle_land_aa_losses(&mut w, &[next, row(10.0, 3.0)]));
        assert_eq!(w.pools.cas[0], 5);
        assert_eq!(w.combat.land_aa_receipts.len(), 1);
        assert_eq!((w.combat.land_aa_receipts[0].hour, w.combat.land_aa_receipts[0].lost), (25, 2));
        let mut old = row(10.0, 10.0);
        old.hour = 23;
        assert!(settle_land_aa_losses(&mut w, &[row(10.0, 10.0), old, next]));
        assert_eq!(w.pools.cas[0], 5);
        next.hour = 26;
        assert!(settle_land_aa_losses(&mut w, &[next]));
        assert_eq!(w.pools.cas[0], 3);
        assert_eq!(w.combat.land_aa_receipts.len(), 1);
        assert_eq!(w.combat.land_aa_receipts[0].hour, 26);
    }
    #[test]
    fn cas_aa_model_references_are_global_aircraft_and_pending_batches_must_exist() {
        let mut w = world();
        named_model(&mut w, 91, EquipmentType::Cas, true);
        named_model(&mut w, 92, EquipmentType::Train, false);
        let mut receipt = LandAaReceipt { owner: 0, wing: 999, model: Some(91), hour: 24, lost: 1 };
        w.combat.land_aa_receipts = vec![receipt.clone()];
        assert!(land_aa_receipts_valid(&w), "retired global aircraft survives deletion of the historical wing");
        let historical = CasAaExposure { owner: 0, wing: 999, model: Some(91), hour: 24, defender: NONE, planes: 1.0, expected: 1.0 };
        assert!(settle_land_aa_losses(&mut w, &[historical]));
        for model in [Some(0), Some(92), Some(u32::MAX)] {
            receipt.model = model;
            w.combat.land_aa_receipts = vec![receipt.clone()];
            assert!(!land_aa_receipts_valid(&w));
        }
        w.combat.land_aa_receipts.clear();
        for model in [Some(91), Some(92), Some(u32::MAX)] {
            let mut absent = row(1.0, 1.0);
            absent.model = model;
            assert!(!settle_land_aa_losses(&mut w, &[row(1.0, 1.0), absent]));
            assert_eq!(w.pools.cas[0], 10);
            assert!(w.combat.land_aa_receipts.is_empty());
            assert!(w.air.air_service.aircraft_service.wing_assignment(7).is_none());
        }
        // An entirely named wing has Some(0), rather than None, for anonymous
        // batch_of(None); positive anonymous exposure is nevertheless invalid.
        use aoww_core::aircraft_service_runtime::AircraftServiceLedger;
        use aoww_core::aircraft_service_runtime::ServiceRole;
        use aoww_core::aircraft_service_runtime::ServiceSnapshot;
        use aoww_core::aircraft_service_runtime::WingEntry;
        w.air.air_service.aircraft_service = AircraftServiceLedger::restore(ServiceSnapshot {
            wings: vec![WingEntry { wing: 7, owner: 0, role: ServiceRole::Cas, batches: vec![(Some(91), 10)] }],
            ..Default::default()
        })
        .unwrap();
        assert!(!settle_land_aa_losses(&mut w, &[row(1.0, 1.0)]));
        assert_eq!(w.pools.cas[0], 10);
        assert!(w.combat.land_aa_receipts.is_empty());
    }
}
