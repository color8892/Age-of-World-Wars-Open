use super::*;
struct Source;
impl ServiceModelSource for Source {
    fn resolve_model(&self, model: u32) -> Result<Option<ModelSpec>, ModelIssue> {
        Ok((model == 42).then_some(ModelSpec {
            role: ServiceRole::Fighter,
            creator: 0,
            stats: ServiceStats { attack: 1.0, defence: 1.0, agility: 1.0, speed: 1.0 },
            attack_stated: true,
        }))
    }
    fn role_total(&self, _: u16, _: ServiceRole) -> Option<i64> {
        Some(1000)
    }
    fn anonymous_stats(&self, _: u16, _: ServiceRole) -> Option<ServiceStats> {
        Some(ServiceStats { attack: 1.0, defence: 1.0, agility: 1.0, speed: 1.0 })
    }
}
fn row(model: Option<u32>, sender: Option<u16>, delta: i32, count: u32) -> ServicePropertyEntry {
    ServicePropertyEntry { owner: 0, role: ServiceRole::Fighter, wing: None, model, sender, reliability_delta_ppm: delta, count }
}
#[test]
fn aircraft_batch_properties_named_donors_remain_correlated_through_sorties_and_exact_casualties() {
    let mut r = AircraftServiceLedger::new();
    r.receive(&Source, 0, ServiceRole::Fighter, Some(42), 100).unwrap();
    r.note_stock_production_property(0, ServiceRole::Fighter, Some(42), 20, 200_000).unwrap();
    r.note_stock_origin(0, 42, 1, 30).unwrap();
    r.receive_stock_physical_batches(&[row(Some(42), Some(2), 100_000, 20)]).unwrap();
    r.assign(&Source, 0, 7, ServiceRole::Fighter, &[(Some(42), 100)]).unwrap();
    assert_eq!(r.wing_reliability_batches(7), vec![(Some(42), 0, 60), (Some(42), 100_000, 20), (Some(42), 200_000, 20)]);
    let sorties = r.wing_sortie_property_batches(7, Some(42), 50).unwrap();
    assert_eq!(sorties.iter().map(|e| e.count).sum::<u32>(), 50);
    assert!(sorties.iter().all(|e| e.reliability_delta_ppm != 100_000 || e.sender == Some(2)));
    let mut loss = sorties.iter().find(|e| e.sender == Some(2)).unwrap().clone();
    loss.count = 4;
    r.apply_physical_property_losses(&[loss]).unwrap();
    assert_eq!(r.wing_assignment(7).unwrap().total(), 96);
    assert!(r.wing_origins(7).contains(&(42, 2, 16)));
    assert_eq!(r.wing_physical_batches(7).iter().find(|e| e.sender == Some(2)).unwrap().count, 16);
    r.withdraw(0, 7, Some(42), 96).unwrap();
    assert!(r.wing_assignment(7).is_none());
    assert!(r.batch_properties_valid());
    let moved = r.take_stock_physical_batches(0, ServiceRole::Fighter, Some(42), 96, 96).unwrap();
    assert!(moved.iter().all(|e| e.reliability_delta_ppm != 100_000 || e.sender == Some(2)));
    assert_eq!(moved.iter().map(|e| e.count).sum::<u32>(), 96);
    assert!(r.snapshot().properties.is_empty());
    assert!(r.snapshot().origins.is_empty());
}
#[test]
fn aircraft_batch_properties_anonymous_old_zero_new_frozen_and_replenishment() {
    let mut r = AircraftServiceLedger::new();
    r.receive(&Source, 0, ServiceRole::Fighter, None, 20).unwrap();
    r.note_stock_production_property(0, ServiceRole::Fighter, None, 10, 200_000).unwrap();
    r.assign(&Source, 0, 8, ServiceRole::Fighter, &[(None, 5)]).unwrap();
    assert_eq!(r.wing_reliability_batches(8), vec![(None, 0, 5)]);
    let plan = r.replenish_preview(&Source, 0, 8, 20).unwrap();
    r.replenish_commit(&Source, &plan).unwrap();
    assert_eq!(r.wing_reliability_batches(8), vec![(None, 0, 10), (None, 200_000, 10)]);
    let mut loss = r.wing_physical_batches(8).into_iter().find(|e| e.reliability_delta_ppm == 200_000).unwrap();
    loss.count = 3;
    r.apply_physical_property_losses(&[loss]).unwrap();
    assert_eq!(r.wing_reliability_batches(8), vec![(None, 0, 10), (None, 200_000, 7)]);
    let restored = AircraftServiceLedger::restore(r.snapshot()).unwrap();
    assert_eq!(restored, r);
    r.clear_batch_properties();
    assert_eq!(r.wing_reliability_batches(8), vec![(None, 0, 17)]);
}
#[test]
fn aircraft_batch_properties_overcounts_donor_conflicts_and_duplicate_losses_are_atomic() {
    let mut r = AircraftServiceLedger::new();
    r.receive(&Source, 0, ServiceRole::Fighter, Some(42), 10).unwrap();
    r.note_stock_production_property(0, ServiceRole::Fighter, Some(42), 5, 200_000).unwrap();
    let before = r.clone();
    assert!(r.note_stock_production_property(0, ServiceRole::Fighter, Some(42), 6, 200_000).is_err());
    assert_eq!(r, before);
    let mut corrupt = r.snapshot();
    corrupt.properties[0].sender = Some(1);
    assert_eq!(AircraftServiceLedger::restore(corrupt).unwrap_err(), RestoreError::InvalidProperties);
    assert!(r.take_stock_physical_batches(0, ServiceRole::Fighter, Some(42), 11, 10).is_err());
    assert_eq!(r, before);
    r.assign(&Source, 0, 9, ServiceRole::Fighter, &[(Some(42), 10)]).unwrap();
    let mut loss = r.wing_physical_batches(9)[0].clone();
    loss.count = 1;
    let before = r.clone();
    assert!(r.apply_physical_property_losses(&[loss.clone(), loss]).is_err());
    assert_eq!(r, before);
}
#[test]
fn aircraft_batch_properties_anonymous_cargo_keeps_frozen_sender_and_delta() {
    let mut r = AircraftServiceLedger::new();
    r.receive(&Source, 0, ServiceRole::Fighter, None, 12).unwrap();
    r.receive_stock_physical_batches(&[row(None, Some(3), 200_000, 12)]).unwrap();
    let mut cargo = r.take_stock_physical_batches(0, ServiceRole::Fighter, None, 12, 12).unwrap();
    assert_eq!(cargo, vec![row(None, Some(3), 200_000, 12)]);
    // Actual count is moved separately by the caller's physical reserve draw.
    r.stock.get_mut(&0).unwrap().anonymous.remove(&ServiceRole::Fighter);
    r.receive(&Source, 1, ServiceRole::Fighter, None, 12).unwrap();
    for e in &mut cargo {
        e.owner = 1;
    }
    r.receive_stock_physical_batches(&cargo).unwrap();
    r.assign(&Source, 1, 10, ServiceRole::Fighter, &[(None, 12)]).unwrap();
    let rows = r.wing_physical_batches(10);
    assert_eq!(rows[0].sender, Some(3));
    assert_eq!(rows[0].reliability_delta_ppm, 200_000);
    assert_eq!(rows[0].count, 12);
}
#[test]
fn aircraft_batch_properties_anonymous_zero_delta_donor_survives_assignment_sorties_refill_and_losses() {
    let mut r = AircraftServiceLedger::new();
    r.receive(&Source, 0, ServiceRole::Fighter, None, 40).unwrap();
    r.receive_stock_physical_batches(&[row(None, Some(1), 0, 15), row(None, Some(2), 200_000, 5)]).unwrap();
    assert_eq!(r.snapshot().properties.len(), 2);
    r.assign(&Source, 0, 11, ServiceRole::Fighter, &[(None, 20)]).unwrap();
    assert_eq!(r.wing_physical_batches(11)[0].sender, None); // Unknown old planes are drawn first.
    let plan = r.replenish_preview(&Source, 0, 11, 40).unwrap();
    r.replenish_commit(&Source, &plan).unwrap();
    let sortie = r.wing_sortie_property_batches(11, None, 20).unwrap();
    assert_eq!(sortie.iter().map(|e| e.count).sum::<u32>(), 20);
    assert_eq!(sortie.iter().find(|e| e.sender == Some(1)).unwrap().count, 8);
    assert_eq!(sortie.iter().find(|e| e.sender == Some(1)).unwrap().reliability_delta_ppm, 0);
    let mut loss = sortie.iter().find(|e| e.sender == Some(1)).unwrap().clone();
    loss.count = 3;
    r.apply_physical_property_losses(&[loss]).unwrap();
    assert_eq!(r.wing_physical_batches(11).iter().find(|e| e.sender == Some(1)).unwrap().count, 12);
    r.trim_wing(0, 11, 35).unwrap();
    assert!(r.batch_properties_valid());
    assert_eq!(AircraftServiceLedger::restore(r.snapshot()).unwrap(), r);
    r.withdraw(0, 11, None, 35).unwrap();
    let cargo = r.take_stock_physical_batches(0, ServiceRole::Fighter, None, 35, 35).unwrap();
    assert_eq!(cargo.iter().find(|e| e.sender == Some(1)).unwrap(), &row(None, Some(1), 0, 12));
    assert!(r.snapshot().properties.is_empty());
}
#[test]
fn aircraft_batch_properties_anonymous_zero_donor_is_strict_and_unknown_old_zero_stays_sparse() {
    let mut r = AircraftServiceLedger::new();
    r.receive(&Source, 0, ServiceRole::Fighter, None, 10).unwrap();
    r.receive_stock_physical_batches(&[row(None, None, 0, 10)]).unwrap();
    assert!(r.snapshot().properties.is_empty());
    r.receive_stock_physical_batches(&[row(None, Some(1), 0, 7)]).unwrap();
    let before = r.clone();
    assert!(r.receive_stock_physical_batches(&[row(None, Some(2), 0, 4)]).is_err());
    assert_eq!(r, before);
    let mut corrupt = r.snapshot();
    corrupt.properties[0].count = 11;
    assert_eq!(AircraftServiceLedger::restore(corrupt).unwrap_err(), RestoreError::InvalidProperties);
    let mut corrupt = r.snapshot();
    corrupt.properties[0].sender = None;
    assert_eq!(AircraftServiceLedger::restore(corrupt).unwrap_err(), RestoreError::InvalidProperties);
    r.clear_origin_sender(1);
    assert!(r.snapshot().properties.is_empty());
    assert!(r.batch_properties_valid());
    assert_eq!(r.anonymous_stock(0, ServiceRole::Fighter), 10);
}

