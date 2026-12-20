use super::*;
use crate::sim::WarMode;
use crate::view::production_licenses::*;
#[test]
fn legacy_license_gui_cancellation_respects_party_and_minimum_days_and_keeps_inventory() {
    let data = crate::testkit::grid_data(8, 4, &["GER", "POL", "FRA"], 2, 2);
    let mut w = crate::sim::new_world(std::sync::Arc::new(crate::testkit::grid_map(8, 4, 0)), &data, WarMode::None, 1.0);
    w.alive[2] = true;
    w.session.human_country = Some(1);
    w.day = 20;
    w.commerce.equipment_market.licenses.push(crate::sim::ProductionLicense {
        licensor: 0,
        licensee: 1,
        equipment: "infantry_equipment_1".into(),
        cost_factor: 1000,
        since: 20,
    });
    w.equipment.stockpiles[1][0] = 17;
    let mut state = LicensesUi::default();
    let p = crate::query::production_licenses::panel(&crate::query::RULES, &w, 1, None);
    assert_eq!(p.legacy_contracts.len(), 1);
    assert_eq!(p.legacy_contracts[0].daily_factories, aoww_core::sim::licenses::license_cost(&w, &w.commerce.equipment_market.licenses[0]));
    if w.st.defines.license_min_active_days > 0 {
        assert!(click(&mut state, &p, "licenses_legacy_cancel_0").is_err());
    }
    let mut runtime = crate::player::Runtime::from_world(&w);
    let seller = "GER".to_string();
    let buyer = "POL".to_string();
    let equipment = "infantry_equipment_1".to_string();
    let invalid = ActionRequest {
        command_id: "legacy-third-party".into(),
        player_revision: runtime.revision,
        action: Action::LegacyLicenseCancel { seller, buyer, equipment },
    };
    w.session.human_country = Some(2);
    crate::testkit::assert_world_unchanged!(w, assert!(runtime.execute(&mut w, 2, &invalid).is_err()));
    assert!(crate::query::production_licenses::panel(&crate::query::RULES, &w, 2, None).legacy_contracts.is_empty());
    w.session.human_country = Some(1);
    w.day = 20 + w.st.defines.license_min_active_days;
    let p = crate::query::production_licenses::panel(&crate::query::RULES, &w, 1, None);
    assert_eq!(p.legacy_contracts[0].remaining_days, 0);
    let request = click(&mut state, &p, "licenses_legacy_cancel_0").unwrap().unwrap();
    let stocks = w.equipment.stockpiles.clone();
    let designs: Vec<_> = w.equipment.equipment_designs.iter().map(|d| d.len()).collect();
    let receipt = runtime.execute(&mut w, 1, &request).unwrap();
    assert!(w.commerce.equipment_market.licenses.is_empty());
    assert_eq!(w.equipment.stockpiles, stocks);
    assert_eq!(w.equipment.equipment_designs.iter().map(|d| d.len()).collect::<Vec<_>>(), designs);
    crate::testkit::assert_world_unchanged!(w, assert_eq!(runtime.execute(&mut w, 1, &request).unwrap(), receipt));
    assert!(crate::query::production_licenses::panel(&crate::query::RULES, &w, 1, None).legacy_contracts.is_empty());
}
#[test]
fn licensing_gui_negotiates_access_with_party_gates_exact_retry_and_receipts() {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    let buyer = 0;
    let seller = 1;
    let tag = w.st.tags[seller as usize].clone();
    w.session.human_country = Some(buyer);
    let mut runtime = crate::player::Runtime::from_world(&w);
    let mut state = LicensesUi { selected: Some(tag.clone()), ..Default::default() };
    let p = crate::query::production_licenses::panel(&crate::query::RULES, &w, buyer, Some(&tag));
    assert!(p.models.is_empty());
    let request = click(&mut state, &p, "licenses_request_access").unwrap().unwrap();
    let retry = click(&mut state, &p, "licenses_request_access").unwrap().unwrap();
    assert_eq!(request.command_id, retry.command_id);
    let receipt = runtime.execute(&mut w, buyer, &request).unwrap();
    crate::testkit::assert_world_unchanged!(w, assert_eq!(runtime.execute(&mut w, buyer, &retry).unwrap(), receipt));
    let id = w.commerce.equipment_market.production_licensing.requests[0].id;
    let buyer_panel = crate::query::production_licenses::panel(&crate::query::RULES, &w, buyer, None);
    assert!(click(&mut state, &buyer_panel, &format!("licenses_accept_{id}")).is_err());
    w.session.human_country = Some(seller);
    let p = crate::query::production_licenses::panel(&crate::query::RULES, &w, seller, None);
    let reply = click(&mut state, &p, &format!("licenses_accept_{id}")).unwrap().unwrap();
    runtime.execute(&mut w, seller, &reply).unwrap();
    assert!(aoww_core::sim::licenses::license_versions::has_license_access(
        &w,
        aoww_types::CountryId(buyer),
        aoww_types::CountryId(seller)
    ));
    let p = crate::query::production_licenses::panel(&crate::query::RULES, &w, buyer, None);
    assert!(click(&mut state, &p, "licenses_revoke_0").is_err());
    let p = crate::query::production_licenses::panel(&crate::query::RULES, &w, seller, None);
    let revoke = click(&mut state, &p, "licenses_revoke_0").unwrap().unwrap();
    runtime.execute(&mut w, seller, &revoke).unwrap();
    assert!(!aoww_core::sim::licenses::license_versions::has_license_access(
        &w,
        aoww_types::CountryId(buyer),
        aoww_types::CountryId(seller)
    ));
    let (tx, rx) = std::sync::mpsc::channel();
    state.pending = Some(rx);
    assert!(click(&mut state, &p, "licenses_revoke_0").is_err());
    tx.send(Err("stale license request".into())).unwrap();
    poll(&mut state);
    assert_eq!(state.feedback, "stale license request");
    assert!(state.pending.is_none());
}

