//! Real production license transactions, immutable source models and v139 continuation.
use aoww_core::sim::CountryId;
use aoww_core::sim::EquipmentType;
use aoww_core::sim::LicenseCatalog;
use aoww_core::sim::LicenseSource;
use aoww_core::sim::World;
use aoww_core::sim::equipment_designs::activate_equipment_designs;
use aoww_core::sim::equipment_designs::line_resource_cost;
use aoww_core::sim::licenses::enabled_equipment;
use aoww_core::sim::licenses::license_versions::has_licensed_design_origin;
use aoww_core::sim::licenses::license_versions::licensed_mio_is_buyer_bound;
use aoww_core::sim::mio::mio_design_change_xp;
use aoww_core::tech::TechData;
use aoww_core::tech::Technology;
use aoww_core::testkit::scenarios::commit_named_license_import;
use aoww_core::testkit::scenarios::initialize_fixture_mio_policies;
use aoww_core::testkit::scenarios::licensed_equipment_production_speed;
use aoww_core::testkit::scenarios::named_license_civs_paid;
use aoww_core::testkit::scenarios::named_license_civs_received;
use aoww_core::testkit::scenarios::prepare_named_license_reply;
use aoww_core::testkit::scenarios::production_licensing_valid;
use aoww_core::testkit::scenarios::resolve_license_equipment_selector;
use aoww_core::testkit::scenarios::resolve_script_license_equipment_selector;
use aoww_core::testkit::scenarios::tick_licenses;
use aoww_core::testkit::scenarios::trade;
use aoww_core::testkit::steps::assign_aircraft_models;
use aoww_core::testkit::steps::cancel_license;
use aoww_core::testkit::steps::license_line_speed;
use aoww_core::testkit::steps::license_train_line_speed;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};

const MODELS: &str = r#"equipments={
 artillery_equipment={is_archetype=yes year=1936 build_cost_ic=3 soft_attack=10 resources={steel=1}}
 artillery_equipment_1={archetype=artillery_equipment year=1939 build_cost_ic=4 soft_attack=20}
 forbidden={is_archetype=yes can_license=no year=1936 build_cost_ic=20}
 forbidden_1={archetype=forbidden year=1940}
}"#;
fn source_dir(text: &str) -> std::path::PathBuf {
    static SERIAL: AtomicU32 = AtomicU32::new(0);
    let temp = std::env::temp_dir();
    let root = temp.join(format!("aoww-license-{}-{}", std::process::id(), SERIAL.fetch_add(1, Ordering::Relaxed)));
    assert!(root.starts_with(&temp));
    std::fs::create_dir_all(root.join("common/units/equipment/upgrades")).unwrap();
    std::fs::write(root.join("common/units/equipment/models.txt"), text).unwrap();
    root
}
fn fixture() -> World {
    let root = source_dir(MODELS);
    let data = aoww_core::testkit::grid_data(24, 6, &["GER", "POL", "FRA"], 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    let st = Arc::make_mut(&mut w.st);
    st.equipment = Arc::new(aoww_core::equipment::load(&root.join("common/units/equipment")).unwrap());
    st.license_catalog = LicenseCatalog::load(&root).unwrap();
    st.tech = Arc::new(TechData {
        techs: vec![Technology { id: "gun".into(), enables: vec!["artillery_equipment_1".into()], ..Default::default() }],
        ..Default::default()
    });
    w.research.researched.iter_mut().for_each(|r| *r = vec![false]);
    w.research.researched[0][0] = true;
    w.commerce.equipment_market.licenses.clear();
    w.commerce.equipment_market.production_licensing = Default::default();
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    w.production.production_manual.fill(true);
    w.equipment.equipment_designs.iter_mut().for_each(Vec::clear);
    w.equipment.next_design_id = 1;
    w.air.air_service.aircraft_design_profiles.clear();
    w.countries.country_mods.fill(Default::default());
    std::fs::remove_dir_all(root).unwrap();
    w
}
use aoww_core::testkit::script;
fn source_model(w: &mut World) -> u32 {
    aoww_core::script::effect_dispatch::run_effects(
        w,
        &script("create_equipment_variant={name=ForeignGun type=artillery_equipment_1 allow_without_tech=yes}"),
        0,
    );
    w.equipment.equipment_designs[0].last().unwrap().id
}
fn access(w: &mut World, buyer: u16, seller: u16) {
    let id =
        aoww_core::sim::licenses::license_versions::request_license_access(w, aoww_types::CountryId(buyer), aoww_types::CountryId(seller))
            .unwrap();
    aoww_core::sim::licenses::license_versions::reply_license_access(w, aoww_types::CountryId(seller), id, true).unwrap();
}
fn acquire(w: &mut World, buyer: u16, seller: u16, source: LicenseSource, cost: f64) -> (u64, u32) {
    if !aoww_core::sim::licenses::license_versions::has_license_access(w, aoww_types::CountryId(buyer), aoww_types::CountryId(seller)) {
        access(w, buyer, seller);
    }
    let request =
        aoww_core::sim::licenses::license_versions::request_named_production_license(w, CountryId(buyer), CountryId(seller), source, cost)
            .unwrap();
    aoww_core::sim::license_imports::reply_named_production_license(w, CountryId(seller), request, true).unwrap().unwrap()
}
use aoww_core::sim::AirMission;
use aoww_core::sim::AirWingType;
use aoww_core::sim::Command;
use aoww_core::sim::FULL;
use aoww_core::sim::ProductionLine;
use aoww_core::sim::WarMode;
use aoww_core::sim::mio;
use aoww_core::sim::res;
use aoww_core::testkit::decode_world as decode;
use aoww_core::testkit::encode_world as encode;
use aoww_core::testkit::scenarios::aircraft_ground_support_daylight;
use aoww_core::testkit::steps::new_wing;
use aoww_core::testkit::steps::service_source;
use std::sync::Arc;
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} != {b}");
}

#[test]
fn license_cost_factor_overflow_rejects_initial_grants_and_renewals_atomically() {
    let mut w = fixture();
    let source = source_model(&mut w);
    access(&mut w, 1, 0);
    let invalid = [-1.0, f64::NAN, f64::INFINITY, f64::MAX, (u32::MAX as f64 + 1.0) / 1000.0];
    for factor in invalid {
        let before = aoww_core::sim::world_day::checksum(&w);
        assert!(!aoww_core::testkit::steps::create_license(&mut w, 0, 1, "artillery_equipment_1", factor));
        assert!(
            aoww_core::sim::licenses::license_versions::request_named_production_license(
                &mut w,
                CountryId(1),
                CountryId(0),
                LicenseSource::Equipment { design: source },
                factor
            )
            .is_err()
        );
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "invalid initial factor leaves both representations unchanged");
    }
    assert!(aoww_core::testkit::steps::create_license(&mut w, 0, 1, "artillery_equipment_1", 2.0));
    let (license, local) = acquire(&mut w, 1, 0, LicenseSource::Equipment { design: source }, 2.0);
    let since = w.commerce.equipment_market.licenses[0].since;
    w.day += 29;
    for factor in invalid {
        let before = aoww_core::sim::world_day::checksum(&w);
        let allocator = w.commerce.equipment_market.production_licensing.next_request;
        assert!(!aoww_core::testkit::steps::create_license(&mut w, 0, 1, "artillery_equipment_1", factor));
        assert!(
            aoww_core::sim::licenses::license_versions::request_named_production_license(
                &mut w,
                CountryId(1),
                CountryId(0),
                LicenseSource::Equipment { design: source },
                factor
            )
            .is_err()
        );
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "invalid renewal must not replace the existing agreed price");
        assert_eq!(w.commerce.equipment_market.production_licensing.next_request, allocator);
        assert_eq!((w.commerce.equipment_market.licenses[0].cost_factor, w.commerce.equipment_market.licenses[0].since), (2000, since));
        let named = w.commerce.equipment_market.production_licensing.imports.iter().find(|l| l.id == license).unwrap();
        assert_eq!((named.cost_factor, named.since, named.local_id), (2000, since, local));
    }
    // The largest exactly representable stored factor remains legal in each API.
    let maximum = u32::MAX as f64 / 1000.0;
    assert!(aoww_core::testkit::steps::create_license(&mut w, 0, 1, "artillery_equipment_1", maximum));
    assert_eq!(w.commerce.equipment_market.licenses[0].cost_factor, u32::MAX);
    assert_eq!(w.commerce.equipment_market.licenses[0].since, since);
    assert_eq!(acquire(&mut w, 1, 0, LicenseSource::Equipment { design: source }, maximum), (license, local));
    let named = w.commerce.equipment_market.production_licensing.imports.iter().find(|l| l.id == license).unwrap();
    assert_eq!((named.cost_factor, named.since), (u32::MAX, since));
    let bytes = encode(&w).unwrap();
    let mut restored = fixture();
    decode(&mut restored, bytes.clone()).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), aoww_core::sim::world_day::checksum(&w));
    assert_eq!(encode(&restored).unwrap(), bytes);
}