#[test]
fn indexed_delta_matches_complete_batches_across_wings_models_and_origins() {
    let mut ledger = AircraftServiceLedger::new();
    let role = ServiceRole::Fighter;
    for model in [None, Some(42)] {
        ledger.receive(&Source, 0, role, model, 80).unwrap();
        ledger.assign(&Source, 0, 1, role, &[(model, 40)]).unwrap();
        let delta = if model.is_some() { -130_000 } else { 210_000 };
        ledger.receive_stock_physical_batches(&[row(model, Some(7), delta, 20)]).unwrap();
        ledger.assign(&Source, 0, 2, role, &[(model, 40)]).unwrap();
    }
    assert!(ledger.batch_properties_valid());
    for wing in [0, 1, 2, 3] {
        let full = ledger.wing_reliability_batches(wing);
        for model in [None, Some(41), Some(42), Some(43)] {
            let expected = full.iter().any(|r| r.0 == model && r.1 != 0);
            assert_eq!(ledger.has_wing_reliability_delta(wing, model), expected, "{wing} {model:?}");
            assert_eq!(expected, wing == 2 && matches!(model, None | Some(42)));
        }
    }
    let split = ledger.wing_physical_batches(2);
    assert_eq!(split.iter().filter(|r| r.sender == Some(7)).map(|r| r.count).sum::<u32>(), 40);
    ledger.apply_physical_property_losses(&split).unwrap();
    assert!(!ledger.has_wing_reliability_delta(2, None));
    assert!(!ledger.has_wing_reliability_delta(2, Some(42)));
    assert_eq!(ledger.wing_assignment(1).unwrap().total(), 80);
}