#[test]
fn licensing_gui_keeps_explicit_model_identity_and_contract_cancellation_boundary() {
    let mut p = ProductionLicensesPanel { country: 0, revision: 9, selected: Some("GER".into()), ..Default::default() };
    p.models = vec![
        LicenseModel {
            label: "Rifle".into(),
            source: LicenseSource::BaseEquipment { equipment: "infantry_equipment_1".into() },
            daily_factories: 1,
            blocked: None,
        },
        LicenseModel { label: "Named".into(), source: LicenseSource::Equipment { design: 42 }, daily_factories: 2, blocked: None },
        LicenseModel {
            label: "Hull version".into(),
            source: LicenseSource::Naval { hull: "ship_hull_light_1".into(), version: Some("Actual version".into()) },
            daily_factories: 3,
            blocked: None,
        },
    ];
    let mut state = LicensesUi::default();
    for i in 0..3 {
        let request = click(&mut state, &p, &format!("licenses_model_{i}")).unwrap().unwrap();
        assert_eq!(request.player_revision, 9);
        if let Action::LicenseRequest { seller, source, cost_factor } = request.action {
            assert_eq!(seller, "GER");
            assert_eq!(cost_factor, None);
            assert_eq!(serde_json::to_value(source).unwrap(), serde_json::to_value(selection(&p.models[i].source)).unwrap());
        } else {
            panic!("wrong action");
        }
    }
    p.contracts.push(LicenseContractRow {
        id: 7,
        buyer: "POL".into(),
        seller: "GER".into(),
        source: p.models[1].source.clone(),
        local_design: 51,
        active: true,
        daily_factories: 1,
        remaining_days: 1,
    });
    assert!(click(&mut state, &p, "licenses_cancel_7").is_err());
    p.contracts[0].remaining_days = 0;
    assert!(matches!(click(&mut state, &p, "licenses_cancel_7").unwrap().unwrap().action, Action::LicenseCancel { license: 7 }));
    p.contracts[0].active = false;
    assert!(click(&mut state, &p, "licenses_cancel_7").is_err());
    p.requests.push(LicenseRequestRow {
        id: 21,
        buyer: "POL".into(),
        seller: "GER".into(),
        source: Some(p.models[2].source.clone()),
        factor: 1.0,
        can_reply: true,
        accept_blocked: Some("Model changed".into()),
    });
    assert!(click(&mut state, &p, "licenses_accept_21").is_err());
    assert!(matches!(
        click(&mut state, &p, "licenses_reject_21").unwrap().unwrap().action,
        Action::LicenseReply { request: 21, accept: false }
    ));
}