#[test]
fn license_script_cost_overflow_rejects_base_and_named_grants_without_partial_state() {
    let mut w = fixture();
    source_model(&mut w);
    for selector in ["new_prioritised=no", "new_prioritised=yes"] {
        let grant = |cost: &str| {
            format!("create_production_license={{target=POL cost_factor={cost} {selector} equipment={{type=artillery_equipment_1}}}}")
        };
        let before = aoww_core::sim::world_day::checksum(&w);
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&grant("4294967.296")), 0);
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&grant("2")), 0);
        w.day += 29;
        let before = aoww_core::sim::world_day::checksum(&w);
        let allocator = w.commerce.equipment_market.production_licensing.next_request;
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&grant("4294967.296")), 0);
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "overflow rejected through actual script selector {selector}");
        assert_eq!(w.commerce.equipment_market.production_licensing.next_request, allocator);
    }
    assert_eq!(w.commerce.equipment_market.licenses.len(), 1);
    assert_eq!(w.commerce.equipment_market.licenses[0].cost_factor, 2000);
    assert_eq!(w.commerce.equipment_market.production_licensing.imports.len(), 1);
    assert_eq!(w.commerce.equipment_market.production_licensing.imports[0].cost_factor, 2000);
}

#[test]
fn physical_imports_and_production_licenses_do_not_grant_third_party_authorization() {
    // The public player designer supports modular tank chassis. This synthetic
    // chassis has an optional armament slot, so an unchanged complete fit needs
    // neither a fabricated module nor a relaxed production API.
    let models = "equipments={light_tank_chassis={is_archetype=yes year=1930 build_cost_ic=4 module_slots={main_armament_slot={required=no allowed_module_categories={gun}}}} light_tank_chassis_1={archetype=light_tank_chassis year=1936}}";
    let mut w = anonymous_fixture(models);
    let (source, _) = aoww_core::sim::equipment_designs::create_player_design(
        &mut w,
        CountryId(0),
        "light_tank_chassis_1",
        "Foreign chassis",
        None,
        &BTreeMap::new(),
    )
    .unwrap();
    let slot = EquipmentType::Tanks.stock_slot().unwrap();
    // Receiving real pieces preserves their source but grants no design or access.
    w.equipment.stockpiles[1][slot] += 10;
    w.equipment.named_inventory.stock[1].0.insert(source, 10);
    w.equipment.named_inventory.stock[1].1.insert((source, 0), 10);
    assert!(!aoww_core::sim::licenses::license_versions::has_license_access(&w, aoww_types::CountryId(1), aoww_types::CountryId(0)));
    assert!(
        aoww_core::sim::licenses::license_versions::freeze_license_source(
            &w,
            aoww_types::CountryId(1),
            &LicenseSource::Equipment { design: source }
        )
        .is_err()
    );
    let (license, local) = acquire(&mut w, 1, 0, LicenseSource::Equipment { design: source }, 0.0);
    assert!(w.commerce.equipment_market.production_licensing.imports.iter().any(|l| l.id == license && l.active));
    access(&mut w, 2, 1);
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(
        aoww_core::sim::licenses::license_versions::request_named_production_license(
            &mut w,
            CountryId(2),
            CountryId(1),
            LicenseSource::Equipment { design: local },
            0.0
        )
        .is_err()
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    w.day += w.st.defines.license_min_active_days;
    aoww_core::sim::licenses::license_versions::cancel_named_production_license(&mut w, aoww_types::CountryId(1), license).unwrap();
    assert!(
        aoww_core::sim::licenses::license_versions::freeze_license_source(
            &w,
            aoww_types::CountryId(1),
            &LicenseSource::Equipment { design: local }
        )
        .is_err(),
        "expired authorization cannot become domestic authorship"
    );
    let (derived, _) = aoww_core::sim::equipment_designs::create_player_design(
        &mut w,
        CountryId(1),
        "light_tank_chassis_1",
        "Buyer derivative",
        Some(local),
        &BTreeMap::new(),
    )
    .unwrap();
    assert!(has_licensed_design_origin(&w, CountryId(1), derived));
    let bytes = encode(&w).unwrap();
    let expected = aoww_core::sim::world_day::checksum(&w);
    let mut restored = anonymous_fixture(models);
    decode(&mut restored, bytes.clone()).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), expected);
    for state in [&mut w, &mut restored] {
        let before = aoww_core::sim::world_day::checksum(state);
        assert!(
            aoww_core::sim::licenses::license_versions::request_named_production_license(
                state,
                CountryId(2),
                CountryId(1),
                LicenseSource::Equipment { design: derived },
                0.0
            )
            .is_err()
        );
        assert_eq!(aoww_core::sim::world_day::checksum(state), before, "canceled licensed derivative remains foreign after restoration");
        aoww_core::script::effect_dispatch::run_effects(
            state,
            &script(
                "create_production_license={target=FRA cost_factor=0 equipment={type=light_tank_chassis_1 version_name=\"Buyer derivative\"}}",
            ),
            1,
        );
        assert_eq!(aoww_core::sim::world_day::checksum(state), before, "the script named-selector path cannot erase import provenance");
    }
    assert_eq!(encode(&restored).unwrap(), bytes);
}

