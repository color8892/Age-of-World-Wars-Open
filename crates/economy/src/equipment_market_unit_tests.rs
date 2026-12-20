use super::*;

#[test]
fn purchase_contract_round_trips_and_offers_sort_by_key() {
    let mut c = PurchaseContract {
        id: 4,
        seller: 1,
        buyer: 2,
        kind: 3,
        model: 77,
        remaining: 9,
        paid: -5,
        tracked_sunk: 2,
        captured: true,
        ..Default::default()
    };
    let mut w = Bin::writer();
    c.state(&mut w);
    let mut back = PurchaseContract::default();
    let mut r = Bin::reader(w.written().unwrap());
    back.state(&mut r);
    assert!(!r.is_err());
    assert_eq!(back, c);
    let offer = MarketOffer { seller: 1, kind: 3, model: 77, captured: true, ..Default::default() };
    assert_eq!(offer.key(), (1, 3, 77, true));
}

#[test]
fn license_source_round_trips_every_variant_and_rejects_unknown_kind() {
    for mut src in [
        LicenseSource::BaseEquipment { equipment: "infantry_equipment".into() },
        LicenseSource::Equipment { design: 12 },
        LicenseSource::Naval { hull: "ship_hull_light".into(), version: Some("v2".into()) },
    ] {
        let mut w = Bin::writer();
        src.state(&mut w);
        let mut back = LicenseSource::default();
        let mut r = Bin::reader(w.written().unwrap());
        back.state(&mut r);
        assert!(!r.is_err());
        assert_eq!(back, src);
    }
    let mut w = Bin::writer();
    w.num(&mut 9u8);
    let mut back = LicenseSource::default();
    let mut r = Bin::reader(w.written().unwrap());
    back.state(&mut r);
    assert!(r.is_err());
}

#[test]
fn license_epoch_ignores_lifecycle_flags_and_state_round_trips() {
    let mut design = EquipmentDesign { id: 5, name: "Export".into(), ..Default::default() };
    design.plan.equipment = "infantry_equipment_1".into();
    let snapshot = LicenseImportSnapshot::Equipment { design: Box::new(design), aircraft: None };
    let mut aged = snapshot.clone();
    if let LicenseImportSnapshot::Equipment { design, .. } = &mut aged {
        design.obsolete = true;
        design.retired = true;
    }
    assert_eq!(snapshot.epoch(), aged.epoch());
    let naval = LicenseImportSnapshot::Naval {
        design: crate::naval_designs::NavalDesign { id: 2, hull: "ship_hull_light_1".into(), ..Default::default() },
    };
    assert_ne!(snapshot.epoch(), naval.epoch());
    let mut state = ProductionLicensingState {
        next_request: 3,
        access: vec![LicenseAccess { seller: 1, buyer: 2 }],
        imports: vec![NamedProductionLicense {
            id: 2,
            seller: 1,
            buyer: 2,
            snapshot: naval,
            local_id: 40,
            active: true,
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut w = Bin::writer();
    state.state(&mut w);
    let mut back = ProductionLicensingState::default();
    let mut r = Bin::reader(w.written().unwrap());
    back.state(&mut r);
    assert!(!r.is_err());
    assert_eq!(back.next_request, 3);
    assert_eq!(back.access, state.access);
    assert_eq!(back.imports[0].snapshot.equipment(), "ship_hull_light_1");
    assert!(back.imports[0].snapshot.is_naval() && back.imports[0].active);
}