#[test]
fn license_access_reply_and_identity_failures_are_atomic() {
    let mut w = fixture();
    let source = source_model(&mut w);
    let selected = LicenseSource::Equipment { design: source };
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(
        aoww_core::sim::licenses::license_versions::request_named_production_license(
            &mut w,
            CountryId(1),
            CountryId(0),
            selected.clone(),
            1.0
        )
        .is_err()
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    let request =
        aoww_core::sim::licenses::license_versions::request_license_access(&mut w, aoww_types::CountryId(1), aoww_types::CountryId(0))
            .unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(aoww_core::sim::licenses::license_versions::reply_license_access(&mut w, aoww_types::CountryId(2), request, true).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    aoww_core::sim::licenses::license_versions::reply_license_access(&mut w, aoww_types::CountryId(0), request, false).unwrap();
    assert!(!aoww_core::sim::licenses::license_versions::has_license_access(&w, aoww_types::CountryId(1), aoww_types::CountryId(0)));
    access(&mut w, 1, 0);
    for cost in [f64::NAN, f64::INFINITY, -1.0, u32::MAX as f64] {
        let before = aoww_core::sim::world_day::checksum(&w);
        assert!(
            aoww_core::sim::licenses::license_versions::request_named_production_license(
                &mut w,
                CountryId(1),
                CountryId(0),
                selected.clone(),
                cost
            )
            .is_err()
        );
        assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    }
    let request = aoww_core::sim::licenses::license_versions::request_named_production_license(
        &mut w,
        CountryId(1),
        CountryId(0),
        selected.clone(),
        1.0,
    )
    .unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(
        aoww_core::sim::licenses::license_versions::request_named_production_license(
            &mut w,
            CountryId(1),
            CountryId(0),
            selected.clone(),
            1.0
        )
        .is_err()
    );
    assert!(aoww_core::sim::license_imports::reply_named_production_license(&mut w, CountryId(2), request, true).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert_eq!(aoww_core::sim::license_imports::reply_named_production_license(&mut w, CountryId(0), request, false).unwrap(), None);
    assert!(w.commerce.equipment_market.production_licensing.imports.is_empty());
    assert!(w.equipment.equipment_designs[1].is_empty());
    let request = aoww_core::sim::licenses::license_versions::request_named_production_license(
        &mut w,
        CountryId(1),
        CountryId(0),
        selected.clone(),
        1.0,
    )
    .unwrap();
    w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == source).unwrap().mio_equipment_bonus.insert("soft_attack".into(), 0.5);
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(aoww_core::sim::license_imports::reply_named_production_license(&mut w, CountryId(0), request, true).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == source).unwrap().mio_equipment_bonus.clear();
    w.equipment.equipment_designs[0].iter_mut().find(|d| d.id == source).unwrap().retired = true;
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(aoww_core::sim::license_imports::reply_named_production_license(&mut w, CountryId(0), request, true).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

#[test]
fn licensed_line_orders_resources_per_assigned_factory() {
    use aoww_core::sim::res;
    let mut w = fixture();
    let source = source_model(&mut w);
    let (_, id) = acquire(&mut w, 1, 0, LicenseSource::Equipment { design: source }, 1.0);
    w.production.production_lines[1].clear();
    aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(1), id, 1, 0.0, None, true).unwrap();
    let line = &mut w.production.production_lines[1][0];
    line.efficiency = 1000;
    line.factories = 10;
    w.research.tech_factory_output[1] = 0.0;
    w.countries.country_mods[1] = Default::default();
    close(licensed_equipment_production_speed(&w, CountryId(1), id), 0.5);
    // The licensed speed lowers output, not what the ten factories use.
    let expected = 10;
    assert_eq!(aoww_core::testkit::scenarios::resource_need(&w)[1][res::STEEL], expected);
}

#[test]
fn license_named_import_actual_line_cost_speed_and_expiry() {
    let mut w = fixture();
    let source = source_model(&mut w);
    let anonymous_enabled_before: std::collections::BTreeSet<String> = enabled_equipment(&w, 1).into_iter().map(str::to_owned).collect();
    let (license, id) = acquire(&mut w, 1, 0, LicenseSource::Equipment { design: source }, 1.0);
    assert_eq!(
        enabled_equipment(&w, 1).into_iter().map(str::to_owned).collect::<std::collections::BTreeSet<_>>(),
        anonymous_enabled_before,
        "a named variant license grants its explicit local design, not anonymous category-model authority"
    );
    assert_ne!(source, id);
    let original = aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(0), source).unwrap();
    let imported = aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(1), id).unwrap();
    assert_eq!(original.plan, imported.plan);
    assert_eq!(imported.effective_ic_cost(), 400);
    assert_eq!(imported.plan.stats["soft_attack"], 20.0);
    assert!(aoww_core::sim::equipment_designs::design_technology_ready(&w, aoww_types::CountryId(1), imported));
    assert!(!w.research.researched[1][0]);
    assert_eq!(named_license_civs_paid(&w, CountryId(1)), 4);
    assert_eq!(named_license_civs_received(&w, CountryId(0)), 4);
    close(licensed_equipment_production_speed(&w, CountryId(1), id), 0.5);
    let line = aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(1), id, 1, 0.0, None, true).unwrap();
    assert_eq!(
        aoww_core::sim::equipment_designs::line_profile(&w, 1, w.production.production_lines[1].iter().find(|l| l.id == line).unwrap()).0,
        400
    );
    let since = w.commerce.equipment_market.production_licensing.imports[0].since;
    w.day += 29;
    let next = w.equipment.next_design_id;
    let (renewed, reused) = acquire(&mut w, 1, 0, LicenseSource::Equipment { design: source }, 0.0);
    assert_eq!((renewed, reused), (license, id));
    assert_eq!(w.equipment.next_design_id, next);
    assert_eq!(w.commerce.equipment_market.production_licensing.imports[0].since, since);
    assert_eq!(named_license_civs_paid(&w, CountryId(1)), 0);
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(
        aoww_core::sim::licenses::license_versions::cancel_named_production_license(&mut w, aoww_types::CountryId(2), license).is_err()
    );
    assert!(
        aoww_core::sim::licenses::license_versions::cancel_named_production_license(&mut w, aoww_types::CountryId(1), license).is_err()
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    w.day += 1;
    aoww_core::sim::licenses::license_versions::cancel_named_production_license(&mut w, aoww_types::CountryId(1), license).unwrap();
    close(licensed_equipment_production_speed(&w, CountryId(1), id), 0.5);
    assert!(aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(1), id).is_some());
    assert!(aoww_core::sim::equipment_designs::production_line_technology_ready(
        &w,
        aoww_types::CountryId(1),
        &w.production.production_lines[1][0]
    ));
    assert!(has_licensed_design_origin(&w, CountryId(1), id));
    assert_eq!(named_license_civs_paid(&w, CountryId(1)), 0);
    // Two legally imported models may have identical physical attributes.
    // A forged prepared reply must still renew only its exact source/parties.
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_equipment_variant={name=OtherForeignGun type=artillery_equipment_1 allow_without_tech=yes}"),
        0,
    );
    let other_source = w.equipment.equipment_designs[0].last().unwrap().id;
    let (other_license, other_id) = acquire(&mut w, 1, 0, LicenseSource::Equipment { design: other_source }, 2.0);
    let request = aoww_core::sim::licenses::license_versions::request_named_production_license(
        &mut w,
        CountryId(1),
        CountryId(0),
        LicenseSource::Equipment { design: source },
        0.0,
    )
    .unwrap();
    let mut prepared = prepare_named_license_reply(&mut w, CountryId(0), request, true).unwrap().unwrap();
    prepared.existing_license = Some(other_license);
    prepared.existing_import = Some(other_id);
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(commit_named_license_import(&mut w, prepared, other_id).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert_eq!(
        aoww_core::sim::license_imports::reply_named_production_license(&mut w, CountryId(0), request, true).unwrap(),
        Some((license, id))
    );
}

#[test]
fn license_war_access_cleanup_keeps_the_physical_import() {
    let mut w = fixture();
    let source = source_model(&mut w);
    let (_, id) = acquire(&mut w, 1, 0, LicenseSource::Equipment { design: source }, 1.0);
    aoww_core::sim::licenses::license_versions::revoke_license_access(&mut w, aoww_types::CountryId(0), aoww_types::CountryId(1)).unwrap();
    assert!(!aoww_core::sim::licenses::license_versions::has_license_access(&w, aoww_types::CountryId(1), aoww_types::CountryId(0)));
    assert_eq!(named_license_civs_paid(&w, CountryId(1)), 4, "view access revocation does not cancel the paid model license");
    access(&mut w, 1, 0);
    let pending = aoww_core::sim::licenses::license_versions::request_named_production_license(
        &mut w,
        CountryId(1),
        CountryId(0),
        LicenseSource::Equipment { design: source },
        2.0,
    )
    .unwrap();
    aoww_core::testkit::declare_fixture_war(&mut w, 0, 1);
    tick_licenses(&mut w);
    assert!(!aoww_core::sim::licenses::license_versions::has_license_access(&w, aoww_types::CountryId(1), aoww_types::CountryId(0)));
    assert!(w.commerce.equipment_market.production_licensing.requests.iter().all(|r| r.id != pending));
    assert_eq!(named_license_civs_paid(&w, CountryId(1)), 0);
    assert!(aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(1), id).is_some());
    close(licensed_equipment_production_speed(&w, CountryId(1), id), 0.5);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn license_original_source_eligibility_and_xp_costs() {
    let Some(dir) = aoww_core::testkit::game_dir() else { return };
    let catalog = LicenseCatalog::load(&dir).unwrap();
    for equipment in ["light_tank_chassis_1", "small_plane_airframe_1", "ship_hull_light_1", "artillery_equipment_2"] {
        assert!(catalog.can_license(equipment), "{equipment}");
    }
    for equipment in
        ["ballistic_missile_equipment_1", "nuclear_missile_equipment_1", "guided_missile_equipment_1", "sam_missile_equipment_1"]
    {
        assert!(!catalog.can_license(equipment), "{equipment}");
    }
    assert_eq!(catalog.licensed_upgrade_costs["tank_nsb_engine_upgrade"], 500);
    assert_eq!(catalog.licensed_upgrade_costs["tank_nsb_armor_upgrade"], 200);
    let Some((w, _)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    assert_eq!(w.st.defines.license_upgrade_xp_factor, 2.0);
    assert_eq!(w.st.defines.license_speed_no_license, -0.5);
}

fn air_fixture() -> World {
    let mut w = aoww_core::testkit::scenarios::aircraft_test_world();
    let root = source_dir("equipments={test_frame={is_archetype=yes year=1936} test_plane={archetype=test_frame year=1939}}");
    Arc::make_mut(&mut w.st).license_catalog = LicenseCatalog::load(&root).unwrap();
    std::fs::remove_dir_all(root).unwrap();
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    w.production.production_manual.fill(true);
    w.countries.country_mods.fill(Default::default());
    w.buildings.offsite_buildings[1][1] = 100;
    w.state_grid.state_eff.fill(FULL);
    w.commerce.trade.res_shortage.iter_mut().for_each(|s| s.fill(0.0));
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).naval_range_to_ingame_distance = 1.0;
    Arc::make_mut(&mut w.st).mio = Arc::new(aoww_core::mio::MioData {
        organizations: vec![
            aoww_core::mio::MioDef {
                token: "foreign_air_team".into(),
                equipment_type: vec!["test_plane".into()],
                initial_trait: Some(aoww_core::mio::MioTrait {
                    equipment_bonus: vec![("air_ground_attack".into(), 0.5), ("air_range".into(), 0.2), ("build_cost_ic".into(), -0.2)],
                    ..Default::default()
                }),
                ..Default::default()
            },
            aoww_core::mio::MioDef {
                token: "buyer_air_team".into(),
                equipment_type: vec!["test_plane".into()],
                initial_trait: Some(aoww_core::mio::MioTrait {
                    equipment_bonus: vec![("air_ground_attack".into(), 0.25)],
                    ..Default::default()
                }),
                ..Default::default()
            },
        ],
        ..Default::default()
    });
    w.production.mio.mios = vec![
        mio::MioInstance { country: 0, org: 0, ..Default::default() },
        mio::MioInstance { country: 1, org: 1, design_change_base: Some(5_000), ..Default::default() },
    ];
    initialize_fixture_mio_policies(&mut w);
    w
}
fn air_config() -> BTreeMap<String, String> {
    BTreeMap::from([
        ("fixed_main_weapon_slot".into(), "gun".into()),
        ("fixed_auxiliary_weapon_slot_1".into(), "bombs".into()),
        ("special_type_slot_1".into(), "fuel_tanks".into()),
    ])
}

fn same_org_air_fixture() -> World {
    let mut w = air_fixture();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).mio).organizations[0].traits.push(aoww_core::mio::MioTrait {
        token: "buyer_growth".into(),
        equipment_bonus: vec![("air_ground_attack".into(), 0.25)],
        ..Default::default()
    });
    w.production
        .mio
        .mios
        .insert(1, mio::MioInstance { country: 1, org: 0, traits: vec![0], design_change_base: Some(5_000), ..Default::default() });
    initialize_fixture_mio_policies(&mut w);
    w
}

#[test]
fn license_same_org_aircraft_mio_takeover_is_paid_once_and_survives_save() {
    let mut w = same_org_air_fixture();
    let (source, _) = aoww_core::testkit::scenarios::create_aircraft_design_with_mio(
        &mut w,
        CountryId(0),
        "test_plane",
        "Foreign same-org plane",
        &air_config(),
        Some(0),
    )
    .unwrap();
    w.research.researched[1].fill(false);
    let (_, id) = acquire(&mut w, 1, 0, LicenseSource::Equipment { design: source }, 0.0);
    assert!(!licensed_mio_is_buyer_bound(&w, CountryId(1), id, false));
    let (frozen, paid) = aoww_core::testkit::scenarios::create_derived_aircraft_design(
        &mut w,
        CountryId(1),
        id,
        "Foreign frozen inheritance",
        &BTreeMap::new(),
        None,
    )
    .unwrap();
    assert_eq!(paid, 0);
    assert!(!licensed_mio_is_buyer_bound(&w, CountryId(1), frozen, false));
    close(aoww_core::testkit::scenarios::aircraft_model_stat(&w, frozen, AirMission::CloseAirSupport, "air_ground_attack").unwrap(), 90.0);
    assert_eq!(
        aoww_core::testkit::scenarios::preview_derived_aircraft_design(&w, CountryId(1), frozen, &BTreeMap::new(), Some(1))
            .unwrap()
            .xp_cost_hundredths,
        Some(500)
    );
    w.air.experience[1] = 499;
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(
        aoww_core::testkit::scenarios::create_derived_aircraft_design(
            &mut w,
            CountryId(1),
            frozen,
            "Underfunded same-org takeover",
            &BTreeMap::new(),
            Some(1)
        )
        .is_err()
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    w.air.experience[1] = 500;
    let (bound, paid) = aoww_core::testkit::scenarios::create_derived_aircraft_design(
        &mut w,
        CountryId(1),
        frozen,
        "Buyer same-org takeover",
        &BTreeMap::new(),
        Some(1),
    )
    .unwrap();
    assert_eq!((paid, w.air.experience[1]), (500, 0));
    assert!(licensed_mio_is_buyer_bound(&w, CountryId(1), bound, false));
    close(aoww_core::testkit::scenarios::aircraft_model_stat(&w, bound, AirMission::CloseAirSupport, "air_ground_attack").unwrap(), 105.0);
    close(aoww_core::testkit::scenarios::aircraft_model_stat(&w, id, AirMission::CloseAirSupport, "air_ground_attack").unwrap(), 90.0);
    let (inherited, paid) = aoww_core::testkit::scenarios::create_derived_aircraft_design(
        &mut w,
        CountryId(1),
        bound,
        "Buyer bound default inheritance",
        &BTreeMap::new(),
        None,
    )
    .unwrap();
    assert_eq!(paid, 0);
    assert!(licensed_mio_is_buyer_bound(&w, CountryId(1), inherited, false));
    close(
        aoww_core::testkit::scenarios::aircraft_model_stat(&w, inherited, AirMission::CloseAirSupport, "air_ground_attack").unwrap(),
        105.0,
    );
    assert_eq!(
        aoww_core::testkit::scenarios::create_derived_aircraft_design(
            &mut w,
            CountryId(1),
            inherited,
            "Same-org repeated assignment",
            &BTreeMap::new(),
            Some(1)
        )
        .unwrap()
        .1,
        0
    );
    let expected = aoww_core::sim::world_day::checksum(&w);
    let bytes = encode(&w).unwrap();
    let mut restored = same_org_air_fixture();
    decode(&mut restored, bytes).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), expected);
    assert_eq!(
        aoww_core::testkit::scenarios::create_derived_aircraft_design(
            &mut restored,
            CountryId(1),
            inherited,
            "Same-org after save",
            &BTreeMap::new(),
            Some(1)
        )
        .unwrap()
        .1,
        0
    );
    close(
        aoww_core::testkit::scenarios::aircraft_model_stat(&restored, inherited, AirMission::CloseAirSupport, "air_ground_attack").unwrap(),
        105.0,
    );
    let mut bad = restored.clone();
    bad.commerce.equipment_market.production_licensing.derivatives.iter_mut().find(|d| d.design == bound).unwrap().buyer_mio_bound = false;
    assert!(!production_licensing_valid(&bad));
    assert!(encode(&bad).is_err());
}

#[test]
fn license_aircraft_real_production_mission_stats_foreign_mio_and_upgrade_payment() {
    let mut w = air_fixture();
    let (source, _) = aoww_core::testkit::scenarios::create_aircraft_design_with_mio(
        &mut w,
        CountryId(0),
        "test_plane",
        "Foreign multi role",
        &air_config(),
        Some(0),
    )
    .unwrap();
    w.research.researched[1].fill(false);
    let (license, id) = acquire(&mut w, 1, 0, LicenseSource::Equipment { design: source }, 1.0);
    assert_eq!(named_license_civs_paid(&w, CountryId(1)), 4, "catalog-only 1939 airframe uses its actual source year");
    let cost = aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(0), source).unwrap().effective_ic_cost();
    assert_eq!(aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(1), id).unwrap().effective_ic_cost(), cost);
    assert_eq!(aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(1), id).unwrap().design_team, Some(0));
    assert!(!w.production.mio.mios.iter().any(|m| m.country == 1 && m.org == 0));
    close(aoww_core::testkit::scenarios::aircraft_model_stat(&w, id, AirMission::CloseAirSupport, "air_ground_attack").unwrap(), 90.0);
    close(aoww_core::testkit::scenarios::aircraft_model_stat(&w, id, AirMission::CloseAirSupport, "air_range").unwrap(), 360.0);
    aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(1), id, 100, 0.0, Some(100), true).unwrap();
    w.production.production_lines[1][0].efficiency = 500;
    for _ in 0..60 {
        aoww_core::testkit::scenarios::production(&mut w);
    }
    assert_eq!(w.air.air_service.aircraft_service.named_stock(1, id), 100);
    assert_eq!(w.pools.fighters[1], 100);
    assert_eq!(w.pools.cas[1], 0);
    let mut wing = new_wing(&mut w, CountryId(1), 2, AirWingType::Fighter, 50);
    wing.target_zone = Some(0);
    wing.mission_efficiency = 100;
    let wid = wing.id;
    w.air.wings.push(wing);
    assign_aircraft_models(&mut w, CountryId(1), wid, &[(Some(id), 50)]).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::AirNavy(aoww_core::sim::AirNavyCommand::SetAirMission {
            owner: CountryId(1),
            wing_id: wid,
            mission: AirMission::CloseAirSupport,
            target_zone: Some(0),
        })],
    );
    // Refill the actual airport store for this final model/mission, as the daily phase does first.
    aoww_core::testkit::fuel_fixture_airports(&mut w);
    assert_eq!(aircraft_ground_support_daylight(&w, CountryId(1), 6), (50.0, 4500.0));
    let change = BTreeMap::from([("engine_type_slot".into(), "engine_2".into())]);
    let p = aoww_core::testkit::scenarios::preview_derived_aircraft_design(&w, CountryId(1), id, &change, None).unwrap();
    assert_eq!(p.xp_cost_hundredths, Some(600));
    w.air.experience[1] = 599;
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(
        aoww_core::testkit::scenarios::create_derived_aircraft_design(&mut w, CountryId(1), id, "Insufficient licensed XP", &change, None)
            .is_err()
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    w.air.experience[1] = 600;
    let (derived, paid) = aoww_core::testkit::scenarios::create_derived_aircraft_design(
        &mut w,
        CountryId(1),
        id,
        "Licensed engine conversion",
        &change,
        None,
    )
    .unwrap();
    assert_eq!((paid, w.air.experience[1]), (600, 0));
    assert!(has_licensed_design_origin(&w, CountryId(1), derived));
    assert_eq!(
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(1), derived).unwrap().mio_equipment_bonus,
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(1), id).unwrap().mio_equipment_bonus
    );
    w.air.experience[1] = 500;
    let (own, paid) = aoww_core::testkit::scenarios::create_derived_aircraft_design(
        &mut w,
        CountryId(1),
        derived,
        "Buyer's explicit MIO",
        &BTreeMap::new(),
        Some(1),
    )
    .unwrap();
    assert_eq!((paid, w.air.experience[1]), (500, 0));
    assert_eq!(aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(1), own).unwrap().design_team, Some(1));
    close(aoww_core::testkit::scenarios::aircraft_model_stat(&w, own, AirMission::CloseAirSupport, "air_ground_attack").unwrap(), 75.0);
    assert_eq!(aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(1), id).unwrap().design_team, Some(0));
    w.day += 30;
    aoww_core::sim::licenses::license_versions::cancel_named_production_license(&mut w, aoww_types::CountryId(0), license).unwrap();
    assert!(has_licensed_design_origin(&w, CountryId(1), derived));
    close(licensed_equipment_production_speed(&w, CountryId(1), derived), 0.5);
    let expected = aoww_core::sim::world_day::checksum(&w);
    let bytes = encode(&w).unwrap();
    let mut restored = air_fixture();
    decode(&mut restored, bytes).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), expected);
    close(
        aoww_core::testkit::scenarios::aircraft_model_stat(&restored, id, AirMission::CloseAirSupport, "air_ground_attack").unwrap(),
        90.0,
    );
    restored.air.air_service.aircraft_service.check_invariants(&service_source(&restored)).unwrap();
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn license_original_tank_linear_upgrade_xp_is_actually_paid() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let (seller, buyer) = (data.tag("GER").unwrap(), data.tag("HUN").unwrap());
    w.research.researched[seller as usize].fill(true);
    activate_equipment_designs(&mut w, CountryId(seller));
    w.experience.army_experience[seller as usize] = 50_000;
    let gun = BTreeMap::from([("main_armament_slot".into(), "tank_small_cannon".into())]);
    let (source, _) = aoww_core::sim::equipment_designs::create_player_design(
        &mut w,
        CountryId(seller),
        "light_tank_chassis_1",
        "Original licensed tank",
        None,
        &gun,
    )
    .unwrap();
    let (_, id) = acquire(&mut w, buyer, seller, LicenseSource::Equipment { design: source }, 0.0);
    w.research.researched[buyer as usize].fill(false);
    w.experience.army_experience[buyer as usize] = 50_000;
    let upgrades = BTreeMap::from([("tank_nsb_engine_upgrade".into(), 1), ("tank_nsb_armor_upgrade".into(), 1)]);
    let (plan, preview, _) = aoww_core::sim::equipment_designs::preview_player_design_with_upgrades(
        &w,
        CountryId(buyer),
        "light_tank_chassis_1",
        "Licensed upgraded tank",
        Some(id),
        &BTreeMap::new(),
        &upgrades,
    )
    .unwrap();
    assert_eq!(preview, 700, "original licensed per-level engine5 / armor2 replace ordinary1 costs");
    let (derived, paid) = aoww_core::sim::equipment_designs::create_player_design_with_upgrades(
        &mut w,
        CountryId(buyer),
        "light_tank_chassis_1",
        "Licensed upgraded tank",
        Some(id),
        &BTreeMap::new(),
        &upgrades,
    )
    .unwrap();
    assert_eq!((paid, w.experience.army_experience[buyer as usize]), (700, 49_300));
    assert!(has_licensed_design_origin(&w, CountryId(buyer), derived));
    assert_eq!(aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(buyer), derived).unwrap().plan, plan);
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(
        aoww_core::sim::equipment_designs::create_player_design_with_upgrades(
            &mut w,
            CountryId(buyer),
            "light_tank_chassis_1",
            "Research required upgrade",
            Some(id),
            &BTreeMap::new(),
            &BTreeMap::from([("tank_nsb_engine_upgrade".into(), 5)])
        )
        .is_err()
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    let expected = aoww_core::sim::world_day::checksum(&w);
    let bytes = encode(&w).unwrap();
    let Some((mut restored, _)) = aoww_core::testkit::real_world(WarMode::None) else { panic!("source disappeared") };
    decode(&mut restored, bytes).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), expected);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn license_original_tank_same_org_mio_takeover_and_default_inheritance() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let (seller, buyer) = (data.tag("GER").unwrap(), data.tag("HUN").unwrap());
    w.research.researched[seller as usize].fill(true);
    activate_equipment_designs(&mut w, CountryId(seller));
    w.experience.army_experience[seller as usize] = 50_000;
    let chassis = "light_tank_chassis_1";
    let seller_mio = w
        .production
        .mio
        .mios
        .iter()
        .enumerate()
        .find(|(m, _)| {
            aoww_core::sim::mio::mio_can_design_equipment(&w, aoww_types::CountryId(seller), chassis, EquipmentType::Tanks, *m as u32)
        })
        .map(|(m, _)| m as u32)
        .expect("original German tank MIO");
    let org = w.production.mio.mios[seller_mio as usize].org;
    let (source, _) = aoww_core::sim::equipment_designs::create_player_design_with_upgrades_and_mio(
        &mut w,
        CountryId(seller),
        chassis,
        "Foreign tank MIO source",
        None,
        &BTreeMap::from([("main_armament_slot".into(), "tank_small_cannon".into())]),
        &BTreeMap::new(),
        Some(seller_mio),
    )
    .unwrap();
    let (_, id) = acquire(&mut w, buyer, seller, LicenseSource::Equipment { design: source }, 0.0);
    w.research.researched[buyer as usize].fill(false);
    let buyer_mio = match w.production.mio.mios.binary_search_by_key(&(buyer, org), |m| (m.country, m.org)) {
        Ok(i) => i,
        Err(i) => {
            w.production
                .mio
                .mios
                .insert(i, mio::MioInstance { country: buyer, org, design_change_base: Some(5_000), ..Default::default() });
            i
        }
    } as u32;
    initialize_fixture_mio_policies(&mut w);
    w.production.mio.mios[buyer_mio as usize].design_change_base = Some(5_000);
    let fee = mio_design_change_xp(&w, buyer_mio);
    assert!(fee > 0);
    let (frozen, paid) = aoww_core::sim::equipment_designs::create_player_design(
        &mut w,
        CountryId(buyer),
        chassis,
        "Foreign tank default inheritance",
        Some(id),
        &BTreeMap::new(),
    )
    .unwrap();
    assert_eq!(paid, 0);
    assert!(!licensed_mio_is_buyer_bound(&w, CountryId(buyer), frozen, false));
    assert_eq!(
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(buyer), frozen).unwrap().mio_equipment_bonus,
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(buyer), id).unwrap().mio_equipment_bonus
    );
    w.experience.army_experience[buyer as usize] = fee - 1;
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(
        aoww_core::sim::equipment_designs::create_player_design_with_upgrades_and_mio(
            &mut w,
            CountryId(buyer),
            chassis,
            "Underfunded tank takeover",
            Some(frozen),
            &BTreeMap::new(),
            &BTreeMap::new(),
            Some(buyer_mio)
        )
        .is_err()
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    w.experience.army_experience[buyer as usize] = fee;
    let (bound, paid) = aoww_core::sim::equipment_designs::create_player_design_with_upgrades_and_mio(
        &mut w,
        CountryId(buyer),
        chassis,
        "Buyer tank same-org takeover",
        Some(frozen),
        &BTreeMap::new(),
        &BTreeMap::new(),
        Some(buyer_mio),
    )
    .unwrap();
    assert_eq!((paid, w.experience.army_experience[buyer as usize]), (fee, 0));
    assert!(licensed_mio_is_buyer_bound(&w, CountryId(buyer), bound, false));
    let (inherited, paid) = aoww_core::sim::equipment_designs::create_player_design(
        &mut w,
        CountryId(buyer),
        chassis,
        "Buyer tank bound default",
        Some(bound),
        &BTreeMap::new(),
    )
    .unwrap();
    assert_eq!(paid, 0);
    assert!(licensed_mio_is_buyer_bound(&w, CountryId(buyer), inherited, false));
    assert_eq!(
        aoww_core::sim::equipment_designs::create_player_design_with_upgrades_and_mio(
            &mut w,
            CountryId(buyer),
            chassis,
            "Buyer tank same-org repeated",
            Some(inherited),
            &BTreeMap::new(),
            &BTreeMap::new(),
            Some(buyer_mio)
        )
        .unwrap()
        .1,
        0
    );
    let expected = aoww_core::sim::world_day::checksum(&w);
    let bytes = encode(&w).unwrap();
    let Some((mut restored, _)) = aoww_core::testkit::real_world(WarMode::None) else { panic!("source data disappeared") };
    decode(&mut restored, bytes).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&restored), expected);
    let restored_mio = restored.production.mio.mios.binary_search_by_key(&(buyer, org), |m| (m.country, m.org)).unwrap() as u32;
    assert_eq!(
        aoww_core::sim::equipment_designs::create_player_design_with_upgrades_and_mio(
            &mut restored,
            CountryId(buyer),
            chassis,
            "Buyer tank same-org after save",
            Some(inherited),
            &BTreeMap::new(),
            &BTreeMap::new(),
            Some(restored_mio)
        )
        .unwrap()
        .1,
        0
    );
    let (cleared, paid) = aoww_core::sim::equipment_designs::create_player_design_with_upgrades_and_mio(
        &mut restored,
        CountryId(buyer),
        chassis,
        "Buyer tank explicit team removal",
        Some(inherited),
        &BTreeMap::new(),
        &BTreeMap::new(),
        None,
    )
    .unwrap();
    assert_eq!(paid, 0);
    assert!(!licensed_mio_is_buyer_bound(&restored, CountryId(buyer), cleared, false));
    assert_eq!(
        aoww_core::sim::equipment_designs::equipment_design(&restored, aoww_types::CountryId(buyer), cleared).unwrap().design_team,
        None
    );
    assert!(production_licensing_valid(&restored));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn license_original_script_exact_version_name_direction_and_atomic_failures() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let (seller, buyer) = (data.tag("GER").unwrap(), data.tag("HUN").unwrap());
    w.research.researched[seller as usize].fill(true);
    activate_equipment_designs(&mut w, CountryId(seller));
    w.experience.army_experience[seller as usize] = 50_000;
    let (a, _) = aoww_core::sim::equipment_designs::create_player_design(
        &mut w,
        CountryId(seller),
        "light_tank_chassis_1",
        "LicenseScriptA",
        None,
        &BTreeMap::from([("main_armament_slot".into(), "tank_small_cannon".into())]),
    )
    .unwrap();
    let version_a = aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(seller), a).unwrap().version;
    assert_eq!(
        resolve_license_equipment_selector(&w, CountryId(seller), "light_tank_chassis_1", Some(version_a), None).unwrap(),
        LicenseSource::Equipment { design: a }
    );
    let (b, _) = aoww_core::sim::equipment_designs::create_player_design_with_upgrades(
        &mut w,
        CountryId(seller),
        "light_tank_chassis_1",
        "LicenseScriptB",
        Some(a),
        &BTreeMap::new(),
        &BTreeMap::from([("tank_nsb_engine_upgrade".into(), 1)]),
    )
    .unwrap();
    let version_b = aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(seller), b).unwrap().version;
    assert_eq!(
        resolve_script_license_equipment_selector(&w, CountryId(seller), "light_tank_chassis_1", Some(version_a), None, true).unwrap(),
        LicenseSource::Equipment { design: b }
    );
    assert_eq!(
        resolve_script_license_equipment_selector(
            &w,
            CountryId(seller),
            "light_tank_chassis_1",
            Some(version_b),
            Some("LicenseScriptA"),
            true
        )
        .unwrap(),
        LicenseSource::Equipment { design: a },
        "latest priority preserves explicit names and ignores numeric version"
    );
    assert!(!aoww_core::sim::licenses::license_versions::has_license_access(
        &w,
        aoww_types::CountryId(buyer),
        aoww_types::CountryId(seller)
    ));
    let before = w.commerce.equipment_market.production_licensing.imports.len();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!(
            "create_production_license={{target=HUN cost_factor=0 new_prioritised=no equipment={{type=light_tank_chassis_1 version={version_a}}}}}"
        )),
        seller,
    );
    assert_eq!(w.commerce.equipment_market.production_licensing.imports.len(), before + 1);
    let first = w.commerce.equipment_market.production_licensing.imports.last().unwrap();
    assert_eq!((first.seller, first.buyer), (seller, buyer));
    assert_eq!(first.source, LicenseSource::Equipment { design: a });
    let first_id = first.local_id;
    assert_eq!(
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(buyer), first_id).unwrap().plan,
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(seller), a).unwrap().plan
    );
    assert!(
        !aoww_core::sim::licenses::license_versions::has_license_access(&w, aoww_types::CountryId(buyer), aoww_types::CountryId(seller)),
        "direct script grant does not invent diplomatic access"
    );
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_production_license={target=HUN cost_factor=0 equipment={type=light_tank_chassis_1 version_name=LicenseScriptB}}"),
        seller,
    );
    assert_eq!(w.commerce.equipment_market.production_licensing.imports.len(), before + 2);
    let second = w.commerce.equipment_market.production_licensing.imports.last().unwrap();
    assert_eq!(second.source, LicenseSource::Equipment { design: b });
    assert_ne!(second.local_id, first_id);
    let selected =
        resolve_license_equipment_selector(&w, CountryId(seller), "light_tank_chassis_1", Some(version_b), Some("LicenseScriptB")).unwrap();
    assert_eq!(selected, LicenseSource::Equipment { design: b });
    for eq in [
        "type=light_tank_chassis_1 version=nan".to_string(),
        "type=light_tank_chassis_1 version=-1".into(),
        "type=light_tank_chassis_1 version=1.5".into(),
        "type=light_tank_chassis_1 version=9999999".into(),
        "type=light_tank_chassis_1 version_name=MissingVariant".into(),
        format!("type=light_tank_chassis_1 version={version_a} version_name=LicenseScriptB"),
    ] {
        let checksum = aoww_core::sim::world_day::checksum(&w);
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script(&format!("create_production_license={{target=HUN cost_factor=0 new_prioritised=no equipment={{{eq}}}}}")),
            seller,
        );
        assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum, "failed script selector leaves no partial request/import: {eq}");
    }
    let checksum = aoww_core::sim::world_day::checksum(&w);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_production_license={target=HUN cost_factor=nan equipment={type=light_tank_chassis_1 version_name=LicenseScriptA}}"),
        seller,
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
}
#[test]
fn imported_model_production_inventory_flows_and_survives_license_cancellation() {
    let mut w = fixture();
    let source = source_model(&mut w);
    let (license, id) = acquire(&mut w, 1, 0, LicenseSource::Equipment { design: source }, 1.0);
    assert_ne!(source, id);
    let slot = EquipmentType::Artillery.stock_slot().unwrap();
    // Six factories: even the 0.5 licensed speed, the 800 efficiency cap and a
    // first-day resource penalty still clear the 4.00 IC cost.
    let line = aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(1), id, 6, 0.0, None, true).unwrap();
    w.production.production_lines[1].iter_mut().find(|l| l.id == line).unwrap().efficiency = 800;
    w.state_grid.state_eff.fill(FULL);
    w.resources.state_resources[1][res::STEEL] = 100;
    let aggregate = w.equipment.stockpiles[1][slot];
    trade(&mut w);
    aoww_core::testkit::scenarios::production(&mut w);
    let made = w.equipment.named_inventory.stock[1].count(id);
    assert!(made > 0, "the imported design produces real stock");
    assert_eq!(w.equipment.stockpiles[1][slot], aggregate + made, "the aggregate matches the named licensed output");
    assert!(
        w.equipment.named_inventory.stock[1].1.range((id, 0)..=(id, u16::MAX)).next().is_none(),
        "own production on an imported design stays domestic without a sender"
    );
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
    // Cancellation after the minimum duration keeps the produced stock, and the
    // documented immutable import keeps producing afterwards.
    w.day += 30;
    assert!(
        aoww_core::sim::licenses::license_versions::cancel_named_production_license(&mut w, aoww_types::CountryId(2), license).is_err()
    );
    aoww_core::sim::licenses::license_versions::cancel_named_production_license(&mut w, aoww_types::CountryId(1), license).unwrap();
    assert_eq!(w.equipment.named_inventory.stock[1].count(id), made, "produced licensed stock survives cancellation");
    assert!(aoww_core::sim::equipment_designs::production_line_technology_ready(
        &w,
        aoww_types::CountryId(1),
        &w.production.production_lines[1][0]
    ));
    let checksum = aoww_core::sim::world_day::checksum(&w);
    let bytes = encode(&w).unwrap();
    let mut loaded = w.clone();
    decode(&mut loaded, bytes).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), checksum);
    for state in [&mut w, &mut loaded] {
        state.day += 1;
        trade(state);
        aoww_core::testkit::scenarios::production(state);
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    assert!(w.equipment.named_inventory.stock[1].count(id) > made, "the immutable import keeps producing after cancellation");
    assert!(aoww_core::sim::equipment_inventory::named_inventory_valid(&w));
}

const ANONYMOUS_MODELS: &str = r#"equipments={
 artillery_equipment={is_archetype=yes year=1930 build_cost_ic=3 resources={steel=1}}
 artillery_equipment_1={archetype=artillery_equipment year=1936 build_cost_ic=4}
 artillery_equipment_2={archetype=artillery_equipment parent=artillery_equipment_1 year=1939 build_cost_ic=7 resources={steel=3 tungsten=2}}
 light_tank_chassis={is_archetype=yes year=1930 build_cost_ic=2}
 light_tank_chassis_1={archetype=light_tank_chassis year=1936 build_cost_ic=4}
 light_tank_chassis_2={archetype=light_tank_chassis year=1940 build_cost_ic=6}
 medium_tank_chassis={is_archetype=yes year=1930 build_cost_ic=8}
 medium_tank_chassis_1={archetype=medium_tank_chassis year=1943 build_cost_ic=10}
}"#;
fn anonymous_fixture(models: &str) -> World {
    let mut w = fixture();
    let root = source_dir(models);
    let st = Arc::make_mut(&mut w.st);
    st.equipment = Arc::new(aoww_core::equipment::load(&root.join("common/units/equipment")).unwrap());
    st.license_catalog = LicenseCatalog::load(&root).unwrap();
    st.tech = Arc::new(TechData {
        techs: ["artillery_equipment_1", "artillery_equipment_2", "light_tank_chassis_1", "light_tank_chassis_2", "medium_tank_chassis_1"]
            .into_iter()
            .map(|model| Technology { id: model.into(), enables: vec![model.into()], ..Default::default() })
            .collect(),
        ..Default::default()
    });
    w.research.researched.iter_mut().for_each(|r| *r = vec![false; 5]);
    w.research.researched[0].fill(true);
    w.diplomacy.factions.leader.fill(None);
    std::fs::remove_dir_all(root).unwrap();
    w
}
fn anonymous_line(w: &mut World, kind: EquipmentType) -> u32 {
    let id = w.production.next_line_id;
    w.production.next_line_id += 1;
    w.production.production_lines[1].push(ProductionLine {
        id,
        equipment_type: kind,
        factories: 100,
        efficiency: 800,
        ..Default::default()
    });
    w.buildings.state_mil.fill(0);
    w.buildings.offsite_buildings.fill([0; 3]);
    w.buildings.offsite_buildings[1][1] = 100;
    w.state_grid.state_eff.fill(FULL);
    for r in &mut w.resources.state_resources {
        r.fill(1_000_000);
    }
    w.commerce.trade.res_shortage.fill([0.0; res::N]);
    id
}

#[test]
fn anonymous_license_selects_exact_model_cost_resources_and_actual_mic_once() {
    let mut w = anonymous_fixture(ANONYMOUS_MODELS);
    w.research.researched[1][0] = true;
    anonymous_line(&mut w, EquipmentType::Artillery);
    let line = w.production.production_lines[1][0];
    assert_eq!(
        aoww_core::sim::equipment_designs::selected_anonymous_production_model(&w, aoww_types::CountryId(1), EquipmentType::Artillery)
            .unwrap()
            .equipment,
        "artillery_equipment_1"
    );
    assert!(aoww_core::testkit::steps::create_license(&mut w, 0, 1, "artillery_equipment_2", 0.0));
    let plan =
        aoww_core::sim::equipment_designs::selected_anonymous_production_model(&w, aoww_types::CountryId(1), EquipmentType::Artillery)
            .unwrap();
    assert_eq!((plan.equipment.as_str(), plan.ic_cost), ("artillery_equipment_2", 700));
    assert_eq!((plan.resources[res::STEEL], plan.resources[res::TUNGSTEN]), (3, 2));
    assert_eq!(aoww_core::sim::equipment_designs::line_profile(&w, 1, &line), (plan.ic_cost, plan.resources));
    assert_eq!(line_resource_cost(&w, 1, &line, 0.0), plan.resources.map(f64::from));
    assert!(aoww_core::sim::equipment_designs::production_line_technology_ready(&w, aoww_types::CountryId(1), &line));
    let slot = EquipmentType::Artillery.stock_slot().unwrap();
    let factor = license_line_speed(&w, 1)[slot];
    close(
        factor,
        1.0 + w.st.defines.license_base_speed as f64
            + 3.0 * w.st.defines.license_speed_per_year as f64
            + w.st.defines.license_speed_not_faction as f64,
    );
    let mut domestic = w.clone();
    cancel_license(&mut domestic, 0, 1, "artillery_equipment_2");
    let a = w.equipment.stockpiles[1][slot];
    let b = domestic.equipment.stockpiles[1][slot];
    aoww_core::testkit::scenarios::try_production(&mut w).unwrap();
    aoww_core::testkit::scenarios::try_production(&mut domestic).unwrap();
    let made = w.equipment.stockpiles[1][slot] - a;
    let own = domestic.equipment.stockpiles[1][slot] - b;
    assert!(made > 0 && own > 0);
    let licensed_ic = made * 700 + w.production.production_lines[1][0].progress;
    let domestic_ic = own * 400 + domestic.production.production_lines[1][0].progress;
    assert!((licensed_ic as f64 - domestic_ic as f64 * factor).abs() < 2.0, "completed and partial work consume one MIC factor");
    let bytes = encode(&w).unwrap();
    let mut loaded = anonymous_fixture(ANONYMOUS_MODELS);
    decode(&mut loaded, bytes.clone()).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    assert_eq!(encode(&loaded).unwrap(), bytes);
    for state in [&mut w, &mut loaded] {
        cancel_license(state, 0, 1, "artillery_equipment_2");
        state.day += 1;
        aoww_core::testkit::scenarios::try_production(state).unwrap();
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&w));
    assert_eq!(aoww_core::sim::equipment_designs::line_profile(&w, 1, &line).0, 400);
}

#[test]
fn anonymous_license_speed_does_not_alias_distinct_tank_chassis_in_one_stock_slot() {
    let mut w = anonymous_fixture(ANONYMOUS_MODELS);
    w.research.researched[1][2] = true;
    let kind = EquipmentType::Tanks;
    let slot = kind.stock_slot().unwrap();
    let line = ProductionLine { equipment_type: kind, ..Default::default() };
    assert!(aoww_core::testkit::steps::create_license(&mut w, 0, 1, "medium_tank_chassis_1", 0.0));
    assert_eq!(
        aoww_core::sim::equipment_designs::selected_anonymous_production_model(&w, aoww_types::CountryId(1), kind).unwrap().equipment,
        "light_tank_chassis_1"
    );
    assert_eq!(license_line_speed(&w, 1)[slot], 1.0, "newer medium chassis is not this light-chassis category's output");
    assert_eq!(aoww_core::sim::equipment_designs::line_profile(&w, 1, &line).0, 400);
    assert!(aoww_core::testkit::steps::create_license(&mut w, 0, 1, "light_tank_chassis_2", 0.0));
    assert_eq!(
        aoww_core::sim::equipment_designs::selected_anonymous_production_model(&w, aoww_types::CountryId(1), kind).unwrap().equipment,
        "light_tank_chassis_2"
    );
    close(
        license_line_speed(&w, 1)[slot],
        1.0 + w.st.defines.license_base_speed as f64
            + 4.0 * w.st.defines.license_speed_per_year as f64
            + w.st.defines.license_speed_not_faction as f64,
    );
    assert_eq!(aoww_core::sim::equipment_designs::line_profile(&w, 1, &line).0, 600);
    w.research.researched[1][3] = true;
    assert_eq!(license_line_speed(&w, 1)[slot], 1.0, "the exact researched selected model is domestic");
}

#[test]
fn anonymous_production_does_not_authorize_locked_oldest_archetype_or_unknown_condition() {
    for (models, researched) in [
        (ANONYMOUS_MODELS, false),
        ("equipments={artillery_equipment={is_archetype=yes year=1930 build_cost_ic=3}}", true),
        (
            "equipments={artillery_equipment={is_archetype=yes year=1930 build_cost_ic=3} artillery_equipment_1={archetype=artillery_equipment year=1936 can_be_produced={not_implemented_native_gate=yes}}}",
            true,
        ),
        (
            "equipments={artillery_equipment={is_archetype=yes year=1930 build_cost_ic=3} artillery_equipment_1={archetype=artillery_equipment year=1936 can_be_produced={always=no}}}",
            true,
        ),
        (
            "equipments={artillery_equipment={is_archetype=yes year=1930 build_cost_ic=0} artillery_equipment_1={archetype=artillery_equipment year=1936}}",
            true,
        ),
        (
            "equipments={artillery_equipment={is_archetype=yes year=1930 build_cost_ic=3 module_slots={gun={required=yes allowed_module_categories={gun}}}} artillery_equipment_1={archetype=artillery_equipment year=1936}}",
            true,
        ),
    ] {
        let mut w = anonymous_fixture(models);
        w.research.researched[1][0] = researched;
        anonymous_line(&mut w, EquipmentType::Artillery);
        let line = w.production.production_lines[1][0];
        let before = w.equipment.stockpiles.clone();
        let progress = line.progress;
        assert!(
            aoww_core::sim::equipment_designs::selected_anonymous_production_model(&w, aoww_types::CountryId(1), EquipmentType::Artillery)
                .is_err()
        );
        assert!(!aoww_core::sim::equipment_designs::production_line_technology_ready(&w, aoww_types::CountryId(1), &line));
        assert_eq!(aoww_core::sim::equipment_designs::line_profile(&w, 1, &line), (i64::MAX, [0; res::N]));
        assert_eq!(line_resource_cost(&w, 1, &line, 0.0), [0.0; res::N]);
        aoww_core::testkit::scenarios::try_production(&mut w).unwrap();
        assert_eq!(w.equipment.stockpiles, before);
        assert_eq!(w.production.production_lines[1][0].progress, progress);
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native equipment and MIC license defines")]
fn native_anonymous_land_and_train_license_profiles_reach_production_and_restore() {
    let dir = aoww_core::testkit::game_dir().expect("installed native data is required");
    let mut w = anonymous_fixture(ANONYMOUS_MODELS);
    let st = Arc::make_mut(&mut w.st);
    st.equipment = Arc::new(aoww_core::equipment::load(&dir.join("common/units/equipment")).unwrap());
    st.license_catalog = LicenseCatalog::load(&dir).unwrap();
    st.tech = Arc::new(aoww_core::tech::load(&dir).unwrap());
    st.defines = Arc::new(aoww_core::defines::load(&dir.join("common/defines")).unwrap());
    let tech_count = w.st.tech.techs.len();
    w.research.researched.iter_mut().for_each(|r| *r = vec![false; tech_count]);
    for (tech, done) in w.st.tech.techs.iter().zip(&mut w.research.researched[1]) {
        *done = tech.enables.iter().any(|m| matches!(m.as_str(), "artillery_equipment_1" | "train_equipment_1"));
    }
    w.research.researched[0].fill(true);
    // This fixture replaces the complete technology catalog. Rebuild the same
    // derived caches as a legitimate grant before asserting exact save bytes.
    for owner in 0..w.st.n_countries {
        aoww_core::testkit::scenarios::refresh_technology_effects(&mut w, CountryId(owner as u16));
    }
    let artillery = anonymous_line(&mut w, EquipmentType::Artillery);
    let train = anonymous_line(&mut w, EquipmentType::Train);
    w.buildings.offsite_buildings[1][1] = 200;
    assert!(aoww_core::testkit::steps::create_license(&mut w, 0, 1, "artillery_equipment_2", 0.0));
    assert!(aoww_core::testkit::steps::create_license(&mut w, 0, 1, "train_equipment_2", 0.0));
    let slot = EquipmentType::Artillery.stock_slot().unwrap();
    let gun =
        aoww_core::sim::equipment_designs::selected_anonymous_production_model(&w, aoww_types::CountryId(1), EquipmentType::Artillery)
            .unwrap();
    let rail =
        aoww_core::sim::equipment_designs::selected_anonymous_production_model(&w, aoww_types::CountryId(1), EquipmentType::Train).unwrap();
    // Native artillery.txt 1939 model costs 4 IC with 2 steel/1 tungsten;
    // trains.txt 1940 model costs 50 IC with 1 steel. These are source oracles,
    // independent of the quoted profile and the old category constants.
    assert_eq!(
        (gun.equipment.as_str(), gun.ic_cost, gun.resources[res::STEEL], gun.resources[res::TUNGSTEN]),
        ("artillery_equipment_2", 400, 2, 1)
    );
    assert_eq!((rail.equipment.as_str(), rail.ic_cost, rail.resources[res::STEEL]), ("train_equipment_2", 5000, 1));
    for (id, plan) in [(artillery, &gun), (train, &rail)] {
        let line = w.production.production_lines[1].iter().find(|l| l.id == id).unwrap();
        assert!(aoww_core::sim::equipment_designs::production_line_technology_ready(&w, aoww_types::CountryId(1), line));
        assert_eq!(aoww_core::sim::equipment_designs::line_profile(&w, 1, line), (plan.ic_cost, plan.resources));
        assert_eq!(line_resource_cost(&w, 1, line, 0.0), plan.resources.map(f64::from));
    }
    close(license_line_speed(&w, 1)[slot], 0.5);
    close(license_train_line_speed(&w, 1), 0.45);
    let mut domestic = w.clone();
    cancel_license(&mut domestic, 0, 1, "artillery_equipment_2");
    cancel_license(&mut domestic, 0, 1, "train_equipment_2");
    let before = w.equipment.stockpiles[1][slot];
    let own_before = domestic.equipment.stockpiles[1][slot];
    let trains = w.equipment.train_stockpiles[1];
    let own_trains = domestic.equipment.train_stockpiles[1];
    aoww_core::testkit::scenarios::try_production(&mut w).unwrap();
    aoww_core::testkit::scenarios::try_production(&mut domestic).unwrap();
    let ic = |world: &World, id: u32, made: i64, cost: i64| {
        made * cost + world.production.production_lines[1].iter().find(|l| l.id == id).unwrap().progress
    };
    let gun_ic = ic(&w, artillery, w.equipment.stockpiles[1][slot] - before, 400);
    let own_gun_ic = ic(&domestic, artillery, domestic.equipment.stockpiles[1][slot] - own_before, 350);
    assert!((gun_ic as f64 - own_gun_ic as f64 * 0.5).abs() < 2.0);
    let rail_ic = ic(&w, train, w.equipment.train_stockpiles[1] - trains, 5000);
    let own_rail_ic = ic(&domestic, train, domestic.equipment.train_stockpiles[1] - own_trains, 7000);
    assert!((rail_ic as f64 - own_rail_ic as f64 * 0.45).abs() < 2.0);
    assert!(w.equipment.stockpiles[1][slot] > before);
    assert!(w.equipment.train_stockpiles[1] > trains);
    let (&model, &count) = w.logistics.train_inventory[1].0.iter().next().unwrap();
    assert_eq!(count, w.equipment.train_stockpiles[1] - trains);
    assert_eq!(aoww_core::sim::equipment_inventory::equipment_design_any(&w, model).unwrap().plan.equipment, "train_equipment_2");
    let bytes = encode(&w).unwrap();
    let expected = aoww_core::sim::world_day::checksum(&w);
    let mut loaded = w.clone();
    decode(&mut loaded, bytes.clone()).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), expected);
    assert_eq!(encode(&loaded).unwrap(), bytes);
    for state in [&mut w, &mut loaded] {
        cancel_license(state, 0, 1, "artillery_equipment_2");
        cancel_license(state, 0, 1, "train_equipment_2");
        state.day += 1;
        aoww_core::testkit::scenarios::try_production(state).unwrap();
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&w), aoww_core::sim::world_day::checksum(&loaded));
    assert!(aoww_core::testkit::scenarios::train_inventory_valid(&w));
}
